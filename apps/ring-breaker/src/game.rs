// The game itself, no Api (host-testable). Fixed point: positions and speeds in 1/256 px, angles in u16 turns
// (0 = 3 o'clock, clockwise). One `step` is one 20 ms tick.

use cmf_wp2_ui::motion::{angle, cos, isqrt, sin};

pub const SIZE: i32 = 466;
pub const C: i32 = SIZE / 2;
pub const Q: i32 = 256;
pub const BALL_R: i32 = 8;
pub const CAP_R: i32 = 13;
pub const RAIL_R0: i32 = 200;
pub const RAIL_R1: i32 = 214;
pub const OUT_R: i32 = C + BALL_R + 4;

/// Brick rings: inner radius, outer radius, bricks in the ring.
pub const RINGS: [(i32, i32, usize); 4] = [(48, 66, 8), (71, 89, 12), (94, 112, 16), (117, 135, 24)];
pub const SECTORS: usize = 24;
pub const STEEL: u8 = 9;
pub const LEVELS: u32 = 8;
pub const MAX_BALLS: usize = 9;
pub const MAX_CAPS: usize = 4;
pub const LIVES: u8 = 3;
pub const CROWN_STEP: i32 = 1456;
pub const HOME: u16 = 16384;
pub const SHIELD_TICKS: u32 = 400;
const ENGLISH: i32 = 7300;
/// Fastest the paddle glides, turns per tick.
const GLIDE: i32 = 2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Ready,
    Playing,
    Over,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Nothing,
    Hit,
    Bonus,
    Cleared,
    Lost,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bonus {
    Shield,
    PaddleBalls,
    Split,
}

#[derive(Clone, Copy, Default)]
pub struct Ball {
    pub on: bool,
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
}

impl Ball {
    pub fn screen(&self) -> (i32, i32) {
        (C + ((self.x + Q / 2) >> 8), C + ((self.y + Q / 2) >> 8))
    }

    pub fn dist(&self) -> i32 {
        let (x, y) = (self.x >> 4, self.y >> 4);
        isqrt(x * x + y * y) >> 4
    }

    pub fn angle(&self) -> u16 {
        angle(self.x >> 4, self.y >> 4)
    }
}

/// A falling bonus: it flies from its brick straight out to the rail.
#[derive(Clone, Copy)]
pub struct Capsule {
    pub at: u16,
    /// Distance from the centre, Q.
    pub r: i32,
    pub kind: Bonus,
}

impl Capsule {
    pub fn screen(&self) -> (i32, i32) {
        let r = self.r >> 8;
        (C + ((r * cos(self.at)) >> 14), C + ((r * sin(self.at)) >> 14))
    }
}

#[derive(Clone)]
pub struct Game {
    pub state: State,
    pub balls: [Ball; MAX_BALLS],
    pub caps: [Option<Capsule>; MAX_CAPS],
    pub paddle: u16,
    /// Where the paddle is gliding to.
    pub aim_at: u16,
    pub bricks: [[u8; SECTORS]; 4],
    pub shield: u32,
    pub level: u32,
    pub lives: u8,
    pub score: u32,
    rng: u32,
}

fn next(rng: &mut u32) -> u32 {
    let mut x = *rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *rng = x;
    x
}

pub fn diff(a: u16, b: u16) -> i32 {
    a.wrapping_sub(b) as i16 as i32
}

/// What brick `i` of `ring` is at the start of a level: 0 none, 1..=3 hits, STEEL.
pub fn layout(level: u32, ring: usize, i: usize) -> u8 {
    let n = RINGS[ring].2;
    if i >= n {
        return 0;
    }
    let a = i * SECTORS / n; // where it is, in 24ths of a turn
    match (level.max(1) - 1) % LEVELS {
        // classic rings
        0 => (ring < 3) as u8,
        // checkerboard
        1 => ((ring + i) % 2 == 0) as u8,
        // pie slices
        2 => match (a / 3) % 2 {
            0 if ring >= 2 => 2,
            0 => 1,
            _ => 0,
        },
        // flower
        3 => {
            let tip = [0, 1, 2, 3, 2, 1][a % 6];
            if ring > tip { 0 } else if ring == tip { 2 } else { 1 }
        }
        // spiral
        4 => {
            if (a + ring * 3) % 8 < 4 { 1 + (ring == 3) as u8 } else { 0 }
        }
        // fortress: steel arcs around a soft core
        5 => match ring {
            0 => 2,
            1 => 1,
            3 if i % 6 < 3 => STEEL,
            _ => 0,
        },
        // stripes
        6 => match ring {
            0 => 2,
            2 => 1,
            3 if i % 2 == 0 => 3,
            _ => 0,
        },
        // the core
        _ => match ring {
            0 if i % 4 == 0 => STEEL,
            0 | 1 => 2,
            2 if i % 2 == 0 => 3,
            _ => 1,
        },
    }
}

