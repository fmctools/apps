//! 12 or 24 hour times of day, chosen on the phone.
//!
//! The watch has no clock setting an app can read, so an app that shows times of day keeps the choice in its own
//! storage on the phone: key [`KEY`], value `12` or `24`, set by its `settings.html`. With no value the app keeps the
//! format it always had. The app asks with [`Fetch`] when it opens, keeps the answer in its saved state
//! ([`Hours::to_byte`]) and formats with [`time`], [`hour`] or [`of_day`].
//!
//! ```text
//! 24 hours   "09:05"     "09:00"
//! 12 hours   "9:05 AM"   "9 AM"
//! ```

use crate::{Call, Got, Msg, OK, storage_get, storage_length};

/// The phone storage key.
pub const KEY: &str = "clock";

/// The format of a time of day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hours {
    Twelve,
    TwentyFour,
}

impl Hours {
    /// The stored value: `12` or `24`, spaces around it allowed; anything else is `None`.
    pub fn parse(value: &[u8]) -> Option<Hours> {
        match value.trim_ascii() {
            b"12" => Some(Hours::Twelve),
            b"24" => Some(Hours::TwentyFour),
            _ => None,
        }
    }

    /// One byte for an app's saved state: 12 or 24.
    pub fn to_byte(self) -> u8 {
        match self {
            Hours::Twelve => 12,
            Hours::TwentyFour => 24,
        }
    }

    /// The other way; `None` for any other byte (state saved before there was a choice).
    pub fn from_byte(b: u8) -> Option<Hours> {
        match b {
            12 => Some(Hours::Twelve),
            24 => Some(Hours::TwentyFour),
            _ => None,
        }
    }
}

/// `hour` (0-23) on a 12 hour clock and whether it's PM: 0 is 12 AM, 12 is 12 PM.
pub fn twelve(hour: u8) -> (u8, bool) {
    let h = hour % 24;
    (if h % 12 == 0 { 12 } else { h % 12 }, h >= 12)
}

/// A formatted time of day, at most 8 bytes of ASCII.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Time {
    buf: [u8; 8],
    len: u8,
}

impl Time {
    fn new() -> Time {
        Time { buf: [0; 8], len: 0 }
    }

    fn push(&mut self, b: &[u8]) -> &mut Time {
        let at = self.len as usize;
        let end = (at + b.len()).min(self.buf.len());
        self.buf[at..end].copy_from_slice(&b[..end - at]);
        self.len = end as u8;
        self
    }

    fn two(&mut self, n: u8) -> &mut Time {
        self.push(&[b'0' + n / 10 % 10, b'0' + n % 10])
    }

    fn one_or_two(&mut self, n: u8) -> &mut Time {
        if n >= 10 { self.two(n) } else { self.push(&[b'0' + n]) }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }
}

impl core::fmt::Display for Time {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl core::fmt::Debug for Time {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

/// "09:05" or "9:05 AM".
pub fn time(hours: Hours, hour: u8, minute: u8) -> Time {
    let mut t = Time::new();
    match hours {
        Hours::TwentyFour => {
            t.two(hour % 24).push(b":").two(minute % 60);
        }
        Hours::Twelve => {
            let (h, pm) = twelve(hour);
            t.one_or_two(h).push(b":").two(minute % 60).push(if pm { b" PM" } else { b" AM" });
        }
    }
    t
}

/// A whole hour: "09:00" or "9 AM".
pub fn hour(hours: Hours, hour: u8) -> Time {
    match hours {
        Hours::TwentyFour => time(hours, hour, 0),
        Hours::Twelve => {
            let (h, pm) = twelve(hour);
            let mut t = Time::new();
            t.one_or_two(h).push(if pm { b" PM" } else { b" AM" });
            t
        }
    }
}

/// [`time`] of minutes from midnight, any day: 1445 is 00:05, -1 is 23:59.
pub fn of_day(hours: Hours, minutes: i32) -> Time {
    let m = minutes.rem_euclid(1440);
    time(hours, (m / 60) as u8, (m % 60) as u8)
}

/// The longest wait between two tries while the phone does not answer.
const LONGEST_MS: u32 = 60_000;

/// Asks the phone for the choice: [`Fetch::start`] when the app opens and on `RESUME`, send what [`Fetch::due`]
/// gives, and pass every message from `api.recv` to [`Fetch::take`].
pub struct Fetch {
    call: Call,
    want: usize,
    value: [u8; 4],
}

impl Fetch {
    pub const fn new() -> Fetch {
        Fetch { call: Call::new(LONGEST_MS), want: 0, value: [0; 4] }
    }

    /// Ask now.
    pub fn start(&mut self, now: u32) {
        self.call.now(now);
    }

    /// The request to send now, if one is due; `ids` is the app's counter shared by its calls.
    pub fn due(&mut self, now: u32, ids: &mut u8) -> Option<Msg> {
        let id = self.call.due(now, ids)?;
        storage_get(id, KEY)
    }

