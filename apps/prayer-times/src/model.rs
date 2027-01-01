//! What the app knows and stores, and the day's plan: which prayer is next, how long until it, what the widget card
//! says. No `Api` here: the device loop hands in the clock and the phone's answers.
//!
//! The location is personal: the phone sends it rounded to 0.1° (about 11 km) with the town's name; the watch keeps
//! both in its app storage only (the name folded to what its font draws, `text::fold_place`), never logs them and
//! never sends them anywhere.

use crate::astro::{self, HighLat, Params, ASR, DHUHR, FAJR, ISHA, MAGHRIB, METHODS, N};
use crate::hijri;
use crate::text::{hhmm, place_ok, Place, Text, PLACE_MAX};
use cmf_wp2_app::HourFormat;

pub const NAMES: [&str; N] = ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"];
/// The five prayers (sunrise is shown, never "next").
pub const PRAYERS: [usize; 5] = [FAJR, DHUHR, ASR, MAGHRIB, ISHA];

pub const METHOD_NAMES: [&str; 5] = ["Egyptian", "MWL", "Umm al-Qura", "ISNA", "Karachi"];
pub const HIGH_LAT_NAMES: [&str; 3] = ["Angle", "1/7 night", "Mid night"];
/// Limits of the settings.
pub const TUNE_MAX: i8 = 30;
pub const HIJRI_MAX: i8 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    /// Index into [`METHODS`]; 0 Egyptian.
    pub method: u8,
    pub hanafi: bool,
    /// 0 angle-based, 1 a seventh of the night, 2 middle of the night.
    pub high_lat: u8,
    /// No alarm at a prayer and no countdown on the watch face.
    pub quiet: bool,
    /// Days added to the tabular Hijri date.
    pub hijri: i8,
    /// Minutes added to each time, Fajr .. Isha.
    pub tune: [i8; N],
}

impl Settings {
    pub const DEFAULT: Settings = Settings { method: 0, hanafi: false, high_lat: 0, quiet: false, hijri: 0, tune: [0; N] };

    pub fn params(&self, ramadan: bool) -> Params {
        Params {
            method: METHODS[self.method as usize % METHODS.len()],
            asr_factor: if self.hanafi { 2 } else { 1 },
            high_lat: match self.high_lat {
                1 => HighLat::Seventh,
                2 => HighLat::Middle,
                _ => HighLat::Angle,
            },
            ramadan,
        }
    }
}

/// Where the times are for, rounded to 0.1°, and when the phone last gave it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Location {
    pub lat_d10: i16,
    pub lon_d10: i16,
    /// Local wall-clock minute (from 1970-01-01 00:00) it was set or last confirmed.
    pub set_min: i32,
    /// The town, folded to the font; empty when the phone gave none we can draw (or the GPS builds stored it).
    pub place: Place,
}

/// Ask the phone again when the location is older than this.
pub const STALE_MIN: i64 = 24 * 60;
/// An answer this far (0.1°) from the stored location in latitude or longitude is a move: stored, times recomputed.
pub const MOVE_D10: i32 = 2;

/// Local wall-clock minutes from 1970-01-01 00:00.
pub fn wall_min(y: i32, m: u32, d: u32, hour: u32, minute: u32) -> i64 {
    astro::days_from_civil(y, m, d) * 1440 + (hour * 60 + minute) as i64
}

impl Location {
    /// The phone's 0.1° position and town set at wall minute `now`; `None` out of range.
    pub fn from_phone(lat_d10: i16, lon_d10: i16, place: Place, now: i64) -> Option<Location> {
        // 180°E and 180°W are one meridian
        let lon = if lon_d10 == -1800 { 1800 } else { lon_d10 };
        let ok = (-900..=900).contains(&lat_d10) && (-1800..=1800).contains(&lon);
        ok.then_some(Location { lat_d10, lon_d10: lon, set_min: now.clamp(0, i32::MAX as i64) as i32, place })
    }

    /// The local day it was set, days from 1970-01-01.
    pub fn set_day(&self) -> i64 {
        (self.set_min as i64).div_euclid(1440)
    }

