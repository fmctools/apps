//! The ball: position and velocity in fixed point, pushed by the tilt, slowed by friction, bouncing softly off the
//! walls. Positions are in 1/256 pixel from the maze's center, velocities in 1/256 pixel per tick.
//!
//! A wall is its center line: an arc of a ring between two gaps, or a straight spoke. The ball's center stays
//! `REACH` away from every line, which makes each wall a band with round ends. For an arc the nearest point is
//! found in polar terms: on the ring at the ball's own angle, or, where that angle falls in a gap, the gap's two
//! ends as points. The ball moves in steps shorter than `REACH`, and a step that cannot be made legal is not
//! taken, so it can never be on the far side of a line it was not on before.

use crate::maze::{Prep, REACH};

/// One pixel.
pub const ONE: i32 = 256;
const REACH_Q: i32 = REACH * ONE;
/// A position this much inside a wall's band still counts as touching it, not as being in it (rounding).
pub const SLACK: i32 = ONE / 4;
/// The longest move between two wall checks.
const STEP: i32 = 5 * ONE / 2;
/// The top speed, per tick.
pub const TOP: i32 = 12 * ONE;
/// Friction: this much of the speed, out of 256, is lost each tick.
const DRAG: i32 = 17;
/// How much of the speed into a wall comes back out, out of 256.
const BOUNCE: i32 = 90;
/// Below this speed into a wall there is no bounce at all, so a ball leaning on a wall lies still.
const DEAD_HIT: i32 = 3 * ONE / 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ball {
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
}

impl Ball {
    pub fn at(px: (i32, i32)) -> Ball {
        Ball { x: px.0 * ONE, y: px.1 * ONE, vx: 0, vy: 0 }
    }

    /// The pixel the ball's center is in.
    pub fn px(&self) -> (i32, i32) {
        ((self.x + ONE / 2) >> 8, (self.y + ONE / 2) >> 8)
    }
}

/// What one tick did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tick {
    /// The hardest hit on a wall this tick: the speed into it, 1/256 pixel per tick.
    pub hit: i32,
    /// The ball is in the lamp's room.
    pub home: bool,
}

fn isqrt(n: i64) -> i32 {
    (n.max(0) as u64).isqrt() as i32
}

fn length(x: i32, y: i32) -> i32 {
    isqrt(x as i64 * x as i64 + y as i64 * y as i64)
}

/// The nearest point of each wall line that is within `within` of (x, y), handed to `near`.
fn walls_near(p: &Prep, x: i32, y: i32, within: i32, mut near: impl FnMut(i32, i32)) {
    let rho = length(x, y);
    for ring in p.rings() {
        let r = ring.r * ONE;
        if (rho - r).abs() >= within {
            continue;
        }
        match ring.gap_at(x, y) {
            // in a gap's opening the wall's nearest points are the two ends of the gap
            Some(ends) => {
                for e in ends {
                    near((ring.r * e.x) >> 6, (ring.r * e.y) >> 6);
                }
            }
            None if rho > 0 => near((x as i64 * r as i64 / rho as i64) as i32, (y as i64 * r as i64 / rho as i64) as i32),
            None => {}
        }
    }
    for bar in p.bars() {
        let along = ((bar.dir.dot(x, y) >> 14) as i32).clamp(bar.r0 * ONE, bar.r1 * ONE);
        near(((along as i64 * bar.dir.x as i64) >> 14) as i32, ((along as i64 * bar.dir.y as i64) >> 14) as i32);
    }
}

/// How far (x, y) is from the nearest wall line, capped at `REACH`.
pub fn clearance(p: &Prep, x: i32, y: i32) -> i32 {
    let mut least = REACH_Q;
    walls_near(p, x, y, REACH_Q, |wx, wy| least = least.min(length(x - wx, y - wy)));
    least
}

