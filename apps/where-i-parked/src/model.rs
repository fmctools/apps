//! The saved spot: when, where (if the GPS had a fix) and the garage level, plus the question before a new spot
//! replaces it.

use crate::clock::Date;
use crate::nav::Pos;

const MAGIC: &[u8; 2] = b"P1";
pub const BLOB_LEN: usize = 18;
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
}

impl Model {
    pub fn new() -> Model {
        Model { spot: None, waiting: false, asking: false }
    }

    /// A tap; `on_button` when it landed on the Park here button. `fix` is the position now, `gps` whether the
    /// watch has a GPS this app can use.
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
        BLOB_LEN
    }

    pub fn load(&mut self, b: &[u8]) {
        if b.len() != BLOB_LEN || &b[..2] != MAGIC {
            return;
        }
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
}