    /// `other` is [`MOVE_D10`] or more away in latitude or longitude (across the date line too).
    pub fn moved(&self, other: &Location) -> bool {
        let dlat = (self.lat_d10 as i32 - other.lat_d10 as i32).abs();
        let dlon = (self.lon_d10 as i32 - other.lon_d10 as i32).abs();
        dlat >= MOVE_D10 || dlon.min(3600 - dlon) >= MOVE_D10
    }

    /// "30.0°N 31.2°E".
    pub fn text(&self) -> Text<48> {
        let mut t = Text::new();
        for (v, pos, neg, sep) in [(self.lat_d10, "N", "S", " "), (self.lon_d10, "E", "W", "")] {
            let a = v.unsigned_abs() as u32;
            t.num(a / 10, 1).push(".").num(a % 10, 1).push("\u{b0}").push(if v < 0 { neg } else { pos }).push(sep);
        }
        t
    }
}

/// Whether to ask the phone: no location, one set [`STALE_MIN`] or more ago, or the clock is unknown or went back
/// (a new time zone: a journey).
pub fn stale(loc: Option<&Location>, now: Option<i64>) -> bool {
    match (loc, now) {
        (Some(l), Some(now)) => !(0..STALE_MIN).contains(&(now - l.set_min as i64)),
        _ => true,
    }
}

/// What a location from the phone did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Took {
    /// The first one, or a move: storage must be written and the times change.
    Saved,
    /// Within [`MOVE_D10`] of the stored one: only its time moved, in RAM (no NAND write for nothing); the stored
    /// town stays.
    Refreshed,
}

/// Everything in storage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stored {
    pub settings: Settings,
    pub location: Option<Location>,
}

const MAGIC: &[u8; 2] = b"PT";
/// 3: the town's name after the settings. 2: the location's time is a wall minute (22 bytes, no name). 1 (the GPS
/// builds): the day of the fix, loaded as its midnight.
const VERSION: u8 = 3;
/// Versions 1 and 2.
const BLOB_OLD: usize = 22;
/// `len:u8 ‖ name` padded to [`PLACE_MAX`].
pub const BLOB: usize = BLOB_OLD + 1 + PLACE_MAX;

impl Stored {
    pub const EMPTY: Stored = Stored { settings: Settings::DEFAULT, location: None };

    /// A location from the phone.
    pub fn take(&mut self, new: Location) -> Took {
        match &mut self.location {
            Some(l) if !l.moved(&new) => {
                l.set_min = new.set_min;
                Took::Refreshed
            }
            _ => {
                self.location = Some(new);
                Took::Saved
            }
        }
    }

    pub fn encode(&self) -> [u8; BLOB] {
        let mut b = [0u8; BLOB];
        b[..2].copy_from_slice(MAGIC);
        b[2] = VERSION;
        let loc = self.location.unwrap_or(Location { lat_d10: 0, lon_d10: 0, set_min: 0, place: Place::new() });
        b[3] = self.location.is_some() as u8;
        b[4..6].copy_from_slice(&loc.lat_d10.to_le_bytes());
        b[6..8].copy_from_slice(&loc.lon_d10.to_le_bytes());
        b[8..12].copy_from_slice(&loc.set_min.to_le_bytes());
        let s = &self.settings;
        b[12] = s.method;
        b[13] = s.hanafi as u8 | (s.quiet as u8) << 1; // builds before 0.2 wrote 0 or 1: their alerts are on
        b[14] = s.high_lat;
        b[15] = s.hijri as u8;
        for i in 0..N {
            b[16 + i] = s.tune[i] as u8;
        }
        let name = loc.place.as_str().as_bytes();
        b[BLOB_OLD] = name.len() as u8;
        b[BLOB_OLD + 1..BLOB_OLD + 1 + name.len()].copy_from_slice(name);
        b
    }

