//! Whether Moody Teas is at a market today.
//!
//! The phone sends what it knows of the days ahead, and the watch answers from that with its own clock, also when
//! the phone is away. The block, as it rides in `MT1M` and `MT1G` (`card.rs`) and in the save blob:
//!
//! `from:u16` `days:u8` `count:u8`, then `count` (at most 2) times `offset:u8` `opens:u16` `closes:u16`
//! `name_len:u8` `name`.
//!
//! `from` is the phone's day when it sent the block, counted from the start of 2000. For the `days` days from then on
//! the block names every market day, so a day without one is a "No". A market is on day `from + offset`; `opens` and
//! `closes` are minutes of that day, all ones when the phone doesn't know them. `name` is the market's, UTF-8, at
//! most 32 bytes. Numbers are little-endian. Nothing here is about the member: it is the public market calendar.

use crate::card::Name;
use crate::line::Line;
use cmf_wp2_app::{HourFormat, time_of_day};

const NAME: usize = 32;
pub const STOPS: usize = 2;
/// The longest a block is.
pub const WRITTEN: usize = 4 + STOPS * (6 + NAME);
const UNKNOWN: u16 = u16::MAX;
const DAY_MINUTES: u16 = 24 * 60;

/// One day at a market.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stop {
    /// Days since the start of 2000.
    pub day: u32,
    pub opens: Option<u16>,
    pub closes: Option<u16>,
    pub name: Name,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Markets {
    from: u16,
    days: u8,
    stops: [Option<Stop>; STOPS],
}

/// The answer for one day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Today<'a> {
    /// The phone has not said, or said too long ago.
    Unknown,
    Yes(&'a Stop),
    /// With the next market the phone named, if any.
    No(Option<&'a Stop>),
}

impl Markets {
    pub fn read(bytes: &[u8]) -> Option<Markets> {
        let (&[low, high, days, count], mut rest) = bytes.split_first_chunk::<4>()?;
        let from = u16::from_le_bytes([low, high]);
        if days == 0 || usize::from(count) > STOPS {
            return None;
        }
        let mut stops = [None; STOPS];
        let mut after = 0;
        for stop in stops.iter_mut().take(usize::from(count)) {
            let (&[offset, o0, o1, c0, c1, length], tail) = rest.split_first_chunk::<6>()?;
            let (name, tail) = tail.split_at_checked(usize::from(length))?;
            let minutes = |low, high| match u16::from_le_bytes([low, high]) {
                UNKNOWN => Some(None),
                minute if minute < DAY_MINUTES => Some(Some(minute)),
                _ => None,
            };
            let day = u32::from(from) + u32::from(offset);
            // in the order of their days, the first of a day only
            if name.len() > NAME || day < after {
                return None;
            }
            *stop = Some(Stop { day, opens: minutes(o0, o1)?, closes: minutes(c0, c1)?, name: Name::new(name)? });
            after = day + 1;
            rest = tail;
        }
        rest.is_empty().then_some(Markets { from, days, stops })
    }

    /// The bytes `read` takes; gives the part of `out` it filled.
    pub fn write<'a>(&self, out: &'a mut [u8; WRITTEN]) -> &'a [u8] {
        out[..2].copy_from_slice(&self.from.to_le_bytes());
        out[2] = self.days;
        let mut at = 4;
        let mut count = 0;
        for stop in self.stops.iter().flatten() {
            let name = stop.name.as_str().as_bytes();
            out[at] = (stop.day - u32::from(self.from)) as u8;
            out[at + 1..at + 3].copy_from_slice(&stop.opens.unwrap_or(UNKNOWN).to_le_bytes());
            out[at + 3..at + 5].copy_from_slice(&stop.closes.unwrap_or(UNKNOWN).to_le_bytes());
            out[at + 5] = name.len() as u8;
            out[at + 6..at + 6 + name.len()].copy_from_slice(name);
            at += 6 + name.len();
            count += 1;
        }
        out[3] = count;
        &out[..at]
    }

    /// A named market day stays a "Yes" however old the block is; a "No" holds only for the days the phone covered.
    pub fn today(&self, day: u32) -> Today<'_> {
        if let Some(stop) = self.stops.iter().flatten().find(|stop| stop.day == day) {
            return Today::Yes(stop);
        }
        let from = u32::from(self.from);
        if day < from || day >= from + u32::from(self.days) {
            return Today::Unknown;
        }
        Today::No(self.stops.iter().flatten().find(|stop| stop.day > day))
    }
}

/// The month (1 to 12) and the day of the month of a day counted from the start of 2000.
fn date(day: u32) -> (u32, u32) {
    // days from 0000-03-01, in 400-year eras: Howard Hinnant's `civil_from_days`
    let days = day + 730_425;
    let of_era = days % 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * of_year + 2) / 153;
    (if march_month < 10 { march_month + 3 } else { march_month - 9 }, of_year - (153 * march_month + 2) / 5 + 1)
}

/// "Sat, Jan 9".
pub fn when(day: u32) -> Line {
    const WEEKDAYS: [&str; 7] = ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (month, of_month) = date(day);
    // the first day of 2000 was a Saturday
    Line::new().text(WEEKDAYS[(day % 7) as usize]).text(", ").text(MONTHS[(month as usize + 11) % 12]).text(" ").number(of_month)
}

