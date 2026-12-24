//! What the app is doing: picking, counting or between sets. Pure, so `cargo test` runs it on the Mac.

use crate::count::{Counter, EXERCISES};

pub const MAX_TARGET: u8 = 99;
/// A set with no swing this long ends by itself: the watch was put down, or the set is over and nobody pressed End.
pub const STILL_END_MS: u32 = 120_000;
/// End set asks once: the second tap within this ends the set, so a stray touch mid-set does not.
pub const END_CONFIRM_MS: u32 = 3_000;

/// The day, as the watch's clock gives it: the set count carries over an exit within the same day only.
pub type Day = (u16, u8, u8);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Pick,
    Count,
    Rest,
}

/// What the crown changes on the pick screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field {
    Exercise,
    Target,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Buzz {
    Rep,
    SetDone,
}

/// The saved blob's length, version 2.
pub const BLOB: usize = 2 + EXERCISES.len() + 6;

pub struct Model {
    pub screen: Screen,
    pub field: Field,
    pub ex: usize,
    pub targets: [u8; EXERCISES.len()],
    pub reps: u8,
    /// Sets finished of this exercise today, kept across an exit.
    pub sets: u16,
    pub counter: Counter,
    /// End set was tapped once, at this time: a second tap before [`END_CONFIRM_MS`] ends the set.
    pub end_armed: Option<u32>,
    /// The day `sets` counts, if the clock was set.
    pub day: Option<Day>,
}

impl Model {
    /// `today`: the watch's date, `None` if its clock is not set (then the set count starts at 0).
    pub fn new(saved: &[u8], today: Option<Day>) -> Model {
        let mut m = Model {
            screen: Screen::Pick,
            field: Field::Exercise,
            ex: 0,
            targets: EXERCISES.map(|e| e.target),
            reps: 0,
            sets: 0,
            counter: Counter::new(0),
            end_armed: None,
            day: today,
        };
        // version 1: [1, exercise, target per exercise]; version 2 adds [sets lo, hi, year lo, hi, month, day]
        let v1 = 2 + EXERCISES.len();
        if (saved.len() == v1 && saved[0] == 1) || (saved.len() == BLOB && saved[0] == 2) {
            m.ex = usize::from(saved[1]).min(EXERCISES.len() - 1);
            for (t, &s) in m.targets.iter_mut().zip(&saved[2..v1]) {
                *t = s.clamp(1, MAX_TARGET);
            }
        }
        if saved.len() == BLOB && saved[0] == 2 {
            let b = &saved[v1..];
            let day = (u16::from_le_bytes([b[2], b[3]]), b[4], b[5]);
            if today == Some(day) {
                m.sets = u16::from_le_bytes([b[0], b[1]]);
            }
        }
        m
    }

    pub fn encode(&self) -> [u8; BLOB] {
        let mut out = [0u8; BLOB];
        let v1 = 2 + EXERCISES.len();
        out[0] = 2;
        out[1] = self.ex as u8;
        out[2..v1].copy_from_slice(&self.targets);
        out[v1..v1 + 2].copy_from_slice(&self.sets.to_le_bytes());
        let (y, mo, d) = self.day.unwrap_or((0, 0, 0));
        out[v1 + 2..v1 + 4].copy_from_slice(&y.to_le_bytes());
        out[v1 + 4] = mo;
        out[v1 + 5] = d;
        out
    }

    /// End set tapped at `now`: `true` when this tap ends the set (the second within [`END_CONFIRM_MS`]).
    pub fn end_tap(&mut self, now: u32) -> bool {
        if self.end_armed.is_some_and(|t| now.wrapping_sub(t) < END_CONFIRM_MS) {
            self.end_armed = None;
            return true;
        }
        self.end_armed = Some(now);
        false
    }

    /// Lets an unconfirmed End set lapse. `true` when it did (the button goes back).
    pub fn end_lapse(&mut self, now: u32) -> bool {
        if self.end_armed.is_some_and(|t| now.wrapping_sub(t) >= END_CONFIRM_MS) {
            self.end_armed = None;
            return true;
        }
        false
    }

    pub fn target(&self) -> u8 {
        self.targets[self.ex]
    }

    pub fn crown(&mut self, delta: i16) {
        if self.screen != Screen::Pick {
            return;
        }
        match self.field {
            Field::Exercise => {
                let n = EXERCISES.len() as i32;
                self.ex = (self.ex as i32 + i32::from(delta)).rem_euclid(n) as usize;
                self.sets = 0;
            }
            Field::Target => {
                let t = i32::from(self.target()) + i32::from(delta);
                self.targets[self.ex] = t.clamp(1, i32::from(MAX_TARGET)) as u8;
            }
        }
    }

    pub fn start(&mut self) {
        self.end_armed = None;
        self.screen = Screen::Count;
        self.reps = 0;
        self.counter = Counter::new(self.ex);
    }

