//! What the app knows and stores, and the day's plan: which prayer is next, how long until it, what the widget card
//! says. No `Api` here: the device loop hands in the clock and the GPS.
//!
//! The location is personal: it is kept only in the watch's app storage, rounded to 0.1° (about 11 km), and never
//! leaves the watch.

use crate::astro::{self, HighLat, Params, ASR, DHUHR, FAJR, ISHA, MAGHRIB, METHODS, N};
use crate::hijri;
use crate::text::{hhmm, Text};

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
    /// Days added to the tabular Hijri date.
    pub hijri: i8,
    /// Minutes added to each time, Fajr .. Isha.
    pub tune: [i8; N],
}

impl Settings {
    pub const DEFAULT: Settings = Settings { method: 0, hanafi: false, high_lat: 0, hijri: 0, tune: [0; N] };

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

/// Where the times are for, rounded to 0.1°, and the day it was found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Location {
    pub lat_d10: i16,
    pub lon_d10: i16,
    /// Local date it was set, days from 1970-01-01.
    pub set_days: i32,
}

/// 1e-7° (the GPS) to 0.1°, rounded half away from zero.
pub fn round_d10(e7: i32) -> i16 {
    let e7 = e7 as i64;
    ((e7 + 500_000 * e7.signum()) / 1_000_000) as i16
}

impl Location {
    pub fn from_fix(lat_e7: i32, lon_e7: i32, set_days: i64) -> Option<Location> {
        let (lat, lon) = (round_d10(lat_e7), round_d10(lon_e7));
        // 180°E and 180°W are one meridian
        let lon = if lon == -1800 { 1800 } else { lon };
        ((-900..=900).contains(&lat) && (-1800..=1800).contains(&lon)).then_some(Location { lat_d10: lat, lon_d10: lon, set_days: set_days as i32 })
    }

    /// "30.0°N 31.2°E".
    pub fn text(&self) -> Text<24> {
        let mut t = Text::new();
        for (v, pos, neg, sep) in [(self.lat_d10, "N", "S", " "), (self.lon_d10, "E", "W", "")] {
            let a = v.unsigned_abs() as u32;
            t.num(a / 10, 1).push(".").num(a % 10, 1).push("\u{b0}").push(if v < 0 { neg } else { pos }).push(sep);
        }
        t
    }
}

/// Everything in storage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stored {
    pub settings: Settings,
    pub location: Option<Location>,
}

const MAGIC: &[u8; 2] = b"PT";
const VERSION: u8 = 1;
pub const BLOB: usize = 22;

impl Stored {
    pub const EMPTY: Stored = Stored { settings: Settings::DEFAULT, location: None };

    pub fn encode(&self) -> [u8; BLOB] {
        let mut b = [0u8; BLOB];
        b[..2].copy_from_slice(MAGIC);
        b[2] = VERSION;
        let loc = self.location.unwrap_or(Location { lat_d10: 0, lon_d10: 0, set_days: 0 });
        b[3] = self.location.is_some() as u8;
        b[4..6].copy_from_slice(&loc.lat_d10.to_le_bytes());
        b[6..8].copy_from_slice(&loc.lon_d10.to_le_bytes());
        b[8..12].copy_from_slice(&loc.set_days.to_le_bytes());
        let s = &self.settings;
        b[12] = s.method;
        b[13] = s.hanafi as u8;
        b[14] = s.high_lat;
        b[15] = s.hijri as u8;
        for i in 0..N {
            b[16 + i] = s.tune[i] as u8;
        }
        b
    }

