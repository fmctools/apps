//! Dates and times of day as the watch shows them, without a heap.

/// A day on the watch's calendar; year 0 means none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl Date {
    pub const NONE: Date = Date { year: 0, month: 0, day: 0 };

    pub fn is_none(self) -> bool {
        self.year == 0
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Text built into a small buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Line<N> {
    pub fn new() -> Self {
        Line { buf: [0; N], len: 0 }
    }

    pub fn push(&mut self, s: &str) -> &mut Self {
        for &b in s.as_bytes() {
            if self.len < N {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        self
    }

    pub fn num(&mut self, n: u32) -> &mut Self {
        let mut digits = [0u8; 10];
        let (mut n, mut i) = (n, 0);
        loop {
            digits[i] = b'0' + (n % 10) as u8;
            i += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        while i > 0 {
            i -= 1;
            if self.len < N {
                self.buf[self.len] = digits[i];
                self.len += 1;
            }
        }
        self
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

/// "9:05 AM" for a minute of the day.
pub fn time_of_day(minute: u16, out: &mut Line<16>) {
    let (h, m) = (minute / 60 % 24, minute % 60);
    out.num(u32::from(if h % 12 == 0 { 12 } else { h % 12 })).push(":");
    if m < 10 {
        out.push("0");
    }
    out.num(u32::from(m)).push(if h < 12 { " AM" } else { " PM" });
}

/// "Dec 3".
pub fn short_date(d: Date, out: &mut Line<32>) {
    out.push(MONTHS[(d.month.clamp(1, 12) - 1) as usize]).push(" ").num(u32::from(d.day));
}

/// Days from 2000-01-01 (proleptic Gregorian).
pub fn days(d: Date) -> i32 {
    let (y, m) = (i32::from(d.year), i32::from(d.month));
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + i32::from(d.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 730_425
}

/// Minutes from 2000-01-01 00:00 local time.
pub fn stamp(d: Date, minute: u16) -> i64 {
    i64::from(days(d)) * 1440 + i64::from(minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: u16, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn times_of_day() {
        let mut l = Line::new();
        time_of_day(0, &mut l);
        assert_eq!(l.as_str(), "12:00 AM");
        let mut l = Line::new();
        time_of_day(9 * 60 + 5, &mut l);
        assert_eq!(l.as_str(), "9:05 AM");
        let mut l = Line::new();
        time_of_day(12 * 60 + 30, &mut l);
        assert_eq!(l.as_str(), "12:30 PM");
        let mut l = Line::new();
        time_of_day(23 * 60 + 59, &mut l);
        assert_eq!(l.as_str(), "11:59 PM");
    }

    #[test]
    fn dates() {
        let mut l = Line::new();
        short_date(d(2026, 12, 3), &mut l);
        assert_eq!(l.as_str(), "Dec 3");
        assert_eq!(days(d(2000, 1, 1)), 0);
        assert_eq!(days(d(2000, 3, 1)), 60);
        assert_eq!(days(d(2027, 1, 1)) - days(d(2026, 12, 31)), 1);
        assert_eq!(stamp(d(2026, 12, 19), 5) - stamp(d(2026, 12, 18), 23 * 60 + 55), 10);
    }
}