    /// `None` for anything that is not a blob [`encode`](Self::encode) wrote, now or as version 1 or 2 (no town;
    /// version 1's GPS location is 0.1° too, and kept): the app then starts empty.
    pub fn decode(b: &[u8]) -> Option<Stored> {
        let size = if b.len() > 2 && b[2] < 3 { BLOB_OLD } else { BLOB };
        if b.len() != size || &b[..2] != MAGIC || !(1..=VERSION).contains(&b[2]) || b[3] > 1 {
            return None;
        }
        let i16_at = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
        let at = i32::from_le_bytes([b[8], b[9], b[10], b[11]]);
        let set_min = if b[2] == 1 { at.checked_mul(1440)? } else { at };
        let mut place = Place::new();
        if size == BLOB {
            let name = b[BLOB_OLD + 1..].get(..b[BLOB_OLD] as usize)?;
            if !place_ok(name) {
                return None;
            }
            place.push(core::str::from_utf8(name).ok()?);
        }
        let location = (b[3] == 1).then_some(Location { lat_d10: i16_at(4), lon_d10: i16_at(6), set_min, place });
        if location.is_some_and(|l| l.lat_d10.abs() > 900 || l.lon_d10.abs() > 1800) {
            return None;
        }
        let mut tune = [0i8; N];
        for i in 0..N {
            tune[i] = b[16 + i] as i8;
        }
        let s = Settings { method: b[12], hanafi: b[13] & 1 != 0, quiet: b[13] & 2 != 0, high_lat: b[14], hijri: b[15] as i8, tune };
        let ok = (s.method as usize) < METHODS.len()
            && b[13] <= 3
            && (s.high_lat as usize) < HIGH_LAT_NAMES.len()
            && s.hijri.abs() <= HIJRI_MAX
            && tune.iter().all(|t| t.abs() <= TUNE_MAX);
        ok.then_some(Stored { settings: s, location })
    }
}

/// The local clock: date (days from 1970-01-01), minute of the day, zone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Clock {
    pub days: i64,
    pub min: i32,
    pub offset_min: i32,
}

impl Clock {
    pub fn new(y: i32, m: u32, d: u32, hour: u32, minute: u32, offset_min: i32) -> Clock {
        Clock { days: astro::days_from_civil(y, m, d), min: (hour * 60 + minute) as i32, offset_min }
    }

    /// Minutes from 1970-01-01 00:00 local.
    pub fn abs(&self) -> i64 {
        self.days * 1440 + self.min as i64
    }
}

/// The tabular Hijri date of a day with the user's adjustment.
pub fn hijri_of(s: &Settings, days: i64) -> (i32, u32, u32) {
    hijri::hijri(days, s.hijri as i32)
}

/// The day's six times in minutes from that day's local midnight; `None` without sunrise or sunset.
pub fn day_times(s: &Settings, loc: &Location, days: i64, offset_min: i32) -> Option<[i32; N]> {
    let (y, m, d) = astro::civil_from_days(days);
    let ramadan = hijri_of(s, days).1 == 9;
    astro::times(y, m, d, loc.lat_d10 as i32 * 1000, loc.lon_d10 as i32 * 1000, offset_min, &s.params(ramadan), &s.tune)
}

/// A prayer on a day: `day` relative to today (-1, 0, 1), `at` minutes from today's midnight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Event {
    pub day: i8,
    pub idx: usize,
    pub at: i32,
}

/// What the screens show at one minute.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plan {
    /// The day the list shows (relative to today): the next prayer's.
    pub list_day: i8,
    /// That day's times, from its own midnight.
    pub list: [i32; N],
    /// Which of the list's times have come.
    pub passed: [bool; N],
    pub next: Event,
    /// The two prayers after the next one.
    pub after: [Event; 2],
    /// Minutes until the next prayer, ≥ 1.
    pub left: i32,
    /// Minutes between the prayer before it and the next one, ≥ `left`.
    pub gap: i32,
}

impl Plan {
    /// Minutes from 1970 local of the next prayer: changes when one comes.
    pub fn next_abs(&self, c: &Clock) -> i64 {
        c.days * 1440 + self.next.at as i64
    }
}