/// Moves the ball out of every wall it is in and takes the speed into the wall away, with a soft bounce. Returns
/// false when the ball is still in a wall afterwards.
fn settle(p: &Prep, b: &mut Ball, hit: &mut i32) -> bool {
    for _ in 0..4 {
        let (x, y) = (b.x, b.y);
        let mut push: Option<(i32, i32, i32)> = None;
        // one wall at a time, the deepest first: the next pass sees the ball where this one left it
        walls_near(p, x, y, REACH_Q, |wx, wy| {
            let d = length(x - wx, y - wy);
            if d < REACH_Q && push.is_none_or(|(_, _, least)| d < least) {
                push = Some((wx, wy, d));
            }
        });
        let Some((wx, wy, d)) = push else { return true };
        if d == 0 {
            return false;
        }
        // the unit vector from the wall to the ball, Q14
        let (nx, ny) = (((b.x - wx) as i64 * 16384 / d as i64) as i32, ((b.y - wy) as i64 * 16384 / d as i64) as i32);
        b.x = wx + ((nx as i64 * (REACH_Q + 2) as i64) >> 14) as i32;
        b.y = wy + ((ny as i64 * (REACH_Q + 2) as i64) >> 14) as i32;
        let into = -((b.vx as i64 * nx as i64 + b.vy as i64 * ny as i64) >> 14) as i32;
        if into > 0 {
            *hit = (*hit).max(into);
            let back = if into > DEAD_HIT { into + into * BOUNCE / 256 } else { into };
            b.vx += ((back as i64 * nx as i64) >> 14) as i32;
            b.vy += ((back as i64 * ny as i64) >> 14) as i32;
        }
    }
    clearance(p, b.x, b.y) >= REACH_Q - SLACK
}

