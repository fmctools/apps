// When the cat calls while the app is closed, and the settings for it. Pure: the alarm itself is set in main.rs.

use crate::pet::{LOW, Pet};

const HOUR: u32 = 3600;
const DAY: u32 = 24 * HOUR;
/// Between two calls, at least.
const GAP: u32 = 3 * HOUR;
/// Never right after the app was closed.
const SOON: u32 = 300;
/// How far and how finely it looks ahead.
const AHEAD: u32 = 7 * DAY;
const STEP: u32 = 600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Alerts {
    pub on: bool,
    /// no calls from `from` to `until` (hours): they wait until then
    pub quiet: bool,
    pub from: u8,
    pub until: u8,
    /// needs the owner knows about: one call each, until it is met
    told: u8,
    last: u32,
}

pub const SAVED: usize = 9;

/// What is wrong, a bit each.
fn needs(p: &Pet) -> u8 {
    if p.is_egg() {
        return 0;
    }
    // not tiredness: it falls asleep by itself
    let low = [p.hunger < LOW, p.joy < LOW, p.clean < LOW, p.skinny()];
    low.into_iter().enumerate().fold(0, |b, (i, l)| b | (l as u8) << i)
}

impl Alerts {
    pub const fn new() -> Alerts {
        Alerts { on: true, quiet: true, from: 22, until: 8, told: 0, last: 0 }
    }

    /// The owner is here, or was just called.
    pub fn told(&mut self, p: &Pet) {
        self.told = needs(p);
    }

    pub fn called(&mut self, p: &Pet) {
        self.told(p);
        self.last = p.at;
    }

    /// When to call next: something new is wrong, or it grew.
    pub fn next(&self, p: &Pet) -> Option<u32> {
        if !self.on {
            return None;
        }
        let (mut then, mut told, stage) = (*p, self.told, p.stage());
        let end = p.at.saturating_add(AHEAD);
        while then.at < end {
            // a need that was met may come up again
            told &= needs(&then);
            if needs(&then) & !told != 0 || then.stage() != stage {
                let gap = if self.last == 0 || self.last > p.at { 0 } else { self.last + GAP };
                return Some(self.awake(then.at.max(p.at + SOON).max(gap)));
            }
            then.live(then.at + STEP);
        }
        None
    }

    /// `at`, or the end of the quiet hours it falls into.
    fn awake(&self, at: u32) -> u32 {
        let (from, until) = (self.from as u32 * HOUR, self.until as u32 * HOUR);
        let now = at % DAY;
        let inside = if from <= until { (from..until).contains(&now) } else { now >= from || now < until };
        if self.quiet && inside { at + (until + DAY - now) % DAY } else { at }
    }

    pub fn encode(&self) -> [u8; SAVED] {
        let l = self.last.to_le_bytes();
        [self.on as u8, self.quiet as u8, self.from, self.until, self.told, l[0], l[1], l[2], l[3]]
    }

    /// Anything else, a save from before the alerts too, is the default.
    pub fn decode(b: &[u8]) -> Alerts {
        match *b {
            [on @ 0..=1, quiet @ 0..=1, from @ 0..=23, until @ 0..=23, told, a, b, c, d] => {
                Alerts { on: on == 1, quiet: quiet == 1, from, until, told, last: u32::from_le_bytes([a, b, c, d]) }
            }
            _ => Alerts::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::{Action, FULL, GROWN, Stage};

    const NOON: u32 = 1000 * DAY + 12 * HOUR;

    fn cat(at: u32) -> Pet {
        Pet { age: GROWN, hunger: FULL, joy: FULL, clean: FULL, energy: FULL, ..Pet::new(at) }
    }

    fn loud() -> Alerts {
        Alerts { quiet: false, ..Alerts::new() }
    }

    #[test]
    fn calls_when_food_runs_low() {
        let p = cat(NOON);
        let at = loud().next(&p).unwrap();
        // three quarters of ten hours
        assert!((at - NOON).abs_diff(7 * HOUR + HOUR / 2) < 1500, "{}", at - NOON);
        let mut then = p;
        then.live(at);
        assert_eq!(needs(&then), 1);
        assert_eq!(Alerts { on: false, ..loud() }.next(&p), None);
    }

    #[test]
    fn waits_for_the_morning() {
        // low at half past two in the night
        let at = Alerts::new().next(&cat(NOON + 7 * HOUR)).unwrap();
        assert_eq!(at, 1001 * DAY + 8 * HOUR);
        let a = Alerts { from: 13, until: 15, ..Alerts::new() };
        for (h, to) in [(12, 12), (13, 15), (14, 15), (15, 15), (23, 23)] {
            assert_eq!(a.awake(h * HOUR), to * HOUR);
        }
        let a = Alerts { from: 9, until: 9, ..a };
        assert_eq!(a.awake(9 * HOUR), 9 * HOUR, "no hours at all");
    }

    #[test]
    fn one_call_a_need_and_not_too_often() {
        let (mut p, mut a) = (cat(NOON), loud());
        let mut calls = [0; 16];
        let mut n = 0;
        while let Some(at) = a.next(&p).filter(|_| n < 4) {
            p.live(at);
            a.called(&p);
            calls[n] = at;
            n += 1;
        }
        assert_eq!(n, 4, "food, fun, a wash, skin and bones");
        assert!(calls[..n].windows(2).all(|w| w[1] - w[0] >= GAP));
        assert!(p.skinny());
        // fed: the next time it is hungry it calls again
        for _ in 0..4 {
            p.act(Action::Feed);
        }
        a.told(&p);
        assert!(a.next(&p).is_some());
    }

    #[test]
    fn gives_up_after_nine_lives() {
        let (mut p, mut a) = (cat(NOON), Alerts::new());
        let mut n = 0;
        while let Some(at) = a.next(&p) {
            p.live(at);
            a.called(&p);
            n += 1;
            assert!(n < 100);
        }
        assert!(p.waits(), "the last call is the new egg");
        assert!((15..=25).contains(&n), "{n} calls in {} days", (p.at - NOON) / DAY);
    }

    #[test]
    fn what_the_owner_saw_is_no_news() {
        let (p, mut a) = (Pet { hunger: 0, ..cat(NOON) }, loud());
        assert_eq!(a.next(&p), Some(NOON + SOON));
        a.told(&p);
        assert!(a.next(&p).unwrap() > NOON + GAP);
    }

    #[test]
    fn says_when_it_hatched() {
        let p = Pet::new(NOON);
        let mut then = p;
        then.live(loud().next(&p).unwrap());
        assert_eq!(then.stage(), Stage::Baby);
    }

    #[test]
    fn saves() {
        let a = Alerts { on: false, from: 5, told: 3, last: 99, ..Alerts::new() };
        assert_eq!(Alerts::decode(&a.encode()), a);
        assert_eq!(Alerts::decode(&[]), Alerts::new());
        assert_eq!(Alerts::decode(&[9; SAVED]), Alerts::new());
    }
}