impl Game {
    pub fn new(seed: u32) -> Game {
        let mut g = Game {
            state: State::Ready,
            balls: [Ball::default(); MAX_BALLS],
            caps: [None; MAX_CAPS],
            paddle: HOME,
            aim_at: HOME,
            bricks: [[0; SECTORS]; 4],
            shield: 0,
            level: 1,
            lives: LIVES,
            score: 0,
            rng: seed | 1,
        };
        g.build();
        g.serve_again();
        g
    }

    pub fn restart(&mut self) {
        (self.level, self.lives, self.score) = (1, LIVES, 0);
        (self.paddle, self.aim_at) = (HOME, HOME);
        self.build();
        self.serve_again();
    }

    pub fn build(&mut self) {
        for ring in 0..4 {
            for i in 0..SECTORS {
                self.bricks[ring][i] = layout(self.level, ring, i);
            }
        }
    }

    /// Breakable bricks still standing.
    pub fn left(&self) -> usize {
        self.bricks.iter().flatten().filter(|&&h| h > 0 && h != STEEL).count()
    }

    pub fn balls_in_play(&self) -> usize {
        self.balls.iter().filter(|b| b.on).count()
    }

    pub fn speed(&self) -> i32 {
        (800 + (self.level.min(16) as i32 - 1) * 48).min(1500)
    }

    /// Paddle length, turns: 60 degrees, shorter each level, never under 40.
    pub fn span(&self) -> i32 {
        (65536 / 6 - 500 * (self.level.min(20) as i32 - 1)).max(65536 / 9)
    }

    /// The paddle still has somewhere to go.
    pub fn gliding(&self) -> bool {
        self.paddle != self.aim_at
    }

    pub fn serve_again(&mut self) {
        self.state = State::Ready;
        self.balls = [Ball::default(); MAX_BALLS];
        self.caps = [None; MAX_CAPS];
        self.shield = 0;
        self.balls[0].on = true;
        self.stick();
    }

    /// The waiting ball sits on the paddle.
    fn stick(&mut self) {
        let r = (RAIL_R0 - BALL_R - 1) * Q;
        let (c, s) = (cos(self.paddle), sin(self.paddle));
        let b = &mut self.balls[0];
        b.x = ((r >> 4) * c) >> 10;
        b.y = ((r >> 4) * s) >> 10;
        (b.vx, b.vy) = (0, 0);
    }

    fn throw(b: &mut Ball, speed: i32, a: u16) {
        b.vx = (speed * cos(a)) >> 14;
        b.vy = (speed * sin(a)) >> 14;
    }

    pub fn launch(&mut self) {
        if self.state != State::Ready {
            return;
        }
        self.state = State::Playing;
        let tilt = (next(&mut self.rng) % 7000) as i32 - 3500;
        let a = self.paddle.wrapping_add((32768 + tilt) as u16);
        let speed = self.speed();
        Self::throw(&mut self.balls[0], speed, a);
    }

    pub fn crown(&mut self, delta: i16) {
        let want = self.aim_at.wrapping_add((delta as i32 * CROWN_STEP) as u16);
        // never more than 100 degrees ahead, or a fast spin would make it glide the other way round
        let ahead = diff(want, self.paddle).clamp(-18000, 18000);
        self.aim_at = self.paddle.wrapping_add(ahead as u16);
    }

    pub fn steer(&mut self, x: i32, y: i32) {
        let (dx, dy) = (x - C, y - C);
        if dx * dx + dy * dy >= 60 * 60 {
            self.aim_at = angle(dx, dy);
        }
    }

    fn glide(&mut self) {
        let d = diff(self.aim_at, self.paddle);
        if d.abs() <= 250 {
            self.paddle = self.aim_at;
        } else {
            let step = (d * 2 / 5).clamp(-GLIDE, GLIDE);
            let step = if step.abs() < 250 { d.signum() * 250 } else { step };
            self.paddle = self.paddle.wrapping_add(step as u16);
        }
    }

    /// The brick the ball overlaps: (ring, index).
    fn touching(&self, b: &Ball) -> Option<(usize, usize)> {
        let d = b.dist();
        for (ring, &(r0, r1, n)) in RINGS.iter().enumerate() {
            if d + BALL_R <= r0 || d - BALL_R >= r1 {
                continue;
            }
            let a = b.angle();
            let w = (BALL_R * 10430 / d.max(1)) as u16;
            for p in [a, a.wrapping_sub(w), a.wrapping_add(w)] {
                let i = (p as usize * n) >> 16;
                if self.bricks[ring][i] > 0 {
                    return Some((ring, i));
                }
            }
        }
        None
    }

