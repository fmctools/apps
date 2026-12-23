//! Local times as minutes since 2000, and how the screen writes them.

use crate::line::Line;
use companion_rpc::clock::{self, Hours};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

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

/// The date of a day from 2000-01-01.
pub fn date(days: i32) -> Date {
    let z = days + 730_425; // days from 0000-03-01
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i32::from(month <= 2);
    Date { year: year as u16, month: month as u8, day: day as u8 }
}

/// Minutes from 2000-01-01 00:00 local time.
pub fn stamp(d: Date, minute: u16) -> u32 {
    (days(d).max(0) as u32) * 1440 + u32::from(minute)
}

/// "9:05 AM" (or "09:05" on a 24 hour clock) for the minute of the day of a stamp.
pub fn time_of_day(stamp: u32, hours: Hours, out: &mut Line<32>) {
    out.push(clock::of_day(hours, (stamp % 1440) as i32).as_str());
}

/// "Today, 9:05 AM", "Yesterday, 11:40 PM" or "Dec 3, 9:05 AM".
pub fn when(stamp: u32, today: u32, hours: Hours, out: &mut Line<32>) {
    let day = stamp / 1440;
    if day == today {
        out.push("Today");
    } else if day + 1 == today {
        out.push("Yesterday");
    } else {
        let d = date(day as i32);
        out.push(MONTHS[(d.month.clamp(1, 12) - 1) as usize]).push(" ").num(d.day.into());
    }
    out.push(", ");
    time_of_day(stamp, hours, out);
}

/// "35m", "2h 5m", "3d 4h".
pub fn span(minutes: u32, out: &mut Line<32>) {
    if minutes < 60 {
        out.num(minutes).push("m");
    } else if minutes < 1440 {
        out.num(minutes / 60).push("h ").num(minutes % 60).push("m");
    } else {
        out.num(minutes / 1440).push("d ").num(minutes % 1440 / 60).push("h");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(year: u16, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn days_and_dates_round_trip() {
        assert_eq!(days(d(2000, 1, 1)), 0);
        assert_eq!(days(d(2000, 3, 1)), 60);
        assert_eq!(days(d(2027, 1, 1)) - days(d(2026, 12, 31)), 1);
        for n in [0, 59, 60, 365, 9_480, 9_850, 20_000] {
            assert_eq!(days(date(n)), n);
        }
        assert_eq!(date(days(d(2026, 12, 20))), d(2026, 12, 20));
        assert_eq!(date(days(d(2028, 2, 29))), d(2028, 2, 29));
    }

    #[test]
    fn times_and_spans() {
        let day = days(d(2026, 12, 20)) as u32;
        let s = stamp(d(2026, 12, 20), 9 * 60 + 5);
        let text = |f: &dyn Fn(&mut Line<32>)| {
            let mut l = Line::new();
            f(&mut l);
            l
        };
        let t = Hours::Twelve;
        assert_eq!(text(&|l| when(s, day, t, l)).as_str(), "Today, 9:05 AM");
        assert_eq!(text(&|l| when(s, day + 1, t, l)).as_str(), "Yesterday, 9:05 AM");
        assert_eq!(text(&|l| when(s - 17 * 1440 - 9 * 60, day, t, l)).as_str(), "Dec 3, 12:05 AM");
        assert_eq!(text(&|l| when(stamp(d(2026, 12, 20), 23 * 60 + 59), day, t, l)).as_str(), "Today, 11:59 PM");
        let tf = Hours::TwentyFour;
        assert_eq!(text(&|l| when(s, day, tf, l)).as_str(), "Today, 09:05");
        assert_eq!(text(&|l| when(s - 17 * 1440 - 9 * 60, day, tf, l)).as_str(), "Dec 3, 00:05");
        assert_eq!(text(&|l| when(stamp(d(2026, 12, 20), 23 * 60 + 59), day, tf, l)).as_str(), "Today, 23:59");
        assert_eq!(text(&|l| span(0, l)).as_str(), "0m");
        assert_eq!(text(&|l| span(59, l)).as_str(), "59m");
        assert_eq!(text(&|l| span(125, l)).as_str(), "2h 5m");
        assert_eq!(text(&|l| span(3 * 1440 + 4 * 60 + 30, l)).as_str(), "3d 4h");
    }
}
