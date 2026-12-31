//! One session, from Start to its end screen, and what is kept between sessions. The heart sensor's readings come
//! in through `heart`; time comes in through `tick`. The starting reading and everything worked out from it stay
//! in this struct, in RAM: the saved record holds a count and a duration, never a rate.

use crate::pulse::{self, BASE_N, Smooth};
use crate::swarm::{HOLD_BEES, N, Swarm};
use cmf_wp2_ui::ONE;

/// No valid reading this long after Start: the watch found no pulse.
pub const FIND_MS: u32 = 25_000;
/// Readings had come and none for this long: the pulse is lost and the swarm waits.
pub const GAP_MS: u32 = 3_000;
/// The pulse stays lost this long: the session gives up.
pub const LOST_MS: u32 = 20_000;
/// The drop has to hold this long to win.
pub const HOLD_MS: u32 = 8_000;
/// A session that has not settled the swarm by now ends.
pub const LIMIT_MS: u32 = 240_000;
/// However often the pulse is lost and found again, a session ends this long after Start: the screen is held on
/// for a session, and that needs an end.
pub const WALL_MS: u32 = 480_000;
/// The last bees get this long to reach the cluster before the result shows.
pub const LANDING_MS: u32 = 2_200;
/// Taps are ignored this long after a screen appears, so a double tap does not skip it.
pub const LOCK_MS: u32 = 600;

const MAGIC: [u8; 2] = *b"QS";
const VERSION: u8 = 1;
pub const BLOB_LEN: usize = 8;

/// What is kept across sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    /// How many times the swarm was settled.
    pub wins: u16,
    /// The shortest time it took, in seconds; 0 before the first win.
    pub best_s: u16,
}

impl Record {
    pub fn save(&self) -> [u8; BLOB_LEN] {
        let mut b = [0u8; BLOB_LEN];
        b[..2].copy_from_slice(&MAGIC);
        b[2] = VERSION;
        b[3..5].copy_from_slice(&self.wins.to_le_bytes());
        b[5..7].copy_from_slice(&self.best_s.to_le_bytes());
        b[7] = b[..7].iter().fold(0x5A, |sum, &v| sum.rotate_left(1) ^ v);
        b
    }

    /// Anything that is not a whole record of this version loads as no record.
    pub fn load(blob: &[u8]) -> Record {
        let Ok(b) = <&[u8; BLOB_LEN]>::try_from(blob) else { return Record::default() };
        let r = Record { wins: u16::from_le_bytes([b[3], b[4]]), best_s: u16::from_le_bytes([b[5], b[6]]) };
        let sane = (r.wins == 0) == (r.best_s == 0) && u32::from(r.best_s) * 1000 <= LIMIT_MS;
        if *b == r.save() && sane { r } else { Record::default() }
    }

    fn won(&mut self, seconds: u16) {
        self.wins = self.wins.saturating_add(1);
        self.best_s = if self.best_s == 0 { seconds } else { self.best_s.min(seconds) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    /// The App Loader has no heart rate for apps.
    NoLoader,
    Session,
    Won,
    /// The time ran out with the swarm still flying.
    StayedUp,
    NoPulse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Collecting the starting reading.
    Finding,
    Play,
    /// Won: the sensor is off and the last bees come in.
    Landing,
}

/// The line under the swarm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    None,
    Finding,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    Button,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Nothing,
    /// Start, Try again or Again: turn the sensor on and call `begin`.
    Begin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// The session goes on: draw what moved.
    Frame,
    /// The drop held: the record changed, save it.
    Won,
    /// Another screen: draw it whole. `true` when the swarm has just come to rest.
    Screen(bool),
}

#[derive(Clone, Debug)]
pub struct Game {
    pub screen: Screen,
    pub phase: Phase,
    pub swarm: Swarm,
    pub record: Record,
    /// The time the last win took, in seconds.
    pub last_s: u16,
    shown_at: u32,
    last_tick: u32,
    paused: bool,
    seed: u32,
    // the pulse, for this session only
    first: [u8; BASE_N],
    firsts: usize,
    start: u8,
    smooth: Smooth,
    any: bool,
    lost: bool,
    since_valid: u32,
    waited: u32,
    lost_for: u32,
    clock: u32,
    wall: u32,
    holding: bool,
    held: u32,
    landing: u32,
}

impl Game {
    pub fn new(record: Record, seed: u32, now: u32) -> Self {
        Game {
            screen: Screen::Start,
            phase: Phase::Finding,
            swarm: Swarm::new(seed),
            record,
            last_s: 0,
            shown_at: now.wrapping_sub(LOCK_MS),
            last_tick: now,
            paused: false,
            seed,
            first: [0; BASE_N],
            firsts: 0,
            start: 0,
            smooth: Smooth::default(),
            any: false,
            lost: false,
            since_valid: 0,
            waited: 0,
            lost_for: 0,
            clock: 0,
            wall: 0,
            holding: false,
            held: 0,
            landing: 0,
        }
    }

