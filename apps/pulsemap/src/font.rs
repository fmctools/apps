//! Antialiased 4-bit glyph rendering and sub-pixel antialiased polygon filling.
//! Every pixel run merges adjacent same-coverage pixels into one `Surface::rect` call.

use cmf_wp2_ui::color::blend565;
use cmf_wp2_ui::{ONE, Surface};

pub struct Glyph {
    pub c: char,
    pub adv: u8,
    /// Ink bounding box offset from pen position on baseline.
    pub x: i8,
    pub y: i8,
    pub w: u8,
    pub h: u8,
    /// Byte offset into 4-bit packed coverage bitmap (two pixels per byte, high nibble first).
    pub off: u16,
}

pub struct Font {
    #[allow(dead_code)]
    pub ascent: i32,
    #[allow(dead_code)]
    pub descent: i32,
    /// Height of capital 'H' above baseline.
    pub cap: i32,
    pub glyphs: &'static [Glyph],
    pub bits: &'static [u8],
}

impl Font {
    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        self.glyphs.iter().find(|g| g.c == c)
    }

    pub fn covers(&self, s: &str) -> bool {
        s.chars().all(|c| self.glyph(c).is_some())
    }

    pub fn width(&self, s: &str) -> i32 {
        s.chars().map(|c| self.glyph(c).map_or(0, |g| g.adv as i32)).sum()
    }

    /// Draws `s` with baseline at `y` starting at `x`, blending 4-bit coverage from `bg` to `fg`.
    pub fn draw(&self, sf: &mut impl Surface, x: i32, y: i32, s: &str, fg: u16, bg: u16) -> i32 {
        let mut ramp = [0u16; 16];
        for (a, slot) in ramp.iter_mut().enumerate() {
            *slot = blend565(bg, fg, a as i32 * ONE / 15);
        }
        let mut pen = x;
        for ch in s.chars() {
            let Some(g) = self.glyph(ch) else { continue };
            let (gx, gy, w) = (pen + g.x as i32, y + g.y as i32, g.w as usize);
            let at = |idx: usize| -> u8 {
                let b = self.bits[g.off as usize + idx / 2];
                if idx.is_multiple_of(2) { b >> 4 } else { b & 0x0F }
            };
            for row in 0..g.h as usize {
                let base = row * w;
                let mut col = 0;
                while col < w {
                    let a = at(base + col);
                    let start = col;
                    while col < w && at(base + col) == a {
                        col += 1;
                    }
                    if a != 0 {
                        sf.rect(gx + start as i32, gy + row as i32, (col - start) as i32, 1, ramp[a as usize]);
                    }
                }
            }
            pen += g.adv as i32;
        }
        pen
    }

    /// Truncates `s` on a UTF-8 char boundary so it fits inside `max_w` px (reserving ellipsis if cut).
    pub fn fit<'a>(&self, s: &'a str, max_w: i32) -> (&'a str, bool) {
        if self.width(s) <= max_w {
            return (s, false);
        }
        let ell = self.glyph('…').map_or(0, |g| g.adv as i32);
        let limit = (max_w - ell).max(0);
        let mut w = 0;
        for (i, ch) in s.char_indices() {
            w += self.glyph(ch).map_or(0, |g| g.adv as i32);
            if w > limit {
                return (s[..i].trim_end(), true);
            }
        }
        (s, false)
    }

    /// Draws `s` left-aligned at `x`, clipped with '…' to at most `max_w` px.
    pub fn draw_fitted(&self, sf: &mut impl Surface, x: i32, y: i32, s: &str, max_w: i32, fg: u16, bg: u16) {
        let (head, cut) = self.fit(s, max_w);
        let end = self.draw(sf, x, y, head, fg, bg);
        if cut {
            self.draw(sf, end, y, "…", fg, bg);
        }
    }

    /// Draws `s` centred at `cx`, clipped with '…' to at most `max_w` px.
    pub fn centre(&self, sf: &mut impl Surface, cx: i32, y: i32, s: &str, max_w: i32, fg: u16, bg: u16) {
        let (head, cut) = self.fit(s, max_w);
        let w = self.width(head) + if cut { self.width("…") } else { 0 };
        let end = self.draw(sf, cx - w / 2, y, head, fg, bg);
        if cut {
            self.draw(sf, end, y, "…", fg, bg);
        }
    }
}

