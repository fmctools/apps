//! The round: a ring of colored segments that turns one step per crown detent, drops that leave the middle and land
//! on the ring, the score and the clock. No `Api`, so the host tests run it. Angles are u16 turns (65536 is a full
//! turn, 0 is 3 o'clock, clockwise), times are milliseconds.
//!
//! Every drop can be caught. A drop's travel time always covers the detents from any ring position at the assumed
//! human rate, and a drop that lands soon after another asks for no more detents than the time between the two
//! landings allows. The tests play whole rounds at that rate to prove it.

/// A round's length.
pub const ROUND_MS: u32 = 30_000;
/// The crown rate the spawns allow for: 8 detents a second.
pub const DETENT_MS: u32 = 125;
/// Time to notice a new drop before the first detent.
pub const REACT_MS: u32 = 350;
/// A drop's way from the bowl to the ring takes this long at the slowest and at the fastest pace.
pub const TRAVEL_SLOW_MS: u32 = 2_800;
pub const TRAVEL_FAST_MS: u32 = 1_700;
/// Time from one drop to the next, slowest and fastest.
pub const EVERY_SLOW_MS: u32 = 1_500;
pub const EVERY_FAST_MS: u32 = 650;
/// Kept free between two landings on top of the detents, for the frame the catch is judged in.
const PAIR_SLACK_MS: u32 = 100;
const FIRST_DROP_MS: u32 = 500;
/// A drop on the wrong color stays at the ring, gray, this long.
pub const RESIDUE_MS: u32 = 450;
/// The ring glides to its new step in this time.
pub const EASE_MS: u32 = 110;
/// A catch is worth the streak's length, up to this.
pub const MAX_WORTH: u32 = 5;
/// Every this many catches in a row the watch ticks.
pub const MILESTONE: u32 = 5;
/// Taps wait this long after a round ends or a tap changed the screen.
pub const HOLD_MS: u32 = 600;
pub const MAX_DROPS: usize = 5;
pub const MIN_COLORS: u8 = 4;
pub const MAX_COLORS: u8 = 6;
/// A frame that comes late moves the game on by no more than this.
const MAX_DT_MS: u32 = 100;
/// The pace runs from 0 to this.
const PACE_ONE: u32 = 1024;
/// How much of the pace the clock brings by the end of the round; a streak brings the rest.
const PACE_CLOCK: u32 = 700;
const PACE_PER_CATCH: u32 = 27;
const PACE_STREAK: u32 = 12;

const MAGIC: &[u8; 3] = b"OW1";
pub const BLOB_LEN: usize = 3 + 1 + 3 * 4;

/// Ring positions in a full turn: a detent is one of them.
pub const fn steps(colors: u8) -> i32 {
    if colors == 5 { 25 } else { 24 }
}

/// Detents across one segment: 6, 5 and 4 for 4, 5 and 6 colors.
pub const fn segment_steps(colors: u8) -> i32 {
    steps(colors) / colors as i32
}

/// The angle the ring's first segment starts at when the ring sits at step `rot`.
pub fn step_angle(colors: u8, rot: i32) -> u16 {
    let s = steps(colors);
    (rot.rem_euclid(s) as u32 * 65536 / s as u32) as u16
}

/// Drops fly along the lines halfway between two ring positions, so no drop lands on a seam.
pub fn drop_angle(colors: u8, dir: u8) -> u16 {
    let s = steps(colors) as u32;
    ((2 * u32::from(dir) % (2 * s) + 1) * 65536 / (2 * s)) as u16
}

/// The color of the segment over `angle` with the ring at step `rot`. A segment owns its start and not its end.
pub fn color_at(colors: u8, rot: i32, angle: u16) -> u8 {
    let from_start = u32::from(angle.wrapping_sub(step_angle(colors, rot)));
    ((from_start * u32::from(colors)) >> 16) as u8
}

/// The highest ring step that catches a drop of `color` flying along `dir`; the steps down to
/// `segment_steps - 1` below it catch it too.
pub fn anchor(colors: u8, color: u8, dir: u8) -> i32 {
    (i32::from(dir) - i32::from(color) * segment_steps(colors)).rem_euclid(steps(colors))
}

/// Detents from step `a` to step `b` the short way round.
pub fn turn(colors: u8, a: i32, b: i32) -> i32 {
    let s = steps(colors);
    let d = (b - a).rem_euclid(s);
    d.min(s - d)
}

/// Signed detents from `rot` to the nearest step that catches the drop (0 when it already does).
pub fn detents_to_catch(colors: u8, rot: i32, color: u8, dir: u8) -> i32 {
    let (s, m) = (steps(colors), segment_steps(colors));
    // how far past the anchor the ring is, going clockwise
    let past = (rot - anchor(colors, color, dir)).rem_euclid(s);
    if past == 0 || past > s - m {
        0
    } else if past <= s - m - past + 1 {
        -past
    } else {
        s - m + 1 - past
    }
}

