//! The game: a ball between a core, rings of bricks and a paddle on the rim. No drawing and no watch calls here.
//!
//! The ball's position and velocity are Cartesian, in 1/256 px from the centre of the field. What it runs into is
//! decided in polar terms: its distance from the centre picks the ring, its angle the segment. The ball is a point
//! for the physics, and everything solid is grown by [`REACH`] instead, so the drawn ball never overlaps a brick.

use crate::levels::{ALL, Board, CHARTS, RINGS, band};
use crate::polar::{FP, angle, arc_angle, isqrt, radius, turn};
use cmf_wp2_ui::motion::{cos, sin};

/// Radius of the solid core, in px.
pub const CORE_R: i32 = 50;
/// Radius of the drawn ball.
pub const BALL_R: i32 = 6;
/// How close the ball's centre comes to anything solid: the ball and two pixels of air.
pub const REACH: i32 = 8;
/// The paddle's band on the rim.
pub const PAD_R0: i32 = 205;
pub const PAD_R1: i32 = 213;
/// The ball's centre is on the paddle's inner face here.
pub const RIM: i32 = PAD_R0 - REACH;
/// A missed ball is gone when its centre is this far out.
pub const GONE: i32 = PAD_R0 + 1;
/// One crown detent moves the paddle this far: 1/32 of a turn.
pub const DETENT: u16 = 2048;
/// Half the paddle's arc: 20 degrees.
pub const HALF_ARC: i32 = 3641;
/// The ball is caught when its centre is within this of the paddle's middle: the arc and half a ball.
pub const CATCH: i32 = HALF_ARC + 160;
/// A ball leaves the paddle at most this far off the line to the centre (15 degrees). At this angle its path still
/// crosses the core, so a ball off the paddle always meets a brick or the core before it sees the rim again.
pub const STEER_MAX: i32 = 2731;
/// And never closer to that line than this (2.5 degrees): a ball sent straight in would come straight back for ever.
pub const STEER_MIN: i32 = 455;
/// The furthest the ball moves in one piece of a tick, in 1/256 px. Rings are 22 px thick.
pub const SUB_MAX: i32 = 2 * FP;
/// Ball speed on chart 1 of the first lap, the gain per chart, and the top speed, in 1/256 px per tick.
pub const SPEED_START: i32 = 5 * FP;
pub const SPEED_PER_CHART: i32 = FP / 3;
pub const SPEED_TOP: i32 = 10 * FP;
/// Each lap through the charts is this much faster, in 1/8.
pub const LAP_GAIN: i32 = 9;
pub const LIVES: u8 = 3;
/// Points for clearing a chart.
pub const CHART_BONUS: u32 = 250;
/// Taps are ignored this long after a tap changed the screen or a ball was lost.
pub const QUIET_MS: u32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The start screen.
    Title,
    /// The ball rests on the paddle until a tap.
    Ready,
    /// The ball is in play.
    Live,
    /// The ball stands still after an interruption, until a tap.
    Held,
    Over,
    /// The last chart is cleared; a tap goes round again, faster.
    Cleared,
}

/// What a tick did, for the motor and the saved best score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    LostBall,
    ChartCleared,
    AllCleared,
    GameOver,
}

/// What the ball met in a tick of flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    Nothing,
    /// At least one brick or the core.
    Solid,
    /// The ball's centre reached the rim at this angle. Nothing has been decided about the paddle yet.
    Rim(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub screen: Screen,
    /// 0..CHARTS.
    pub chart: usize,
    /// How many times all charts were cleared in this game.
    pub lap: u32,
    pub lives: u8,
    pub score: u32,
    pub best: u32,
    pub board: Board,
    /// Ball position, 1/256 px from the centre.
    pub x: i32,
    pub y: i32,
    /// Ball velocity per piece of a tick; `pieces` of them make a tick.
    pub vx: i32,
    pub vy: i32,
    pub pieces: i32,
    /// The ball passed the rim away from the paddle and is on its way out.
    pub falling: bool,
    /// Where the paddle's middle is drawn, and where the crown has sent it.
    pub paddle: u16,
    pub target: u16,
    /// This game has beaten the best score that stood when it began.
    pub record: bool,
    quiet_until: u32,
}

/// Points for a brick: 10 on the outer ring, 10 more for every ring further in, twice that for a two-hit brick.
pub fn points(slot: usize, two_hit: bool) -> u32 {
    (RINGS - slot) as u32 * 10 * if two_hit { 2 } else { 1 }
}

/// Ball speed for a chart and a lap, in 1/256 px per tick.
pub fn speed(chart: usize, lap: u32) -> i32 {
    let mut s = SPEED_START + chart as i32 * SPEED_PER_CHART;
    for _ in 0..lap.min(8) {
        s = s * LAP_GAIN / 8;
    }
    s.min(SPEED_TOP)
}