/// The plan at `c`; `None` if yesterday, today or tomorrow has no sunrise or sunset here.
pub fn plan(s: &Settings, loc: &Location, c: &Clock) -> Option<Plan> {
    let mut days = [[0i32; N]; 3];
    for (k, d) in days.iter_mut().enumerate() {
        *d = day_times(s, loc, c.days + k as i64 - 1, c.offset_min)?;
    }
    // the 15 prayers of the three days in time order (a large tune may swap two)
    let mut ev = [Event { day: 0, idx: 0, at: 0 }; 15];
    for k in 0..3 {
        for (j, &i) in PRAYERS.iter().enumerate() {
            ev[k * 5 + j] = Event { day: k as i8 - 1, idx: i, at: (k as i32 - 1) * 1440 + days[k][i] };
        }
    }
    ev.sort_unstable_by_key(|e| (e.at, e.day, e.idx));
    let n = ev.iter().position(|e| e.at > c.min)?;
    let next = ev[n];
    let after = [ev.get(n + 1).copied().unwrap_or(next), ev.get(n + 2).copied().unwrap_or(next)];
    let list = days[(next.day + 1) as usize];
    // yesterday's five are in the list, so one always lies before; a tune may put two at the same minute
    let gap = next.at - ev[n.saturating_sub(1)].at.min(c.min);
    let mut passed = [false; N];
    for i in 0..N {
        passed[i] = next.day as i32 * 1440 + list[i] <= c.min;
    }
    Some(Plan { list_day: next.day, list, passed, next, after, left: next.at - c.min, gap })
}

/// A prayer this long ago still rings: the alarm comes a moment late, or when the app that was open is gone.
const RING_MIN: i32 = 3;

/// The prayer that has just come: its minute from 1970 local, and which it is.
pub fn came(s: &Settings, loc: &Location, c: &Clock) -> Option<(i64, usize)> {
    let next = plan(s, loc, &Clock { min: c.min - RING_MIN, ..*c })?.next;
    (next.at <= c.min).then_some((c.days * 1440 + next.at as i64, next.idx))
}

/// "Asr 15:26" or "Asr 3:26 PM" (at most 15 chars: the stock card cuts longer lines, so "Maghrib 10:05PM").
pub fn event_line(e: &Event, hours: HourFormat) -> Text<16> {
    let at = hhmm(e.at, hours);
    let mut t = Text::new();
    t.push(NAMES[e.idx]).push(" ");
    if NAMES[e.idx].len() + 1 + at.as_str().len() > 15 {
        for part in at.as_str().split(' ') {
            t.push(part);
        }
    } else {
        t.push(at.as_str());
    }
    t
}