/// The most detents any ring position is away from catching a drop.
pub const fn farthest(colors: u8) -> i32 {
    (steps(colors) - segment_steps(colors) + 1) / 2
}

pub fn travel_ms(pace: u32) -> u32 {
    TRAVEL_SLOW_MS - (TRAVEL_SLOW_MS - TRAVEL_FAST_MS) * pace.min(PACE_ONE) / PACE_ONE
}

pub fn every_ms(pace: u32) -> u32 {
    EVERY_SLOW_MS - (EVERY_SLOW_MS - EVERY_FAST_MS) * pace.min(PACE_ONE) / PACE_ONE
}

pub fn worth(streak: u32) -> u32 {
    streak.clamp(1, MAX_WORTH)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    Playing,
    /// A popup covered the round: the clock and the drops wait for Resume.
    Paused,
    Over,
}

/// What a tap lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Start,
    /// A ring of this many colors, on the start screen.
    Colors(u8),
    Again,
    /// Back to the start screen, to pick another ring.
    Change,
    Resume,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drop {
    pub color: u8,
    pub dir: u8,
    /// Since it left the bowl.
    pub age: u32,
    pub travel: u32,
    /// It landed on the wrong color and lies there until `travel + RESIDUE_MS`.
    pub missed: bool,
}

impl Drop {
    /// 0 at the bowl, 1024 at the ring.
    pub fn way(&self) -> i32 {
        (self.age.min(self.travel) * 1024 / self.travel) as i32
    }
}

/// What one `advance` did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tick {
    pub caught: u32,
    pub missed: u32,
    /// The streak reached a multiple of [`MILESTONE`].
    pub milestone: bool,
    /// The round ended.
    pub over: bool,
}

/// A small xorshift generator: the rounds only have to differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(seed | 1)
    }

    /// 0 .. n
    pub fn below(&mut self, n: u32) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) % n
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub screen: Screen,
    /// Segments on the ring: 4, 5 or 6.
    pub colors: u8,
    /// The ring's step, `0..steps(colors)`.
    pub rot: i32,
    /// The best score for each ring size.
    pub best: [u32; 3],
    pub score: u32,
    pub streak: u32,
    pub caught: u32,
    pub missed: u32,
    /// Into the round.
    pub elapsed: u32,
    /// The best before this round ended.
    pub best_before: u32,
    pub drops: [Option<Drop>; MAX_DROPS],
    /// How far behind its step the ring is drawn (an angle, signed) at the start of the glide, and how long ago.
    lag: i32,
    lag_age: u32,
    next_drop: u32,
    /// The last drop made: its anchor and when it lands.
    last: Option<(i32, u32)>,
    /// The time of the last `advance`.
    clock: u32,
    quiet_until: Option<u32>,
    rng: Rng,
}

/// The first segment sits at the top.
fn home(colors: u8) -> i32 {
    steps(colors) * 3 / 4 - segment_steps(colors) / 2
}

impl Model {
    pub const fn new() -> Model {
        Model {
            screen: Screen::Start,
            colors: MIN_COLORS,
            rot: 15,
            best: [0; 3],
            score: 0,
            streak: 0,
            caught: 0,
            missed: 0,
            elapsed: 0,
            best_before: 0,
            drops: [None; MAX_DROPS],
            lag: 0,
            lag_age: 0,
            next_drop: 0,
            last: None,
            clock: 0,
            quiet_until: None,
            rng: Rng(1),
        }
    }

    pub fn seed(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
    }

    pub fn best_now(&self) -> u32 {
        self.best[usize::from(self.colors - MIN_COLORS)]
    }

    pub fn new_best(&self) -> bool {
        self.screen == Screen::Over && self.score > self.best_before
    }

    /// 0 at the start of the round, more as the clock runs and the streak grows.
    pub fn pace(&self) -> u32 {
        (self.elapsed * PACE_CLOCK / ROUND_MS + self.streak.min(PACE_STREAK) * PACE_PER_CATCH).min(PACE_ONE)
    }

    /// A wrong color landed a moment ago.
    pub fn stumbling(&self) -> bool {
        self.drops.iter().flatten().any(|d| d.missed)
    }

    /// The angle the ring is drawn at: its step's, less what is left of the glide.
    pub fn ring_angle(&self) -> u16 {
        step_angle(self.colors, self.rot).wrapping_sub(self.lag_now() as u16)
    }

    fn lag_now(&self) -> i32 {
        if self.lag_age >= EASE_MS {
            return 0;
        }
        // ease out, cubic
        let left = (EASE_MS - self.lag_age) as i32;
        let ease = EASE_MS as i32;
        (i64::from(self.lag) * i64::from(left * left * left) / i64::from(ease * ease * ease)) as i32
    }

