//! Antialiased 4-bit RLE/packed glyph rendering, fast bitmask text halos, and sub-pixel polygon filling.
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
    /// Byte offset into `Font::bits`.
    pub off: u16,
}

pub struct Font {
    #[allow(dead_code)]
    pub ascent: i32,
    #[allow(dead_code)]
    pub descent: i32,
    /// Height of capital 'H' above baseline.
    pub cap: i32,
    /// `true`: 1 byte per run (`coverage << 4 | (len - 1)`, never crossing a row).
    /// `false`: packed 4-bit coverage, two pixels per byte.
    pub rle: bool,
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

    #[inline]
    fn runs(&self, g: &Glyph, mut f: impl FnMut(usize, usize, usize, u8)) {
        let w = g.w as usize;
        if w == 0 || g.h == 0 {
            return;
        }
        let mut at = g.off as usize;
        for row in 0..g.h as usize {
            let mut col = 0;
            let mut open_s = 0usize;
            let mut open_l = 0usize;
            let mut open_a = 0u8;
            while col < w {
                let (a, n) = if self.rle {
                    let b = self.bits[at];
                    at += 1;
                    (b >> 4, (b & 15) as usize + 1)
                } else {
                    let i = row * w + col;
                    let b = self.bits[g.off as usize + i / 2];
                    (if i.is_multiple_of(2) { b >> 4 } else { b & 15 }, 1)
                };
                let n = n.min(w - col);
                if open_l > 0 && open_a == a {
                    open_l += n;
                } else {
                    if open_l > 0 && open_a != 0 {
                        f(row, open_s, open_l, open_a);
                    }
                    open_s = col;
                    open_l = n;
                    open_a = a;
                }
                col += n;
            }
            if open_l > 0 && open_a != 0 {
                f(row, open_s, open_l, open_a);
            }
        }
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
            let (gx, gy) = (pen + g.x as i32, y + g.y as i32);
            self.runs(g, |row, start, len, a| {
                sf.rect(gx + start as i32, gy + row as i32, len as i32, 1, ramp[a as usize]);
            });
            pen += g.adv as i32;
        }
        pen
    }

    /// Fast solid outline `r` px (≤ 4) around glyph ink using row bitmasks, clipped to `[by0, by1)`.
    #[allow(clippy::too_many_arguments)]
    pub fn halo_band(&self, sf: &mut impl Surface, x: i32, y: i32, s: &str, r: i32, bg: u16, by0: i32, by1: i32) {
        const ROWS: usize = 68;
        let r = r.clamp(0, 4);
        if r == 0 {
            return;
        }
        let mut pen = x;
        for ch in s.chars() {
            let Some(g) = self.glyph(ch) else { continue };
            let (w, h) = (g.w as i32, g.h as i32);
            let (gx, gy) = (pen + g.x as i32 - r, y + g.y as i32 - r);
            pen += g.adv as i32;
            let n = (h + 2 * r) as usize;
            if w == 0 || w + 2 * r > 64 || n > ROWS || gy + n as i32 <= by0 || gy >= by1 {
                continue;
            }
            let mut ink = [0u64; ROWS];
            self.runs(g, |row, start, len, a| {
                if a >= 4 {
                    let run = if len >= 64 { u64::MAX } else { (1u64 << len) - 1 };
                    ink[row + r as usize] |= run << (start as i32 + r);
                }
            });
            let oy0 = (by0 - gy).max(0) as usize;
            let oy1 = (by1 - gy).min(n as i32) as usize;
            for oy in oy0..oy1 {
                let mut out = 0u64;
                for dy in -r..=r {
                    let sy = oy as i32 + dy;
                    if sy < 0 || sy >= n as i32 {
                        continue;
                    }
                    let m = ink[sy as usize];
                    if m == 0 {
                        continue;
                    }
                    let reach = if dy.abs() == r && r >= 2 { r - 1 } else { r };
                    let mut row_m = m;
                    for dx in 1..=reach {
                        row_m |= (m << dx) | (m >> dx);
                    }
                    out |= row_m;
                }
                while out != 0 {
                    let start = out.trailing_zeros();
                    let shifted = out >> start;
                    let len = shifted.trailing_ones();
                    sf.rect(gx + start as i32, gy + oy as i32, len as i32, 1, bg);
                    out = if start + len >= 64 { 0 } else { out & !(((1u64 << len) - 1) << start) };
                }
            }
        }
    }

    /// Draws haloed text over live map pixels inside band `[by0, by1)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_halo(&self, sf: &mut impl Surface, x: i32, y: i32, s: &str, r: i32, fg: u16, halo: u16, by0: i32, by1: i32) -> i32 {
        self.halo_band(sf, x, y, s, r, halo, by0, by1);
        self.draw(sf, x, y, s, fg, halo)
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

    /// Draws `s` centred at `cx`, clipped with '…' to at most `max_w` px.
    pub fn centre(&self, sf: &mut impl Surface, cx: i32, y: i32, s: &str, max_w: i32, fg: u16, bg: u16) {
        let (head, cut) = self.fit(s, max_w);
        let w = self.width(head) + if cut { self.width("…") } else { 0 };
        let end = self.draw(sf, cx - w / 2, y, head, fg, bg);
        if cut {
            self.draw(sf, end, y, "…", fg, bg);
        }
    }

    /// Draws haloed `s` centred at `cx` inside `[by0, by1)`, clipped with '…' to at most `max_w` px.
    #[allow(clippy::too_many_arguments)]
    pub fn centre_halo(&self, sf: &mut impl Surface, cx: i32, y: i32, s: &str, max_w: i32, r: i32, fg: u16, halo: u16, by0: i32, by1: i32) {
        let (head, cut) = self.fit(s, max_w);
        let w = self.width(head) + if cut { self.width("…") } else { 0 };
        let x0 = cx - w / 2;
        self.halo_band(sf, x0, y, head, r, halo, by0, by1);
        let end = self.draw(sf, x0, y, head, fg, halo);
        if cut {
            self.halo_band(sf, end, y, "…", r, halo, by0, by1);
            self.draw(sf, end, y, "…", fg, halo);
        }
    }
}

/// Fills an even-odd polygon (half-pixel coords, 4×4 AA) strictly inside rows `[by0, by1)`.
pub fn poly_half_band(sf: &mut impl Surface, pts: &[(i32, i32)], bg: u16, by0: i32, by1: i32, paint: impl Fn(i32) -> u16) {
    const SUB: i32 = 4;
    let n = pts.len();
    if n < 3 || n > 8 || by1 <= by0 {
        return;
    }
    let (mut min_y, mut max_y) = (pts[0].1, pts[0].1);
    for p in &pts[1..] {
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    }
    let y0 = ((min_y - 1) >> 1).max(by0);
    let y1 = ((max_y + 2) >> 1).min(by1 - 1);
    if y1 < y0 {
        return;
    }

    for y in y0..=y1 {
        let mut xs = [0i32; 8];
        let mut cov_x0 = i32::MAX;
        let mut cov_x1 = i32::MIN;
        let mut sub_xs = [[0i32; 8]; SUB as usize];
        let mut sub_n = [0usize; SUB as usize];

        for s in 0..SUB as usize {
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
            let max_hits = 2 * SUB * SUB;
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