/// How far off the line to the centre a ball leaves the paddle, for where it landed (`off`: clockwise of the
/// paddle's middle is positive). Positive sends it on clockwise.
pub fn steer(off: i32) -> i32 {
    let s = off.clamp(-CATCH, CATCH) * STEER_MAX / CATCH;
    if s.abs() >= STEER_MIN {
        s
    } else if off < 0 {
        -STEER_MIN
    } else {
        STEER_MIN
    }
}

impl Game {
    pub fn new(best: u32) -> Game {
        let mut g = Game {
            screen: Screen::Title,
            chart: 0,
            lap: 0,
            lives: LIVES,
            score: 0,
            best,
            board: Board::new(&ALL[0]),
            x: 0,
            y: 0,
            vx: 0,
            vy: 0,
            pieces: 1,
            falling: false,
            // the paddle starts at the bottom of the screen
            paddle: 16384,
            target: 16384,
            record: false,
            quiet_until: 0,
        };
        g.rest();
        g
    }

    fn quiet(&mut self, now: u32) {
        self.quiet_until = now.wrapping_add(QUIET_MS);
    }

    fn is_quiet(&self, now: u32) -> bool {
        (now.wrapping_sub(self.quiet_until) as i32) < 0
    }

    /// Puts the ball on the middle of the paddle.
    fn rest(&mut self) {
        self.falling = false;
        self.x = (RIM * FP * cos(self.paddle)) >> 14;
        self.y = (RIM * FP * sin(self.paddle)) >> 14;
        (self.vx, self.vy) = (0, 0);
    }

    fn load(&mut self, chart: usize) {
        self.chart = chart;
        self.board = Board::new(&ALL[chart]);
        self.rest();
    }

    /// The speed of one piece of a tick, and the pieces per tick, so that no piece is longer than [`SUB_MAX`].
    fn pace(&self) -> (i32, i32) {
        let s = speed(self.chart, self.lap);
        let pieces = (s + SUB_MAX - 1) / SUB_MAX;
        (s / pieces, pieces)
    }

    /// Sends the ball inwards from where it is, `off` away from the paddle's middle.
    fn serve(&mut self, off: i32) {
        let (s, pieces) = self.pace();
        let dir = angle(self.x, self.y).wrapping_add(32768).wrapping_sub(steer(off) as i16 as u16);
        self.vx = (s * cos(dir)) >> 14;
        self.vy = (s * sin(dir)) >> 14;
        self.pieces = pieces;
    }

    /// A tap that landed: `on_button` says whether it hit the screen's button. Returns whether anything changed.
    pub fn tap(&mut self, on_button: bool, now: u32) -> bool {
        if self.is_quiet(now) {
            return false;
        }
        match self.screen {
            Screen::Title | Screen::Over if on_button => {
                (self.lives, self.score, self.lap, self.record) = (LIVES, 0, 0, false);
                self.load(0);
                self.screen = Screen::Ready;
            }
            Screen::Cleared if on_button => {
                self.lap += 1;
                self.load(0);
                self.screen = Screen::Ready;
            }
            Screen::Ready => {
                self.rest();
                self.serve(0);
                self.screen = Screen::Live;
            }
            Screen::Held => self.screen = Screen::Live,
            _ => return false,
        }
        self.quiet(now);
        true
    }

    /// One crown detent each way. Only while a chart is on screen and the ball is not frozen.
    pub fn crown(&mut self, delta: i32) -> bool {
        if !matches!(self.screen, Screen::Ready | Screen::Live) || delta == 0 {
            return false;
        }
        self.target = self.target.wrapping_add((delta.signum() * i32::from(DETENT)) as u16);
        true
    }

    /// Something covered the app: a ball in play freezes where it is.
    pub fn pause(&mut self) {
        if self.screen == Screen::Live {
            self.screen = Screen::Held;
        }
    }

    /// The app is back: taps wait a moment, as after any change of screen.
    pub fn resume(&mut self, now: u32) {
        self.quiet(now);
    }

    /// Counts the score towards the best. Returns whether the best changed (then it wants saving).
    pub fn bank(&mut self) -> bool {
        let better = self.score > self.best;
        self.best = self.best.max(self.score);
        self.record |= better;
        better
    }

    /// Whether ticks are needed: a ball in play, or a paddle still easing to where the crown sent it.
    pub fn moving(&self) -> bool {
        self.screen == Screen::Live || (self.screen == Screen::Ready && self.paddle != self.target)
    }

    /// The paddle goes half the way to its target each tick, and at least an eighth of a detent.
    fn ease(&mut self) {
        let d = turn(self.target, self.paddle);
        let step = if d.abs() <= i32::from(DETENT) / 8 { d } else { (d / 2).clamp(-2 * i32::from(DETENT), 2 * i32::from(DETENT)) };
        self.paddle = self.paddle.wrapping_add(step as u16);
    }

