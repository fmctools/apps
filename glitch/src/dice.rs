// Dice Roller, after the Nothing widget: two dark grey rounded dice, tilted, overlapping a little, white pips and a red
// pip on a 1. Tap to roll: they tumble, then land on random faces at random tilts. The total sits below in dots.

use crate::gfx::*;
use cmf_wp2_ui::color::{Rgb, rgb565};
use cmf_wp2_ui::draw::disc;
use cmf_wp2_ui::motion::{cos, sin};
use cmf_wp2_ui::Surface;

/// 3x3 pip masks, row-major bit 0 = top-left.
const PIPS: [u16; 7] = [0, 0b000_010_000, 0b100_000_001, 0b100_010_001, 0b101_000_101, 0b101_010_101, 0b101_101_101];
const H: i32 = 63; // half side
const R: i32 = 23; // corner radius
const BODY: u16 = rgb565(45, 46, 53);
const BODYC: Rgb = Rgb(45, 46, 53);
const CY: i32 = C - 35;
const CX: [i32; 2] = [C - 67, C + 67];
const DY: [i32; 2] = [-14, 15];

pub struct Dice {
    rng: Rng,
    pub face: [u8; 2],
    tilt: [i32; 2], // angle units, 65536 = a turn
    left: u8,
    redraw: bool,
}

/// A rounded square (an octagon with short chamfers), `h` half side, turned by `a`, filled row by row.
fn body<S: Surface>(s: &mut S, cx: i32, cy: i32, h: i32, a: i32, c: u16) {
    let (sn, cs) = (sin(a as u16), cos(a as u16));
    let r = h * 142 / 100 + 1;
    for dy in -r..=r {
        let (mut x0, mut x1) = (i32::MAX, i32::MIN);
        for dx in -r..=r {
            let u = (dx * cs + dy * sn) >> 14;
            let v = (-dx * sn + dy * cs) >> 14;
            let (au, av) = (u.abs(), v.abs());
            let (ex, ey) = ((au - (h - R)).max(0), (av - (h - R)).max(0));
            if au <= h && av <= h && ex * ex + ey * ey <= R * R {
                x0 = x0.min(dx);
                x1 = x1.max(dx);
            }
        }
        if x0 <= x1 {
            s.rect(cx + x0, cy + dy, x1 - x0 + 1, 1, c);
        }
    }
}

fn die<S: Surface>(s: &mut S, cx: i32, cy: i32, face: u8, a: i32) {
    body(s, cx, cy, H, a, BODY);
    let (sn, cs) = (sin(a as u16), cos(a as u16));
    let m = PIPS[face as usize];
    for i in 0..9 {
        if m >> i & 1 != 0 {
            let (u, v) = ((i % 3 - 1) * 34, (i / 3 - 1) * 34);
            let (x, y) = (cx + ((u * cs - v * sn) >> 14), cy + ((u * sn + v * cs) >> 14));
            disc(s, x, y, 10, if face == 1 { REDC } else { WHITEC }, BODYC);
        }
    }
}

impl Dice {
    fn shuffle(&mut self) {
        self.face = [1 + self.rng.below(6) as u8, 1 + self.rng.below(6) as u8];
        self.tilt = [self.rng.below(8000) as i32 - 4000, self.rng.below(8000) as i32 - 4000];
    }
}

impl Game for Dice {
    fn new(seed: u32, _best: u32) -> Self {
        let mut d = Dice { rng: Rng::new(seed), face: [6, 1], tilt: [0, 0], left: 0, redraw: true };
        d.shuffle();
        d.tilt = [-2300, 2600];
        d
    }

    fn period(&self) -> u32 {
        70
    }

    fn running(&self) -> bool {
        self.left > 0
    }

    fn tick(&mut self) -> u8 {
        if self.left == 0 {
            return 0;
        }
        self.left -= 1;
        self.shuffle();
        EV_DIRTY | if self.left == 0 { EV_DONE } else { EV_TICK }
    }

    fn touch(&mut self, _x: i32, _y: i32, down: bool) -> u8 {
        if down && self.left == 0 {
            self.left = 10;
            return EV_TICK;
        }
        0
    }

    fn crown(&mut self, d: i32) -> u8 {
        // turning the crown rolls too: the primary input on the watch
        if d != 0 { self.touch(0, 0, true) } else { 0 }
    }

    fn score(&self) -> u32 {
        0
    }

    fn draw<S: Surface>(&mut self, s: &mut S, full: bool) {
        if full || self.redraw {
            clear(s);
            self.redraw = false;
        } else {
            s.rect(C - 190, 90, 380, 270, BG);
        }
        for i in 0..2 {
            die(s, CX[i], CY + DY[i], self.face[i], self.tilt[i]);
        }
        if self.left == 0 {
            let mut buf = [0u8; 11];
            let t = cmf_wp2_ui::text::int((self.face[0] + self.face[1]) as i32, &mut buf);
            txt(s, C, 286, t, 7, 5, WHITE);
        }
        txt_adv(s, C, 366, "TAP TO ROLL", 2, 1, 12, GREY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_ends_on_valid_faces_and_tilts() {
        let mut g = Dice::new(2, 0);
        g.touch(0, 0, true);
        let mut done = false;
        for _ in 0..20 {
            if g.tick() & EV_DONE != 0 {
                done = true;
            }
            assert!((1..=6).contains(&g.face[0]) && (1..=6).contains(&g.face[1]));
            assert!(g.tilt[0].abs() <= 4000);
        }
        assert!(done && !g.running());
    }

    #[test]
    fn every_face_shows_up() {
        let mut g = Dice::new(9, 0);
        let mut seen = [false; 7];
        for _ in 0..200 {
            g.shuffle();
            seen[g.face[0] as usize] = true;
        }
        assert!(seen[1..].iter().all(|v| *v));
    }
}

#[cfg(test)]
impl Dice {
    pub fn set_ref(&mut self, face: [u8; 2], tilt: [i32; 2]) {
        self.face = face;
        self.tilt = tilt;
        self.redraw = true;
    }
}
