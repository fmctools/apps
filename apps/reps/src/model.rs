//! What the app is doing: picking, counting or between sets. Pure, so `cargo test` runs it on the Mac.

use crate::count::{Counter, EXERCISES};

pub const MAX_TARGET: u8 = 99;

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

pub struct Model {
    pub screen: Screen,
    pub field: Field,
    pub ex: usize,
    pub targets: [u8; EXERCISES.len()],
    pub reps: u8,
    /// Sets finished of this exercise since the app opened.
    pub sets: u16,
    pub counter: Counter,
}

impl Model {
    pub fn new(saved: &[u8]) -> Model {
        let mut m = Model {
            screen: Screen::Pick,
            field: Field::Exercise,
            ex: 0,
            targets: EXERCISES.map(|e| e.target),
            reps: 0,
            sets: 0,
            counter: Counter::new(0),
        };
        // [1, exercise, target per exercise]
        if saved.len() == 2 + EXERCISES.len() && saved[0] == 1 {
            m.ex = usize::from(saved[1]).min(EXERCISES.len() - 1);
            for (t, &s) in m.targets.iter_mut().zip(&saved[2..]) {
                *t = s.clamp(1, MAX_TARGET);
            }
        }
        m
    }

    pub fn encode(&self) -> [u8; 2 + EXERCISES.len()] {
        let mut out = [0u8; 2 + EXERCISES.len()];
        out[0] = 1;
        out[1] = self.ex as u8;
        out[2..].copy_from_slice(&self.targets);
        out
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
        self.screen = Screen::Count;
        self.reps = 0;
        self.counter = Counter::new(self.ex);
    }

    /// One accelerometer sample while counting.
    pub fn sample(&mut self, accel: [i16; 3]) -> Option<Buzz> {
        if self.screen != Screen::Count || !self.counter.push(accel) {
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
        let mut m = Model::new(&[]);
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
        let mut m = Model::new(&[]);
        m.ex = 2;
        m.targets[2] = 25;
        let again = Model::new(&m.encode());
        assert_eq!((again.ex, again.target()), (2, 25));
        assert_eq!(Model::new(&[9, 9, 9]).ex, 0, "a blob from somewhere else is ignored");
    }

    #[test]
    fn a_set_ends_at_the_target() {
        let mut m = Model::new(&[]);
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
}
