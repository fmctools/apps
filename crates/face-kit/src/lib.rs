//! A dial composed row by row: every pixel is worked out in a line buffer and written once, so layers over a changing
//! background (a theme that fades, digits that roll) never flicker. Shapes take 1/16 px, text comes from
//! `bake-type` next to this crate.
#![cfg_attr(not(test), no_std)]
use cmf_wp2_app::Api;
use cmf_wp2_ui::motion::{Q14, cos, isqrt, sin};
use cmf_wp2_ui::{C, ONE, Rgb, SIZE};

const W: usize = SIZE as usize;
const LINES: usize = 8;

/// One row of the dial being composed.
pub struct Row<'a> {
    pub y: i32,
    px: &'a mut [Rgb; W],
    lo: i32,
    hi: i32,
}

/// Composes the rows y0..y1 over `bg` and puts them on the screen (without `show`). App thread only.
pub fn paint(api: &Api, y0: i32, y1: i32, bg: Rgb, mut layers: impl FnMut(&mut Row)) {
    // statics: the fast copy (Api::pixels) takes pixels of the app's own image, and the stack is 8 KiB
    static mut LINE: [Rgb; W] = [Rgb(0, 0, 0); W];
    static mut OUT: [u16; W * LINES] = [0; W * LINES];
    let (line, out) = unsafe { (&mut *core::ptr::addr_of_mut!(LINE), &mut *core::ptr::addr_of_mut!(OUT)) };
    let (y0, y1) = (y0.max(0), y1.min(SIZE));
    let mut y = y0;
    line.fill(bg);
    while y < y1 {
        let n = (LINES as i32).min(y1 - y);
        out.fill(bg.rgb565());
        for i in 0..n {
            let mut row = Row { y: y + i, px: &mut *line, lo: SIZE, hi: 0 };
            layers(&mut row);
            let (lo, hi) = (row.lo, row.hi);
            for x in lo..hi {
                out[i as usize * W + x as usize] = line[x as usize].rgb565();
                line[x as usize] = bg;
            }
        }
        api.pixels(&out[..n as usize * W], 0, y as i16, SIZE as u16, n as u16);
        y += n;
    }
}

