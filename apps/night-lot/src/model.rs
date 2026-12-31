//! The game's state: which screen is up, the maze being played, its clock, the best times and when play pauses.
//! No drawing and no watch calls here: the device feeds in taps, crown turns, sensor batches and ticks, and reads
//! back what to do.

use crate::maze::{MAZES, Prep};
use crate::physics::{self, Ball, ONE};
use crate::tilt::{Filter, Level, Measure, Refused, push};

pub const COUNT: usize = MAZES.len();
/// One step of the physics, and of a maze's clock.
pub const TICK_MS: u32 = 33;
/// List rows on screen at once.
pub const ROWS: usize = 5;
/// After a tap changed the screen, or a maze ended, taps are dropped this long: the second tap of a double tap was
/// meant for the screen before.
pub const GUARD_MS: u32 = 600;
/// With the tilt and the ball unchanged this long, play pauses and the screen is let go.
pub const IDLE_MS: u32 = 30_000;
/// A change of tilt (mg) or of the ball's place (pixels) that counts as the player still playing.
const NUDGE_TILT: i32 = 30;
const NUDGE_BALL: i32 = 2;
/// Samples in a row, at 25 a second, with the watch turned far away from level before play pauses: two seconds.
pub const AWAY_SAMPLES: u32 = 50;
/// A hit on a wall this fast (1/256 pixel per tick) is worth a tick of the motor, at most one per `BUZZ_GAP_MS`.
const HARD_HIT: i32 = 3 * ONE;
const BUZZ_GAP_MS: u32 = 400;
/// Without a sensor batch for this long the last tilt is no longer trusted and the push stops.
const STALE_MS: u32 = 1_000;
/// The longest time kept, in ms: 99:59.9.
const LONGEST: u32 = 5_999_900;

const MAGIC: [u8; 2] = *b"NL";
const VERSION: u8 = 1;
pub const BLOB_LEN: usize = 4 + 4 * COUNT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The loader has no motion sensors for apps.
    NoSensor,
    List,
    /// "Hold your wrist the way you want to play, then tap", or why the last hold was not taken.
    Ask(Option<Refused>),
    /// Averaging gravity.
    Measuring,
    Play,
    Paused,
    /// The ball is under the lamp.
    Done,
}

/// What a tap landed on, as the view sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    Row(usize),
    Mazes,
    Recalibrate,
    Next,
    Again,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Buzz {
    #[default]
    None,
    Wall,
    Lamp,
}

/// What the device has to do after an input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fx {
    /// The screen changed: draw it whole.
    pub redraw: bool,
    pub buzz: Buzz,
    /// The best times changed: save them.
    pub save: bool,
}

const REDRAW: Fx = Fx { redraw: true, buzz: Buzz::None, save: false };
const NOTHING: Fx = Fx { redraw: false, buzz: Buzz::None, save: false };

fn since(now: u32, then: u32) -> u32 {
    now.wrapping_sub(then)
}

pub struct Game {
    pub screen: Screen,
    /// The maze on screen, or last picked.
    pub maze: usize,
    /// The first list row shown.
    pub scroll: usize,
    /// Best time per maze in ms, 0 for none yet.
    pub bests: [u32; COUNT],
    pub prep: Prep,
    pub ball: Ball,
    /// Physics ticks played in this maze: its clock.
    pub ticks: u32,
    /// The time of the maze just finished, and whether it is a new best.
    pub time: u32,
    pub new_best: bool,
    level: Option<Level>,
    /// The measuring starts a maze from its beginning (false: it goes on from a pause).
    fresh: bool,
    filter: Filter,
    measure: Measure,
    /// The tilt the sensor last gave and the one the ball feels, which follows it over a tick or two.
    target: (i32, i32),
    tilt: (i32, i32),
    batch_at: u32,
    away: u32,
    guard: Option<u32>,
    active_at: u32,
    anchor_tilt: (i32, i32),
    anchor_ball: (i32, i32),
    buzzed_at: Option<u32>,
}

