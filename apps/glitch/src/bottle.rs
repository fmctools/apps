// Spin the Bottle, after the Nothing widget: a dark grey field says SPIN ME. Tap and a bottle made of small white squares
// spins and slows down (a haptic click per notch). When it stops the field turns red, says TRUTH or DARE, and the
// bottle's neck, marked with a small white triangle, points wherever it landed. Tap again to reset.

use crate::gfx::*;
use cmf_wp2_ui::draw::disc;
use cmf_wp2_ui::motion::{cos, sin};
use cmf_wp2_ui::Surface;

const SQ: i32 = 11; // square side
const NOTCH: i32 = 65536 / 16;
/// The pointer triangle sits this far from the bottle's centre along the neck.
const TIP: i32 = 168;
/// The mosaic's lattice axis relative to the neck, 44 deg in turn units (65536 = 360).
const LAT: i32 = 8010;
/// The squares of the real bottle, as measured centres (px, neck up), read off a clean screenshot.
const CELLS: [(i16, i16); 48] = [(17, -132), (-2, -131), (-21, -131), (17, -107), (-20, -107), (17, -88), (-20, -88), (17, -69), (-20, -69), (18, -50), (-20, -50), (28, -41), (-29, -40), (37, -32), (-39, -31), (37, -13), (-38, -11), (28, -3), (9, -3), (-10, -3), (-28, -2), (38, 6), (-38, 7), (29, 16), (10, 16), (-9, 16), (-28, 17), (38, 25), (-37, 26), (29, 34), (10, 35), (-9, 35), (-28, 36), (39, 44), (-37, 45), (29, 53), (10, 54), (-9, 54), (-28, 54), (39, 63), (-37, 64), (39, 82), (-36, 83), (40, 101), (21, 101), (2, 101), (-17, 102), (-36, 102)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum St {
    Idle,
    Spin,
    Done,
}

pub struct Bottle {
    rng: Rng,
    pub st: St,
    angle: i32,
    vel: i32,
    drawn: Option<i32>,
    pub dare: bool,
    redraw: bool,
}

/// A square of side `d` turned by the lattice angle, filled row by row (integer only).
fn rot_sq<S: Surface>(s: &mut S, cx: i32, cy: i32, d: i32, sn: i32, cs: i32, c: u16) {
    let r = d * 3 / 4 + 1;
    let lim = d << 13; // |2u| <= d in Q14
    for dy in -r..=r {
        let (mut x0, mut x1) = (i32::MAX, i32::MIN);
        for dx in -r..=r {
            let u = dx * cs + dy * sn;
            let v = -dx * sn + dy * cs;
            if u.abs() <= lim && v.abs() <= lim {
                x0 = x0.min(dx);
                x1 = x1.max(dx);
            }
        }
        if x0 <= x1 {
            s.rect(cx + x0, cy + dy, x1 - x0 + 1, 1, c);
        }
    }
}

impl Bottle {
    /// `a` = 0 points the neck up. Squares and lattice turn together, like the real mosaic.
    fn squares<S: Surface>(&self, s: &mut S, a: i32, c: u16, tc: u16, d: i32) {
        let phi = (a + LAT) as u16;
        let (sn, cs) = (sin(phi), cos(phi)); // Q14
        let (sa, ca) = (sin(a as u16), cos(a as u16));
        for &(px, py) in CELLS.iter() {
            let (px, py) = (px as i32, py as i32);
            let x = C + ((px * ca - py * sa) >> 14);
            let y = C + ((px * sa + py * ca) >> 14);
            rot_sq(s, x, y, d, sn, cs, c);
        }
        // the pointer: a small triangle past the mouth, apex outward
        let (na, nb) = (sin(a as u16), cos(a as u16)); // neck direction = (na, -nb)
        let (px, py) = (C + ((TIP * na) >> 14), C - ((TIP * nb) >> 14));
        let col = tc;
        let pts = [(8i32, 0i32), (-6, -7), (-6, 7)]; // (along, across)
        let v: [(i32, i32); 3] = core::array::from_fn(|i| {
            let (al, ac) = pts[i];
            (px + ((al * na + ac * nb) >> 14), py + ((-al * nb + ac * na) >> 14))
        });
        let (minx, maxx) = (v.iter().map(|p| p.0).min().unwrap_or(0) - 1, v.iter().map(|p| p.0).max().unwrap_or(0) + 1);
        let (miny, maxy) = (v.iter().map(|p| p.1).min().unwrap_or(0) - 1, v.iter().map(|p| p.1).max().unwrap_or(0) + 1);
        let edge = |a: (i32, i32), b: (i32, i32), x: i32, y: i32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
        for y in miny..=maxy {
            let (mut x0, mut x1) = (i32::MAX, i32::MIN);
            for x in minx..=maxx {
                let (e0, e1, e2) = (edge(v[0], v[1], x, y), edge(v[1], v[2], x, y), edge(v[2], v[0], x, y));
                if (e0 >= 0 && e1 >= 0 && e2 >= 0) || (e0 <= 0 && e1 <= 0 && e2 <= 0) {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                }
            }
            if x0 <= x1 {
                s.rect(x0, y, x1 - x0 + 1, 1, col);
            }
        }
    }
}

impl Game for Bottle {
    fn new(seed: u32, _best: u32) -> Self {
        Bottle { rng: Rng::new(seed), st: St::Idle, angle: 0, vel: 0, drawn: None, dare: false, redraw: true }
    }

    fn period(&self) -> u32 {
        33
    }

    fn running(&self) -> bool {
        self.st == St::Spin
    }

    fn tick(&mut self) -> u8 {
        if self.st != St::Spin {
            return 0;
        }
        let before = self.angle.div_euclid(NOTCH);
        self.angle = (self.angle + self.vel) & 0xFFFF;
        let after = self.angle.div_euclid(NOTCH);
        self.vel = self.vel * 247 / 256;
        let mut ev = EV_DIRTY;
        if before != after && self.vel > 600 {
            ev |= EV_TICK;
        }
        if self.vel < 60 {
            self.st = St::Done;
            self.redraw = true;
            ev |= EV_DONE;
        }
        ev
    }

    fn touch(&mut self, _x: i32, _y: i32, down: bool) -> u8 {
        if !down {
            return 0;
        }
        match self.st {
            St::Idle => {
                self.vel = 6000 + self.rng.below(4000) as i32;
                self.angle = self.rng.below(65536) as i32;
                self.dare = self.rng.below(2) == 1;
                self.st = St::Spin;
                self.redraw = true;
                EV_TICK | EV_DIRTY
            }
            St::Done => {
                self.st = St::Idle;
                self.redraw = true;
                EV_DIRTY
            }
            St::Spin => 0,
        }
    }

    fn crown(&mut self, d: i32) -> u8 {
        if d != 0 && self.st != St::Spin { self.touch(0, 0, true) } else { 0 }
    }

    fn score(&self) -> u32 {
        0
    }

    fn draw<S: Surface>(&mut self, s: &mut S, full: bool) {
        if full || self.redraw {
            self.redraw = false;
            self.drawn = None;
            clear(s);
            match self.st {
                St::Idle => txt(s, C, C - 16, "SPIN ME", 4, 3, WHITE),
                St::Done => {
                    disc(s, C, C, 232, REDC, BGC);
                    txt_adv(s, C, 89, if self.dare { "Dare" } else { "Truth" }, 5, 3, 31, WHITE);
                }
                St::Spin => {}
            }
        }
        match self.st {
            St::Spin => {
                if let Some(a) = self.drawn {
                    self.squares(s, a, BG, BG, SQ + 3);
                }
                self.squares(s, self.angle, WHITE, RED, SQ);
                self.drawn = Some(self.angle);
            }
            St::Done => {
                if self.drawn.is_none() {
                    self.squares(s, self.angle, WHITE, WHITE, SQ);
                    self.drawn = Some(self.angle);
                }
            }
            St::Idle => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spin_stops_after_turns_and_lands_anywhere() {
        let mut ends = [0u8; 4];
        for seed in 1..40 {
            let mut g = Bottle::new(seed * 7919, 0);
            g.touch(0, 0, true);
            let (mut turned, mut n, mut ticks) = (0i64, 0, 0);
            let mut last = g.angle;
            while g.running() && n < 2000 {
                if g.tick() & EV_TICK != 0 {
                    ticks += 1;
                }
                turned += (g.angle - last).rem_euclid(65536) as i64;
                last = g.angle;
                n += 1;
            }
            assert_eq!(g.st, St::Done, "never stopped");
            assert!(turned > 65536 * 2 && ticks > 10);
            ends[(g.angle / 16384) as usize] += 1;
            assert_eq!(g.touch(0, 0, true) & EV_DIRTY, EV_DIRTY); // back to idle
            assert_eq!(g.st, St::Idle);
        }
        assert!(ends.iter().all(|n| *n > 0), "lands only in some quadrants: {ends:?}");
    }

    #[test]
    fn shape_has_a_bottle_profile() {
        assert!((46..=50).contains(&CELLS.len()), "{}", CELLS.len());
    }
}

#[cfg(test)]
impl Bottle {
    pub fn set_ref(&mut self, angle: i32, st: St, dare: bool) {
        self.angle = angle;
        self.st = st;
        self.dare = dare;
        self.redraw = true;
        self.drawn = None;
    }
}