    pub fn has_button(&self) -> bool {
        !matches!(self.screen, Screen::Session | Screen::NoLoader)
    }

    pub fn tap(&mut self, hit: Hit, now: u32) -> Tap {
        if hit == Hit::Button && self.has_button() && now.wrapping_sub(self.shown_at) >= LOCK_MS { Tap::Begin } else { Tap::Nothing }
    }

    /// A new session. `sensor`: the heart sensor could be turned on.
    pub fn begin(&mut self, sensor: bool, now: u32) {
        let seed = self.seed.wrapping_mul(1_664_525).wrapping_add(now | 1);
        *self = Game { record: self.record, last_s: self.last_s, ..Game::new(self.record, seed, now) };
        self.screen = if sensor { Screen::Session } else { Screen::NoLoader };
        self.shown_at = now;
    }

    /// The heart sensor is wanted from Start until the session's end.
    pub fn wants_sensor(&self) -> bool {
        self.screen == Screen::Session && self.phase != Phase::Landing
    }

    /// The panel has to stay lit for the sensor to read, and while the last bees land.
    pub fn wants_screen(&self) -> bool {
        self.screen == Screen::Session
    }

    pub fn status(&self) -> Status {
        match (self.screen, self.phase) {
            (Screen::Session, Phase::Finding | Phase::Play) if self.lost => Status::Lost,
            (Screen::Session, Phase::Finding) => Status::Finding,
            _ => Status::None,
        }
    }

    /// The session's time so far, in ms: it runs from the starting reading, and only while there is a pulse.
    pub fn clock(&self) -> u32 {
        self.clock
    }

    fn live(&self) -> bool {
        self.wants_sensor() && !self.paused
    }

    /// A HEART event: `worn` the watch's wrist flag, `bpm` its reading (0 for none).
    pub fn heart(&mut self, worn: bool, bpm: i32) {
        if !self.live() {
            return;
        }
        let Some(bpm) = pulse::valid(worn, bpm) else {
            // off the wrist: at once. A reading that is merely missing or wild gets GAP_MS first.
            self.lost |= self.any && !worn;
            return;
        };
        (self.any, self.lost, self.since_valid, self.lost_for) = (true, false, 0, 0);
        if self.phase == Phase::Finding {
            self.first[self.firsts] = bpm;
            self.firsts += 1;
            if self.firsts == BASE_N {
                self.start = pulse::median(&self.first);
                self.smooth = Smooth::filled(self.start);
                self.phase = Phase::Play;
            }
        } else {
            self.smooth.push(bpm);
        }
    }

    /// How many bees belong in the cluster: most follow the drop, the last few land one a second while it holds.
    pub fn settled(&self) -> usize {
        match self.phase {
            Phase::Finding => 0,
            Phase::Landing => N,
            Phase::Play if self.holding => N - HOLD_BEES + (self.held * HOLD_BEES as u32 / HOLD_MS) as usize,
            Phase::Play => (self.level().max(0) as usize * (N - HOLD_BEES) / ONE as usize).min(N - HOLD_BEES),
        }
    }

    fn level(&self) -> i32 {
        match self.phase {
            Phase::Finding => 0,
            Phase::Landing => ONE,
            Phase::Play if self.holding => ONE,
            Phase::Play => pulse::level(self.start, &self.smooth),
        }
    }