/// "10:00 AM to 2:00 PM" ("10:00 to 14:00" on a 24 hour watch), or what of it the phone knew.
pub fn hours(stop: &Stop, format: HourFormat) -> Option<Line> {
    let time = |line: Line, minute: u16| line.text(time_of_day::of_day(format, i32::from(minute)).as_str());
    match (stop.opens, stop.closes) {
        (Some(opens), Some(closes)) => Some(time(time(Line::new(), opens).text(" to "), closes)),
        (Some(opens), None) => Some(time(Line::new().text("From "), opens)),
        (None, Some(closes)) => Some(time(Line::new().text("Until "), closes)),
        (None, None) => None,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::steep;
    use cmf_wp2_app::Time;

    pub fn day(year: u16, month: u8, of_month: u8) -> u32 {
        steep::seconds(&Time { year, month, day: of_month, ..Time::default() }) / 86_400
    }

    pub fn stop(day: u32, name: &str) -> Stop {
        Stop { day, opens: Some(600), closes: Some(840), name: Name::new(name.as_bytes()).unwrap() }
    }

    /// Sent on Friday 2026-12-18 for a week: a market on Sunday the 20th, the next one on 2027-01-09.
    pub fn sent() -> Markets {
        let from = day(2026, 12, 18);
        Markets { from: from as u16, days: 7, stops: [Some(stop(from + 2, "Riverside Winter Market")), Some(stop(day(2027, 1, 9), "Lakeview Market"))] }
    }

    #[test]
    fn yes_on_a_market_day_no_on_a_covered_day_and_unknown_past_what_the_phone_covered() {
        let markets = sent();
        let from = day(2026, 12, 18);
        let (sunday, january) = (markets.stops[0].unwrap(), markets.stops[1].unwrap());
        assert_eq!(markets.today(from), Today::No(Some(&sunday)));
        assert_eq!(markets.today(from + 2), Today::Yes(&sunday));
        assert_eq!(markets.today(from + 3), Today::No(Some(&january)));
        assert_eq!(markets.today(from + 6), Today::No(Some(&january)));
        assert_eq!(markets.today(from + 7), Today::Unknown);
        assert_eq!(markets.today(from - 1), Today::Unknown, "the clock went back");
        assert_eq!(markets.today(day(2027, 1, 9)), Today::Yes(&january), "a named day stays a yes");
        assert_eq!(markets.today(day(2027, 1, 10)), Today::Unknown);
        let none = Markets { from: from as u16, days: 7, stops: [None; STOPS] };
        assert_eq!(none.today(from + 1), Today::No(None));
    }

    #[test]
    fn written_and_read() {
        let mut out = [0; WRITTEN];
        let from = day(2026, 12, 18);
        let long = Stop { day: from + 255, opens: None, closes: Some(0), name: Name::new(&[b'a'; NAME]).unwrap() };
        let full = Markets { from: from as u16, days: 255, stops: [Some(long), None] };
        for markets in [sent(), full, Markets { from: 0, days: 1, stops: [None; STOPS] }] {
            assert_eq!(Markets::read(markets.write(&mut out)), Some(markets));
        }
        // the phone app's tests hold the same bytes
        let hex: String = sent().write(&mut out).iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, "782607020258024803175269766572736964652057696e746572204d61726b657416580248030f4c616b6576696577204d61726b6574");
    }

    #[test]
    fn refuses_anything_else() {
        let mut out = [0; WRITTEN];
        let good = sent().write(&mut out).to_vec();
        let with = |at: usize, value: u8| {
            let mut bad = good.clone();
            bad[at] = value;
            bad
        };
        let swapped = Markets { from: 100, days: 7, stops: [Some(stop(105, "b")), Some(stop(105, "a"))] };
        let mut second = [0; WRITTEN];
        let bad = [
            good[..good.len() - 1].to_vec(),
            [&good[..], &[0]].concat(),
            with(2, 0),
            with(3, 3),
            with(6, 0x06),
            with(8, 0x06),
            with(9, 33),
            with(10, b'\n'),
            swapped.write(&mut second).to_vec(),
            vec![],
        ];
        for block in bad {
            assert_eq!(Markets::read(&block), None, "{block:?}");
        }
    }

    #[test]
    fn days_and_hours_as_they_are_written() {
        assert_eq!(when(0).as_str(), "Sat, Jan 1");
        assert_eq!(when(day(2026, 12, 20)).as_str(), "Sun, Dec 20");
        assert_eq!(when(day(2027, 1, 9)).as_str(), "Sat, Jan 9");
        assert_eq!(when(day(2028, 2, 29)).as_str(), "Tue, Feb 29");
        assert_eq!(when(day(2028, 3, 1)).as_str(), "Wed, Mar 1");
        assert_eq!(when(day(2099, 12, 31)).as_str(), "Thu, Dec 31");
        assert_eq!(hours(&stop(0, ""), HourFormat::Twelve).unwrap().as_str(), "10:00 AM to 2:00 PM");
        assert_eq!(hours(&stop(0, ""), HourFormat::TwentyFour).unwrap().as_str(), "10:00 to 14:00");
        let odd = |opens, closes| hours(&Stop { opens, closes, ..stop(0, "") }, HourFormat::Twelve);
        assert_eq!(odd(Some(0), Some(725)).unwrap().as_str(), "12:00 AM to 12:05 PM");
        assert_eq!(odd(Some(450), None).unwrap().as_str(), "From 7:30 AM");
        assert_eq!(odd(None, Some(1439)).unwrap().as_str(), "Until 11:59 PM");
        assert!(odd(None, None).is_none());
        let odd = |opens, closes| hours(&Stop { opens, closes, ..stop(0, "") }, HourFormat::TwentyFour);
        assert_eq!(odd(Some(0), Some(725)).unwrap().as_str(), "00:00 to 12:05");
        assert_eq!(odd(Some(450), None).unwrap().as_str(), "From 07:30");
    }
}