    /// The ring still glides: keep drawing.
    pub fn gliding(&self) -> bool {
        self.lag_now() != 0
    }

    fn nudge(&mut self, angle: i32) {
        self.lag = (self.lag_now() + angle).clamp(-16384, 16384);
        self.lag_age = 0;
    }

    /// Crown detents: +1 turns the ring one step clockwise. On every screen but the paused one.
    pub fn crown(&mut self, delta: i32) {
        if self.screen == Screen::Paused || delta == 0 {
            return;
        }
        let s = steps(self.colors);
        self.rot = (self.rot + delta).rem_euclid(s);
        self.nudge(delta * (65536 / s));
    }

    fn set_colors(&mut self, colors: u8) {
        self.colors = colors.clamp(MIN_COLORS, MAX_COLORS);
        self.rot = home(self.colors);
        self.lag = 0;
    }

    fn begin(&mut self, now: u32) {
        self.screen = Screen::Playing;
        (self.score, self.streak, self.caught, self.missed, self.elapsed) = (0, 0, 0, 0, 0);
        self.best_before = self.best_now();
        self.drops = [None; MAX_DROPS];
        self.next_drop = FIRST_DROP_MS;
        self.last = None;
        self.clock = now;
    }

    fn is_quiet(&self, now: u32) -> bool {
        self.quiet_until.is_some_and(|until| (now.wrapping_sub(until) as i32) < 0)
    }

    fn hold(&mut self, now: u32) {
        self.quiet_until = Some(now.wrapping_add(HOLD_MS));
    }

    /// A tap. True if it changed anything.
    pub fn tap(&mut self, hit: Hit, now: u32) -> bool {
        if self.is_quiet(now) {
            return false;
        }
        match (self.screen, hit) {
            (Screen::Start, Hit::Colors(n)) if n != self.colors => self.set_colors(n),
            (Screen::Start, Hit::Start) | (Screen::Over, Hit::Again) => {
                self.begin(now);
                self.hold(now);
            }
            (Screen::Over, Hit::Change) => {
                self.screen = Screen::Start;
                self.hold(now);
            }
            (Screen::Paused, Hit::Resume) => {
                self.screen = Screen::Playing;
                self.clock = now;
                self.hold(now);
            }
            _ => return false,
        }
        true
    }

    /// A stock popup covers the app: a running round waits.
    pub fn pause(&mut self) {
        if self.screen == Screen::Playing {
            self.screen = Screen::Paused;
        }
    }

    fn free_slot(&self) -> Option<usize> {
        self.drops.iter().position(Option::is_none)
    }

    /// Makes the drop due at `next_drop`, or ends the spawning when it could not land before the round does.
    fn spawn(&mut self, slot: usize) {
        let at = self.next_drop;
        let pace = self.pace();
        let travel = travel_ms(pace);
        let lands = at + travel;
        if lands > ROUND_MS {
            self.next_drop = u32::MAX;
            return;
        }
        let (s, m) = (steps(self.colors), segment_steps(self.colors));
        // the detents the time since the last landing pays for
        let reach = self.last.map_or(s, |(_, landed)| (lands.saturating_sub(landed).saturating_sub(PAIR_SLACK_MS) / DETENT_MS) as i32);
        let anchor = match self.last {
            Some((last, _)) if reach < s / 2 => (last + self.rng.below(2 * reach as u32 + 1) as i32 - reach).rem_euclid(s),
            _ => self.rng.below(s as u32) as i32,
        };
        let color = self.rng.below(u32::from(self.colors)) as u8;
        let dir = (anchor + i32::from(color) * m).rem_euclid(s) as u8;
        self.drops[slot] = Some(Drop { color, dir, age: self.elapsed - at, travel, missed: false });
        self.last = Some((anchor, lands));
        self.next_drop = at + every_ms(pace);
    }

    /// The flying drop that is furthest past its landing time, if one is due.
    fn landing(&self) -> Option<usize> {
        let due = |d: &Drop| (!d.missed && d.age >= d.travel).then(|| d.age - d.travel);
        (0..MAX_DROPS).filter(|&i| self.drops[i].as_ref().and_then(due).is_some()).max_by_key(|&i| self.drops[i].as_ref().and_then(due))
    }

