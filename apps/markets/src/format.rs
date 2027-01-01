//! The texts the screens and the widget card show: prices with thousands separators, signed changes, times.
//! ASCII only (the watch's font has ASCII and Cyrillic), integers only.

use crate::parse::{SCALE, SCALE_DIGITS, div_round};
use cmf_wp2_app::{HourFormat, time_of_day};

/// A short text built in place; what doesn't fit is cut.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Line {
    buf: [u8; 48],
    len: usize,
}

impl Line {
    pub const fn new() -> Line {
        Line { buf: [0; 48], len: 0 }
    }

    pub fn of(s: &str) -> Line {
        let mut l = Line::new();
        l.push(s);
        l
    }

    pub fn push(&mut self, s: &str) {
        for c in s.bytes() {
            self.byte(c);
        }
    }

    pub fn byte(&mut self, c: u8) {
        if self.len < self.buf.len() && c.is_ascii() {
            self.buf[self.len] = c;
            self.len += 1;
        }
    }

    /// `n` in decimal, at least `width` digits (zero padded), with a `,` every three digits if `commas`.
    pub fn uint(&mut self, n: u64, width: usize, commas: bool) {
        let mut d = [0u8; 20];
        let (mut i, mut v) = (0, n);
        while (v > 0 || i < width.max(1)) && i < d.len() {
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            i += 1;
        }
        while i > 0 {
            i -= 1;
            self.byte(d[i]);
            if commas && i > 0 && i % 3 == 0 {
                self.byte(b',');
            }
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl core::fmt::Debug for Line {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

/// The decimals a price is shown with: the instrument's, or 4 below 1 so a cheap coin isn't "0.00".
pub fn decimals(price: i64, wanted: u8) -> u8 {
    if price.unsigned_abs() < SCALE as u64 { 4 } else { wanted.min(SCALE_DIGITS as u8) }
}

/// A price ×[`SCALE`] as "7,344.73" with `decimals` (0-4), rounded half away from zero.
pub fn price(p: i64, decimals: u8) -> Line {
    let d = decimals.min(SCALE_DIGITS as u8) as u32;
    let q = div_round(p, 10i64.pow(SCALE_DIGITS as u32 - d));
    let unit = 10u64.pow(d);
    let mut l = Line::new();
    if q < 0 {
        l.byte(b'-');
    }
    let a = q.unsigned_abs();
    l.uint(a / unit, 1, true);
    if d > 0 {
        l.byte(b'.');
        l.uint(a % unit, d as usize, false);
    }
    l
}

/// A change in hundredths of a percent as "+0.65%", "-12.30%", "0.00%".
pub fn change(bp: i32) -> Line {
    let mut l = Line::new();
    match bp.signum() {
        1 => l.byte(b'+'),
        -1 => l.byte(b'-'),
        _ => {}
    }
    let a = bp.unsigned_abs() as u64;
    l.uint(a / 100, 1, false);
    l.byte(b'.');
    l.uint(a % 100, 2, false);
    l.byte(b'%');
    l
}

/// "14:05", or "2:05 PM" on 12 hours, of wall-clock minutes.
pub fn hhmm(wall: i32, hours: HourFormat) -> Line {
    Line::of(time_of_day::of_day(hours, wall).as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_with_separators() {
        assert_eq!(price(73_447_300, 2).as_str(), "7,344.73");
        assert_eq!(price(600_707_500, 2).as_str(), "60,070.75");
        assert_eq!(price(591_050_000, 0).as_str(), "59,105");
        assert_eq!(price(591_055_000, 0).as_str(), "59,106"); // rounded
        assert_eq!(price(717_800, 2).as_str(), "71.78");
        assert_eq!(price(9_999_950, 2).as_str(), "1,000.00"); // 999.995 rounds up a digit
        assert_eq!(price(0, 2).as_str(), "0.00");
        assert_eq!(price(1_234, 4).as_str(), "0.1234");
        assert_eq!(price(-12_345_000, 2).as_str(), "-1,234.50");
        assert_eq!(price(123_456_789_012_345_678, 2).as_str(), "12,345,678,901,234.57");
        assert_eq!(price(i64::MAX, 0).as_str(), "922,337,203,685,478");
        assert_eq!(price(i64::MIN + 1, 4).as_str(), "-922,337,203,685,477.5807");
    }

    #[test]
    fn small_prices_get_more_decimals() {
        assert_eq!(decimals(9_999, 2), 4);
        assert_eq!(decimals(10_000, 2), 2);
        assert_eq!(decimals(591_050_000, 0), 0);
        assert_eq!(decimals(-5, 0), 4);
        assert_eq!(price(41, decimals(41, 2)).as_str(), "0.0041");
    }

    #[test]
    fn signed_changes() {
        assert_eq!(change(65).as_str(), "+0.65%");
        assert_eq!(change(-70).as_str(), "-0.70%");
        assert_eq!(change(0).as_str(), "0.00%");
        assert_eq!(change(-1230).as_str(), "-12.30%");
        assert_eq!(change(5).as_str(), "+0.05%");
        assert_eq!(change(i32::MIN).as_str(), "-21474836.48%");
    }

    #[test]
    fn times() {
        let (t, tf) = (HourFormat::Twelve, HourFormat::TwentyFour);
        assert_eq!(hhmm(14 * 60 + 5, tf).as_str(), "14:05");
        assert_eq!(hhmm(1440 * 20_000 + 59, tf).as_str(), "00:59");
        assert_eq!(hhmm(-1, tf).as_str(), "23:59");
        assert_eq!(hhmm(14 * 60 + 5, t).as_str(), "2:05 PM");
        assert_eq!(hhmm(1440 * 20_000 + 59, t).as_str(), "12:59 AM");
    }

    #[test]
    fn line_cuts_and_keeps_ascii() {
        let mut l = Line::of("ab€c");
        assert_eq!(l.as_str(), "abc");
        for _ in 0..60 {
            l.push("x");
        }
        assert_eq!(l.len(), 48);
    }
}