    /// Bounce off a brick. `from` is the ball's distance before the move that touched it.
    fn bounce(b: &mut Ball, speed: i32, ring: usize, i: usize, from: i32) {
        let (r0, r1, n) = RINGS[ring];
        let a = b.angle();
        let (c, s) = (cos(a), sin(a));
        let vr = (b.vx * c + b.vy * s) >> 14;
        let vt = (b.vy * c - b.vx * s) >> 14;
        let (new_r, new_t) = if from + BALL_R <= r0 + 2 {
            (-vr.abs(), vt)
        } else if from - BALL_R >= r1 - 2 {
            (vr.abs(), vt)
        } else {
            let mid = ((i * 65536 + 32768) / n) as u16;
            (vr, if diff(a, mid) >= 0 { vt.abs().max(Q) } else { -vt.abs().max(Q) })
        };
        let vx = (new_r * c - new_t * s) >> 14;
        let vy = (new_r * s + new_t * c) >> 14;
        Self::throw(b, speed, angle(vx, vy));
    }

    fn maybe_drop(&mut self, ring: usize, i: usize) {
        let roll = next(&mut self.rng);
        if roll % 6 != 0 {
            return;
        }
        let kind = match (roll >> 8) % 3 {
            0 => Bonus::Shield,
            1 => Bonus::PaddleBalls,
            _ => Bonus::Split,
        };
        let (r0, r1, n) = RINGS[ring];
        if let Some(slot) = self.caps.iter_mut().find(|c| c.is_none()) {
            *slot = Some(Capsule { at: ((i * 65536 + 32768) / n) as u16, r: (r0 + r1) / 2 * Q, kind });
        }
    }

    fn add_ball(&mut self, x: i32, y: i32, a: u16) {
        let speed = self.speed();
        if let Some(b) = self.balls.iter_mut().find(|b| !b.on) {
            *b = Ball { on: true, x, y, vx: 0, vy: 0 };
            Self::throw(b, speed, a);
        }
    }

    pub fn apply(&mut self, kind: Bonus) {
        match kind {
            Bonus::Shield => self.shield = SHIELD_TICKS,
            Bonus::PaddleBalls => {
                let r = RAIL_R0 - BALL_R - 2;
                for side in [-1i32, 1] {
                    let at = self.paddle.wrapping_add((side * self.span() / 4) as u16);
                    let (x, y) = ((r * cos(at)) >> 6, (r * sin(at)) >> 6);
                    self.add_ball(x, y, at.wrapping_add((32768 + side * 3000) as u16));
                }
            }
            Bonus::Split => {
                if let Some(b) = self.balls.iter().find(|b| b.on).copied() {
                    let a = angle(b.vx, b.vy);
                    for side in [-7300i32, 7300] {
                        self.add_ball(b.x, b.y, a.wrapping_add(side as u16));
                    }
                }
            }
        }
    }

    fn move_capsules(&mut self) -> bool {
        let mut caught = false;
        for k in 0..MAX_CAPS {
            let Some(mut c) = self.caps[k] else { continue };
            c.r += 560;
            let r = c.r >> 8;
            let reach = self.span() / 2 + CAP_R * 52;
            if (RAIL_R0 - CAP_R..RAIL_R1).contains(&r) && (self.shield > 0 || diff(c.at, self.paddle).abs() <= reach) {
                self.caps[k] = None;
                self.apply(c.kind);
                caught = true;
            } else {
                self.caps[k] = (r < C + CAP_R).then_some(c);
            }
        }
        caught
    }