/// One tick: `ax`, `ay` is the push from the tilt in 1/256 pixel per tick, each tick.
pub fn step(p: &Prep, b: &mut Ball, ax: i32, ay: i32) -> Tick {
    // friction rounds away from zero, so a slow ball stops instead of creeping
    let drag = |v: i32| (v * DRAG + v.signum() * 255) / 256;
    b.vx += ax - drag(b.vx);
    b.vy += ay - drag(b.vy);
    let speed = length(b.vx, b.vy);
    if speed > TOP {
        b.vx = (b.vx as i64 * TOP as i64 / speed as i64) as i32;
        b.vy = (b.vy as i64 * TOP as i64 / speed as i64) as i32;
    }
    let parts = speed.min(TOP) / STEP + 1;
    let mut tick = Tick::default();
    for _ in 0..parts {
        let was = *b;
        b.x += b.vx / parts;
        b.y += b.vy / parts;
        let legal = settle(p, b, &mut tick.hit);
        // a move that ends in a wall, or further off than one short step allows, is not made
        if !legal || length(b.x - was.x, b.y - was.y) >= REACH_Q {
            *b = Ball { vx: 0, vy: 0, ..was };
            break;
        }
    }
    let inner = (p.inner() - REACH) * ONE;
    tick.home = length(b.x, b.y) <= inner;
    tick
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::maze::{HALF, MAZES, Maze, turns};

    /// A wall's center line for the test's own geometry, in floats, apart from the code under test.
    pub enum Line {
        /// Radius, start and sweep in radians (clockwise on screen).
        Arc(f64, f64, f64),
        /// From, to.
        Seg((f64, f64), (f64, f64)),
    }

    pub fn lines(m: &Maze) -> Vec<Line> {
        let tau = std::f64::consts::TAU;
        let mut out = Vec::new();
        for w in m.walls {
            let r = w.r as f64;
            if w.gaps.is_empty() {
                out.push(Line::Arc(r, 0.0, tau));
                continue;
            }
            let mut ends: Vec<(f64, f64)> = w.gaps.iter().map(|&(at, px)| ((at as f64).to_radians().rem_euclid(tau), px as f64 / (2.0 * r))).collect();
            ends.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (i, &(at, half)) in ends.iter().enumerate() {
                let (next, next_half) = ends[(i + 1) % ends.len()];
                let from = at + half;
                let sweep = (next - next_half - from).rem_euclid(tau);
                out.push(Line::Arc(r, from, sweep));
            }
        }
        for s in m.spokes {
            let a = (s.at as f64).to_radians();
            let (r0, r1) = (m.walls[s.ring].r as f64, m.walls[s.ring + 1].r as f64);
            out.push(Line::Seg((r0 * a.cos(), r0 * a.sin()), (r1 * a.cos(), r1 * a.sin())));
        }
        out
    }

    /// The free ends of a wall line: where an arc stops at a gap.
    pub fn ends(l: &Line) -> Vec<(f64, f64)> {
        match *l {
            Line::Arc(r, from, sweep) if sweep < std::f64::consts::TAU - 0.001 => vec![(r * from.cos(), r * from.sin()), (r * (from + sweep).cos(), r * (from + sweep).sin())],
            _ => Vec::new(),
        }
    }

    /// Distance from a point to a wall line.
    pub fn distance(l: &Line, x: f64, y: f64) -> f64 {
        let tau = std::f64::consts::TAU;
        match *l {
            Line::Arc(r, from, sweep) => {
                let a = (y.atan2(x) - from).rem_euclid(tau);
                if a <= sweep {
                    (x.hypot(y) - r).abs()
                } else {
                    let end = |t: f64| (x - r * t.cos()).hypot(y - r * t.sin());
                    end(from).min(end(from + sweep))
                }
            }
            Line::Seg(a, b) => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
            }
        }
    }

    /// The least distance from the straight path a -> b to a wall line, sampled every tenth of a pixel.
    fn path_clearance(ls: &[Line], a: (f64, f64), b: (f64, f64)) -> f64 {
        let n = ((b.0 - a.0).hypot(b.1 - a.1) * 10.0).ceil().max(1.0) as usize;
        (0..=n)
            .map(|i| {
                let t = i as f64 / n as f64;
                let (x, y) = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
                ls.iter().map(|l| distance(l, x, y)).fold(f64::MAX, f64::min)
            })
            .fold(f64::MAX, f64::min)
    }

    pub struct Rng(pub u32);

    impl Rng {
        pub fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0
        }
    }

    fn f(b: &Ball) -> (f64, f64) {
        (b.x as f64 / 256.0, b.y as f64 / 256.0)
    }

    /// Drives the ball with `push(tick)` and checks after every tick that it is clear of every wall and that the
    /// straight path it took came nowhere near a wall's center line. The second check is the one that fails if the
    /// ball were ever to jump a wall.
    fn drive(m: &Maze, ticks: u32, mut push: impl FnMut(u32, &Ball) -> (i32, i32)) {
        let p = Prep::new(m);
        let ls = lines(m);
        let mut b = Ball::at(p.start);
        let reach = REACH as f64;
        assert!(ls.iter().all(|l| distance(l, f(&b).0, f(&b).1) >= reach), "{}: the start is in a wall", m.name);
        for t in 0..ticks {
            let was = b;
            let (ax, ay) = push(t, &b);
            let tick = step(&p, &mut b, ax, ay);
            let (x, y) = f(&b);
            let least = ls.iter().map(|l| distance(l, x, y)).fold(f64::MAX, f64::min);
            assert!(least >= reach - 0.3, "{} tick {t}: the ball is {least:.2} px from a wall line at {x:.1},{y:.1}", m.name);
            // a path across a wall would come to 0 from its line; rolling round the end of a wall, the straight
            // line between two ticks cuts the corner by a pixel or two, no more
            let path = path_clearance(&ls, f(&was), (x, y));
            assert!(path >= reach - 4.0, "{} tick {t}: the path came {path:.2} px from a wall line", m.name);
            assert!(length(b.vx, b.vy) <= TOP + ONE, "{} tick {t}: too fast", m.name);
            assert!(x.hypot(y) <= (crate::maze::RIM - REACH) as f64 + 0.3, "{} tick {t}: past the rim", m.name);
            if tick.home {
                // on from the lamp's room: put it back at the start and keep driving
                b = Ball::at(p.start);
            }
        }
    }

    /// The hardest push the tilt can give, in a direction given in degrees.
    fn full(deg: i32) -> (i32, i32) {
        let d = crate::maze::Dir::at(turns(deg));
        let top = crate::tilt::TOP_PUSH;
        ((d.x * top) >> 14, (d.y * top) >> 14)
    }

    #[test]
    fn the_ball_never_passes_a_wall_under_random_tilt() {
        for (i, m) in MAZES.iter().enumerate() {
            let mut rng = Rng(0x9E37_79B9 ^ (i as u32 + 1));
            let mut held = (0, 0);
            drive(m, 40_000, |t, _| {
                // a new direction and strength every so often, now and then harder than the tilt cap allows
                if t % (1 + rng.next() % 40) == 0 {
                    let (x, y) = full((rng.next() % 360) as i32);
                    let k = (rng.next() % 400) as i32;
                    held = (x * k / 256, y * k / 256);
                }
                held
            });
        }
    }

    #[test]
    fn the_ball_never_passes_a_wall_under_the_worst_tilt() {
        for m in &MAZES {
            // straight at the nearest wall with three times the hardest push, turning on it now and then
            let mut turn = 0;
            drive(m, 12_000, |t, b| {
                if t % 150 == 0 {
                    turn += 37;
                }
                let out = (b.y as f64).atan2(b.x as f64).to_degrees() as i32;
                let (x, y) = full(out + turn);
                (3 * x, 3 * y)
            });
            // slammed back and forth across the lanes
            drive(m, 12_000, |t, _| {
                let (x, y) = full((t / 9 % 2 * 180 + t / 300 * 23) as i32);
                (4 * x, 4 * y)
            });
            // a push that flips every tick, and one that spins
            drive(m, 6_000, |t, _| full((t % 2 * 180 + t / 60 * 11) as i32));
            drive(m, 6_000, |t, _| full((t * 31) as i32));
        }
    }

    #[test]
    fn a_ball_leaning_on_a_wall_lies_still() {
        for m in &MAZES {
            let p = Prep::new(m);
            let mut b = Ball::at(p.start);
            let (ax, ay) = full(m.start + 35);
            for _ in 0..400 {
                step(&p, &mut b, ax, ay);
            }
            let rest = b.px();
            for _ in 0..200 {
                step(&p, &mut b, ax, ay);
                let now = b.px();
                assert!((now.0 - rest.0).abs() <= 1 && (now.1 - rest.1).abs() <= 1, "{}: the ball creeps", m.name);
            }
        }
    }

    #[test]
    fn friction_stops_the_ball() {
        let p = Prep::new(&MAZES[0]);
        let mut b = Ball::at(p.start);
        b.vx = 3 * ONE;
        for _ in 0..200 {
            step(&p, &mut b, 0, 0);
        }
        assert_eq!((b.vx, b.vy), (0, 0));
    }

    #[test]
    fn a_hard_hit_is_reported_and_bounces_softly() {
        let p = Prep::new(&MAZES[0]);
        let mut b = Ball::at(p.start);
        // up at the rim, fast
        b.vy = -8 * ONE;
        let mut hardest = 0;
        let mut came_back = false;
        for _ in 0..10 {
            hardest = hardest.max(step(&p, &mut b, 0, 0).hit);
            came_back |= b.vy > 0;
        }
        assert!(hardest > 5 * ONE, "{hardest}");
        assert!(came_back && b.vy < 4 * ONE, "a soft bounce, slower than the hit");
        // the ball's edge is on the paint's edge
        assert_eq!(REACH, crate::maze::BALL + HALF);
    }

    #[test]
    fn the_lamps_room_is_home() {
        let p = Prep::new(&MAZES[0]);
        let mut b = Ball::at((0, 0));
        assert!(step(&p, &mut b, 0, 0).home);
        let mut b = Ball::at(p.start);
        assert!(!step(&p, &mut b, 0, 0).home);
    }
}