    /// Moves the game on to `now`: the ring's glide on every screen, the round while it plays.
    pub fn advance(&mut self, now: u32) -> Tick {
        let dt = now.wrapping_sub(self.clock).min(MAX_DT_MS);
        self.clock = now;
        self.lag_age = self.lag_age.saturating_add(dt);
        let mut tick = Tick::default();
        if self.screen != Screen::Playing {
            return tick;
        }
        let dt = dt.min(ROUND_MS - self.elapsed);
        self.elapsed += dt;
        for d in self.drops.iter_mut().flatten() {
            d.age += dt;
        }
        while let Some(i) = self.landing() {
            let Some(d) = self.drops[i].as_mut() else { break };
            if color_at(self.colors, self.rot, drop_angle(self.colors, d.dir)) == d.color {
                self.drops[i] = None;
                self.streak += 1;
                self.caught += 1;
                self.score += worth(self.streak);
                tick.caught += 1;
                tick.milestone |= self.streak % MILESTONE == 0;
            } else {
                d.missed = true;
                self.streak = 0;
                self.missed += 1;
                tick.missed += 1;
                // the ring jolts a third of a step
                self.nudge(65536 / steps(self.colors) / 3);
            }
        }
        for slot in &mut self.drops {
            if slot.is_some_and(|d| d.missed && d.age >= d.travel + RESIDUE_MS) {
                *slot = None;
            }
        }
        while self.elapsed >= self.next_drop {
            let Some(slot) = self.free_slot() else { break };
            self.spawn(slot);
        }
        if self.elapsed >= ROUND_MS {
            self.screen = Screen::Over;
            self.drops = [None; MAX_DROPS];
            if self.score > self.best_before {
                self.best[usize::from(self.colors - MIN_COLORS)] = self.score;
            }
            self.hold(now);
            tick.over = true;
        }
        tick
    }

    /// The bests and the ring size, kept across restarts.
    pub fn save(&self) -> [u8; BLOB_LEN] {
        let mut out = [0u8; BLOB_LEN];
        out[..3].copy_from_slice(MAGIC);
        out[3] = self.colors;
        for (i, best) in self.best.iter().enumerate() {
            out[4 + 4 * i..8 + 4 * i].copy_from_slice(&best.to_le_bytes());
        }
        out
    }