impl Row<'_> {
    /// `c` over the pixel at `x`, `k` of [`ONE`] of it.
    pub fn mix(&mut self, x: i32, c: Rgb, k: i32) {
        if k > 0 && (0..SIZE).contains(&x) {
            let p = &mut self.px[x as usize];
            *p = if k >= ONE { c } else { p.mix(c, k) };
            (self.lo, self.hi) = (self.lo.min(x), self.hi.max(x + 1));
        }
    }

    /// A rectangle in whole pixels.
    pub fn bar(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb, k: i32) {
        if (y..y + h).contains(&self.y) {
            (x..x + w).for_each(|x| self.mix(x, c, k));
        }
    }

    /// Pixels at a distance from (cx, cy) under `r1`, with their distance.
    fn around(&mut self, cx: i32, cy: i32, r0: i32, r1: i32, mut f: impl FnMut(&mut Self, i32, i32, i32, i32)) {
        let dy = 16 * self.y - cy;
        if dy.abs() >= r1 {
            return;
        }
        let out = isqrt(r1 * r1 - dy * dy) / 16 + 1;
        let hole = if r0 > dy.abs() { isqrt(r0 * r0 - dy * dy) / 16 - 1 } else { -1 };
        for x in (cx / 16 - out).max(0)..=(cx / 16 + out + 1).min(SIZE - 1) {
            let dx = 16 * x - cx;
            if dx.abs() / 16 >= hole {
                f(self, x, dx, dy, isqrt(dx * dx + dy * dy));
            }
        }
    }

    pub fn disc(&mut self, cx: i32, cy: i32, r: i32, c: Rgb, k: i32) {
        self.around(cx, cy, 0, r + 8, |s, x, _, _, d| s.mix(x, c, cover(r + 8 - d) * k / ONE));
    }

    /// The disc without the part another disc of the same size, moved by (mx, my), covers.
    #[allow(clippy::too_many_arguments)]
    pub fn crescent(&mut self, cx: i32, cy: i32, r: i32, mx: i32, my: i32, c: Rgb, k: i32) {
        self.around(cx, cy, 0, r + 8, |s, x, dx, dy, d| {
            let bite = cover(r + 8 - isqrt((dx - mx).pow(2) + (dy - my).pow(2)));
            s.mix(x, c, cover(r + 8 - d) * (ONE - bite) / ONE * k / ONE);
        });
    }

    /// A ring segment `w` wide around (cx, cy), clockwise from `start` over `sweep` (at most half a turn), butt ends.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: i32, cy: i32, r: i32, w: i32, start: u16, sweep: u16, c: Rgb, k: i32) {
        let (a, b) = (start, start.wrapping_add(sweep));
        let (a, b) = ((cos(a), sin(a)), (cos(b), sin(b)));
        self.around(cx, cy, r - w / 2 - 24, r + w / 2 + 8, |s, x, dx, dy, d| {
            let past = |(ux, uy): (i32, i32)| (ux * (dy / 2) - uy * (dx / 2)) / (Q14 / 2);
            let side = cover(past(a) + 8).min(cover(8 - past(b)));
            s.mix(x, c, cover(w / 2 + 8 - (d - r).abs()).min(side) * k / ONE);
        });
    }

    /// A round-capped stroke `w` wide.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, w: i32, c: Rgb, k: i32) {
        let (edge, py) = (w / 2 + 8, 16 * self.y);
        if py < y0.min(y1) - edge || py > y0.max(y1) + edge {
            return;
        }
        let len = isqrt((x1 - x0).pow(2) + (y1 - y0).pow(2)).max(1);
        let (ux, uy) = ((x1 - x0) * Q14 / len, (y1 - y0) * Q14 / len);
        for x in (x0.min(x1) - edge) / 16..=(x0.max(x1) + edge) / 16 + 1 {
            let (dx, dy) = (16 * x - x0, py - y0);
            let along = ((dx * ux + dy * uy) >> 14).clamp(0, len);
            let (ex, ey) = (dx - (along * ux >> 14), dy - (along * uy >> 14));
            self.mix(x, c, cover(edge - isqrt(ex * ex + ey * ey)) * k / ONE);
        }
    }

    /// A big digit with its origin at (x, base), only between the rows of `clip`.
    #[allow(clippy::too_many_arguments)]
    pub fn digit(&mut self, t: &Digits, d: u8, x: i32, base: i32, clip: (i32, i32), c: Rgb, k: i32) {
        let g = &t.glyphs[usize::from(d % 10)];
        let r = self.y - base - i32::from(g.y);
        if r < 0 || r >= i32::from(g.h) || self.y < clip.0 || self.y >= clip.1 {
            return;
        }
        let at = usize::from(g.rows) + r as usize;
        let mut x = x + i32::from(g.x);
        for run in &t.runs[usize::from(t.rows[at])..usize::from(t.rows[at + 1])] {
            let n = i32::from(run & 15) + 1;
            let v = i32::from(run >> 4) * ONE / 15 * k / ONE;
            let v = if run >> 4 == 15 { k } else { v };
            (x..x + n).for_each(|x| self.mix(x, c, v));
            x += n;
        }
    }

    /// Placed letters moved down by `down` px, only between the rows of `clip`.
    pub fn letters(&mut self, t: &Labels, text: &[Placed], down: i32, clip: (i32, i32), c: Rgb, k: i32) {
        if self.y < clip.0 || self.y >= clip.1 {
            return;
        }
        for p in text {
            let g = &t.glyphs[usize::from(p.glyph)];
            let dy = 16 * (self.y - down) - p.y;
            if dy.abs() > p.reach {
                continue;
            }
            // a quarter of a pixel each way: four samples a pixel, in the letter's own frame
            for x in (p.x - p.reach) / 16..=(p.x + p.reach) / 16 {
                let dx = 16 * x - p.x;
                let mut sum = 0;
                for (ox, oy) in [(-4, -4), (4, -4), (-4, 4), (4, 4)] {
                    let (dx, dy) = (dx + ox, dy + oy);
                    let u = ((dx * p.ux + dy * p.uy) >> 14) * p.inv / 256 + 8 * i32::from(g.adv);
                    let v = ((dy * p.ux - dx * p.uy) >> 14) * p.inv / 256 - 8 * t.cap;
                    sum += g.at(t, (u >> 4) - i32::from(g.x), (v >> 4) - i32::from(g.y));
                }
                self.mix(x, c, sum * ONE / 60 * k / ONE);
            }
        }
    }
}