    /// The standing brick whose grown outline holds the point at distance `r` (1/256 px) and angle `a`.
    pub fn brick_at(&self, r: i32, a: u16) -> Option<(usize, usize)> {
        let grow = arc_angle(REACH, r / FP) as u32;
        let mut found = None;
        for slot in 0..RINGS {
            let (r0, r1) = band(slot);
            if r <= (r0 - REACH) * FP || r >= (r1 + REACH) * FP {
                continue;
            }
            if let Some(i) = self.board.cell_at(slot, a).filter(|&i| self.board.hits[slot][i] > 0) {
                return Some((slot, i)); // squarely over or under it
            }
            for i in 0..usize::from(self.board.count[slot]) {
                let (start, width) = self.board.span(slot, i);
                let grown = width + 2 * grow;
                let within = grown >= 65536 || u32::from(a.wrapping_sub(start.wrapping_sub(grow as u16))) < grown;
                if self.board.hits[slot][i] > 0 && within {
                    found = found.or(Some((slot, i)));
                }
            }
        }
        found
    }

    fn hit(&mut self, slot: usize, i: usize) {
        let two_hit = ALL[self.chart].rings[slot][i].hits == 2;
        self.board.hits[slot][i] -= 1;
        if self.board.hits[slot][i] == 0 {
            self.board.left -= 1;
            self.score += points(slot, two_hit);
        }
    }

    /// Turns the velocity round at the ball's place: `radial` flips the part along the line to the centre (a ring's
    /// face, the core), otherwise the part across it (a segment's side). The speed is put back to `s` afterwards.
    fn reflect(&mut self, radial: bool, s: i32) {
        // the part of the velocity along the line to the centre, as a vector
        let (x, y) = (i64::from(self.x), i64::from(self.y));
        let rr = (x * x + y * y).max(1);
        let along = i64::from(self.vx) * x + i64::from(self.vy) * y;
        let (ax, ay) = ((along * x / rr) as i32, (along * y / rr) as i32);
        let (vx, vy) = if radial { (self.vx - 2 * ax, self.vy - 2 * ay) } else { (2 * ax - self.vx, 2 * ay - self.vy) };
        let len = isqrt((vx * vx + vy * vy) as u32).max(1) as i32;
        self.vx = vx * s / len;
        self.vy = vy * s / len;
    }

    /// One tick of flight with no paddle: the ball moves in pieces, bounces off bricks and the core, and stops at
    /// the rim.
    pub fn fly(&mut self) -> Met {
        let (s, pieces) = self.pace();
        let mut met = Met::Nothing;
        for _ in 0..pieces {
            let (nx, ny) = (self.x + self.vx, self.y + self.vy);
            let (r, a) = (radius(nx, ny), angle(nx, ny));
            if r >= RIM * FP {
                return Met::Rim(a);
            }
            if r <= (CORE_R + REACH) * FP {
                self.reflect(true, s);
                met = Met::Solid;
            } else if let Some((slot, i)) = self.brick_at(r, a) {
                // the ball was outside the brick's grown ring a piece ago: it came through a face, not a side
                let (r0, r1) = band(slot);
                let was = radius(self.x, self.y);
                let face = was <= (r0 - REACH) * FP || was >= (r1 + REACH) * FP;
                self.reflect(face, s);
                self.hit(slot, i);
                met = Met::Solid;
                if self.board.left == 0 {
                    return met;
                }
            } else {
                (self.x, self.y) = (nx, ny);
            }
        }
        met
    }

    /// Whether a ball reaching the rim at angle `a` lands on the paddle, and how far from its middle.
    pub fn catches(&self, a: u16) -> Option<i32> {
        let off = turn(a, self.paddle);
        (off.abs() <= CATCH).then_some(off)
    }

    /// One tick. `now` is the clock, for the pause in taps after a lost ball.
    pub fn step(&mut self, now: u32) -> Step {
        match self.screen {
            Screen::Ready => {
                self.ease();
                self.rest();
                Step::Nothing
            }
            Screen::Live => {
                self.ease();
                self.live(now)
            }
            _ => Step::Nothing,
        }
    }

    fn live(&mut self, now: u32) -> Step {
        if self.falling {
            self.x += self.vx * self.pieces;
            self.y += self.vy * self.pieces;
            if radius(self.x, self.y) < GONE * FP {
                return Step::Nothing;
            }
            self.lives -= 1;
            self.quiet(now);
            self.bank();
            if self.lives == 0 {
                self.screen = Screen::Over;
                return Step::GameOver;
            }
            self.screen = Screen::Ready;
            self.rest();
            return Step::LostBall;
        }
        match self.fly() {
            Met::Rim(a) => match self.catches(a) {
                Some(off) => self.serve(off),
                None => self.falling = true,
            },
            _ if self.board.left == 0 => {
                self.score += CHART_BONUS;
                self.quiet(now);
                self.bank();
                if self.chart + 1 == CHARTS {
                    self.screen = Screen::Cleared;
                    return Step::AllCleared;
                }
                self.load(self.chart + 1);
                self.screen = Screen::Ready;
                return Step::ChartCleared;
            }
            _ => {}
        }
        Step::Nothing
    }
}

/// The best score as stored: "DD", a version, the score, and the score again inverted.
pub const BLOB_LEN: usize = 11;
const MAGIC: [u8; 3] = [b'D', b'D', 1];