/// The widget card: the next prayer as the title, the two after it below.
pub fn widget(p: Option<&Plan>, stored: &Stored, zone_known: bool, hours: HourFormat) -> (Text<24>, Text<40>) {
    let mut v = Text::<40>::new();
    let title = match p {
        _ if stored.location.is_none() => {
            v.push("Open to set\nyour location");
            Text::from("Prayer Times")
        }
        _ if !zone_known => {
            v.push("Set time zone\non your phone");
            Text::from("Prayer Times")
        }
        None => {
            v.push("No sunrise or\nsunset here");
            Text::from("Prayer Times")
        }
        Some(p) => {
            v.push(event_line(&p.after[0], hours).as_str()).push("\n").push(event_line(&p.after[1], hours).as_str());
            Text::from(event_line(&p.next, hours).as_str())
        }
    };
    (title, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAIRO: Location = Location { lat_d10: 300, lon_d10: 312, set_min: 20_789 * 1440 + 600, place: Place::new() };

    fn clock(h: u32, m: u32) -> Clock {
        Clock::new(2026, 3, 5, h, m, 120)
    }

    #[test]
    fn storage_round_trip() {
        let s = Stored {
            settings: Settings { method: 2, hanafi: true, high_lat: 1, quiet: true, hijri: -2, tune: [-30, 0, 1, 2, 3, 30] },
            location: Some(Location { lat_d10: -339, lon_d10: 184, set_min: 20_000 * 1440 + 754, place: Place::from("Cape Town") }),
        };
        assert_eq!(Stored::decode(&s.encode()), Some(s));
        assert_eq!(Stored::decode(&Stored::EMPTY.encode()), Some(Stored::EMPTY));
        // a name of the full 32 bytes, and none
        for name in ["Llanfairpwllgwyngyllgogerychwyrn", ""] {
            let mut t = s;
            t.location.as_mut().unwrap().place = Place::from(name);
            assert_eq!(Stored::decode(&t.encode()), Some(t), "{name:?}");
        }
        // garbage, other versions, out-of-range values: empty
        let good = s.encode();
        assert_eq!(good[2], 3);
        assert_eq!(BLOB, 55);
        assert_eq!(Stored::decode(&good[..BLOB - 1]), None);
        assert_eq!(Stored::decode(&good[..22]), None);
        assert_eq!(Stored::decode(b""), None);
        assert_eq!(Stored::decode(b"PT"), None);
        for (i, v) in [(0, b'X'), (2, 0), (2, 4), (3, 2), (12, 5), (13, 4), (14, 3), (15, 3), (16, 31), (21, 0xE1), (22, 33), (23, 0xC3), (24, b'\n')] {
            let mut b = good;
            b[i] = v;
            assert_eq!(Stored::decode(&b), None, "byte {i} = {v}");
        }
        let mut b = good;
        b[4..6].copy_from_slice(&901i16.to_le_bytes());
        assert_eq!(Stored::decode(&b), None);
    }

    /// A blob of 22 bytes, version 1 (the GPS builds: the day of the fix) or 2 (a minute): no town.
    fn old_blob(version: u8, at: i32) -> [u8; 22] {
        let mut b = [0u8; 22];
        b[..3].copy_from_slice(&[b'P', b'T', version]);
        b[3] = 1;
        b[4..6].copy_from_slice(&300i16.to_le_bytes());
        b[6..8].copy_from_slice(&312i16.to_le_bytes());
        b[8..12].copy_from_slice(&at.to_le_bytes());
        b[12..16].copy_from_slice(&[2, 1, 1, (-1i8) as u8]);
        b[16] = 5;
        b
    }

    /// The GPS builds' blob keeps its 0.1° location and settings, with no town; its time is that day's midnight, so
    /// the phone is asked at the next start.
    #[test]
    fn old_blobs_load() {
        let mut b = old_blob(1, 20_789);
        let s = Stored::decode(&b).unwrap();
        assert_eq!(s.location, Some(Location { set_min: 20_789 * 1440, ..CAIRO }));
        assert_eq!(s.location.unwrap().place.as_str(), "");
        assert_eq!(s.location.unwrap().set_day(), 20_789);
        assert_eq!(s.settings, Settings { method: 2, hanafi: true, high_lat: 1, quiet: false, hijri: -1, tune: [5, 0, 0, 0, 0, 0] });
        assert!(stale(s.location.as_ref(), Some(20_790 * 1440 + 600)));
        // saved again, it is version 3
        assert_eq!(s.encode()[2], 3);
        assert_eq!(Stored::decode(&s.encode()), Some(s));
        // no location in it
        b[3] = 0;
        assert_eq!(Stored::decode(&b).unwrap().location, None);
        // a day that overflows as minutes
        b[3] = 1;
        b[8..12].copy_from_slice(&i32::MAX.to_le_bytes());
        assert_eq!(Stored::decode(&b), None);
        // version 2 of this branch: a minute, no town
        let s = Stored::decode(&old_blob(2, CAIRO.set_min)).unwrap();
        assert_eq!(s.location, Some(CAIRO));
        // a version 3 blob cut to 22 bytes, or an old one at 55, is no blob
        let mut long = [0u8; BLOB];
        long[..22].copy_from_slice(&old_blob(2, 0));
        assert_eq!(Stored::decode(&long), None);
    }

    #[test]
    fn rings_for_the_prayer_that_came() {
        let s = Settings::DEFAULT;
        let day = 20_517 * 1440;
        // Asr is at 15:27, Isha at 19:14 (Cairo, 5 March 2026)
        let asr = Some((day + 15 * 60 + 27, 3));
        let at = |h, m| came(&s, &CAIRO, &clock(h, m));
        assert_eq!((at(15, 26), at(15, 27), at(15, 29), at(15, 30)), (None, asr, asr, None));
        let p = plan(&s, &CAIRO, &clock(15, 27)).unwrap();
        assert_eq!((p.next.idx, p.gap, p.left), (4, p.left, p.left));
        let p = plan(&s, &CAIRO, &clock(23, 0)).unwrap();
        assert_eq!(p.gap - p.left, 23 * 60 - (19 * 60 + 14));
        // at any minute of the day, midnight too, the ring is within the countdown
        for m in 0..1440 {
            let c = clock(m / 60, m % 60);
            let p = plan(&s, &CAIRO, &c).unwrap();
            assert!((1..=p.gap).contains(&p.left), "{m}");
            assert!(came(&s, &CAIRO, &c).is_none_or(|(at, _)| (0..RING_MIN as i64).contains(&(c.abs() - at))), "{m}");
        }
    }

    fn named(l: Location, name: &str) -> Location {
        Location { place: Place::from(name), ..l }
    }

    #[test]
    fn location_from_the_phone() {
        let now = 20_789 * 1440 + 600;
        let l = Location::from_phone(300, 312, Place::from("Cairo"), now).unwrap();
        assert_eq!(l, named(CAIRO, "Cairo"));
        assert_eq!(l.text().as_str(), "30.0\u{b0}N 31.2\u{b0}E");
        assert_eq!(l.set_day(), 20_789);
        let l = Location::from_phone(-339, -1800, Place::new(), now).unwrap();
        assert_eq!(l.text().as_str(), "33.9\u{b0}S 180.0\u{b0}E");
        let l = Location::from_phone(-229, -432, Place::new(), now).unwrap();
        assert_eq!(l.text().as_str(), "22.9\u{b0}S 43.2\u{b0}W");
        for (lat, lon) in [(901, 0), (-901, 0), (0, 1801), (0, -1801), (i16::MIN, 0)] {
            assert_eq!(Location::from_phone(lat, lon, Place::new(), now), None, "{lat} {lon}");
        }
        assert!(Location::from_phone(900, 1800, Place::new(), now).is_some());
    }

    #[test]
    fn a_move_is_two_tenths() {
        let at = |lat, lon| Location { lat_d10: lat, lon_d10: lon, set_min: 0, place: Place::new() };
        assert!(!CAIRO.moved(&CAIRO));
        assert!(!CAIRO.moved(&at(301, 313)) && !CAIRO.moved(&at(299, 311)));
        assert!(CAIRO.moved(&at(302, 312)) && CAIRO.moved(&at(298, 312)));
        assert!(CAIRO.moved(&at(300, 314)) && CAIRO.moved(&at(300, 310)));
        assert!(CAIRO.moved(&at(-300, -312)));
        // across the date line: 179.9°E and 179.9°W are 0.2° apart, 180.0°E and 179.9°W 0.1°
        assert!(at(0, 1799).moved(&at(0, -1799)));
        assert!(!at(0, 1800).moved(&at(0, -1799)));
        assert!(!at(0, 1799).moved(&at(0, 1800)));
    }

    #[test]
    fn staleness_is_a_day() {
        let l = CAIRO;
        let set = l.set_min as i64;
        assert!(stale(None, Some(set)));
        assert!(stale(Some(&l), None), "no clock: ask");
        assert!(!stale(Some(&l), Some(set)));
        assert!(!stale(Some(&l), Some(set + STALE_MIN - 1)));
        assert!(stale(Some(&l), Some(set + STALE_MIN)));
        assert!(stale(Some(&l), Some(set - 60)), "the clock went back: a new zone");
    }

    #[test]
    fn a_new_answer_is_saved_only_when_it_moved() {
        let mut s = Stored::EMPTY;
        let day = 20_789 * 1440;
        let new = |lat, lon, name, at| Location::from_phone(lat, lon, Place::from(name), at).unwrap();
        assert_eq!(s.take(new(300, 312, "Cairo", day)), Took::Saved);
        assert_eq!(s.location, Some(Location { set_min: day as i32, ..named(CAIRO, "Cairo") }));
        // 0.1° off a day later, another name: the same place; only the time moves (in RAM; the caller writes
        // nothing), the stored name stays
        assert_eq!(s.take(new(301, 311, "Giza", day + 1440)), Took::Refreshed);
        assert_eq!(s.location, Some(Location { set_min: (day + 1440) as i32, ..named(CAIRO, "Cairo") }));
        // 0.2° off: a move, with its name
        assert_eq!(s.take(new(302, 312, "Shubra", day + 2880)), Took::Saved);
        assert_eq!(s.location, Some(Location { lat_d10: 302, lon_d10: 312, set_min: (day + 2880) as i32, place: Place::from("Shubra") }));
        // a move to a place without a name we can draw
        assert_eq!(s.take(new(557, 376, "", day + 4320)), Took::Saved);
        assert_eq!(s.location.unwrap().place.as_str(), "");
    }

    #[test]
    fn next_prayer_through_the_day() {
        let s = Settings::DEFAULT;
        // Cairo, 2026-03-05, Egyptian: 04:50 06:17 12:07 15:26 17:57 19:14 (0.1° from the city centre: ±1 min)
        let t = day_times(&s, &CAIRO, clock(0, 0).days, 120).unwrap();
        let want = [4 * 60 + 50, 6 * 60 + 17, 12 * 60 + 7, 15 * 60 + 26, 17 * 60 + 57, 19 * 60 + 14];
        for i in 0..N {
            assert!((t[i] - want[i]).abs() <= 1, "{i}: {} vs {}", t[i], want[i]);
        }
        let p = plan(&s, &CAIRO, &clock(14, 14)).unwrap();
        assert_eq!((p.next.idx, p.next.day, p.list_day), (ASR, 0, 0));
        assert_eq!(p.left, t[ASR] - (14 * 60 + 14));
        assert_eq!(p.passed, [true, true, true, false, false, false]);
        assert_eq!([p.after[0].idx, p.after[1].idx], [MAGHRIB, ISHA]);
        // sunrise is never next: between Fajr and Dhuhr it is Dhuhr
        let p = plan(&s, &CAIRO, &clock(5, 30)).unwrap();
        assert_eq!(p.next.idx, DHUHR);
        assert_eq!(p.passed, [true, false, false, false, false, false]);
        // at the prayer's minute it has come: the next is the one after
        let p = plan(&s, &CAIRO, &Clock { min: t[ASR], ..clock(0, 0) }).unwrap();
        assert_eq!(p.next.idx, MAGHRIB);
        assert!(p.passed[ASR]);
        let p = plan(&s, &CAIRO, &Clock { min: t[ASR] - 1, ..clock(0, 0) }).unwrap();
        assert_eq!((p.next.idx, p.left), (ASR, 1));
    }

    #[test]
    fn after_isha_comes_tomorrows_fajr() {
        let s = Settings::DEFAULT;
        let p = plan(&s, &CAIRO, &clock(22, 0)).unwrap();
        let tomorrow = day_times(&s, &CAIRO, clock(0, 0).days + 1, 120).unwrap();
        assert_eq!((p.next.idx, p.next.day, p.list_day), (FAJR, 1, 1));
        assert_eq!(p.list, tomorrow);
        assert_eq!(p.passed, [false; N]);
        assert_eq!(p.left, 1440 + tomorrow[FAJR] - 22 * 60);
        assert_eq!([p.after[0].idx, p.after[1].idx], [DHUHR, ASR]);
        // just after midnight it is today's Fajr
        let p = plan(&s, &CAIRO, &clock(0, 5)).unwrap();
        assert_eq!((p.next.idx, p.next.day), (FAJR, 0));
    }

    #[test]
    fn isha_after_midnight_belongs_to_yesterday() {
        // Oslo at midsummer: Isha 00:14 (Egyptian) is yesterday's, still to come at 00:05
        let oslo = Location { lat_d10: 599, lon_d10: 108, set_min: 0, place: Place::new() };
        let c = Clock::new(2026, 6, 22, 0, 5, 120);
        let p = plan(&Settings::DEFAULT, &oslo, &c).unwrap();
        assert_eq!((p.next.idx, p.next.day, p.list_day), (ISHA, -1, -1));
        assert!(p.left > 0 && p.left < 20, "{}", p.left);
        assert_eq!(p.passed, [true, true, true, true, true, false]);
    }

    #[test]
    fn umm_al_qura_in_ramadan() {
        let s = Settings { method: 2, ..Settings::DEFAULT };
        // 2026-03-05 is 16 Ramadan 1447: Isha two hours after Maghrib; 2026-03-20 is 1 Shawwal: 90 minutes again
        let t = day_times(&s, &CAIRO, clock(0, 0).days, 120).unwrap();
        assert_eq!(t[ISHA] - t[MAGHRIB], 120);
        let d = astro::days_from_civil(2026, 3, 20);
        assert_eq!(hijri_of(&s, d), (1447, 10, 1));
        let t = day_times(&s, &CAIRO, d, 120).unwrap();
        assert_eq!(t[ISHA] - t[MAGHRIB], 90);
        // the user's Hijri adjustment moves Ramadan too
        let s = Settings { hijri: -1, ..s };
        let t = day_times(&s, &CAIRO, d, 120).unwrap();
        assert_eq!(t[ISHA] - t[MAGHRIB], 120);
    }

    #[test]
    fn polar_night_has_no_plan() {
        let north = Location { lat_d10: 700, lon_d10: 190, set_min: 0, place: Place::new() };
        assert_eq!(plan(&Settings::DEFAULT, &north, &Clock::new(2026, 12, 21, 12, 0, 60)), None);
    }

    fn lines(s: &str) -> std::vec::Vec<&str> {
        s.split('\n').collect()
    }

    /// The stock card wraps a line over 15 chars and cuts it with "…": every line of every card stays within.
    #[test]
    fn widget_lines_fit_the_card() {
        for hours in [HourFormat::TwentyFour, HourFormat::Twelve] {
            widget_lines_fit_the_card_in(hours);
        }
        let e = Event { day: 0, idx: MAGHRIB, at: 22 * 60 + 5 };
        assert_eq!(event_line(&e, HourFormat::Twelve).as_str(), "Maghrib 10:05PM");
        assert_eq!(event_line(&Event { day: 0, idx: MAGHRIB, at: 17 * 60 }, HourFormat::Twelve).as_str(), "Maghrib 5:00 PM");
    }

    fn widget_lines_fit_the_card_in(hours: HourFormat) {
        let s = Settings::DEFAULT;
        let stored = Stored { settings: s, location: Some(CAIRO) };
        let mut seen = 0;
        for h in 0..24 {
            for m in [0, 30] {
                let p = plan(&s, &CAIRO, &clock(h, m));
                let (t, v) = widget(p.as_ref(), &stored, true, hours);
                assert!(t.len() <= 23 && v.len() <= 39);
                assert_eq!(lines(v.as_str()).len(), 2);
                for l in core::iter::once(t.as_str()).chain(lines(v.as_str())) {
                    assert!(l.chars().count() <= 15 && l.is_ascii(), "{l:?}");
                    seen += 1;
                }
            }
        }
        assert!(seen > 100);
        for (p, st, zone) in [(None, Stored::EMPTY, true), (None, stored, false), (None, stored, true)] {
            let (t, v) = widget(p, &st, zone, hours);
            for l in core::iter::once(t.as_str()).chain(lines(v.as_str())) {
                assert!(l.chars().count() <= 15, "{l:?}");
            }
        }
        // the longest name with a time
        let e = Event { day: 0, idx: MAGHRIB, at: 23 * 60 + 59 };
        let longest = if hours == HourFormat::Twelve { "Maghrib 11:59PM" } else { "Maghrib 23:59" };
        assert_eq!(event_line(&e, hours).as_str(), longest);
        let p = plan(&s, &CAIRO, &clock(14, 14)).unwrap();
        let (t, v) = widget(Some(&p), &stored, true, hours);
        assert_eq!(t.as_str(), event_line(&p.next, hours).as_str());
        assert!(t.as_str().starts_with("Asr "));
        assert!(v.as_str().starts_with("Maghrib ") && v.as_str().contains("\nIsha "));
    }
}
