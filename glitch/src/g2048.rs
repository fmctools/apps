// 2048 on a round screen: a 4x4 board inscribed in the circle. Swipe (or turn the crown for up/down) to slide.
// Tile numbers are dot-matrix. Grey tiles for low numbers, red from 256.

use crate::gfx::*;
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::draw::rrect;
use cmf_wp2_ui::text::int;
use cmf_wp2_ui::Surface;

const T: i32 = 66;
const GAP: i32 = 10;
const X0: i32 = C - (4 * T + 3 * GAP) / 2;
const Y0: i32 = 100;

const GREYB: u16 = cmf_wp2_ui::color::rgb565(120, 120, 126);

pub struct G2048 {
    pub b: [u8; 16], // exponents, 0 = empty
    pub score: u32,
    best: u32,
    rng: Rng,
    pub over: bool,
    tx: i32,
    ty: i32,
    redraw: bool,
    lock: bool,
}

fn idx(dir: usize, i: usize, j: usize) -> usize {
    match dir {
        0 => i * 4 + j,
        1 => i * 4 + 3 - j,
        2 => j * 4 + i,
        _ => (3 - j) * 4 + i,
    }
}

impl G2048 {
    fn spawn(&mut self) {
        let mut n = 0;
        for v in self.b.iter() {
            if *v == 0 {
                n += 1;
            }
        }
        if n == 0 {
            return;
        }
        let mut k = self.rng.below(n);
        let e = if self.rng.below(10) == 0 { 2 } else { 1 };
        for v in self.b.iter_mut() {
            if *v == 0 {
                if k == 0 {
                    *v = e;
                    return;
                }
                k -= 1;
            }
        }
    }

    /// 0 left, 1 right, 2 up, 3 down. Returns whether anything moved.
    pub fn slide(&mut self, dir: usize) -> bool {
        let mut moved = false;
        for i in 0..4 {
            let mut out = [0u8; 4];
            let mut merged = [false; 4];
            let mut n = 0;
            for j in 0..4 {
                let v = self.b[idx(dir, i, j)];
                if v == 0 {
                    continue;
                }
                if n > 0 && out[n - 1] == v && !merged[n - 1] {
                    out[n - 1] += 1;
                    merged[n - 1] = true;
                    self.score += 1 << out[n - 1];
                } else {
                    out[n] = v;
                    n += 1;
                }
            }
            for j in 0..4 {
                let k = idx(dir, i, j);
                if self.b[k] != out[j] {
                    moved = true;
                }
                self.b[k] = out[j];
            }
        }
        moved
    }

    pub fn stuck(&self) -> bool {
        for i in 0..16 {
            if self.b[i] == 0 {
                return false;
            }
            if i % 4 < 3 && self.b[i] == self.b[i + 1] {
                return false;
            }
            if i < 12 && self.b[i] == self.b[i + 4] {
                return false;
            }
        }
        true
    }

    fn mv(&mut self, dir: usize) -> u8 {
        if self.over || !self.slide(dir) {
            return 0;
        }
        self.spawn();
        self.redraw = true;
        if self.stuck() {
            self.over = true;
            self.lock = true;
            return EV_DONE | EV_DIRTY;
        }
        EV_TICK | EV_DIRTY
    }

    fn fresh(&mut self) {
        self.b = [0; 16];
        self.score = 0;
        self.over = false;
        self.spawn();
        self.spawn();
        self.redraw = true;
    }
}

fn tile_colour(e: u8) -> (Rgb, Rgb) {
    let white = Rgb(241, 240, 246);
    match e {
        0 => (Rgb(47, 48, 53), white),
        1 => (Rgb(81, 82, 87), white),
        2 => (Rgb(93, 94, 99), white),
        3 => (Rgb(108, 107, 113), white),
        4 => (Rgb(116, 117, 122), white),
        5 => (Rgb(124, 125, 130), white),
        6 => (Rgb(132, 133, 138), white),
        7 => (Rgb(142, 142, 148), white),
        8 | 9 => (Rgb(226, 32, 38), white),
        _ => (Rgb(255, 72, 64), white),
    }
}

impl Game for G2048 {
    fn new(seed: u32, best: u32) -> Self {
        let mut g = G2048 { b: [0; 16], score: 0, best, rng: Rng::new(seed), over: false, tx: 0, ty: 0, redraw: true, lock: false };
        g.fresh();
        g
    }

    fn period(&self) -> u32 {
        100
    }

    fn running(&self) -> bool {
        false
    }

    fn tick(&mut self) -> u8 {
        0
    }