impl Game {
    pub fn new(sensor: bool) -> Game {
        Game {
            screen: if sensor { Screen::List } else { Screen::NoSensor },
            maze: 0,
            scroll: 0,
            bests: [0; COUNT],
            prep: Prep::new(&MAZES[0]),
            ball: Ball::default(),
            ticks: 0,
            time: 0,
            new_best: false,
            level: None,
            fresh: true,
            filter: Filter::default(),
            measure: Measure::default(),
            target: (0, 0),
            tilt: (0, 0),
            batch_at: 0,
            away: 0,
            guard: None,
            active_at: 0,
            anchor_tilt: (0, 0),
            anchor_ball: (0, 0),
            buzzed_at: None,
        }
    }

    /// A maze can be played once the one before it has a time.
    pub fn open(&self, maze: usize) -> bool {
        maze < COUNT && (maze == 0 || self.bests[maze - 1] > 0)
    }

    pub fn max_scroll(&self) -> usize {
        COUNT.saturating_sub(ROWS)
    }

    /// The maze's clock in ms.
    pub fn clock(&self) -> u32 {
        (self.ticks as u64 * 100 / 3).min(LONGEST as u64) as u32
    }

    /// The screen is to be held on: only while the ball is in play.
    pub fn holds_screen(&self) -> bool {
        self.screen == Screen::Play
    }

    /// The motion sensor is wanted.
    pub fn wants_motion(&self) -> bool {
        matches!(self.screen, Screen::Ask(_) | Screen::Measuring | Screen::Play)
    }

    pub fn save(&self) -> [u8; BLOB_LEN] {
        let mut out = [0u8; BLOB_LEN];
        out[..2].copy_from_slice(&MAGIC);
        out[2] = VERSION;
        out[3] = COUNT as u8;
        for (chunk, best) in out[4..].chunks_exact_mut(4).zip(self.bests) {
            chunk.copy_from_slice(&best.to_le_bytes());
        }
        out
    }

