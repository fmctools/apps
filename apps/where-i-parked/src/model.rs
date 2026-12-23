//! The saved spot: when, where (if the GPS had a fix) and the garage level, plus the question before a new spot
//! replaces it.

use crate::clock::Date;
use crate::nav::Pos;
use companion_rpc::clock::Hours;

const MAGIC: &[u8; 2] = b"P1";
/// The spot (18 B), then the clock chosen on the phone (1 B, `Hours::to_byte`) once it answered.
pub const BLOB_LEN: usize = 19;
const SPOT_LEN: usize = 18;
/// Garage levels from B9 to 60; 0 is the ground floor.
pub const LEVEL_MIN: i8 = -9;
pub const LEVEL_MAX: i8 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub date: Date,
    pub minute: u16,
    pub pos: Option<Pos>,
    pub level: Option<i8>,
}

/// What a tap did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// The spot is saved (with a position if there was a fix).
    Parked,
    /// A spot is saved already: asks before replacing it.
    Asked,
    /// The question went away.
    Cancelled,
    Nothing,
}

pub struct Model {
    pub spot: Option<Spot>,
    /// The spot waits for the first fix to get its position.
    pub waiting: bool,
    pub asking: bool,
    /// 12 or 24 hours, as chosen on the phone; `None` until it was (12 hours).
    pub clock: Option<Hours>,
}

impl Model {
    pub fn new() -> Model {
        Model { spot: None, waiting: false, asking: false, clock: None }
    }

    /// How times of day are written: 12 hours unless 24 was chosen on the phone.
    pub fn hours(&self) -> Hours {
        self.clock.unwrap_or(Hours::Twelve)
    }

    /// A tap; `on_button` when it landed on the Park here button. `fix` is the position now (not an earlier one:
    /// `None` once the fix is lost or too old, and the spot then waits for a fresh one), `gps` whether the watch
    /// has a GPS this app can use.
    pub fn tap(&mut self, on_button: bool, date: Date, minute: u16, fix: Option<Pos>, gps: bool) -> Tap {
        if self.spot.is_some() && !self.asking {
            if on_button {
                self.asking = true;
                return Tap::Asked;
            }
            return Tap::Nothing;
        }
        if self.asking && !on_button {
            self.asking = false;
            return Tap::Cancelled;
        }
        if !on_button {
            return Tap::Nothing;
        }
        // a new spot keeps the level of the old one: the same garage, most days
        let level = self.spot.and_then(|s| s.level);
        self.spot = Some(Spot { date, minute, pos: fix, level });
        self.waiting = fix.is_none() && gps;
        self.asking = false;
        Tap::Parked
    }

    /// A fix came in; `true` if it gave the waiting spot its position.
    pub fn fix(&mut self, at: Pos) -> bool {
        match &mut self.spot {
            Some(spot) if self.waiting => {
                spot.pos = Some(at);
                self.waiting = false;
                true
            }
            _ => false,
        }
    }

    /// Crown steps on the level; `true` if it changed. From no level, up starts at 1 and down at the ground floor.
    pub fn turn(&mut self, steps: i32) -> bool {
        self.asking = false;
        let Some(spot) = &mut self.spot else { return false };
        let from = match spot.level {
            Some(l) => i32::from(l),
            None if steps > 0 => 0,
            None => 1,
        };
        let level = (from + steps).clamp(i32::from(LEVEL_MIN), i32::from(LEVEL_MAX)) as i8;
        let changed = spot.level != Some(level);
        spot.level = Some(level);
        changed
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        let Some(s) = self.spot else { return 0 };
        out[..2].copy_from_slice(MAGIC);
        out[2..4].copy_from_slice(&s.date.year.to_le_bytes());
        out[4] = s.date.month;
        out[5] = s.date.day;
        out[6..8].copy_from_slice(&s.minute.to_le_bytes());
        out[8] = u8::from(s.pos.is_some()) | u8::from(s.level.is_some()) << 1;
        let p = s.pos.unwrap_or(Pos { lat_e7: 0, lon_e7: 0 });
        out[9..13].copy_from_slice(&p.lat_e7.to_le_bytes());
        out[13..17].copy_from_slice(&p.lon_e7.to_le_bytes());
        out[17] = s.level.unwrap_or(0) as u8;
        match self.clock {
            Some(h) => {
                out[SPOT_LEN] = h.to_byte();
                SPOT_LEN + 1
            }
            None => SPOT_LEN,
        }
    }

