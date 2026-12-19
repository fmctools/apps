//! When to buzz for the next turn. Pure: `make test` covers it.
//!
//! Two buzzes per turn: one when it comes within `SOON_M`, one when it is within `NOW_M`. A turn is told apart from
//! the next one by its maneuver and by the distance going back up (the phone moved on to the next step). Leaving the
//! route buzzes once, as does arriving.

use crate::proto::{State, man};

/// "Turn coming up": far enough ahead to look at the watch.
pub const SOON_M: u16 = 250;
/// "Turn now".
pub const NOW_M: u16 = 40;
/// The distance rising by more than this means a new step, even with the same maneuver.
const NEW_STEP_M: u16 = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cue {
    None,
    Soon,
    Now,
    OffRoute,
    Arrived,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Cues {
    maneuver: u8,
    dist_m: u16,
    soon: bool,
    now: bool,
    arrived: bool,
}

/// A turn worth a buzz (not "continue" or nothing).
fn turns(m: u8) -> bool {
    !matches!(m, man::NONE | man::CONTINUE | man::OFF_ROUTE)
}

impl Cues {
    pub const fn new() -> Cues {
        Cues { maneuver: 0, dist_m: 0, soon: false, now: false, arrived: false }
    }

    /// The cue for a new drive state, at most one per state.
    pub fn next(&mut self, s: &State) -> Cue {
        if !s.active() {
            *self = Cues::new();
            return Cue::None;
        }
        let was = *self;
        let new_step = s.maneuver != was.maneuver || s.dist_m > was.dist_m.saturating_add(NEW_STEP_M);
        if new_step {
            (self.soon, self.now) = (false, false);
        }
        self.maneuver = s.maneuver;
        self.dist_m = s.dist_m;
        if s.arrived() || s.maneuver == man::ARRIVE && s.dist_m <= NOW_M {
            if self.arrived {
                return Cue::None;
            }
            self.arrived = true;
            return Cue::Arrived;
        }
        self.arrived = false;
        if s.maneuver == man::OFF_ROUTE {
            return if was.maneuver != man::OFF_ROUTE { Cue::OffRoute } else { Cue::None };
        }
        if !turns(s.maneuver) {
            return Cue::None;
        }
        if s.dist_m <= NOW_M && !self.now {
            // a step that starts already this close gets only the one buzz
            (self.soon, self.now) = (true, true);
            return Cue::Now;
        }
        if s.dist_m <= SOON_M && !self.soon {
            self.soon = true;
            return Cue::Soon;
        }
        Cue::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{F_ACTIVE, F_ARRIVED};

    fn st(maneuver: u8, dist_m: u16) -> State {
        State { flags: F_ACTIVE, maneuver, dist_m, ..State::default() }
    }

    fn run(c: &mut Cues, steps: &[(u8, u16)]) -> Vec<Cue> {
        steps.iter().map(|&(m, d)| c.next(&st(m, d))).filter(|&q| q != Cue::None).collect()
    }

    #[test]
    fn soon_then_now_once_each() {
        let mut c = Cues::new();
        let got = run(&mut c, &[(man::LEFT, 900), (man::LEFT, 400), (man::LEFT, 240), (man::LEFT, 200),
            (man::LEFT, 90), (man::LEFT, 35), (man::LEFT, 20), (man::LEFT, 5)]);
        assert_eq!(got, [Cue::Soon, Cue::Now]);
    }

    #[test]
    fn next_turn_rearms() {
        let mut c = Cues::new();
        let got = run(&mut c, &[(man::LEFT, 200), (man::LEFT, 30), (man::RIGHT, 600), (man::RIGHT, 220),
            (man::RIGHT, 10)]);
        assert_eq!(got, [Cue::Soon, Cue::Now, Cue::Soon, Cue::Now]);
    }

    #[test]
    fn same_maneuver_twice_rearms_on_distance_jump() {
        let mut c = Cues::new();
        let got = run(&mut c, &[(man::RIGHT, 100), (man::RIGHT, 20), (man::RIGHT, 500), (man::RIGHT, 100)]);
        assert_eq!(got, [Cue::Soon, Cue::Now, Cue::Soon]);
    }

    #[test]
    fn close_step_buzzes_once_and_gps_jitter_does_not_repeat() {
        let mut c = Cues::new();
        let got = run(&mut c, &[(man::LEFT, 30), (man::LEFT, 45), (man::LEFT, 25), (man::LEFT, 70)]);
        assert_eq!(got, [Cue::Now]);
    }

    #[test]
    fn continue_is_quiet_off_route_and_arrival_once() {
        let mut c = Cues::new();
        let got = run(&mut c, &[(man::CONTINUE, 100), (man::CONTINUE, 10), (man::OFF_ROUTE, 0),
            (man::OFF_ROUTE, 0), (man::ARRIVE, 200), (man::ARRIVE, 30), (man::ARRIVE, 10)]);
        assert_eq!(got, [Cue::OffRoute, Cue::Soon, Cue::Arrived]);
        let mut done = st(man::ARRIVE, 0);
        done.flags |= F_ARRIVED;
        assert_eq!(c.next(&done), Cue::None);
    }

    #[test]
    fn drive_end_resets() {
        let mut c = Cues::new();
        assert_eq!(c.next(&st(man::LEFT, 100)), Cue::Soon);
        assert_eq!(c.next(&State::default()), Cue::None);
        assert_eq!(c.next(&st(man::LEFT, 100)), Cue::Soon);
    }
}