    /// Takes a saved blob; anything that is not one leaves the model as it is.
    pub fn load(&mut self, blob: &[u8]) {
        if blob.len() != BLOB_LEN || &blob[..3] != MAGIC || !(MIN_COLORS..=MAX_COLORS).contains(&blob[3]) {
            return;
        }
        self.set_colors(blob[3]);
        for (i, best) in self.best.iter_mut().enumerate() {
            *best = u32::from_le_bytes([blob[4 + 4 * i], blob[5 + 4 * i], blob[6 + 4 * i], blob[7 + 4 * i]]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: u32 = 33;

    fn playing(colors: u8, seed: u32) -> Model {
        let mut m = Model::new();
        m.seed(seed);
        assert!(m.tap(Hit::Colors(colors), 0) || colors == MIN_COLORS);
        assert!(m.tap(Hit::Start, 0));
        m
    }

    /// A player who sees a drop `REACT_MS` after it left and turns one detent every `DETENT_MS`, always toward
    /// the drop that lands next.
    struct Hand {
        free_at: u32,
    }

    impl Hand {
        fn play(&mut self, m: &mut Model) {
            let next = m.drops.iter().flatten().filter(|d| !d.missed && d.age >= REACT_MS).min_by_key(|d| d.travel - d.age.min(d.travel));
            let Some(d) = next else { return };
            let need = detents_to_catch(m.colors, m.rot, d.color, d.dir);
            if need != 0 && m.elapsed >= self.free_at {
                m.crown(need.signum());
                self.free_at = m.elapsed + DETENT_MS;
            }
        }
    }

    /// Plays a round, the hand moving before each frame. Returns the drops as (spawned, lands, anchor).
    fn round(m: &mut Model, mut hand: Option<Hand>) -> Vec<(u32, u32, i32)> {
        let mut spawned = Vec::new();
        let mut now = 0;
        let mut before = m.drops;
        while m.screen == Screen::Playing {
            if let Some(h) = hand.as_mut() {
                h.play(m);
            }
            now += FRAME;
            m.advance(now);
            for i in 0..MAX_DROPS {
                if let (Some(d), true) = (m.drops[i], m.drops[i].map(|d| (d.color, d.dir, d.travel)) != before[i].map(|d| (d.color, d.dir, d.travel))) {
                    let at = m.elapsed - d.age;
                    spawned.push((at, at + d.travel, anchor(m.colors, d.color, d.dir)));
                }
            }
            before = m.drops;
        }
        spawned
    }

    #[test]
    fn the_seam_and_the_segment_edges() {
        // 4 colors at step 0: quarters from 3 o'clock, clockwise
        assert_eq!(color_at(4, 0, 0), 0);
        assert_eq!(color_at(4, 0, 16383), 0);
        assert_eq!(color_at(4, 0, 16384), 1);
        assert_eq!(color_at(4, 0, 32768), 2);
        assert_eq!(color_at(4, 0, 49152), 3);
        assert_eq!(color_at(4, 0, 65535), 3);
        // a step clockwise moves every edge 15 degrees on: the last segment now lies over the seam at 0
        assert_eq!(step_angle(4, 1), 2730);
        assert_eq!(color_at(4, 1, 0), 3);
        assert_eq!(color_at(4, 1, 2729), 3);
        assert_eq!(color_at(4, 1, 2730), 0);
        assert_eq!(color_at(4, 1, 65535), 3);
        // steps wrap both ways
        assert_eq!(step_angle(4, 24), 0);
        assert_eq!(step_angle(4, -1), step_angle(4, 23));
        assert_eq!(step_angle(5, 25), 0);
        // 5 and 6 colors: every edge, from both sides
        for colors in [5u8, 6] {
            for rot in 0..steps(colors) {
                for i in 0..u32::from(colors) {
                    let edge = step_angle(colors, rot).wrapping_add((i * 65536).div_ceil(u32::from(colors)) as u16);
                    assert_eq!(u32::from(color_at(colors, rot, edge)), i, "{colors} {rot} {i}");
                    let before = (i + u32::from(colors) - 1) % u32::from(colors);
                    assert_eq!(u32::from(color_at(colors, rot, edge.wrapping_sub(1))), before, "{colors} {rot} {i}");
                }
            }
        }
    }

    #[test]
    fn a_quarter_turn_is_six_detents() {
        assert_eq!((steps(4), steps(5), steps(6)), (24, 25, 24));
        assert_eq!((segment_steps(4), segment_steps(5), segment_steps(6)), (6, 5, 4));
        let mut m = Model::new();
        let from = step_angle(m.colors, m.rot);
        for _ in 0..6 {
            m.crown(1);
        }
        assert_eq!(step_angle(m.colors, m.rot).wrapping_sub(from), 16384);
        for _ in 0..24 {
            m.crown(-1);
        }
        assert_eq!(step_angle(m.colors, m.rot).wrapping_sub(from), 16384);
    }

    #[test]
    fn the_ring_glides_to_its_step() {
        let mut m = Model::new();
        m.advance(1000);
        let from = m.ring_angle();
        m.crown(1);
        // not there yet, and no jump
        assert!(m.ring_angle().wrapping_sub(from) <= 1);
        assert!(m.gliding());
        let mut last = 0;
        for t in (1010..=1000 + EASE_MS).step_by(10) {
            m.advance(t);
            let moved = m.ring_angle().wrapping_sub(from);
            assert!(moved >= last && moved <= 2730, "{moved}");
            last = moved;
        }
        assert_eq!(m.ring_angle(), step_angle(4, m.rot));
        assert!(!m.gliding());
        // a second detent mid-glide carries on from where the ring is
        m.crown(-1);
        m.advance(1000 + EASE_MS + 30);
        let mid = m.ring_angle();
        m.crown(-1);
        assert!(m.ring_angle().abs_diff(mid) <= 1);
    }

    #[test]
    fn the_steps_that_catch_agree_with_the_angles() {
        for colors in MIN_COLORS..=MAX_COLORS {
            let (s, m) = (steps(colors), segment_steps(colors));
            for color in 0..colors {
                for dir in 0..s as u8 {
                    let a = anchor(colors, color, dir);
                    let mut catching = 0;
                    for rot in 0..s {
                        let hit = color_at(colors, rot, drop_angle(colors, dir)) == color;
                        let in_run = (a - rot).rem_euclid(s) < m;
                        assert_eq!(hit, in_run, "{colors} colors, color {color}, dir {dir}, rot {rot}");
                        catching += u32::from(hit);
                        // the count of detents leads to a catch, and no shorter way does
                        let need = detents_to_catch(colors, rot, color, dir);
                        assert_eq!(color_at(colors, rot + need, drop_angle(colors, dir)), color);
                        assert_eq!(need == 0, hit);
                        assert!(need.abs() <= farthest(colors));
                        for less in 1..need.abs() {
                            assert_ne!(color_at(colors, rot + less, drop_angle(colors, dir)), color);
                            assert_ne!(color_at(colors, rot - less, drop_angle(colors, dir)), color);
                        }
                    }
                    assert_eq!(catching, m as u32);
                }
            }
        }
    }

    #[test]
    fn drops_fly_between_ring_positions() {
        for colors in MIN_COLORS..=MAX_COLORS {
            let s = steps(colors) as u32;
            for dir in 0..s as u8 {
                let a = u32::from(drop_angle(colors, dir));
                // half a step past its own position, half a step before the next
                let own = u32::from(step_angle(colors, i32::from(dir)));
                let half = 65536 / s / 2;
                assert!(a.abs_diff(own + half) <= 2, "{colors} {dir}");
            }
        }
    }

    #[test]
    fn the_pace_climbs_with_the_clock_and_the_streak() {
        let mut m = Model::new();
        assert_eq!((m.pace(), travel_ms(0), every_ms(0)), (0, TRAVEL_SLOW_MS, EVERY_SLOW_MS));
        m.elapsed = 15_000;
        let half = m.pace();
        assert!(half > 300 && travel_ms(half) < TRAVEL_SLOW_MS);
        m.streak = 5;
        assert!(m.pace() > half);
        m.streak = 500;
        m.elapsed = ROUND_MS;
        assert_eq!(m.pace(), PACE_ONE);
        assert_eq!((travel_ms(PACE_ONE), every_ms(PACE_ONE)), (TRAVEL_FAST_MS, EVERY_FAST_MS));
        assert_eq!(travel_ms(5000), TRAVEL_FAST_MS);
        // a new drop is seen before the one ahead of it lands, at every pace
        for pace in 0..=PACE_ONE {
            assert!(every_ms(pace) + REACT_MS < travel_ms(pace));
        }
    }

    #[test]
    fn the_fastest_drop_can_be_reached_from_anywhere() {
        for colors in MIN_COLORS..=MAX_COLORS {
            assert!(REACT_MS + farthest(colors) as u32 * DETENT_MS <= TRAVEL_FAST_MS, "{colors}");
        }
        assert_eq!((farthest(4), farthest(5), farthest(6)), (9, 10, 10));
    }

    #[test]
    fn every_spawn_leaves_time_for_its_detents() {
        for colors in MIN_COLORS..=MAX_COLORS {
            for seed in 1..=300 {
                // one round with a hand that keeps the streak up, one with the ring left alone
                for with_hand in [true, false] {
                    let mut m = playing(colors, seed);
                    let drops = round(&mut m, with_hand.then_some(Hand { free_at: 0 }));
                    assert!(drops.len() >= 15, "{colors} {seed}: {} drops", drops.len());
                    for (i, &(at, lands, anchor)) in drops.iter().enumerate() {
                        // alone: from any ring position, after the time to see it
                        let alone = (lands - at - REACT_MS) / DETENT_MS;
                        assert!(alone as i32 >= farthest(colors), "{colors} {seed} drop {i}");
                        assert!(lands <= ROUND_MS);
                        // after the one before: from any step that caught that one
                        if i > 0 {
                            let (_, before, last) = drops[i - 1];
                            assert!(lands > before, "{colors} {seed} drop {i} lands out of turn");
                            let need = turn(colors, last, anchor);
                            assert!((need as u32) * DETENT_MS + PAIR_SLACK_MS <= lands - before, "{colors} {seed} drop {i}: {need} detents in {} ms", lands - before);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_hand_at_eight_detents_a_second_catches_every_drop() {
        let mut most = 0;
        for colors in MIN_COLORS..=MAX_COLORS {
            for seed in 1..=300 {
                let mut m = playing(colors, seed);
                // from every ring position the first drop can meet
                m.rot = (seed as i32) % steps(colors);
                let drops = round(&mut m, Some(Hand { free_at: 0 }));
                assert_eq!((m.missed, m.caught as usize), (0, drops.len()), "{colors} colors, seed {seed}");
                assert_eq!(m.streak, m.caught);
                let n = m.caught;
                assert_eq!(m.score, (1..=n).map(worth).sum::<u32>());
                most = most.max(n);
            }
        }
        assert!((25..=40).contains(&most), "{most}");
    }

    #[test]
    fn a_ring_left_alone_catches_some_and_misses_some() {
        let (mut caught, mut missed) = (0, 0);
        for seed in 1..=50 {
            let mut m = playing(4, seed);
            round(&mut m, None);
            assert_eq!(m.screen, Screen::Over);
            caught += m.caught;
            missed += m.missed;
        }
        assert!(caught > 100 && missed > 3 * caught / 2, "{caught} {missed}");
    }

    /// A model with one drop about to land along `dir`.
    fn with_drop(color: u8, dir: u8) -> Model {
        let mut m = playing(4, 9);
        m.next_drop = u32::MAX;
        m.drops[0] = Some(Drop { color, dir, age: 990, travel: 1000, missed: false });
        m
    }

    #[test]
    fn catches_score_the_streak_and_a_wrong_color_breaks_it() {
        let mut m = playing(4, 9);
        m.next_drop = u32::MAX;
        let mut now = 0;
        let mut total = 0;
        for n in 1..=8u32 {
            let color = (n % 4) as u8;
            m.drops[0] = Some(Drop { color, dir: 3, age: 990, travel: 1000, missed: false });
            m.rot = anchor(4, color, 3);
            now += FRAME;
            let tick = m.advance(now);
            total += n.min(MAX_WORTH);
            assert_eq!((tick.caught, tick.missed, tick.milestone), (1, 0, n == 5));
            assert_eq!((m.streak, m.score, m.caught), (n, total, n));
            assert_eq!(m.drops[0], None);
        }
        // the wrong color: no points, the streak is gone, the drop lies there, the ring jolts
        m.drops[0] = Some(Drop { color: 2, dir: 3, age: 990, travel: 1000, missed: false });
        m.rot = anchor(4, 1, 3);
        now += FRAME;
        let tick = m.advance(now);
        assert_eq!((tick.caught, tick.missed), (0, 1));
        assert_eq!((m.streak, m.score, m.missed), (0, total, 1));
        assert!(m.stumbling() && m.gliding());
        assert_eq!(m.screen, Screen::Playing);
        // the residue goes, and the next catch starts at 1
        for _ in 0..=RESIDUE_MS / FRAME {
            now += FRAME;
            m.advance(now);
        }
        assert!(!m.stumbling() && m.drops[0].is_none());
        m.drops[0] = Some(Drop { color: 1, dir: 3, age: 990, travel: 1000, missed: false });
        now += FRAME;
        m.advance(now);
        assert_eq!((m.streak, m.score), (1, total + 1));
    }

    #[test]
    fn the_step_under_the_drop_decides() {
        for (rot, caught) in [(anchor(4, 1, 7), 1), (anchor(4, 1, 7) - 5, 1), (anchor(4, 1, 7) + 1, 0), (anchor(4, 1, 7) - 6, 0)] {
            let mut m = with_drop(1, 7);
            m.rot = rot.rem_euclid(24);
            assert_eq!(m.advance(FRAME).caught, caught, "{rot}");
        }
    }

    #[test]
    fn two_landings_in_one_frame_count_in_order() {
        let mut m = playing(4, 9);
        m.next_drop = u32::MAX;
        m.streak = 3;
        // the miss was due first: the catch after it starts a new streak
        m.drops[0] = Some(Drop { color: 0, dir: 3, age: 990, travel: 1000, missed: false });
        m.drops[1] = Some(Drop { color: 2, dir: 3, age: 999, travel: 1000, missed: false });
        m.rot = anchor(4, 0, 3);
        let tick = m.advance(FRAME);
        assert_eq!((tick.caught, tick.missed, m.streak, m.score), (1, 1, 1, 1));
    }

    #[test]
    fn the_round_lasts_thirty_seconds() {
        let mut m = playing(4, 5);
        let mut now = 0;
        let mut frames = 0;
        while m.screen == Screen::Playing {
            now += FRAME;
            let tick = m.advance(now);
            frames += 1;
            assert_eq!(tick.over, m.screen == Screen::Over);
        }
        assert_eq!(m.elapsed, ROUND_MS);
        assert_eq!(frames, ROUND_MS.div_ceil(FRAME));
        // every drop that left has landed
        assert!(m.drops.iter().all(Option::is_none));
        assert!(m.caught + m.missed >= 15);
        // the clock stands on the result
        m.advance(now + 5000);
        assert_eq!(m.elapsed, ROUND_MS);
    }

    #[test]
    fn a_late_frame_does_not_jump_the_round() {
        let mut m = playing(4, 5);
        m.advance(10_000);
        assert_eq!(m.elapsed, MAX_DT_MS);
    }

    #[test]
    fn a_pause_stops_the_clock_until_resume_is_tapped() {
        let mut m = playing(4, 5);
        let mut now = 0;
        while m.elapsed < 3000 {
            now += FRAME;
            m.advance(now);
        }
        let held = (m.elapsed, m.drops, m.score, m.rot);
        m.pause();
        assert_eq!(m.screen, Screen::Paused);
        m.advance(now + 20_000);
        m.crown(3);
        assert!(!m.tap(Hit::Start, now + 20_000) && !m.tap(Hit::Nothing, now + 20_000));
        assert_eq!((m.elapsed, m.drops, m.score, m.rot), held);
        assert!(m.tap(Hit::Resume, now + 20_000));
        assert_eq!(m.screen, Screen::Playing);
        m.advance(now + 20_000 + FRAME);
        assert_eq!(m.elapsed, held.0 + FRAME);
        // a pause on another screen changes nothing
        let mut m = Model::new();
        m.pause();
        assert_eq!(m.screen, Screen::Start);
    }

    fn finished(colors: u8, score: u32, now: &mut u32) -> Model {
        let mut m = playing(colors, 3);
        m.clock = *now;
        m.next_drop = u32::MAX;
        m.score = score;
        while m.screen == Screen::Playing {
            *now += MAX_DT_MS;
            m.advance(*now);
        }
        m
    }

    #[test]
    fn a_new_best_is_kept_for_its_ring() {
        let mut now = 0;
        let mut m = finished(4, 12, &mut now);
        assert!(m.new_best());
        assert_eq!((m.best, m.best_before), ([12, 0, 0], 0));
        // a lower score is no new best
        now += 1000;
        assert!(m.tap(Hit::Again, now));
        m.score = 7;
        m.next_drop = u32::MAX;
        while m.screen == Screen::Playing {
            now += MAX_DT_MS;
            m.advance(now);
        }
        assert!(!m.new_best());
        assert_eq!((m.best, m.best_before), ([12, 0, 0], 12));
        // the same score is not new either
        let mut again = m;
        again.score = 12;
        again.best_before = 12;
        assert!(!again.new_best());
        // another ring has its own best
        now += 1000;
        assert!(m.tap(Hit::Change, now));
        now += 1000;
        assert!(m.tap(Hit::Colors(6), now));
        assert_eq!(m.best_now(), 0);
        assert!(m.tap(Hit::Start, now));
        m.score = 3;
        m.next_drop = u32::MAX;
        while m.screen == Screen::Playing {
            now += MAX_DT_MS;
            m.advance(now);
        }
        assert!(m.new_best());
        assert_eq!(m.best, [12, 0, 3]);
    }

    #[test]
    fn a_second_tap_right_after_does_nothing() {
        let mut now = 50_000;
        let mut m = finished(4, 5, &mut now);
        // the round just ended: the tap that was meant for the round is not Play again
        assert!(!m.tap(Hit::Again, now + HOLD_MS - 1));
        assert!(!m.tap(Hit::Change, now + 10));
        assert_eq!(m.screen, Screen::Over);
        assert!(m.tap(Hit::Change, now + HOLD_MS));
        // Start sits where Change ring was: the second tap of a double tap does not start a round
        assert!(!m.tap(Hit::Start, now + HOLD_MS + 150));
        assert!(!m.tap(Hit::Colors(5), now + HOLD_MS + 150));
        assert_eq!((m.screen, m.colors), (Screen::Start, 4));
        assert!(m.tap(Hit::Start, now + 2 * HOLD_MS));
        assert_eq!(m.screen, Screen::Playing);
        // taps do nothing in a round
        for hit in [Hit::Start, Hit::Again, Hit::Change, Hit::Resume, Hit::Colors(5), Hit::Nothing] {
            assert!(!m.tap(hit, now + 10_000));
        }
        // the clock may wrap
        let mut m = Model::new();
        m.screen = Screen::Over;
        m.hold(u32::MAX - 100);
        assert!(!m.tap(Hit::Again, 200));
        assert!(m.tap(Hit::Again, 600));
    }

    #[test]
    fn picking_a_ring() {
        let mut m = Model::new();
        assert!(!m.tap(Hit::Colors(4), 0));
        assert!(m.tap(Hit::Colors(5), 0));
        assert_eq!((m.colors, m.rot), (5, home(5)));
        assert!(m.tap(Hit::Colors(6), 100));
        assert!((0..steps(6)).contains(&m.rot));
        // the first color starts at the top
        for colors in MIN_COLORS..=MAX_COLORS {
            assert_eq!(color_at(colors, home(colors), 49152), 0, "{colors}");
        }
        assert_eq!(Model::new().rot, home(4));
    }

    #[test]
    fn the_crown_spins_the_ring_before_and_after_a_round() {
        let mut m = Model::new();
        m.crown(-2);
        assert_eq!((m.rot, m.screen), (13, Screen::Start));
        m.screen = Screen::Over;
        m.crown(30);
        assert_eq!((m.rot, m.screen), ((13 + 30) % 24, Screen::Over));
    }

    #[test]
    fn save_and_load() {
        let mut m = Model::new();
        m.best = [41, 7, 123_456];
        m.tap(Hit::Colors(6), 0);
        let blob = m.save();
        assert_eq!(blob.len(), BLOB_LEN);
        let mut back = Model::new();
        back.load(&blob);
        assert_eq!((back.best, back.colors, back.rot), ([41, 7, 123_456], 6, home(6)));
        assert_eq!(back.screen, Screen::Start);
        // short, long, another app's, a ring that does not exist: all load as nothing
        for bad in [&blob[..BLOB_LEN - 1], &[0u8; BLOB_LEN + 1][..], b"LO1\x04aaaabbbbcccc", b"OW2\x04aaaabbbbcccc", b"OW1\x07aaaabbbbcccc", b"OW1\x00aaaabbbbcccc", &[], &[0xFF; BLOB_LEN]] {
            let mut fresh = Model::new();
            fresh.load(bad);
            assert_eq!(fresh, Model::new(), "{bad:?}");
        }
    }
}