    fn touch(&mut self, x: i32, y: i32, down: bool) -> u8 {
        if down {
            self.tx = x;
            self.ty = y;
            return 0;
        }
        let (dx, dy) = (x - self.tx, y - self.ty);
        if self.over {
            self.fresh();
            return EV_DIRTY;
        }
        if dx.abs().max(dy.abs()) < 30 {
            return 0;
        }
        let dir = if dx.abs() > dy.abs() {
            if dx < 0 { 0 } else { 1 }
        } else if dy < 0 {
            2
        } else {
            3
        };
        self.mv(dir)
    }

    fn crown(&mut self, d: i32) -> u8 {
        self.mv(if d < 0 { 2 } else { 3 })
    }

    fn score(&self) -> u32 {
        self.score
    }

    fn draw<S: Surface>(&mut self, s: &mut S, full: bool) {
        if full {
            clear(s);
        }
        self.redraw = false;
        for i in 0..16 {
            let (x, y) = (X0 + (i as i32 % 4) * (T + GAP), Y0 + (i as i32 / 4) * (T + GAP));
            let e = self.b[i];
            let (bg, fg) = tile_colour(e);
            rrect(s, x, y, T, T, 15, bg, BGC);
            if e > 0 {
                let mut buf = [0u8; 11];
                let t = int(1 << e, &mut buf);
                let n = t.len() as i32;
                let c = cmf_wp2_ui::color::rgb565(fg.0, fg.1, fg.2);
                // one digit height for every tile, as in the widget; 5 columns of 3 px per digit
                let adv = if n >= 4 { 14 } else { 15 };
                txt_adv(s, x + T / 2, y + T / 2 - 11, t, 3, 2, adv, c);
            }
        }
        // score top-left, BEST top-right, in dots (opaque: replaces the old number without a clear)
        let mut b1 = [0u8; 11];
        let mut b2 = [0u8; 11];
        let sc = int(self.score as i32, &mut b1);
        let bt = int(self.best.max(self.score) as i32, &mut b2);
        s.rect(C - 150, 56, 300, 30, BG);
        txt_at(s, C - 140, 62, sc, 3, 2, WHITE);
        let w = (bt.len() as i32 + 5) * 16;
        txt_at(s, C + 140 - w, 66, "BEST", 2, 1, GREYB);
        txt_at(s, C + 140 - bt.len() as i32 * 16, 66, bt, 2, 1, GREYB);
        if self.over {
            s.rect(C - 120, C - 34, 240, 68, BG);
            txt(s, C, C - 24, "GAME OVER", 3, 2, RED);
            txt(s, C, C + 8, "TAP TO RETRY", 2, 2, GREY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(b: [u8; 16]) -> G2048 {
        let mut g = G2048::new(1, 0);
        g.b = b;
        g.score = 0;
        g
    }

    #[test]
    fn merges_once_per_move_and_scores() {
        let mut g = with([1, 1, 1, 1, 0, 0, 0, 0, 2, 0, 2, 0, 0, 0, 0, 0]);
        assert!(g.slide(0));
        assert_eq!(&g.b[..4], &[2, 2, 0, 0]);
        assert_eq!(&g.b[8..12], &[3, 0, 0, 0]);
        assert_eq!(g.score, 4 + 4 + 8);
    }

    #[test]
    fn every_direction_and_no_op() {
        let mut g = with([1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(g.slide(1));
        assert_eq!(&g.b[..4], &[0, 0, 0, 2]);
        assert!(!g.slide(1));
        let mut g = with([1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(g.slide(2));
        assert_eq!(g.b[0], 2);
        let mut g = with([1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        assert!(g.slide(3));
        assert_eq!(g.b[12], 2);
    }

    #[test]
    fn detects_stuck() {
        let g = with([1, 2, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1]);
        assert!(g.stuck());
        let g = with([1, 1, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1]);
        assert!(!g.stuck());
    }

    #[test]
    fn swipe_moves_and_spawns() {
        let mut g = with([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        g.touch(200, 200, true);
        let ev = g.touch(320, 205, false);
        assert!(ev & EV_DIRTY != 0);
        assert_eq!(g.b[3], 1);
        assert_eq!(g.b.iter().filter(|v| **v > 0).count(), 2);
    }
}

#[cfg(test)]
impl G2048 {
    /// Test hook: the board of the reference screenshot.
    pub fn set_ref(&mut self, b: [u8; 16], score: u32, best: u32) {
        self.b = b;
        self.score = score;
        self.best = best;
        self.redraw = true;
    }
}