    pub fn load(&mut self, b: &[u8]) {
        if !(SPOT_LEN..=BLOB_LEN).contains(&b.len()) || &b[..2] != MAGIC {
            return;
        }
        self.clock = b.get(SPOT_LEN).and_then(|&h| Hours::from_byte(h));
        let le = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let date = Date { year: u16::from_le_bytes([b[2], b[3]]), month: b[4], day: b[5] };
        if !(1..=12).contains(&date.month) || !(1..=31).contains(&date.day) {
            return;
        }
        let pos = Pos { lat_e7: le(9), lon_e7: le(13) };
        let sane = pos.lat_e7.abs() <= 900_000_000 && pos.lon_e7.abs() <= 1_800_000_000;
        let level = b[17] as i8;
        self.spot = Some(Spot {
            date,
            minute: u16::from_le_bytes([b[6], b[7]]) % 1440,
            pos: (b[8] & 1 != 0 && sane).then_some(pos),
            level: (b[8] & 2 != 0 && (LEVEL_MIN..=LEVEL_MAX).contains(&level)).then_some(level),
        });
    }
}

/// "3", "G", "B2".
pub fn level_name(level: i8, out: &mut crate::clock::Line<16>) {
    if level < 0 {
        out.push("B").num(u32::from(level.unsigned_abs()));
    } else if level == 0 {
        out.push("G");
    } else {
        out.num(level as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Line;
    use crate::nav::{FIX_MAX_AGE_MS, LastFix};

    const DAY: Date = Date { year: 2026, month: 12, day: 18 };
    // a made-up place
    const HERE: Pos = Pos { lat_e7: 100_000_000, lon_e7: 200_000_000 };

    #[test]
    fn one_tap_parks_with_the_fix() {
        let mut m = Model::new();
        assert_eq!(m.tap(false, DAY, 600, Some(HERE), true), Tap::Nothing);
        assert_eq!(m.tap(true, DAY, 600, Some(HERE), true), Tap::Parked);
        assert_eq!(m.spot.unwrap().pos, Some(HERE));
        assert!(!m.waiting);
    }

    #[test]
    fn without_a_fix_it_waits_for_one() {
        let mut m = Model::new();
        m.tap(true, DAY, 600, None, true);
        assert!(m.waiting);
        assert!(m.fix(HERE));
        assert_eq!(m.spot.unwrap().pos, Some(HERE));
        assert!(!m.fix(HERE));
    }

    #[test]
    fn without_a_gps_it_keeps_the_time_only() {
        let mut m = Model::new();
        m.tap(true, DAY, 600, None, false);
        assert!(!m.waiting);
        assert!(!m.fix(HERE));
        assert_eq!(m.spot.unwrap().pos, None);
    }

    #[test]
    fn a_new_spot_needs_a_second_tap() {
        let mut m = Model::new();
        m.tap(true, DAY, 600, None, false);
        m.turn(3);
        assert_eq!(m.tap(true, DAY, 700, Some(HERE), true), Tap::Asked);
        assert_eq!(m.spot.unwrap().minute, 600);
        assert_eq!(m.tap(false, DAY, 700, Some(HERE), true), Tap::Cancelled);
        assert_eq!(m.tap(true, DAY, 700, Some(HERE), true), Tap::Asked);
        assert!(m.turn(0) == false && !m.asking);
        m.tap(true, DAY, 700, Some(HERE), true);
        assert_eq!(m.tap(true, DAY, 701, Some(HERE), true), Tap::Parked);
        let s = m.spot.unwrap();
        assert_eq!((s.minute, s.pos, s.level), (701, Some(HERE), Some(3)));
    }

    #[test]
    fn levels() {
        let mut m = Model::new();
        assert!(!m.turn(1));
        m.tap(true, DAY, 0, None, false);
        m.turn(1);
        assert_eq!(m.spot.unwrap().level, Some(1));
        m.spot.as_mut().unwrap().level = None;
        m.turn(-1);
        assert_eq!(m.spot.unwrap().level, Some(0));
        m.turn(-30);
        assert_eq!(m.spot.unwrap().level, Some(LEVEL_MIN));
        let name = |l| {
            let mut s = Line::new();
            level_name(l, &mut s);
            s.as_str().to_string()
        };
        assert_eq!((name(-2), name(0), name(12)), ("B2".into(), "G".into(), "12".into()));
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        let mut out = [0u8; BLOB_LEN];
        assert_eq!(m.save(&mut out), 0);
        m.tap(true, DAY, 1439, Some(HERE), true);
        m.turn(-2);
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.spot, m.spot);
        let mut bad = out;
        bad[4] = 13;
        let mut none = Model::new();
        none.load(&bad);
        none.load(&out[..n - 1]);
        assert_eq!(none.spot, None);
    }

    #[test]
    fn keeps_the_clock_after_the_spot_and_reads_old_blobs() {
        let mut m = Model::new();
        m.tap(true, DAY, 600, Some(HERE), true);
        assert_eq!(m.hours(), Hours::Twelve);
        let mut out = [0u8; BLOB_LEN];
        assert_eq!(m.save(&mut out), 18, "no clock byte until the phone answered");
        m.clock = Some(Hours::TwentyFour);
        assert_eq!(m.save(&mut out), BLOB_LEN);
        let mut back = Model::new();
        back.load(&out);
        assert_eq!((back.spot, back.clock), (m.spot, Some(Hours::TwentyFour)));
        let mut old = Model::new();
        old.load(&out[..18]);
        assert_eq!((old.spot, old.clock), (m.spot, None), "a blob from before the choice");
    }

    // somewhere else: where the GPS last worked, outside the garage
    const OUTSIDE: Pos = Pos { lat_e7: 100_010_000, lon_e7: 200_000_000 };

    #[test]
    fn a_lost_fix_is_not_saved_as_the_spot() {
        let mut gps = LastFix::default();
        let mut m = Model::new();
        // a position on the street, then driving into the garage: a reading without a fix
        assert_eq!(gps.reading(1, OUTSIDE, 1000), Some(OUTSIDE));
        assert_eq!(gps.reading(0, Pos { lat_e7: 0, lon_e7: 0 }, 2000), None);
        assert_eq!(m.tap(true, DAY, 600, gps.current(2500), true), Tap::Parked);
        // the time is saved and the level can be, the position waits
        let s = m.spot.unwrap();
        assert_eq!((s.date, s.minute, s.pos), (DAY, 600, None));
        assert!(m.waiting);
        // three steps down from no level: G, B1, B2
        assert!(m.turn(-3));
        assert_eq!(m.spot.unwrap().level, Some(-2));
        let mut out = [0u8; BLOB_LEN];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.spot, Some(Spot { date: DAY, minute: 600, pos: None, level: Some(-2) }));
        // the next fix fills the position in
        let at = gps.reading(1, HERE, 60_000).unwrap();
        assert!(m.fix(at));
        assert_eq!(m.spot.unwrap(), Spot { date: DAY, minute: 600, pos: Some(HERE), level: Some(-2) });
        assert!(!m.waiting);
    }

    #[test]
    fn a_fix_that_stopped_updating_is_not_saved_as_the_spot() {
        let mut gps = LastFix::default();
        let mut m = Model::new();
        // the readings stop without one that says the fix is lost
        gps.reading(1, OUTSIDE, 1000);
        let now = 1000 + FIX_MAX_AGE_MS;
        assert_eq!(gps.current(now), None);
        assert_eq!(m.tap(true, DAY, 600, gps.current(now), true), Tap::Parked);
        assert_eq!(m.spot.unwrap().pos, None);
        assert_eq!(m.spot.unwrap().minute, 600);
        assert!(m.waiting);
        assert!(m.turn(3));
        // a fresh one fills it in
        let at = gps.reading(1, HERE, now + 20_000).unwrap();
        assert!(m.fix(at));
        assert_eq!(m.spot.unwrap(), Spot { date: DAY, minute: 600, pos: Some(HERE), level: Some(3) });
        // while the readings keep coming, a tap saves the position at once
        let mut fresh = Model::new();
        gps.reading(1, HERE, now + 21_000);
        fresh.tap(true, DAY, 601, gps.current(now + 21_500), true);
        assert_eq!(fresh.spot.unwrap().pos, Some(HERE));
        assert!(!fresh.waiting);
    }
}