    fn end(&mut self, screen: Screen, now: u32) -> Step {
        self.screen = screen;
        self.shown_at = now;
        Step::Screen(screen == Screen::Won)
    }

    pub fn tick(&mut self, now: u32) -> Step {
        let dt = now.wrapping_sub(self.last_tick).min(250);
        self.last_tick = now;
        if self.screen != Screen::Session || self.paused {
            return Step::Nothing;
        }
        if self.phase == Phase::Landing {
            self.landing += dt;
            self.swarm.advance(dt, ONE, N);
            if self.landing >= LANDING_MS {
                self.swarm.settle_all();
                return self.end(Screen::Won, now);
            }
            return Step::Frame;
        }
        self.wall += dt;
        if self.wall >= WALL_MS {
            return self.end(if self.lost || !self.any { Screen::NoPulse } else { Screen::StayedUp }, now);
        }
        if !self.any {
            self.waited += dt;
            if self.waited >= FIND_MS {
                return self.end(Screen::NoPulse, now);
            }
        } else {
            self.since_valid += dt;
            self.lost |= self.since_valid >= GAP_MS;
        }
        if self.lost {
            // the swarm stays where it is and the session's clock stands
            self.lost_for += dt;
            return if self.lost_for >= LOST_MS { self.end(Screen::NoPulse, now) } else { Step::Frame };
        }
        let mut step = Step::Frame;
        if self.phase == Phase::Play {
            self.clock += dt;
            // The drop counts from the moment it reaches the target, and keeps counting while it stays within
            // one beat of it: a reading that flickers by a beat at the line does not start the wait over.
            let (drop, need) = (pulse::drop_q4(self.start, &self.smooth), pulse::target(self.start) * 16);
            self.holding = drop >= need || (self.holding && drop >= need - 16);
            self.held = if self.holding { self.held + dt } else { 0 };
            if self.held >= HOLD_MS {
                self.phase = Phase::Landing;
                self.last_s = (self.clock / 1000) as u16;
                self.record.won(self.last_s);
                step = Step::Won;
            } else if self.clock >= LIMIT_MS {
                return self.end(Screen::StayedUp, now);
            }
        }
        self.swarm.advance(dt, self.level(), self.settled());
        step
    }

    /// A stock popup covers the app: the loader stops the sensor, and the session stands still.
    pub fn pause(&mut self) {
        self.paused = true;
        self.lost |= self.wants_sensor() && self.any;
    }

    /// The popup is gone. The loader starts the sensor again with its reading cleared, so the pulse counts as lost
    /// until a reading comes back; the starting reading is kept.
    pub fn resume(&mut self, now: u32) {
        self.paused = false;
        self.last_tick = now;
        (self.lost_for, self.waited, self.since_valid) = (0, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game with a session running, at t = 1000.
    fn started() -> (Game, u32) {
        let mut g = Game::new(Record::default(), 9, 0);
        assert_eq!(g.tap(Hit::Button, 1000), Tap::Begin);
        g.begin(true, 1000);
        assert_eq!((g.screen, g.status()), (Screen::Session, Status::Finding));
        (g, 1000)
    }

    /// One second: 25 frames, then the reading `bpm` (0: none, worn).
    fn second(g: &mut Game, t: &mut u32, worn: bool, bpm: i32) -> Step {
        let mut out = Step::Nothing;
        for _ in 0..25 {
            *t += 40;
            match g.tick(*t) {
                Step::Frame | Step::Nothing => {}
                other => out = other,
            }
        }
        g.heart(worn, bpm);
        out
    }

    fn feed(g: &mut Game, t: &mut u32, readings: &[i32]) -> Step {
        let mut out = Step::Nothing;
        for &bpm in readings {
            match second(g, t, true, bpm) {
                Step::Nothing => {}
                other => out = other,
            }
        }
        out
    }

    #[test]
    fn the_start_comes_from_the_first_nine_noisy_readings() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[0, 0, 78, 81, 80, 79, 140, 80, 82, 80]);
        assert_eq!(g.phase, Phase::Finding, "eight valid readings are not enough");
        feed(&mut g, &mut t, &[81]);
        assert_eq!((g.phase, g.start, g.status()), (Phase::Play, 80, Status::None));
        // implausible readings are no readings: they do not count toward the nine
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[25, 230, 70, 70, 70, 70, 70, 70, 70, 70]);
        assert_eq!(g.phase, Phase::Finding);
    }