    /// Ms until [`Fetch::due`] has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// One message from the phone. `Some(choice)` once it answered: `Some(None)` when nothing usable is stored, so
    /// the app's own format applies. `None` for anything else, including an error: the app keeps what it has.
    pub fn take(&mut self, m: &[u8]) -> Option<Option<Hours>> {
        match self.call.take(m) {
            Got::Record { index, record, last, .. } => {
                if index == 0 {
                    self.want = storage_length(record).map_or(0, usize::from);
                } else if index == 1 {
                    let n = record.len().min(self.value.len());
                    self.value[..n].copy_from_slice(&record[..n]);
                }
                if !last {
                    return None;
                }
                let n = self.want.min(self.value.len());
                Some(if self.want > self.value.len() { None } else { Hours::parse(&self.value[..n]) })
            }
            Got::Status(OK) => Some(None),
            Got::Status(_) | Got::Nothing => None,
        }
    }
}

impl Default for Fetch {
    fn default() -> Fetch {
        Fetch::new()
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    // "R1A id status index total record"
    fn reply(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
        let mut m = std::vec![b'R', b'1', b'A', id, status, index, total];
        m.extend_from_slice(record);
        m
    }

    fn stored(value: &[u8]) -> Option<Option<Hours>> {
        let mut f = Fetch::new();
        let mut ids = 0;
        f.start(0);
        let msg = f.due(0, &mut ids).unwrap();
        assert_eq!(&msg.as_bytes()[3..], b"\x01\x60clock");
        let len = (value.len() as u16).to_le_bytes();
        assert_eq!(f.take(&reply(1, OK, 0, 2, &len)), None);
        f.take(&reply(1, OK, 1, 2, value))
    }

    #[test]
    fn formats() {
        let (t, tf) = (Hours::Twelve, Hours::TwentyFour);
        assert_eq!(time(tf, 9, 5).as_str(), "09:05");
        assert_eq!(time(tf, 23, 59).as_str(), "23:59");
        assert_eq!(time(t, 0, 0).as_str(), "12:00 AM");
        assert_eq!(time(t, 9, 5).as_str(), "9:05 AM");
        assert_eq!(time(t, 12, 30).as_str(), "12:30 PM");
        assert_eq!(time(t, 23, 59).as_str(), "11:59 PM");
        assert_eq!(hour(tf, 7).as_str(), "07:00");
        assert_eq!(hour(t, 0).as_str(), "12 AM");
        assert_eq!(hour(t, 13).as_str(), "1 PM");
        assert_eq!(of_day(tf, 1440 * 3 + 65).as_str(), "01:05");
        assert_eq!(of_day(t, -1).as_str(), "11:59 PM");
        assert_eq!(std::format!("{}", time(t, 10, 0)), "10:00 AM");
    }

    #[test]
    fn bytes_round_trip() {
        for h in [Hours::Twelve, Hours::TwentyFour] {
            assert_eq!(Hours::from_byte(h.to_byte()), Some(h));
        }
        assert_eq!(Hours::from_byte(0), None);
        assert_eq!(Hours::parse(b" 12\n"), Some(Hours::Twelve));
        assert_eq!(Hours::parse(b"12h"), None);
    }

    #[test]
    fn reads_the_phone() {
        assert_eq!(stored(b"12"), Some(Some(Hours::Twelve)));
        assert_eq!(stored(b"24"), Some(Some(Hours::TwentyFour)));
        assert_eq!(stored(b"x"), Some(None));
        // nothing stored: OK with no records
        let mut f = Fetch::new();
        let mut ids = 7;
        f.start(0);
        f.due(0, &mut ids).unwrap();
        assert_eq!(f.take(&reply(7, 9, 0, 0, b"")), None, "another call's id");
        assert_eq!(f.take(&reply(8, OK, 0, 0, b"")), Some(None));
        // an error keeps what the app has
        f.start(10);
        f.due(10, &mut ids).unwrap();
        assert_eq!(f.take(&reply(9, crate::UNAVAILABLE, 0, 0, b"")), None);
        // a long value is not a choice
        let mut f = Fetch::new();
        let mut ids = 0;
        f.start(0);
        f.due(0, &mut ids).unwrap();
        assert_eq!(f.take(&reply(1, OK, 0, 2, &300u16.to_le_bytes())), None);
        assert_eq!(f.take(&reply(1, OK, 1, 2, b"12")), Some(None));
    }

    #[test]
    fn retries_while_the_phone_is_silent() {
        let mut f = Fetch::new();
        let mut ids = 0;
        f.start(0);
        assert!(f.due(0, &mut ids).is_some());
        assert!(f.due(1000, &mut ids).is_none());
        assert_eq!(f.wait(1000), 2000);
        assert!(f.due(3000, &mut ids).is_some());
    }
}