/// Fills an even-odd polygon (up to 8 vertices, coordinates in whole pixels) with 4× vertical sub-row AA.
#[allow(dead_code)]
pub fn poly(sf: &mut impl Surface, pts: &[(i32, i32)], bg: u16, paint: impl Fn(i32) -> u16) {
    if pts.len() < 3 || pts.len() > 8 {
        return;
    }
    let mut hp = [(0i32, 0i32); 8];
    for (dst, p) in hp.iter_mut().zip(pts) {
        *dst = (p.0 * 2, p.1 * 2);
    }
    poly_half(sf, &hp[..pts.len()], bg, paint);
}

/// Fills an even-odd polygon whose vertex coords are in half-pixels (2 = 1 px), 4× vertical sub-row AA.
/// `paint(x_px)` selects the fill colour per pixel column for crisp two-tone 3D arrows/chevrons.
pub fn poly_half(sf: &mut impl Surface, pts: &[(i32, i32)], bg: u16, paint: impl Fn(i32) -> u16) {
    const SUB: i32 = 4;
    let n = pts.len();
    if n < 3 || n > 8 {
        return;
    }
    let (mut min_y, mut max_y) = (pts[0].1, pts[0].1);
    for p in &pts[1..] {
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    }
    let y0 = (min_y - 1) >> 1;
    let y1 = (max_y + 2) >> 1;

    for y in y0..=y1 {
        let mut xs = [0i32; 8];
        let mut cov_x0 = i32::MAX;
        let mut cov_x1 = i32::MIN;
        let mut sub_xs = [[0i32; 8]; SUB as usize];
        let mut sub_n = [0usize; SUB as usize];

        for s in 0..SUB as usize {
            // Sample center in half-pixel coordinates: row y covers [2y, 2y+2].
            let sy = y * 2 * SUB + s as i32 * 2 + 1;
            let mut cnt = 0usize;
            for i in 0..n {
                let a = (pts[i].0 * SUB, pts[i].1 * SUB);
                let b = (pts[(i + 1) % n].0 * SUB, pts[(i + 1) % n].1 * SUB);
                let (lo, hi) = if a.1 <= b.1 { (a, b) } else { (b, a) };
                if sy >= lo.1 && sy < hi.1 && cnt < xs.len() {
                    let x_sub = lo.0 as i64 + (hi.0 - lo.0) as i64 * (sy - lo.1) as i64 / (hi.1 - lo.1) as i64;
                    xs[cnt] = x_sub as i32;
                    cnt += 1;
                }
            }
            xs[..cnt].sort_unstable();
            sub_xs[s] = xs;
            sub_n[s] = cnt;
            if cnt >= 2 {
                cov_x0 = cov_x0.min(xs[0] / (2 * SUB));
                cov_x1 = cov_x1.max((xs[cnt - 1] + 2 * SUB - 1) / (2 * SUB));
            }
        }
        if cov_x0 > cov_x1 {
            continue;
        }
        let mut run_x = cov_x0;
        let mut run_len = 0i32;
        let mut run_c = 0u16;
        for px in cov_x0..=cov_x1 {
            // Evaluate 4x4 sub-pixel box coverage (0..=16) for silky diagonal edges.
            let mut hits = 0i32;
            let x_left = px * 2 * SUB;
            for s in 0..SUB as usize {
                let cnt = sub_n[s];
                let xs = &sub_xs[s];
                let mut i = 0;
                while i + 1 < cnt {
                    let a = xs[i].max(x_left);
                    let b = xs[i + 1].min(x_left + 2 * SUB);
                    if b > a {
                        hits += b - a;
                    }
                    i += 2;
                }
            }
            let max_hits = 2 * SUB * SUB; // 32
            if hits > 0 {
                let fg = paint(px);
                let c = if hits >= max_hits { fg } else { blend565(bg, fg, hits * ONE / max_hits) };
                if run_len > 0 && px == run_x + run_len && c == run_c {
                    run_len += 1;
                } else {
                    if run_len > 0 {
                        sf.rect(run_x, y, run_len, 1, run_c);
                    }
                    run_x = px;
                    run_len = 1;
                    run_c = c;
                }
            }
        }
        if run_len > 0 {
            sf.rect(run_x, y, run_len, 1, run_c);
        }
    }
}