    /// `None` for anything that is not a blob [`encode`](Self::encode) wrote: the app then starts empty.
    pub fn decode(b: &[u8]) -> Option<Stored> {
        if b.len() != BLOB || &b[..2] != MAGIC || b[2] != VERSION || b[3] > 1 {
            return None;
        }
        let i16_at = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
        let location = (b[3] == 1).then(|| Location { lat_d10: i16_at(4), lon_d10: i16_at(6), set_days: i32::from_le_bytes([b[8], b[9], b[10], b[11]]) });
        if location.is_some_and(|l| l.lat_d10.abs() > 900 || l.lon_d10.abs() > 1800) {
            return None;
        }
        let mut tune = [0i8; N];
        for i in 0..N {
            tune[i] = b[16 + i] as i8;
        }
        let s = Settings { method: b[12], hanafi: b[13] == 1, high_lat: b[14], hijri: b[15] as i8, tune };
        let ok = (s.method as usize) < METHODS.len()
            && b[13] <= 1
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
    let mut passed = [false; N];
    for i in 0..N {
        passed[i] = next.day as i32 * 1440 + list[i] <= c.min;
    }
    Some(Plan { list_day: next.day, list, passed, next, after, left: next.at - c.min })
}

/// "Asr 15:26" (at most 15 chars: the stock card cuts longer lines).
pub fn event_line(e: &Event) -> Text<16> {
    let mut t = Text::new();
    t.push(NAMES[e.idx]).push(" ").push(hhmm(e.at).as_str());
    t
}

/// The widget card: the next prayer as the title, the two after it below.
pub fn widget(p: Option<&Plan>, stored: &Stored, zone_known: bool) -> (Text<24>, Text<40>) {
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
            v.push(event_line(&p.after[0]).as_str()).push("\n").push(event_line(&p.after[1]).as_str());
            Text::from(event_line(&p.next).as_str())
        }
    };
    (title, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAIRO: Location = Location { lat_d10: 300, lon_d10: 312, set_days: 20_789 };

    fn clock(h: u32, m: u32) -> Clock {
        Clock::new(2026, 3, 5, h, m, 120)
    }

    #[test]
    fn storage_round_trip() {
        let s = Stored {
            settings: Settings { method: 2, hanafi: true, high_lat: 1, hijri: -2, tune: [-30, 0, 1, 2, 3, 30] },
            location: Some(Location { lat_d10: -339, lon_d10: 184, set_days: 20_000 }),
        };
        assert_eq!(Stored::decode(&s.encode()), Some(s));
        assert_eq!(Stored::decode(&Stored::EMPTY.encode()), Some(Stored::EMPTY));
        // garbage, other versions, out-of-range values: empty
        let good = s.encode();
        assert_eq!(Stored::decode(&good[..BLOB - 1]), None);
        assert_eq!(Stored::decode(b""), None);
        for (i, v) in [(0, b'X'), (2, 2), (3, 2), (12, 5), (13, 2), (14, 3), (15, 3), (16, 31), (21, 0xE1)] {
            let mut b = good;
            b[i] = v;
            assert_eq!(Stored::decode(&b), None, "byte {i} = {v}");
        }
        let mut b = good;
        b[4..6].copy_from_slice(&901i16.to_le_bytes());
        assert_eq!(Stored::decode(&b), None);
    }

    #[test]
    fn fix_rounding() {
        assert_eq!(round_d10(300_444_000), 300);
        assert_eq!(round_d10(312_357_000), 312);
        assert_eq!(round_d10(-339_249_000), -339);
        assert_eq!(round_d10(-339_500_000), -340);
        assert_eq!(round_d10(500_000), 1);
        assert_eq!(round_d10(-499_999), 0);
        let l = Location::from_fix(300_444_000, 312_357_000, 20_789).unwrap();
        assert_eq!(l, CAIRO);
        assert_eq!(l.text().as_str(), "30.0\u{b0}N 31.2\u{b0}E");
        assert_eq!(Location::from_fix(-339_249_000, -1_799_600_000, 1).unwrap().text().as_str(), "33.9\u{b0}S 180.0\u{b0}E");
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
        let oslo = Location { lat_d10: 599, lon_d10: 108, set_days: 0 };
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
        let north = Location { lat_d10: 700, lon_d10: 190, set_days: 0 };
        assert_eq!(plan(&Settings::DEFAULT, &north, &Clock::new(2026, 12, 21, 12, 0, 60)), None);
    }

    fn lines(s: &str) -> std::vec::Vec<&str> {
        s.split('\n').collect()
    }

    /// The stock card wraps a line over 15 chars and cuts it with "…": every line of every card stays within.
    #[test]
    fn widget_lines_fit_the_card() {
        let s = Settings::DEFAULT;
        let stored = Stored { settings: s, location: Some(CAIRO) };
        let mut seen = 0;
        for h in 0..24 {
            for m in [0, 30] {
                let p = plan(&s, &CAIRO, &clock(h, m));
                let (t, v) = widget(p.as_ref(), &stored, true);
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
            let (t, v) = widget(p, &st, zone);
            for l in core::iter::once(t.as_str()).chain(lines(v.as_str())) {
                assert!(l.chars().count() <= 15, "{l:?}");
            }
        }
        // the longest name with a time
        let e = Event { day: 0, idx: MAGHRIB, at: 23 * 60 + 59 };
        assert_eq!(event_line(&e).as_str(), "Maghrib 23:59");
        let p = plan(&s, &CAIRO, &clock(14, 14)).unwrap();
        let (t, v) = widget(Some(&p), &stored, true);
        assert_eq!(t.as_str(), event_line(&p.next).as_str());
        assert!(t.as_str().starts_with("Asr "));
        assert!(v.as_str().starts_with("Maghrib ") && v.as_str().contains("\nIsha "));
    }
}