    /// Move one ball a tick. True if it hit something.
    fn move_ball(&mut self, k: usize) -> bool {
        let mut b = self.balls[k];
        let mut hit = false;
        let speed = self.speed();
        let subs = speed / (3 * Q) + 1;
        for _ in 0..subs {
            let (ox, oy, from) = (b.x, b.y, b.dist());
            b.x += b.vx / subs;
            b.y += b.vy / subs;
            if let Some((ring, i)) = self.touching(&b) {
                hit = true;
                Self::bounce(&mut b, speed, ring, i, from);
                (b.x, b.y) = (ox, oy);
                if self.bricks[ring][i] != STEEL {
                    self.bricks[ring][i] -= 1;
                    self.score += 10;
                    if self.bricks[ring][i] == 0 {
                        self.maybe_drop(ring, i);
                    }
                }
                continue;
            }
            let d = b.dist();
            let outward = (b.x >> 4) * b.vx + (b.y >> 4) * b.vy > 0;
            if outward && d + BALL_R >= RAIL_R0 && d <= RAIL_R0 {
                let at = b.angle();
                let off = diff(at, self.paddle);
                let half = self.span() / 2;
                if self.shield > 0 || off.abs() <= half + BALL_R * 52 {
                    let tilt = if self.shield > 0 && off.abs() > half {
                        (next(&mut self.rng) % 7000) as i32 - 3500
                    } else {
                        (off * ENGLISH / half).clamp(-ENGLISH, ENGLISH)
                    };
                    Self::throw(&mut b, speed, at.wrapping_add((32768 - tilt) as u16));
                    (b.x, b.y) = (ox, oy);
                    hit = true;
                    continue;
                }
            }
            if d > OUT_R {
                b.on = false;
                break;
            }
        }
        self.balls[k] = b;
        hit
    }

    pub fn step(&mut self) -> Step {
        if self.state == State::Over {
            return Step::Nothing;
        }
        self.glide();
        if self.state == State::Ready {
            self.stick();
            return Step::Nothing;
        }
        self.shield = self.shield.saturating_sub(1);
        let mut result = Step::Nothing;
        // balls born this tick wait for the next one
        let moving: [bool; MAX_BALLS] = core::array::from_fn(|k| self.balls[k].on);
        for (k, _) in moving.iter().enumerate().filter(|(_, on)| **on) {
            if self.move_ball(k) {
                result = Step::Hit;
            }
        }
        if self.left() == 0 {
            self.level += 1;
            self.build();
            self.serve_again();
            return Step::Cleared;
        }
        if self.move_capsules() {
            result = Step::Bonus;
        }
        if self.balls_in_play() == 0 {
            self.lives -= 1;
            if self.lives == 0 {
                self.state = State::Over;
                self.caps = [None; MAX_CAPS];
                self.shield = 0;
            } else {
                self.serve_again();
            }
            return Step::Lost;
        }
        result
    }
}

pub fn encode(best: u32) -> [u8; 7] {
    let b = best.to_le_bytes();
    [b'R', b'B', b'1', b[0], b[1], b[2], b[3]]
}

pub fn decode(blob: &[u8]) -> u32 {
    match blob {
        [b'R', b'B', b'1', a, b, c, d] => u32::from_le_bytes([*a, *b, *c, *d]),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_level_can_be_cleared() {
        for level in 1..=LEVELS {
            let mut g = Game::new(level * 7919);
            g.level = level;
            g.build();
            g.serve_again();
            assert!(g.left() > 0);
            let mut cleared = false;
            for t in 0u32..200_000 {
                g.launch();
                // a perfect player: the shield never runs out
                g.shield = 100;
                if g.step() == Step::Cleared {
                    cleared = true;
                    break;
                }
                assert!(g.balls_in_play() > 0, "level {level} tick {t}");
            }
            assert!(cleared, "level {level}: {} left", g.left());
        }
    }

    #[test]
    fn bonuses_add_balls_and_a_life_goes_with_the_last_one() {
        let mut g = Game::new(3);
        g.launch();
        g.apply(Bonus::PaddleBalls);
        assert_eq!(g.balls_in_play(), 3);
        g.apply(Bonus::Split);
        assert_eq!(g.balls_in_play(), 5);
        for _ in 0..5 {
            g.apply(Bonus::Split);
        }
        assert_eq!(g.balls_in_play(), MAX_BALLS);
        let mut lost = 0;
        for _ in 0..20_000 {
            g.paddle = g.balls.iter().find(|b| b.on).map_or(0, |b| b.angle()).wrapping_add(32768);
            g.aim_at = g.paddle;
            g.caps = [None; MAX_CAPS];
            if g.step() == Step::Lost {
                lost += 1;
                break;
            }
        }
        assert_eq!((lost, g.lives, g.balls_in_play()), (1, 2, 1));
    }

    #[test]
    fn the_paddle_glides_to_the_crown() {
        let mut g = Game::new(1);
        g.crown(3);
        g.step();
        assert!(g.paddle > HOME && g.paddle < g.aim_at);
        for _ in 0..40 {
            g.step();
        }
        assert_eq!(g.paddle, HOME + 3 * CROWN_STEP as u16);
    }

    #[test]
    fn best_score_blob() {
        assert_eq!(decode(&encode(1234)), 1234);
        assert_eq!(decode(b"AK1"), 0);
    }
}