    /// One accelerometer sample while counting.
    pub fn sample(&mut self, accel: [i16; 3]) -> Option<Buzz> {
        if self.screen != Screen::Count {
            return None;
        }
        if !self.counter.push(accel) {
            if self.counter.still_ms() >= STILL_END_MS {
                self.finish();
                return Some(Buzz::SetDone);
            }
            return None;
        }
        self.reps += 1;
        if self.reps >= self.target() {
            self.finish();
            return Some(Buzz::SetDone);
        }
        Some(Buzz::Rep)
    }

    /// Ends the set early; a set with no reps is not counted.
    pub fn finish(&mut self) {
        self.end_armed = None;
        if self.reps > 0 {
            self.sets += 1;
        }
        self.screen = Screen::Rest;
    }

    pub fn change(&mut self) {
        self.screen = Screen::Pick;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::count::fake::Stream;

    #[test]
    fn crown_moves_the_field() {
        let mut m = Model::new(&[], None);
        m.crown(-1);
        assert_eq!(m.ex, EXERCISES.len() - 1);
        m.crown(1);
        m.field = Field::Target;
        m.crown(-50);
        assert_eq!(m.target(), 1);
        m.crown(200);
        assert_eq!(m.target(), MAX_TARGET);
    }

    #[test]
    fn saved_choice_comes_back() {
        let mut m = Model::new(&[], None);
        m.ex = 2;
        m.targets[2] = 25;
        let again = Model::new(&m.encode(), None);
        assert_eq!((again.ex, again.target()), (2, 25));
        assert_eq!(Model::new(&[9, 9, 9], None).ex, 0, "a blob from somewhere else is ignored");
    }

    #[test]
    fn a_set_ends_at_the_target() {
        let mut m = Model::new(&[], None);
        m.field = Field::Target;
        m.crown(-(i16::from(m.target()) - 3));
        assert_eq!(m.target(), 3);
        m.start();
        let mut s = Stream::new(1);
        s.still(1000).reps(5, 2500, 2, 450.0).still(1000);
        let buzzes: Vec<Buzz> = s.samples.iter().filter_map(|&a| m.sample(a)).collect();
        assert_eq!(buzzes, [Buzz::Rep, Buzz::Rep, Buzz::SetDone]);
        assert_eq!((m.screen, m.reps, m.sets), (Screen::Rest, 3, 1));
        m.start();
        assert_eq!((m.reps, m.sets), (0, 1));
        m.finish();
        assert_eq!(m.sets, 1, "an empty set is not a set");
        m.change();
        m.field = Field::Exercise;
        m.crown(1);
        assert_eq!(m.sets, 0, "another exercise starts again");
    }

    #[test]
    fn a_set_with_no_swing_ends_by_itself() {
        let mut m = Model::new(&[], None);
        m.start();
        let mut s = Stream::new(3);
        s.reps(2, 2500, 2, 450.0).still(STILL_END_MS - 10_000);
        assert!(s.samples.iter().filter_map(|&a| m.sample(a)).all(|b| b == Buzz::Rep));
        assert_eq!(m.screen, Screen::Count, "not yet");
        let mut s = Stream::new(4);
        s.still(20_000);
        let buzzes: Vec<Buzz> = s.samples.iter().filter_map(|&a| m.sample(a)).collect();
        assert_eq!(buzzes, [Buzz::SetDone]);
        assert_eq!((m.screen, m.reps, m.sets), (Screen::Rest, 2, 1));
        // a set left still from the start ends too, and counts as no set
        let mut m = Model::new(&[], None);
        m.start();
        let mut s = Stream::new(5);
        s.still(STILL_END_MS + 1_000);
        assert_eq!(s.samples.iter().filter_map(|&a| m.sample(a)).count(), 1);
        assert_eq!((m.screen, m.sets), (Screen::Rest, 0));
    }

    #[test]
    fn end_set_takes_a_second_tap() {
        let mut m = Model::new(&[], None);
        m.start();
        assert!(!m.end_tap(1_000), "one stray touch does not end it");
        assert!(m.end_armed.is_some());
        assert!(!m.end_lapse(3_999));
        assert!(m.end_lapse(4_000), "it lapses");
        assert!(!m.end_tap(5_000));
        assert!(m.end_tap(7_999), "a second tap in time ends it");
        assert!(!m.end_tap(9_000), "and the next one arms again");
    }

    #[test]
    fn the_set_count_survives_an_exit_the_same_day() {
        let today = Some((2026, 12, 20));
        let mut m = Model::new(&[], today);
        m.ex = 1;
        m.start();
        m.reps = 4;
        m.finish();
        m.start();
        m.reps = 2;
        m.finish();
        let saved = m.encode();
        let again = Model::new(&saved, today);
        assert_eq!((again.ex, again.sets), (1, 2));
        assert_eq!(Model::new(&saved, Some((2026, 12, 21))).sets, 0, "a new day starts at 0");
        assert_eq!(Model::new(&saved, None).sets, 0, "no clock, no carry-over");
        // a version 1 blob still gives the exercise and the targets
        let mut v1 = [1u8, 3, 0, 0, 0, 0];
        v1[2..].copy_from_slice(&[5, 6, 7, 8]);
        let old = Model::new(&v1, today);
        assert_eq!((old.ex, old.target(), old.sets), (3, 8, 0));
    }
}