    /// Takes the best times from a saved blob. Anything that is not exactly a blob of this version leaves none.
    pub fn load(&mut self, blob: &[u8]) {
        self.bests = [0; COUNT];
        if blob.len() != BLOB_LEN || blob[..2] != MAGIC || blob[2] != VERSION || blob[3] as usize != COUNT {
            return;
        }
        let mut bests = [0u32; COUNT];
        for (best, chunk) in bests.iter_mut().zip(blob[4..].chunks_exact(4)) {
            *best = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        // a time past the longest, or a maze with a time after one without, was never written by this app
        let sane = bests.iter().all(|&b| b <= LONGEST) && bests.windows(2).all(|w| w[0] > 0 || w[1] == 0);
        if sane {
            self.bests = bests;
        }
        self.show_list();
    }

    /// The list, scrolled so the furthest open maze shows.
    fn show_list(&mut self) {
        let furthest = (0..COUNT).rev().find(|&i| self.open(i)).unwrap_or(0);
        self.scroll = (furthest + 1).saturating_sub(ROWS).min(self.max_scroll());
        if self.screen != Screen::NoSensor {
            self.screen = Screen::List;
        }
    }

    fn ask(&mut self, maze: usize, fresh: bool) {
        if fresh {
            self.maze = maze;
            self.prep = Prep::new(&MAZES[maze]);
        }
        self.fresh = fresh;
        self.screen = Screen::Ask(None);
    }

    fn play(&mut self, now: u32) {
        if self.fresh {
            self.ball = Ball::at(self.prep.start);
            self.ticks = 0;
            self.fresh = false;
        }
        self.ball.vx = 0;
        self.ball.vy = 0;
        self.filter = Filter::default();
        (self.target, self.tilt) = ((0, 0), (0, 0));
        self.batch_at = now;
        self.away = 0;
        self.active_at = now;
        self.anchor_tilt = (0, 0);
        self.anchor_ball = self.ball.px();
        self.screen = Screen::Play;
    }

    fn pause(&mut self) {
        self.ball.vx = 0;
        self.ball.vy = 0;
        self.screen = Screen::Paused;
    }

    /// A tap, once the finger has lifted in place. `hit` is what the view found under it.
    pub fn tap(&mut self, hit: Hit, now: u32) -> Fx {
        if self.guard.is_some_and(|at| since(now, at) < GUARD_MS) {
            return NOTHING;
        }
        let was = self.screen;
        match (self.screen, hit) {
            (Screen::List, Hit::Row(i)) if self.open(i) => self.ask(i, true),
            (Screen::Ask(_), Hit::Mazes) => self.show_list(),
            (Screen::Ask(_), _) => {
                self.measure = Measure::default();
                self.screen = Screen::Measuring;
            }
            (Screen::Play, _) => self.pause(),
            (Screen::Paused, Hit::Recalibrate) => self.ask(self.maze, false),
            (Screen::Paused | Screen::Done, Hit::Mazes) => self.show_list(),
            (Screen::Paused, _) if self.level.is_some() => self.play(now),
            (Screen::Done, Hit::Next) if self.open(self.maze + 1) => self.ask(self.maze + 1, true),
            (Screen::Done, Hit::Again) => self.ask(self.maze, true),
            _ => {}
        }
        if self.screen == was {
            return NOTHING;
        }
        self.guard = Some(now);
        REDRAW
    }

    /// One crown detent: the list scrolls a row.
    pub fn crown(&mut self, delta: i16) -> Fx {
        if self.screen != Screen::List {
            return NOTHING;
        }
        let to = if delta > 0 { (self.scroll + 1).min(self.max_scroll()) } else { self.scroll.saturating_sub(1) };
        if to == self.scroll {
            return NOTHING;
        }
        self.scroll = to;
        REDRAW
    }

    /// A popup covers the app: play pauses, a measurement is dropped.
    pub fn covered(&mut self) -> Fx {
        match self.screen {
            Screen::Play => self.pause(),
            Screen::Measuring => self.screen = Screen::Ask(None),
            _ => return NOTHING,
        }
        REDRAW
    }

    /// A batch of accelerometer samples, oldest first, in mg.
    pub fn samples(&mut self, batch: &[[i16; 3]], now: u32) -> Fx {
        match self.screen {
            Screen::Measuring => {
                for &s in batch {
                    match self.measure.push(s) {
                        None => {}
                        Some(Ok(level)) => {
                            self.level = Some(level);
                            self.play(now);
                            return REDRAW;
                        }
                        Some(Err(why)) => {
                            self.screen = Screen::Ask(Some(why));
                            return REDRAW;
                        }
                    }
                }
                NOTHING
            }
            Screen::Play => {
                let Some(level) = self.level else { return NOTHING };
                for &s in batch {
                    self.filter.push(s);
                    let g = self.filter.get().unwrap_or([0, 0, 1000]);
                    // one odd reading on the way through a swing is not a lowered wrist: it has to last
                    self.away = if level.away(g) { self.away + 1 } else { 0 };
                }
                if let Some(g) = self.filter.get() {
                    // a wrist on its way down is not steering: the ball coasts until the pause
                    self.target = if self.away > 0 { (0, 0) } else { level.tilt(g) };
                    self.batch_at = now;
                }
                if self.away >= AWAY_SAMPLES {
                    self.pause();
                    return REDRAW;
                }
                NOTHING
            }
            _ => NOTHING,
        }
    }

    /// One tick of play.
    pub fn tick(&mut self, now: u32) -> Fx {
        if self.screen != Screen::Play {
            return NOTHING;
        }
        if since(now, self.batch_at) > STALE_MS {
            self.target = (0, 0);
        }
        self.tilt = ((self.tilt.0 + self.target.0) / 2, (self.tilt.1 + self.target.1) / 2);
        let (ax, ay) = push(self.tilt);
        let tick = physics::step(&self.prep, &mut self.ball, ax, ay);
        self.ticks += 1;
        let mut fx = NOTHING;
        if tick.home {
            self.time = self.clock().max(1);
            let best = self.bests[self.maze];
            self.new_best = best == 0 || self.time < best;
            if self.new_best {
                self.bests[self.maze] = self.time;
                fx.save = true;
            }
            self.screen = Screen::Done;
            self.guard = Some(now);
            fx.redraw = true;
            fx.buzz = Buzz::Lamp;
            return fx;
        }
        if tick.hit >= HARD_HIT && self.buzzed_at.is_none_or(|at| since(now, at) >= BUZZ_GAP_MS) {
            self.buzzed_at = Some(now);
            fx.buzz = Buzz::Wall;
        }
        let px = self.ball.px();
        let far = |a: (i32, i32), b: (i32, i32), by: i32| (a.0 - b.0).abs() > by || (a.1 - b.1).abs() > by;
        if far(self.target, self.anchor_tilt, NUDGE_TILT) || far(px, self.anchor_ball, NUDGE_BALL) {
            self.anchor_tilt = self.target;
            self.anchor_ball = px;
            self.active_at = now;
        } else if since(now, self.active_at) >= IDLE_MS {
            self.pause();
            fx.redraw = true;
        }
        fx
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const FLAT: [i16; 3] = [0, 0, 1000];

    /// A game in play on `maze`, level taken lying flat at time `now`.
    pub fn playing(maze: usize, now: u32) -> Game {
        let mut g = Game::new(true);
        for i in 0..maze {
            g.bests[i] = 60_000;
        }
        assert_eq!(g.tap(Hit::Row(maze), now), REDRAW);
        assert_eq!(g.screen, Screen::Ask(None));
        assert_eq!(g.tap(Hit::Nothing, now + GUARD_MS), REDRAW);
        assert_eq!(g.screen, Screen::Measuring);
        assert_eq!(g.samples(&[FLAT; 5], now + 700), NOTHING);
        assert_eq!(g.samples(&[FLAT; 5], now + 900), NOTHING);
        assert_eq!(g.samples(&[FLAT; 5], now + 1100), REDRAW);
        assert_eq!(g.screen, Screen::Play);
        g
    }

    /// Runs `ticks` of play from `now` with the sensor reading `a` throughout. Returns the time after.
    pub fn run(g: &mut Game, a: [i16; 3], ticks: u32, mut now: u32) -> (u32, Fx) {
        let mut last = NOTHING;
        for i in 0..ticks {
            if i % 6 == 0 {
                let fx = g.samples(&[a; 5], now);
                if fx != NOTHING {
                    return (now, fx);
                }
            }
            now += TICK_MS;
            let fx = g.tick(now);
            if fx.redraw {
                return (now, fx);
            }
            if fx != NOTHING {
                last = fx;
            }
        }
        (now, last)
    }

    #[test]
    fn the_first_maze_is_open_and_the_rest_wait() {
        let mut g = Game::new(true);
        assert_eq!(g.screen, Screen::List);
        assert!(g.open(0) && !g.open(1) && !g.open(COUNT));
        assert_eq!(g.tap(Hit::Row(1), 0), NOTHING);
        assert_eq!(g.tap(Hit::Nothing, 0), NOTHING);
        assert_eq!(g.screen, Screen::List);
        g.bests[0] = 9_000;
        assert!(g.open(1) && !g.open(2));
    }

    #[test]
    fn a_maze_starts_from_a_measured_hold() {
        let g = playing(0, 5_000);
        assert_eq!(g.ball.px(), g.prep.start);
        assert_eq!(g.ticks, 0);
        assert!(g.holds_screen() && g.wants_motion());
    }

    #[test]
    fn a_steep_or_moving_hold_asks_again() {
        let mut g = Game::new(true);
        g.tap(Hit::Row(0), 0);
        g.tap(Hit::Nothing, 1_000);
        g.samples(&[[0, 990, 140]; 5], 1_200);
        g.samples(&[[0, 990, 140]; 5], 1_400);
        assert_eq!(g.samples(&[[0, 990, 140]; 5], 1_600), REDRAW);
        assert_eq!(g.screen, Screen::Ask(Some(Refused::Steep)));
        assert!(!g.holds_screen());
        g.tap(Hit::Nothing, 3_000);
        g.samples(&[[0, 0, 1000], [200, 0, 1000], [0, 0, 1000], [200, 0, 1000], [0, 0, 1000]], 3_200);
        g.samples(&[FLAT; 5], 3_400);
        assert_eq!(g.samples(&[FLAT; 5], 3_600), REDRAW);
        assert_eq!(g.screen, Screen::Ask(Some(Refused::Moved)));
        // a third try, held still at 20 degrees
        g.tap(Hit::Nothing, 5_000);
        g.samples(&[[0, 342, 940]; 5], 5_200);
        g.samples(&[[0, 342, 940]; 5], 5_400);
        g.samples(&[[0, 342, 940]; 5], 5_600);
        assert_eq!(g.screen, Screen::Play);
        // at that hold the ball lies still
        let start = g.ball;
        run(&mut g, [0, 342, 940], 60, 5_600);
        assert_eq!(g.ball, start);
    }

    #[test]
    fn the_ball_rolls_to_the_low_side() {
        // the watch reports x and y; the ball goes to (-x, +y)
        for (a, dx, dy) in [([-200, 0, 980], 1, 0), ([200, 0, 980], -1, 0), ([0, 200, 980], 0, 1), ([0, -200, 980], 0, -1)] {
            let mut g = playing(0, 0);
            let start = g.ball.px();
            run(&mut g, a, 12, 2_000);
            let (x, y) = g.ball.px();
            assert_eq!(((x - start.0).signum(), (y - start.1).signum()), (dx, dy), "{a:?}");
        }
    }

    #[test]
    fn a_tap_pauses_and_a_tap_goes_on_with_the_same_level() {
        let mut g = playing(0, 0);
        let (now, _) = run(&mut g, [-150, 0, 989], 30, 2_000);
        let (ticks, place) = (g.ticks, g.ball.px());
        assert_eq!(g.tap(Hit::Nothing, now), REDRAW);
        assert_eq!(g.screen, Screen::Paused);
        assert!(!g.holds_screen() && !g.wants_motion());
        // the second tap of a double tap does not go straight on
        assert_eq!(g.tap(Hit::Nothing, now + 200), NOTHING);
        assert_eq!(g.screen, Screen::Paused);
        // the clock stands while paused
        assert_eq!(g.tick(now + 5_000), NOTHING);
        assert_eq!(g.ticks, ticks);
        assert_eq!(g.tap(Hit::Nothing, now + 9_000), REDRAW);
        assert_eq!(g.screen, Screen::Play);
        assert_eq!((g.ticks, g.ball.px()), (ticks, place));
        assert_eq!((g.ball.vx, g.ball.vy), (0, 0));
        // level is still flat: the same tilt rolls it on the same way
        run(&mut g, [-150, 0, 989], 12, now + 9_000);
        assert!(g.ball.px().0 > place.0);
    }

    #[test]
    fn recalibrate_takes_a_new_level_and_keeps_the_run() {
        let mut g = playing(0, 0);
        let (now, _) = run(&mut g, [-150, 0, 989], 30, 2_000);
        let (ticks, place) = (g.ticks, g.ball.px());
        g.tap(Hit::Nothing, now);
        assert_eq!(g.tap(Hit::Recalibrate, now + 1_000), REDRAW);
        assert_eq!(g.screen, Screen::Ask(None));
        g.tap(Hit::Nothing, now + 2_000);
        for i in 0..3 {
            g.samples(&[[-150, 0, 989]; 5], now + 2_200 + 200 * i);
        }
        assert_eq!(g.screen, Screen::Play);
        assert_eq!((g.ticks, g.ball.px()), (ticks, place));
        // what rolled the ball before is level now
        run(&mut g, [-150, 0, 989], 30, now + 3_000);
        assert_eq!(g.ball.px(), place);
    }

    #[test]
    fn a_popup_pauses_play_and_drops_a_measurement() {
        let mut g = playing(0, 0);
        assert_eq!(g.covered(), REDRAW);
        assert_eq!(g.screen, Screen::Paused);
        assert_eq!(g.covered(), NOTHING);
        let mut g = Game::new(true);
        g.tap(Hit::Row(0), 0);
        g.tap(Hit::Nothing, 1_000);
        g.samples(&[FLAT; 5], 1_100);
        assert_eq!(g.covered(), REDRAW);
        assert_eq!(g.screen, Screen::Ask(None));
        // the samples before the popup do not count towards the next hold
        g.tap(Hit::Nothing, 2_000);
        g.samples(&[FLAT; 5], 2_100);
        g.samples(&[FLAT; 5], 2_300);
        assert_eq!(g.screen, Screen::Measuring);
    }

    #[test]
    fn a_still_watch_pauses_after_half_a_minute() {
        let mut g = playing(0, 0);
        let (now, fx) = run(&mut g, FLAT, 2_000, 2_000);
        assert_eq!(fx, REDRAW);
        assert_eq!(g.screen, Screen::Paused);
        // half a minute from the start of play, which `playing` put at 1100
        assert!((IDLE_MS..IDLE_MS + 400).contains(&(now - 1_100)), "{now}");
        assert!(!g.holds_screen());
    }

    #[test]
    fn a_moving_wrist_keeps_play_going() {
        let mut g = playing(0, 0);
        let mut now = 2_000;
        for i in 0..40 {
            // a little one way, a little the other: the ball stays in its lane, the tilt keeps changing
            let a = if i % 2 == 0 { [60, 0, 998] } else { [-60, 0, 998] };
            let (t, fx) = run(&mut g, a, 60, now);
            assert!(!fx.redraw);
            now = t;
        }
        assert_eq!(g.screen, Screen::Play);
        assert!(now > 2 * IDLE_MS);
    }

    #[test]
    fn a_lowered_wrist_pauses_within_seconds() {
        let mut g = playing(0, 0);
        let (now, fx) = run(&mut g, [-980, 150, 100], 400, 2_000);
        assert_eq!(fx, REDRAW);
        assert_eq!(g.screen, Screen::Paused);
        assert!(now - 2_000 < 3_000, "{now}");
        assert_eq!(g.target, (0, 0), "the lowered wrist did not push the ball");
        let (sx, sy) = (g.prep.start.0 * 256, g.prep.start.1 * 256);
        assert!((g.ball.x - sx).abs() < 12 * 256 && (g.ball.y - sy).abs() < 12 * 256, "{:?}", g.ball);
        // a short swing through the same reading does not
        let mut g = playing(0, 0);
        run(&mut g, [-980, 150, 100], 30, 2_000);
        let (_, fx) = run(&mut g, FLAT, 30, 3_000);
        assert!(!fx.redraw);
        assert_eq!(g.screen, Screen::Play);
    }

    #[test]
    fn a_silent_sensor_stops_the_push() {
        let mut g = playing(0, 0);
        run(&mut g, [-200, 0, 980], 6, 2_000);
        assert_ne!(g.target, (0, 0));
        let mut now = 2_000 + 6 * TICK_MS;
        for _ in 0..40 {
            now += TICK_MS;
            g.tick(now);
        }
        assert_eq!(g.target, (0, 0));
    }

    /// Puts the ball a step from the lamp and lets a tick carry it in.
    pub fn finish(g: &mut Game, ticks: u32, now: u32) -> Fx {
        g.ball = Ball::at((0, 0));
        g.ticks = ticks;
        g.tick(now)
    }

    #[test]
    fn reaching_the_lamp_ends_the_maze_and_keeps_the_best_time() {
        let mut g = playing(0, 0);
        let fx = finish(&mut g, 299, 20_000);
        assert_eq!(fx, Fx { redraw: true, buzz: Buzz::Lamp, save: true });
        assert_eq!(g.screen, Screen::Done);
        assert_eq!((g.time, g.new_best, g.bests[0]), (10_000, true, 10_000));
        assert!(!g.holds_screen() && !g.wants_motion());
        // taps right after the end are dropped: the result stays up
        assert_eq!(g.tap(Hit::Next, 20_100), NOTHING);
        assert_eq!(g.tap(Hit::Again, 20_500), NOTHING);
        assert_eq!(g.screen, Screen::Done);
        // again, slower: no new best, nothing to save
        assert_eq!(g.tap(Hit::Again, 21_000), REDRAW);
        g.tap(Hit::Nothing, 22_000);
        for i in 0..3 {
            g.samples(&[FLAT; 5], 22_200 + 200 * i);
        }
        assert_eq!((g.screen, g.ticks), (Screen::Play, 0));
        let fx = finish(&mut g, 599, 50_000);
        assert_eq!(fx, Fx { redraw: true, buzz: Buzz::Lamp, save: false });
        assert_eq!((g.time, g.new_best, g.bests[0]), (20_000, false, 10_000));
        // next: the second maze is open now
        assert_eq!(g.tap(Hit::Next, 51_000), REDRAW);
        assert_eq!((g.screen, g.maze), (Screen::Ask(None), 1));
    }

    #[test]
    fn the_last_maze_has_no_next() {
        let mut g = playing(COUNT - 1, 0);
        finish(&mut g, 100, 10_000);
        assert_eq!(g.tap(Hit::Next, 12_000), NOTHING);
        assert_eq!(g.tap(Hit::Mazes, 12_000), REDRAW);
        assert_eq!(g.screen, Screen::List);
        assert_eq!(g.scroll, g.max_scroll());
    }

    #[test]
    fn hard_hits_tick_the_motor_but_not_often() {
        let mut g = playing(0, 0);
        let mut buzzes = 0;
        let mut now = 2_000;
        // thrown back and forth across the lane for six seconds
        for i in 0..180 {
            let a = if i / 15 % 2 == 0 { [0, 600, 800] } else { [0, -600, 800] };
            g.samples(&[a; 5], now);
            now += TICK_MS;
            if g.tick(now).buzz == Buzz::Wall {
                buzzes += 1;
            }
        }
        assert!((2..=15).contains(&buzzes), "{buzzes}");
        // a ball rolled gently into a wall does not buzz
        let mut g = playing(0, 0);
        let (_, fx) = run(&mut g, [0, 60, 998], 200, 2_000);
        assert_eq!(fx.buzz, Buzz::None);
    }

    #[test]
    fn the_crown_scrolls_the_list_only() {
        let mut g = Game::new(true);
        assert_eq!(g.crown(-1), NOTHING);
        assert_eq!(g.crown(1), REDRAW);
        assert_eq!(g.scroll, 1);
        assert_eq!(g.crown(1), NOTHING);
        assert_eq!(g.crown(-1), REDRAW);
        assert_eq!(g.scroll, 0);
        let mut g = playing(0, 0);
        assert_eq!(g.crown(1), NOTHING);
        assert_eq!(g.screen, Screen::Play);
    }

    #[test]
    fn best_times_survive_a_save_and_bad_blobs_load_as_none() {
        let mut g = Game::new(true);
        g.bests = [12_300, 45_600, 0, 0, 0, 0];
        let blob = g.save();
        let mut h = Game::new(true);
        h.load(&blob);
        assert_eq!(h.bests, g.bests);
        assert!(h.open(2) && !h.open(3));
        for bad in [&blob[..BLOB_LEN - 1], &[][..], &[0u8; BLOB_LEN][..], &[0xFF; BLOB_LEN][..], &[blob.as_slice(), &[0]].concat()[..]] {
            h.bests = [1; COUNT];
            h.load(bad);
            assert_eq!(h.bests, [0; COUNT], "{bad:?}");
        }
        let mut wrong = blob;
        wrong[2] = 2;
        h.load(&wrong);
        assert_eq!(h.bests, [0; COUNT]);
        // a time for a maze whose predecessor has none, or an absurd time
        let mut odd = Game::new(true);
        odd.bests = [0, 5_000, 0, 0, 0, 0];
        h.load(&odd.save());
        assert_eq!(h.bests, [0; COUNT]);
        odd.bests = [u32::MAX, 0, 0, 0, 0, 0];
        h.load(&odd.save());
        assert_eq!(h.bests, [0; COUNT]);
    }

    #[test]
    fn the_list_opens_on_the_furthest_open_maze() {
        let mut g = Game::new(true);
        g.bests = [1, 1, 1, 1, 1, 0];
        g.load(&g.save());
        assert_eq!(g.scroll, 1);
        let mut g = Game::new(true);
        g.load(&[]);
        assert_eq!((g.scroll, g.screen), (0, Screen::List));
        let mut g = Game::new(false);
        g.load(&[]);
        assert_eq!(g.screen, Screen::NoSensor);
        assert_eq!(g.tap(Hit::Row(0), 0), NOTHING);
    }

    #[test]
    fn the_clock_counts_ticks() {
        let mut g = playing(0, 0);
        g.ticks = 30;
        assert_eq!(g.clock(), 1_000);
        g.ticks = u32::MAX;
        assert_eq!(g.clock(), LONGEST);
    }
}