fn cover(v: i32) -> i32 {
    v.clamp(0, 16) * (ONE / 16)
}

/// Big digits, run-length coded by row.
pub struct Digits {
    pub glyphs: &'static [Digit],
    pub rows: &'static [u16],
    pub runs: &'static [u8],
}
pub struct Digit {
    pub rows: u16,
    pub w: u8,
    pub h: u8,
    pub x: i8,
    pub y: i16,
    pub adv: u8,
}

/// Capitals and figures, 4 bits a pixel, `cap` px high; drawn at any size and angle.
pub struct Labels {
    pub cap: i32,
    pub glyphs: &'static [Label],
    pub px: &'static [u8],
}
pub struct Label {
    pub code: u8,
    pub at: u16,
    pub w: u8,
    pub h: u8,
    pub x: i8,
    pub y: i8,
    pub adv: u8,
}

impl Label {
    fn at(&self, t: &Labels, x: i32, y: i32) -> i32 {
        let (w, h) = (i32::from(self.w), i32::from(self.h));
        if x < 0 || y < 0 || x >= w || y >= h {
            return 0;
        }
        let i = usize::from(self.at) + (y * ((w + 1) / 2) + x / 2) as usize;
        i32::from(t.px[i] >> (4 * (x & 1)) & 15)
    }
}

/// A letter on the dial: its middle (1/16 px, at half the height of a capital) and the way its line runs (Q14).
#[derive(Clone, Copy, Default)]
pub struct Placed {
    glyph: u8,
    x: i32,
    y: i32,
    ux: i32,
    uy: i32,
    inv: i32,
    reach: i32,
}

/// Where a line of text runs.
#[derive(Clone, Copy)]
pub enum Along {
    /// centred on this point (px)
    Middle(i32, i32),
    /// clockwise round the dial's centre: radius, the angle of its middle; letters stand away from the centre
    Over(i32, u16),
    /// the other way round, for the lower half: letters stand towards the centre
    Under(i32, u16),
}

/// Places `text` (other characters than the baked ones are spaces) with capitals `cap` px high and `track` 1/16 px between
/// letters. Returns the letters.
pub fn place<'a, const N: usize>(t: &Labels, text: &[&str], cap: i32, track: i32, way: Along, out: &'a mut [Placed; N]) -> &'a [Placed] {
    let chars = || text.iter().flat_map(|s| s.bytes());
    let find = |c: u8| t.glyphs.iter().position(|g| g.code == c);
    let adv = |c: u8| find(c).map_or(t.cap * 5, |i| 16 * i32::from(t.glyphs[i].adv)) * cap / t.cap + track;
    let mut at = -(chars().map(adv).sum::<i32>() - track) / 2;
    let mut n = 0;
    for c in chars() {
        let mid = at + (adv(c) - track) / 2;
        at += adv(c);
        let Some(i) = find(c).filter(|_| n < N) else { continue };
        // 65536 / 2π turns of a radian
        let turn = |r: i32| (mid * 10430 / (16 * r)) as i16 as u16;
        let ring = |r: i32, a: u16| (16 * C + (16 * r * cos(a) >> 14), 16 * C + (16 * r * sin(a) >> 14));
        let ((x, y), ux, uy) = match way {
            Along::Middle(x, y) => ((16 * x + mid, 16 * y), Q14, 0),
            Along::Over(r, a) => {
                let a = a.wrapping_add(turn(r));
                (ring(r, a), -sin(a), cos(a))
            }
            Along::Under(r, a) => {
                let a = a.wrapping_sub(turn(r));
                (ring(r, a), sin(a), -cos(a))
            }
        };
        let g = &t.glyphs[i];
        let reach = (i32::from(g.w.max(g.adv)) + i32::from(g.h)) * 16 * cap / t.cap * 3 / 4;
        out[n] = Placed { glyph: i as u8, x, y, ux, uy, inv: 256 * t.cap / cap, reach };
        n += 1;
    }
    &out[..n]
}