    #[test]
    fn the_settled_share_follows_the_drop() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        assert_eq!(g.settled(), 0);
        feed(&mut g, &mut t, &[77; 5]); // half of the 6 beats asked for at 80
        assert_eq!(g.settled(), (N - HOLD_BEES) / 2);
        feed(&mut g, &mut t, &[79; 5]);
        assert!(g.settled() < (N - HOLD_BEES) / 4);
        feed(&mut g, &mut t, &[75; 5]);
        assert!(g.settled() > (N - HOLD_BEES) * 3 / 4 && g.settled() < N - HOLD_BEES);
        // one wild reading does not move it
        let before = g.settled();
        feed(&mut g, &mut t, &[130]);
        assert_eq!(g.settled(), before);
        feed(&mut g, &mut t, &[75, 75]);
        assert_eq!(g.settled(), before);
    }

    #[test]
    fn the_same_drop_settles_more_at_a_low_start() {
        let share = |start: i32| {
            let (mut g, mut t) = started();
            feed(&mut g, &mut t, &[start; 9]);
            feed(&mut g, &mut t, &[start - 2; 5]);
            g.settled()
        };
        assert!(share(60) > share(80) && share(80) > share(100));
    }

    #[test]
    fn a_win_needs_the_drop_to_hold() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        // reaches the target, then slips away after five seconds: no win, and the wait starts over
        assert_eq!(feed(&mut g, &mut t, &[74; 9]), Step::Nothing);
        assert!(g.settled() > N - HOLD_BEES);
        feed(&mut g, &mut t, &[78; 5]);
        assert_eq!((g.phase, g.settled() < N - HOLD_BEES), (Phase::Play, true));
        assert_eq!(feed(&mut g, &mut t, &[74; 9]), Step::Nothing);
        // a flicker of one beat at the line does not start it over
        assert_eq!(feed(&mut g, &mut t, &[75, 75, 75, 74]), Step::Won);
        assert_eq!((g.phase, g.settled(), g.record.wins), (Phase::Landing, N, 1));
        assert!(!g.wants_sensor() && g.wants_screen());
        let seconds = g.last_s;
        assert_eq!(g.record.best_s, seconds);
        assert_eq!(u32::from(seconds), g.clock() / 1000);
        // the last bees come in, then the result
        g.heart(true, 120);
        assert_eq!(feed(&mut g, &mut t, &[0, 0, 0]), Step::Screen(true));
        assert_eq!((g.screen, g.swarm.landed()), (Screen::Won, N));
        assert!(!g.wants_screen());
    }

    #[test]
    fn a_rise_spreads_the_swarm_and_nothing_else() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[70; 9]);
        feed(&mut g, &mut t, &[70; 5]);
        let at_start = g.swarm.k;
        assert_eq!(feed(&mut g, &mut t, &[76; 8]), Step::Nothing);
        assert!(g.swarm.k < at_start && g.swarm.k > -ONE);
        feed(&mut g, &mut t, &[110; 8]);
        assert_eq!((g.swarm.k, g.settled(), g.screen, g.status()), (-ONE, 0, Screen::Session, Status::None));
    }

    #[test]
    fn no_reading_times_out() {
        let (mut g, mut t) = started();
        assert_eq!(feed(&mut g, &mut t, &[0; 24]), Step::Nothing);
        assert_eq!(g.status(), Status::Finding);
        assert_eq!(feed(&mut g, &mut t, &[0; 2]), Step::Screen(false));
        assert_eq!(g.screen, Screen::NoPulse);
        assert!(!g.wants_sensor() && !g.wants_screen());
        // implausible values alone are no reading either
        let (mut g, mut t) = started();
        assert_eq!(feed(&mut g, &mut t, &[250; 26]), Step::Screen(false));
    }

    #[test]
    fn a_lost_pulse_freezes_the_swarm_and_the_clock_then_goes_on() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        feed(&mut g, &mut t, &[77; 6]);
        let (clock, swarm) = (g.clock(), g.swarm);
        // off the wrist: at once
        second(&mut g, &mut t, false, 0);
        assert_eq!(g.status(), Status::Lost);
        let frozen_at = g.clock();
        assert!(frozen_at - clock <= 1000);
        let swarm_then = g.swarm;
        for _ in 0..10 {
            second(&mut g, &mut t, false, 0);
        }
        assert_eq!((g.clock(), g.swarm == swarm_then, g.screen), (frozen_at, true, Screen::Session));
        assert!(swarm != swarm_then);
        // back on: the session goes on from where it stood, with the same start
        second(&mut g, &mut t, true, 77);
        assert_eq!((g.status(), g.start), (Status::None, 80));
        feed(&mut g, &mut t, &[77; 3]);
        assert!(g.clock() > frozen_at && g.swarm != swarm_then);
        assert_eq!(g.settled(), (N - HOLD_BEES) / 2);
    }

    #[test]
    fn readings_that_stop_while_worn_count_as_lost_after_three_seconds() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        feed(&mut g, &mut t, &[0, 0]);
        assert_eq!(g.status(), Status::None);
        feed(&mut g, &mut t, &[0, 0]);
        assert_eq!(g.status(), Status::Lost);
        // while the start is still being found, too
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80, 80, 0, 0, 0, 0]);
        assert_eq!((g.phase, g.status()), (Phase::Finding, Status::Lost));
        feed(&mut g, &mut t, &[80; 7]);
        assert_eq!((g.phase, g.status()), (Phase::Play, Status::None));
    }

    #[test]
    fn a_pulse_lost_for_twenty_seconds_ends_at_the_no_pulse_screen() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        second(&mut g, &mut t, false, 0);
        let mut out = Step::Nothing;
        let mut seconds = 0;
        while out == Step::Nothing {
            out = second(&mut g, &mut t, false, 0);
            seconds += 1;
        }
        assert_eq!((out, g.screen), (Step::Screen(false), Screen::NoPulse));
        assert!((19..=21).contains(&seconds), "{seconds}");
        assert_eq!(g.record, Record::default());
    }

    #[test]
    fn a_session_that_does_not_settle_ends_after_four_minutes() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        assert_eq!(feed(&mut g, &mut t, &[78; 239]), Step::Nothing);
        assert_eq!(feed(&mut g, &mut t, &[78; 2]), Step::Screen(false));
        assert_eq!((g.screen, g.record), (Screen::StayedUp, Record::default()));
        // time without a pulse does not count toward the four minutes
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        feed(&mut g, &mut t, &[78; 230]);
        for _ in 0..15 {
            second(&mut g, &mut t, false, 0);
        }
        assert_eq!(feed(&mut g, &mut t, &[78; 8]), Step::Nothing);
        assert_eq!(g.screen, Screen::Session);
    }

    #[test]
    fn a_strap_that_keeps_slipping_cannot_hold_the_screen_on_forever() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[80; 9]);
        let mut seconds = 9;
        // one reading, then nineteen seconds without: never lost for long enough to give up
        while g.screen == Screen::Session {
            second(&mut g, &mut t, true, 80);
            for _ in 0..19 {
                second(&mut g, &mut t, false, 0);
            }
            seconds += 20;
            assert!(seconds <= WALL_MS / 1000 + 20);
        }
        assert_eq!(g.screen, Screen::NoPulse);
        assert!(seconds >= WALL_MS / 1000 && g.clock() < LIMIT_MS);
    }

    #[test]
    fn a_popup_stops_the_session_and_keeps_the_start() {
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[90; 9]);
        feed(&mut g, &mut t, &[86; 5]);
        let (clock, swarm) = (g.clock(), g.swarm);
        g.pause();
        t += 90_000;
        assert_eq!(g.tick(t), Step::Nothing);
        g.heart(true, 60);
        g.resume(t);
        assert_eq!((g.status(), g.clock(), g.swarm == swarm, g.start), (Status::Lost, clock, true, 90));
        // the sensor starts over: nothing for a few seconds, then readings, and the session goes on
        feed(&mut g, &mut t, &[0, 0, 0, 0]);
        assert_eq!((g.status(), g.screen), (Status::Lost, Screen::Session));
        feed(&mut g, &mut t, &[86]);
        assert_eq!(g.status(), Status::None);
        // a popup before any reading gives the sensor its whole time again
        let (mut g, mut t) = started();
        feed(&mut g, &mut t, &[0; 20]);
        g.pause();
        g.resume(t);
        assert_eq!(feed(&mut g, &mut t, &[0; 20]), Step::Nothing);
        assert_eq!(g.status(), Status::Finding);
    }

    #[test]
    fn a_double_tap_does_not_skip_a_screen_and_a_session_has_no_buttons() {
        let (mut g, mut t) = started();
        assert_eq!(g.tap(Hit::Button, t + 5000), Tap::Nothing, "nothing to tap in a session");
        feed(&mut g, &mut t, &[0; 25]);
        assert_eq!(g.screen, Screen::NoPulse);
        assert_eq!(g.tap(Hit::Button, t + 200), Tap::Nothing);
        assert_eq!(g.tap(Hit::Nothing, t + 700), Tap::Nothing);
        assert_eq!(g.tap(Hit::Button, t + 700), Tap::Begin);
        g.begin(false, t + 700);
        assert_eq!(g.screen, Screen::NoLoader);
        assert_eq!(g.tap(Hit::Button, t + 5000), Tap::Nothing);
        assert!(!g.wants_sensor() && !g.wants_screen());
    }

    fn win(start: i32, low: i32, record: Record) -> Game {
        let mut g = Game::new(record, 4, 0);
        g.begin(true, 1000);
        let mut t = 1000;
        feed(&mut g, &mut t, &[start; 9]);
        feed(&mut g, &mut t, &[start; 20]);
        assert_eq!(feed(&mut g, &mut t, &[low; 11]), Step::Won);
        g
    }

    #[test]
    fn the_saved_bytes_cannot_hold_a_rate() {
        // two sessions with different readings and the same duration save the same bytes
        let (a, b) = (win(96, 70, Record::default()), win(58, 48, Record::default()));
        assert_eq!(a.last_s, b.last_s);
        assert_eq!(a.record.save(), b.record.save());
        assert_eq!(a.record, Record { wins: 1, best_s: a.last_s });
        // and the bytes are the count and the seconds, nothing more
        let bytes = a.record.save();
        assert_eq!(&bytes[..3], b"QS\x01");
        assert_eq!(u16::from_le_bytes([bytes[3], bytes[4]]), 1);
        assert_eq!(u16::from_le_bytes([bytes[5], bytes[6]]), a.last_s);
    }

    #[test]
    fn the_best_time_is_the_shortest_and_wins_add_up() {
        let mut r = Record::default();
        r.won(120);
        r.won(95);
        r.won(140);
        assert_eq!(r, Record { wins: 3, best_s: 95 });
        let g = win(80, 70, Record { wins: 3, best_s: 20 });
        assert_eq!(g.record, Record { wins: 4, best_s: 20 });
        assert!(g.last_s > 20);
        // a new session keeps the record
        let mut g = g;
        g.begin(true, 500_000);
        assert_eq!(g.record, Record { wins: 4, best_s: 20 });
    }

    #[test]
    fn a_record_survives_saving_and_bad_blobs_load_as_none() {
        let r = Record { wins: 12, best_s: 73 };
        assert_eq!(Record::load(&r.save()), r);
        assert_eq!(Record::load(&Record::default().save()), Record::default());
        let good = r.save();
        assert_eq!(Record::load(&[]), Record::default());
        assert_eq!(Record::load(&good[..7]), Record::default());
        let mut long = good.to_vec();
        long.push(0);
        assert_eq!(Record::load(&long), Record::default());
        for i in 0..BLOB_LEN {
            let mut bad = good;
            bad[i] ^= 0x10;
            assert_eq!(Record::load(&bad), Record::default(), "byte {i}");
        }
        assert_eq!(Record::load(&[0xFF; BLOB_LEN]), Record::default());
        // a time longer than a session can last, or a time with no wins, is not a record
        assert_eq!(Record::load(&Record { wins: 1, best_s: 900 }.save()), Record::default());
        assert_eq!(Record::load(&Record { wins: 0, best_s: 50 }.save()), Record::default());
    }
}