pub fn encode(best: u32) -> [u8; BLOB_LEN] {
    let mut b = [0u8; BLOB_LEN];
    b[..3].copy_from_slice(&MAGIC);
    b[3..7].copy_from_slice(&best.to_le_bytes());
    b[7..].copy_from_slice(&(!best).to_le_bytes());
    b
}

/// 0 for anything that is not exactly a blob of ours.
pub fn decode(blob: &[u8]) -> u32 {
    if blob.len() != BLOB_LEN || blob[..3] != MAGIC {
        return 0;
    }
    let word = |at: usize| u32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]]);
    if word(3) == !word(7) { word(3) } else { 0 }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::levels::CELLS;

    /// A game on `chart` with the ball resting on the paddle.
    pub fn on_chart(chart: usize, lap: u32) -> Game {
        let mut g = Game::new(0);
        assert!(g.tap(true, 1000));
        g.lap = lap;
        g.load(chart);
        g
    }

    fn empty(g: &mut Game) {
        g.board.hits = [[0; CELLS]; RINGS];
    }

    /// Puts the ball at `r` px and angle `a`, moving at `dir`.
    fn place(g: &mut Game, r: i32, a: u16, dir: u16) {
        let (s, pieces) = g.pace();
        (g.x, g.y) = ((r * FP * cos(a)) >> 14, (r * FP * sin(a)) >> 14);
        (g.vx, g.vy, g.pieces) = ((s * cos(dir)) >> 14, (s * sin(dir)) >> 14, pieces);
        g.screen = Screen::Live;
    }

    /// The velocity as (towards the rim, clockwise) for a ball at angle `a`, in 1/256 px per piece.
    fn parts_at(g: &Game, a: u16) -> (i32, i32) {
        ((g.vx * cos(a) + g.vy * sin(a)) >> 14, (g.vy * cos(a) - g.vx * sin(a)) >> 14)
    }

    fn parts(g: &Game) -> (i32, i32) {
        parts_at(g, angle(g.x, g.y))
    }

    fn damage(g: &Game) -> u32 {
        g.board.hits.iter().flatten().map(|&h| u32::from(h)).sum()
    }

    #[test]
    fn the_core_turns_the_ball_back_along_the_line_to_the_centre() {
        for a in (0..65536u32).step_by(4099) {
            let mut g = on_chart(0, 0);
            empty(&mut g);
            // heading in, 20 degrees off the line to the centre
            place(&mut g, CORE_R + REACH + 1, a as u16, (a as u16).wrapping_add(32768 + 3641));
            let before = parts(&g);
            assert!(before.0 < 0);
            assert_eq!(g.fly(), Met::Solid);
            let after = parts_at(&g, a as u16);
            assert!((after.0 + before.0).abs() <= 6, "{a}: {before:?} {after:?}");
            assert!((after.1 - before.1).abs() <= 6, "{a}: {before:?} {after:?}");
            assert!(radius(g.x, g.y) > (CORE_R + REACH) * FP);
        }
    }

    #[test]
    fn a_ring_face_flips_the_radial_part_and_a_side_the_other() {
        // chart 1, slot 1: one brick from 49152 over 20480, across the seam; its band is 81..103
        let inner_ring_only = || {
            let mut g = on_chart(0, 0);
            (g.board.hits[2], g.board.hits[3]) = ([0; CELLS], [0; CELLS]);
            g
        };
        let mut g = inner_ring_only();
        let (r0, r1) = band(1);
        // from outside, onto the outer face, squarely over the middle of the brick
        place(&mut g, r1 + REACH + 1, 60000, 60000u16.wrapping_add(32768 + 2000));
        let before = parts(&g);
        assert_eq!(g.fly(), Met::Solid);
        let after = parts_at(&g, 60000);
        assert!(before.0 < 0 && (after.0 + before.0).abs() <= 6 && (after.1 - before.1).abs() <= 6, "{before:?} {after:?}");
        assert_eq!(g.board.hits[1][0], 0);
        assert_eq!(g.score, points(1, false));

        // from inside, onto the inner face of the next brick round
        let mut g = inner_ring_only();
        place(&mut g, r0 - REACH - 1, 8000, 8000 + 1500);
        let before = parts(&g);
        assert_eq!(g.fly(), Met::Solid);
        let after = parts_at(&g, 8000);
        assert!(before.0 > 0 && (after.0 + before.0).abs() <= 6 && (after.1 - before.1).abs() <= 6, "{before:?} {after:?}");
        assert_eq!(g.board.hits[1][1], 0);

        // inside the ring's band, in the hole a broken brick left, running clockwise into the next brick's side
        let mut g = inner_ring_only();
        g.board.hits[1][0] = 0;
        let side = g.board.edges[1][1];
        let grown = arc_angle(REACH, (r0 + r1) / 2) as u16;
        let at = side.wrapping_sub(grown + 150);
        place(&mut g, (r0 + r1) / 2, at, at.wrapping_add(16384 + 1500));
        let before = parts(&g);
        assert!(before.1 > 0);
        assert_eq!(g.fly(), Met::Solid);
        let after = parts_at(&g, at);
        assert!((after.1 + before.1).abs() <= 6 && (after.0 - before.0).abs() <= 6, "{before:?} {after:?}");
        assert_eq!(g.board.hits[1][1], 0);
    }

    #[test]
    fn a_bounce_keeps_the_speed() {
        let mut g = on_chart(4, 0);
        g.tap(false, 5000);
        let (s, _) = g.pace();
        for _ in 0..3000 {
            if let Met::Rim(a) = g.fly() {
                g.paddle = a;
                g.serve(0);
            }
            let v = isqrt((g.vx * g.vx + g.vy * g.vy) as u32) as i32;
            assert!((v - s).abs() <= 2, "{v} vs {s}");
            if g.board.left == 0 {
                break;
            }
        }
    }

    #[test]
    fn speeds_rise_by_chart_and_lap_up_to_the_top() {
        assert_eq!(speed(0, 0), 5 * FP);
        for lap in 0..12 {
            for chart in 0..CHARTS {
                let s = speed(chart, lap);
                assert!(s <= SPEED_TOP);
                assert!(chart == 0 || s >= speed(chart - 1, lap));
                assert!(lap == 0 || s >= speed(chart, lap - 1));
                let mut g = on_chart(chart, lap);
                g.tap(false, 5000);
                assert!(g.pieces * SUB_MAX >= s && isqrt((g.vx * g.vx + g.vy * g.vy) as u32) as i32 <= SUB_MAX);
            }
        }
        assert_eq!(speed(4, 9), SPEED_TOP);
        assert!((0..CHARTS).all(|c| speed(c, 1) > speed(c, 0)), "every chart is faster on the next lap");
    }

    #[test]
    fn nothing_is_tunneled_at_top_speed() {
        // chart 5 is a closed wall on every ring: from anywhere on the rim, at any angle the paddle can give, the
        // first brick to go is on the outer ring, and the ball is never found inside a standing brick or the core
        for start in (0..65536u32).step_by(331) {
            for off in [-CATCH, -CATCH / 2, 0, CATCH / 3, CATCH] {
                let mut g = on_chart(4, 9);
                g.paddle = start as u16;
                g.rest();
                g.serve(off);
                g.screen = Screen::Live;
                let whole = damage(&g);
                let mut ticks = 0;
                while damage(&g) == whole {
                    assert_ne!(g.fly(), Met::Rim(0));
                    let (r, a) = (radius(g.x, g.y), angle(g.x, g.y));
                    assert_eq!(g.brick_at(r, a), None, "inside a brick from {start} off {off}");
                    ticks += 1;
                    assert!(ticks < 10);
                }
                let outer: u32 = g.board.hits[4].iter().map(|&h| u32::from(h)).sum();
                let was: u32 = ALL[4].rings[4].iter().map(|c| u32::from(c.hits)).sum();
                assert_eq!(outer + 1, was, "from {start} off {off}: the first hit was not on the outer ring");
            }
        }
        // and a long rally at top speed never ends up inside anything
        let mut g = on_chart(4, 9);
        g.tap(false, 5000);
        for _ in 0..20_000 {
            if let Met::Rim(a) = g.fly() {
                g.paddle = a.wrapping_add(900);
                g.serve(-900);
            }
            let (r, a) = (radius(g.x, g.y), angle(g.x, g.y));
            assert!(r > (CORE_R + REACH) * FP && r < RIM * FP);
            assert_eq!(g.brick_at(r, a), None);
            if g.board.left == 0 {
                break;
            }
        }
        assert_eq!(g.board.left, 0);
    }

    #[test]
    fn the_paddle_catches_across_the_seam() {
        let mut g = on_chart(0, 0);
        g.paddle = 100;
        assert_eq!(g.catches(100), Some(0));
        assert_eq!(g.catches(65_436), Some(-200));
        assert_eq!(g.catches(100u16.wrapping_sub(CATCH as u16)), Some(-CATCH));
        assert_eq!(g.catches(100u16.wrapping_sub(CATCH as u16 + 1)), None);
        assert_eq!(g.catches(100 + CATCH as u16), Some(CATCH));
        assert_eq!(g.catches(100 + CATCH as u16 + 1), None);
        assert_eq!(g.catches(32_868), None);
        g.paddle = 65_500;
        assert_eq!(g.catches(40), Some(76));
        assert_eq!(g.catches(65_000), Some(-500));
    }

    #[test]
    fn where_the_ball_lands_on_the_paddle_steers_it() {
        assert_eq!(steer(CATCH), STEER_MAX);
        assert_eq!(steer(-CATCH), -STEER_MAX);
        assert_eq!(steer(5 * CATCH), STEER_MAX);
        assert_eq!(steer(0), STEER_MIN);
        assert_eq!(steer(-1), -STEER_MIN);
        assert!((-CATCH..=CATCH).all(|off| (STEER_MIN..=STEER_MAX).contains(&steer(off).abs())));
        assert!((1..=CATCH).all(|off| steer(off) >= steer(off - 1)));
        // landing clockwise of the middle sends the ball on clockwise, and always inwards
        for (off, sign) in [(CATCH, 1), (-CATCH, -1), (CATCH / 2, 1), (0, 1)] {
            let mut g = on_chart(0, 0);
            place(&mut g, RIM - 1, 3000, 0);
            g.serve(off);
            let (out, clockwise) = parts(&g);
            assert!(out < 0 && clockwise * sign > 0, "{off}: {out} {clockwise}");
        }
        // the steepest path still crosses the core: sin(15 degrees) * RIM < CORE_R + REACH
        assert!(RIM * sin(STEER_MAX as u16) / 16384 < CORE_R + REACH);
    }

    #[test]
    fn a_ball_off_the_paddle_meets_a_brick_or_the_core_before_the_rim() {
        // on every chart, standing or stripped of its bricks, from every place on the rim and every place on the
        // paddle: something solid within the time it takes to cross to the core, and never the rim first
        let bound = (RIM - CORE_R - REACH) * FP / SPEED_START * 3 / 2;
        for chart in 0..=CHARTS {
            for at in (0..65536u32).step_by(257) {
                for off in (-CATCH..=CATCH).step_by(181) {
                    let mut g = on_chart(chart.min(CHARTS - 1), 0);
                    if chart == CHARTS {
                        empty(&mut g);
                    }
                    g.paddle = at as u16;
                    let a = (at as u16).wrapping_add(off as u16);
                    place(&mut g, RIM - 1, a, 0);
                    let off = g.catches(a).unwrap();
                    g.serve(off);
                    let mut ticks = 0;
                    loop {
                        match g.fly() {
                            Met::Solid => break,
                            Met::Rim(_) => panic!("chart {chart}, paddle {at}, off {off}: back at the rim"),
                            Met::Nothing => ticks += 1,
                        }
                        assert!(ticks <= bound, "chart {chart}, paddle {at}, off {off}");
                    }
                }
            }
        }
    }

    /// Where the ball in flight will reach the rim, how many ticks from now, and the game at that moment.
    fn landing(g: &Game) -> Option<(u16, i32, Game)> {
        let mut ghost = g.clone();
        for ticks in 0..4000 {
            if let Met::Rim(a) = ghost.fly() {
                return Some((a, ticks, ghost));
            }
            if ghost.board.left == 0 {
                return None;
            }
        }
        panic!("the ball never came back to the rim");
    }

    /// The crown may turn one detent every this many ticks: 7.5 a second, under the 8 the game is built for.
    const DETENT_TICKS: i32 = 4;

    /// A player who knows where the ball will land and what each place on the paddle would do with it, but can
    /// turn the crown no faster than a person. Returns the detents (signed) to turn from the current target.
    fn plan(g: &Game) -> i32 {
        let Some((land, ticks, at_rim)) = landing(g) else { return 0 };
        let can = (ticks - 5).max(0) / DETENT_TICKS;
        let mut best = (i64::MIN, 0);
        for k in -16i32..16 {
            let p = g.target.wrapping_add((k * i32::from(DETENT)) as u16);
            let off = turn(land, p);
            if off.abs() > CATCH - 250 {
                continue;
            }
            let mut value = -i64::from((k.abs() - can).max(0)) * 1_000_000;
            // what this bounce would break, and how hard the ball after it is to reach
            let mut next = at_rim.clone();
            next.paddle = p;
            next.target = p;
            next.serve(off);
            let whole = damage(&next);
            match landing(&next) {
                None => value += 500_000,
                Some((land2, ticks2, after)) => {
                    value += i64::from(whole - damage(&after)) * 4000;
                    let need = (turn(land2, p).abs() - CATCH / 2).max(0) / i32::from(DETENT) + 1;
                    value -= i64::from((need - (ticks2 - 5) / DETENT_TICKS).max(0)) * 20_000;
                }
            }
            value -= i64::from(off.abs()) / 16;
            if value > best.0 {
                best = (value, k);
            }
        }
        best.1
    }

    /// Plays `g` with the planning player until the chart count rises, the game ends or `ticks` run out.
    fn play(g: &mut Game, ticks: u32) -> (Step, u32) {
        let (mut todo, mut wait, mut now) = (0i32, 0i32, 10_000u32);
        for t in 0..ticks {
            now += 33;
            if g.screen == Screen::Ready {
                assert!(g.tap(false, now + QUIET_MS));
                now += QUIET_MS;
                todo = plan(g);
            }
            wait -= 1;
            if todo != 0 && wait <= 0 {
                assert!(g.crown(todo.signum()));
                todo -= todo.signum();
                wait = DETENT_TICKS;
            }
            let left = g.board.left;
            let v = (g.vx, g.vy);
            match g.step(now) {
                Step::Nothing => {}
                done @ (Step::ChartCleared | Step::AllCleared | Step::GameOver) => return (done, t),
                Step::LostBall => todo = 0,
            }
            // a new flight: off the paddle, or off anything that changed the path the plan was made for
            if g.screen == Screen::Live && !g.falling && (v != (g.vx, g.vy) && left == g.board.left && radius(g.x, g.y) > (RIM - 12) * FP) {
                todo = plan(g);
            }
        }
        (Step::Nothing, ticks)
    }

    #[test]
    fn a_player_at_eight_detents_a_second_clears_every_chart() {
        for lap in 0..2 {
            for chart in 0..CHARTS {
                let mut g = on_chart(chart, lap);
                let (step, ticks) = play(&mut g, 200_000);
                let want = if chart + 1 == CHARTS { Step::AllCleared } else { Step::ChartCleared };
                assert_eq!(step, want, "lap {lap} chart {chart} after {ticks} ticks with {} bricks left", g.board.left);
                println!("lap {lap} chart {chart}: cleared in {} s with {} of {LIVES} balls", ticks / 30, g.lives);
            }
        }
    }

    #[test]
    fn a_player_who_never_turns_the_crown_loses_every_ball() {
        for chart in 0..CHARTS {
            for start in [16384u16, 0, 40000, 61000] {
                let mut g = on_chart(chart, 0);
                (g.paddle, g.target) = (start, start);
                let mut now = 10_000;
                let mut over = false;
                for _ in 0..40_000 {
                    now += 33;
                    if g.screen == Screen::Ready {
                        now += QUIET_MS;
                        assert!(g.tap(false, now));
                    }
                    match g.step(now) {
                        Step::GameOver => {
                            over = true;
                            break;
                        }
                        Step::ChartCleared | Step::AllCleared => panic!("chart {chart} cleared itself from {start}"),
                        _ => {}
                    }
                }
                assert!(over && g.screen == Screen::Over && g.lives == 0, "chart {chart} from {start}: {} balls left", g.lives);
            }
        }
    }

    #[test]
    fn scoring() {
        assert_eq!(points(4, false), 10);
        assert_eq!(points(0, false), 50);
        assert_eq!(points(0, true), 100);
        assert!((1..RINGS).all(|s| points(s, false) < points(s - 1, false)));
        // a two-hit brick scores when it goes, not on its first hit
        let mut g = on_chart(2, 0);
        g.hit(0, 0);
        assert_eq!((g.score, g.board.hits[0][0], g.board.left), (0, 1, 37));
        g.hit(0, 0);
        assert_eq!((g.score, g.board.hits[0][0], g.board.left), (100, 0, 36));
        // the last brick of a chart adds the bonus and brings the next chart with the ball back on the paddle
        let mut g = on_chart(0, 0);
        empty(&mut g);
        g.board.hits[1][0] = 1;
        g.board.left = 1;
        place(&mut g, band(1).1 + REACH + 1, 60000, 60000u16.wrapping_add(32768));
        assert_eq!(g.step(20_000), Step::ChartCleared);
        assert_eq!((g.score, g.chart, g.screen, g.lives), (40 + CHART_BONUS, 1, Screen::Ready, LIVES));
        assert_eq!(g.board, Board::new(&ALL[1]));
        assert_eq!(g.best, 40 + CHART_BONUS);
        // the last chart ends the lap; Keep going starts the next one with the score and the balls kept
        let mut g = on_chart(4, 0);
        g.lives = 2;
        empty(&mut g);
        g.board.hits[4][0] = 1;
        g.board.left = 1;
        let mid = g.board.edges[4][0].wrapping_add(1000);
        place(&mut g, band(4).1 + REACH + 1, mid, mid.wrapping_add(32768));
        assert_eq!(g.step(20_000), Step::AllCleared);
        assert_eq!(g.screen, Screen::Cleared);
        let score = g.score;
        assert!(!g.tap(true, 20_100), "a second tap right after the last brick");
        assert!(!g.tap(false, 30_000), "a tap beside the button");
        assert!(g.tap(true, 30_000));
        assert_eq!((g.screen, g.lap, g.chart, g.score, g.lives), (Screen::Ready, 1, 0, score, 2));
        assert!(speed(0, 1) > speed(0, 0));
    }

    #[test]
    fn the_best_score_survives_a_save_and_a_bad_blob_loads_as_none() {
        for best in [0u32, 1, 250, 65_536, u32::MAX] {
            assert_eq!(decode(&encode(best)), best);
        }
        let good = encode(1234);
        assert_eq!(decode(&good[..BLOB_LEN - 1]), 0, "short");
        let mut long = good.to_vec();
        long.push(0);
        assert_eq!(decode(&long), 0, "long");
        assert_eq!(decode(&[]), 0);
        for i in 0..BLOB_LEN {
            let mut bad = good;
            bad[i] ^= 0x10;
            assert_eq!(decode(&bad), 0, "byte {i}");
        }
        assert_eq!(decode(&[0xFF; BLOB_LEN]), 0);
        // the score counts towards the best when a ball is lost and when the app is left
        let mut g = Game::new(300);
        g.tap(true, 1000);
        g.score = 200;
        assert!(!g.bank());
        g.score = 420;
        assert!(g.bank() && g.record);
        assert_eq!(g.best, 420);
        assert!(!g.bank());
        // a new game keeps the best and forgets the rest
        g.screen = Screen::Over;
        assert!(g.tap(true, 9000));
        assert_eq!((g.best, g.score, g.record, g.lives), (420, 0, false, LIVES));
    }

    #[test]
    fn taps_start_launch_and_continue_and_nothing_else() {
        let mut g = Game::new(0);
        assert!(!g.tap(false, 1000), "beside Start");
        assert!(!g.crown(1), "the crown does nothing on the start screen");
        assert!(g.tap(true, 1000));
        assert_eq!(g.screen, Screen::Ready);
        assert!(!g.tap(true, 1000 + QUIET_MS - 1), "the second tap of a double tap does not launch");
        assert_eq!(g.screen, Screen::Ready);
        assert!(g.tap(false, 1000 + QUIET_MS), "anywhere launches");
        assert_eq!(g.screen, Screen::Live);
        let before = g.clone();
        assert!(!g.tap(true, 9000) && !g.tap(false, 9000), "taps do nothing while the ball is in play");
        assert_eq!(g, before);
        // a pause freezes the ball, and the crown with it; a tap after the wait sets it going again
        g.step(9000);
        g.pause();
        let frozen = g.clone();
        assert_eq!(g.screen, Screen::Held);
        assert_eq!(g.step(9033), Step::Nothing);
        assert!(!g.crown(1));
        assert_eq!(g, frozen);
        g.resume(20_000);
        assert!(!g.tap(false, 20_100));
        assert!(g.tap(false, 20_000 + QUIET_MS));
        assert_eq!((g.screen, g.x, g.y, g.vx, g.vy), (Screen::Live, frozen.x, frozen.y, frozen.vx, frozen.vy));
        // a pause anywhere else changes nothing
        for screen in [Screen::Title, Screen::Ready, Screen::Over, Screen::Cleared] {
            let mut g = Game::new(0);
            g.screen = screen;
            g.pause();
            assert_eq!(g.screen, screen);
        }
        // game over: taps wait, then only Play again starts over
        let mut g = on_chart(0, 0);
        g.lives = 1;
        g.score = 70;
        place(&mut g, RIM - 1, 0, 0);
        g.paddle = 32768;
        let mut now = 50_000;
        while g.step(now) != Step::GameOver {
            now += 33;
            assert!(now < 60_000);
        }
        assert_eq!((g.screen, g.lives, g.best), (Screen::Over, 0, 70));
        assert!(!g.tap(true, now + 100));
        assert!(!g.tap(false, now + QUIET_MS));
        assert!(!g.crown(-1));
        assert!(g.tap(true, now + QUIET_MS));
        assert_eq!((g.screen, g.score, g.lives, g.chart), (Screen::Ready, 0, LIVES, 0));
    }

    #[test]
    fn the_crown_moves_the_paddle_a_detent_with_a_short_ease() {
        let mut g = on_chart(0, 0);
        let from = g.paddle;
        assert!(g.crown(1));
        assert_eq!(g.target, from.wrapping_add(DETENT));
        assert!(g.moving());
        let mut seen = vec![];
        while g.moving() {
            g.step(0);
            seen.push(turn(g.paddle, from));
        }
        assert_eq!(seen, [1024, 1536, 1792, 2048], "no jump, and there within four ticks");
        // the resting ball rides along
        assert!((turn(angle(g.x, g.y), g.paddle)).abs() < 20 && (radius(g.x, g.y) - RIM * FP).abs() < FP);
        // a fast spin the other way, across the seam
        (g.paddle, g.target) = (1000, 1000);
        for _ in 0..5 {
            g.crown(-3); // one detent, whatever the number
        }
        assert_eq!(g.target, 1000u16.wrapping_sub(5 * DETENT));
        for _ in 0..12 {
            let before = g.paddle;
            g.step(0);
            assert!(turn(g.paddle, before).abs() <= 2 * i32::from(DETENT));
        }
        assert_eq!(g.paddle, g.target);
        // the paddle is wide enough that some detent always puts the ball well onto it
        assert!(i32::from(DETENT) / 2 < CATCH / 2);
    }

    #[test]
    fn a_missed_ball_costs_a_life_and_the_next_one_rests_on_the_paddle() {
        let mut g = on_chart(0, 0);
        g.paddle = 32768;
        g.target = 32768;
        place(&mut g, RIM - 2, 0, 0);
        let mut steps = vec![];
        for t in 0..10 {
            steps.push(g.step(7000 + t * 33));
            if g.screen != Screen::Live {
                break;
            }
            assert!(radius(g.x, g.y) < (PAD_R1 + 1 - BALL_R) * FP, "the falling ball stays inside the field");
        }
        assert_eq!(steps.last(), Some(&Step::LostBall));
        assert!(steps.len() >= 2, "it is seen passing the rim before it goes");
        assert_eq!((g.lives, g.screen, g.falling), (LIVES - 1, Screen::Ready, false));
        assert!(turn(angle(g.x, g.y), g.paddle).abs() < 20);
        assert!(!g.tap(false, 7000 + 330), "a tap meant for the lost ball does not launch the next");
    }
}