/// `app_features!` flag of an app that can be the watch face (stub 27) and the event for its always-on frame, `delta` 1 at
/// screen-off and 0 at wake.
// ponytail: cmf-watch-sdk has both from ca1811a on; use its own once WP2_APPS_REV is past that
pub const FACE: u8 = 4;
pub const AOD: u8 = 14;

/// The way a changed digit rolls in figOS: a critically damped spring of stiffness 260, 0 to [`ONE`] in [`ROLL_MS`].
pub const ROLL_MS: u32 = 520;
pub fn roll(ms: u32) -> i32 {
    // 1 - (1 + wt)e^-wt, w = √260, every 40 ms
    const P: [i16; 14] = [0, 140, 378, 590, 746, 852, 920, 962, 988, 1003, 1012, 1017, 1020, 1024];
    let i = (ms / 40) as usize;
    if i >= P.len() - 1 {
        return ONE;
    }
    let (a, b) = (i32::from(P[i]), i32::from(P[i + 1]));
    a + (b - a) * (ms % 40) as i32 / 40
}

/// Two digits, `now` rolled in over `old` by `p` ([`roll`]): a digit that changed goes up and out as the new one comes up
/// from below, the other stays. `x` is the pair's left edge, `step` the way to the second digit, `rise` how far they go.
#[allow(clippy::too_many_arguments)]
pub fn rolled(s: &mut Row, t: &Digits, old: u8, now: u8, p: i32, x: i32, base: i32, step: i32, rise: i32, c: Rgb) {
    let clip = (base + t.glyphs.iter().map(|g| i32::from(g.y)).min().unwrap_or(0) - 4, base + 5);
    for (i, (o, n)) in [(old / 10, now / 10), (old % 10, now % 10)].into_iter().enumerate() {
        // centred in its half: the digits have different widths
        let left = |d: u8| x + step * i as i32 + (step - i32::from(t.glyphs[usize::from(d % 10)].adv)) / 2;
        if o == n || p >= ONE {
            s.digit(t, n, left(n), base, clip, c, ONE);
        } else {
            s.digit(t, o, left(o), base - p * rise / ONE, clip, c, (ONE - p * 8 / 5).clamp(0, ONE));
            s.digit(t, n, left(n), base + (ONE - p) * rise / ONE, clip, c, (p * 7 / 5 - ONE / 5).clamp(0, ONE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_runs_from_0_to_one() {
        assert_eq!((roll(0), roll(ROLL_MS), roll(9999)), (0, ONE, ONE));
        assert!((1..ROLL_MS).all(|t| roll(t) >= roll(t - 1)));
    }

    #[test]
    fn shapes_cover_their_pixels() {
        let mut px = [Rgb(0, 0, 0); W];
        let on = Rgb(255, 255, 255);
        let mut row = Row { y: 100, px: &mut px, lo: SIZE, hi: 0 };
        row.disc(1600, 1600, 160, on, ONE);
        assert_eq!((row.lo, row.hi), (90, 111));
        assert_eq!((px[100], px[92], px[80]), (on, on, Rgb(0, 0, 0)));
        // the upper half of a ring round the centre: nothing below it
        let mut row = Row { y: C + 40, px: &mut px, lo: SIZE, hi: 0 };
        row.arc(16 * C, 16 * C, 1600, 32, 32768, 32767, on, ONE);
        assert_eq!((row.lo, row.hi), (SIZE, 0));
        let mut row = Row { y: C - 60, px: &mut px, lo: SIZE, hi: 0 };
        row.arc(16 * C, 16 * C, 1600, 32, 32768, 32767, on, ONE);
        assert!(row.lo <= C - 80 && row.hi >= C + 80);
    }
}
