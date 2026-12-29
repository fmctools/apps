//! Single-pass SDF vector turn maneuver signs and idle button icons.
//! Drawing each icon as the distance union of capsules, rings, and triangles prevents dark seams where shapes join.

use cmf_wp2_ui::color::blend565;
use cmf_wp2_ui::motion::{cos, isqrt, sin};
use cmf_wp2_ui::{ONE, Surface};

const U: i64 = 16;

#[derive(Clone, Copy)]
enum Part {
    Seg((i32, i32), (i32, i32)),
    Ring((i32, i32), i32),
    Disc((i32, i32), i32),
    Tri([(i32, i32); 3]),
}

pub struct Sign {
    parts: [Part; 20],
    n: usize,
    w: i32,
}

impl Sign {
    pub fn new(w: i32) -> Self {
        Self { parts: [Part::Ring((0, 0), 0); 20], n: 0, w }
    }

    fn push(&mut self, p: Part) -> &mut Self {
        if self.n < self.parts.len() {
            self.parts[self.n] = p;
            self.n += 1;
        }
        self
    }

    pub fn seg(&mut self, a: (i32, i32), b: (i32, i32)) -> &mut Self {
        self.push(Part::Seg(a, b))
    }

    pub fn ring(&mut self, c: (i32, i32), r: i32) -> &mut Self {
        self.push(Part::Ring(c, r))
    }

    pub fn disc(&mut self, c: (i32, i32), r: i32) -> &mut Self {
        self.push(Part::Disc(c, r))
    }

    pub fn tri(&mut self, t: [(i32, i32); 3]) -> &mut Self {
        self.push(Part::Tri(t))
    }

    pub fn arc(&mut self, c: (i32, i32), r: i32, start: u16, sweep: i32, steps: i32) -> &mut Self {
        let at = |a: u16| (c.0 + ((r * cos(a)) >> 14), c.1 + ((r * sin(a)) >> 14));
        let mut prev = at(start);
        for i in 1..=steps {
            let p = at(start.wrapping_add((sweep * i / steps) as u16));
            self.seg(prev, p);
            prev = p;
        }
        self
    }

    fn dist(&self, part: &Part, p: (i64, i64)) -> i64 {
        let half = self.w as i64 * U / 2;
        let q = |v: (i32, i32)| (v.0 as i64 * U + U / 2, v.1 as i64 * U + U / 2);
        match *part {
            Part::Seg(a, b) => {
                let (a, b) = (q(a), q(b));
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len2 = dx * dx + dy * dy;
                let t = if len2 == 0 { 0 } else { ((p.0 - a.0) * dx + (p.1 - a.1) * dy).clamp(0, len2) };
                let (cx, cy) = if len2 == 0 { a } else { (a.0 + dx * t / len2, a.1 + dy * t / len2) };
                isqrt64(((p.0 - cx) * (p.0 - cx) + (p.1 - cy) * (p.1 - cy)) as u64) - half
            }
            Part::Ring(c, r) => {
                let c = q(c);
                (isqrt64(((p.0 - c.0) * (p.0 - c.0) + (p.1 - c.1) * (p.1 - c.1)) as u64) - r as i64 * U).abs() - half
            }
            Part::Disc(c, r) => {
                let c = q(c);
                isqrt64(((p.0 - c.0) * (p.0 - c.0) + (p.1 - c.1) * (p.1 - c.1)) as u64) - r as i64 * U
            }
            Part::Tri(t) => {
                let v = [q(t[0]), q(t[1]), q(t[2])];
                let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[1].1 - v[0].1) * (v[2].0 - v[0].0);
                let sgn = if area > 0 { 1 } else { -1 };
                let mut best = i64::MIN;
                for i in 0..3 {
                    let (a, b) = (v[i], v[(i + 1) % 3]);
                    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                    let len = isqrt64((ex * ex + ey * ey) as u64).max(1);
                    let d = -sgn * (ex * (p.1 - a.1) - ey * (p.0 - a.0)) / len;
                    if d > best {
                        best = d;
                    }
                }
                best
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_band(&self, sf: &mut impl Surface, cx: i32, cy: i32, half_box: i32, fg: u16, bg: u16, by0: i32, by1: i32) {
        let (x0, x1) = (cx - half_box, cx + half_box);
        let y0 = (cy - half_box).max(by0);
        let y1 = (cy + half_box).min(by1 - 1);
        if y1 < y0 {
            return;
        }
        for y in y0..=y1 {
            let py = y as i64 * U + U / 2;
            let mut run_x = x0;
            let mut run_len = 0i32;
            let mut run_c = 0u16;
            for x in x0..=x1 {
                let px = x as i64 * U + U / 2;
                let mut d = i64::MAX;
                for i in 0..self.n {
                    let di = self.dist(&self.parts[i], (px, py));
                    if di < d {
                        d = di;
                    }
                }
                // Soft 1px antialiased transition across [-U/2, +U/2]
                let alpha = (U / 2 - d).clamp(0, U);
                if alpha > 0 {
                    let c = if alpha >= U { fg } else { blend565(bg, fg, (alpha * ONE as i64 / U) as i32) };
                    if run_len > 0 && x == run_x + run_len && c == run_c {
                        run_len += 1;
                    } else {
                        if run_len > 0 {
                            sf.rect(run_x, y, run_len, 1, run_c);
                        }
                        run_x = x;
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
}

fn isqrt64(n: u64) -> i64 {
    if n <= u32::MAX as u64 {
        return isqrt(n as i32) as i64;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros()).div_ceil(2));
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x as i64;
        }
        x = y;
    }
}

/// Draws a filled arrowhead pointing from `base` toward `tip`.
fn head(s: &mut Sign, tip: (i32, i32), back: (i32, i32), wing: i32) {
    let (dx, dy) = (tip.0 - back.0, tip.1 - back.1);
    let len = isqrt(dx * dx + dy * dy).max(1);
    let (nx, ny) = (-dy * wing / len, dx * wing / len);
    s.tri([tip, (back.0 + nx, back.1 + ny), (back.0 - nx, back.1 - ny)]);
}

/// Draws crisp bold turn maneuver icon centred at `(cx, cy)`, strictly clipped to `[by0, by1)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_maneuver(sf: &mut impl Surface, m: u8, cx: i32, cy: i32, fg: u16, bg: u16, by0: i32, by1: i32) {
    if cy + 28 < by0 || cy - 28 >= by1 {
        return;
    }
    let mut s = Sign::new(9);
    match m {
        // Left turn
        3 => {
            s.seg((cx + 7, cy + 19), (cx + 7, cy - 2));
            s.arc((cx + 1, cy - 2), 6, 0, -16384, 6);
            s.seg((cx + 1, cy - 8), (cx - 10, cy - 8));
            head(&mut s, (cx - 21, cy - 8), (cx - 7, cy - 8), 12);
        }
        // Slight left / Keep left
        2 | 8 => {
            s.seg((cx + 7, cy + 20), (cx + 7, cy + 3));
            s.seg((cx + 7, cy + 3), (cx - 7, cy - 11));
            head(&mut s, (cx - 16, cy - 19), (cx - 5, cy - 8), 12);
        }
        // Sharp left
        4 => {
            s.seg((cx + 9, cy + 20), (cx + 9, cy - 8));
            s.seg((cx + 9, cy - 8), (cx - 9, cy + 8));
            head(&mut s, (cx - 18, cy + 16), (cx - 6, cy + 5), 12);
        }
        // Right turn
        6 => {
            s.seg((cx - 7, cy + 19), (cx - 7, cy - 2));
            s.arc((cx - 1, cy - 2), 6, 32768, 16384, 6);
            s.seg((cx - 1, cy - 8), (cx + 10, cy - 8));
            head(&mut s, (cx + 21, cy - 8), (cx + 7, cy - 8), 12);
        }
        // Slight right / Keep right
        5 | 9 => {
            s.seg((cx - 7, cy + 20), (cx - 7, cy + 3));
            s.seg((cx - 7, cy + 3), (cx + 7, cy - 11));
            head(&mut s, (cx + 16, cy - 19), (cx + 5, cy - 8), 12);
        }
        // Sharp right
        7 => {
            s.seg((cx - 9, cy + 20), (cx - 9, cy - 8));
            s.seg((cx - 9, cy - 8), (cx + 9, cy + 8));
            head(&mut s, (cx + 18, cy + 16), (cx + 6, cy + 5), 12);
        }
        // U-turn
        10 => {
            s.seg((cx + 9, cy + 20), (cx + 9, cy - 6));
            s.arc((cx, cy - 6), 9, 0, -32768, 12);
            s.seg((cx - 9, cy - 6), (cx - 9, cy + 6));
            head(&mut s, (cx - 9, cy + 19), (cx - 9, cy + 4), 12);
        }
        // Roundabout
        11 => {
            s.ring((cx, cy - 2), 10);
            s.seg((cx, cy + 8), (cx, cy + 20));
            s.seg((cx + 7, cy - 9), (cx + 13, cy - 15));
            head(&mut s, (cx + 20, cy - 21), (cx + 10, cy - 12), 10);
        }
        // Off route (warning triangle + exclamation)
        12 => {
            s.seg((cx, cy - 18), (cx - 18, cy + 15));
            s.seg((cx - 18, cy + 15), (cx + 18, cy + 15));
            s.seg((cx + 18, cy + 15), (cx, cy - 18));
            s.draw_band(sf, cx, cy, 26, fg, bg, by0, by1);
            let mut inner = Sign::new(6);
            inner.seg((cx, cy - 6), (cx, cy + 4));
            inner.disc((cx, cy + 10), 3);
            inner.draw_band(sf, cx, cy, 20, fg, bg, by0, by1);
            return;
        }
        // Arrived (flag / pin)
        13 => {
            s.disc((cx, cy - 6), 12);
            s.tri([(cx - 11, cy - 2), (cx + 11, cy - 2), (cx, cy + 20)]);
            s.draw_band(sf, cx, cy, 26, fg, bg, by0, by1);
            let mut hole = Sign::new(1);
            hole.disc((cx, cy - 6), 5);
            hole.draw_band(sf, cx, cy, 9, bg, fg, by0, by1);
            return;
        }
        // Straight / continue
        _ => {
            s.seg((cx, cy + 20), (cx, cy - 8));
            head(&mut s, (cx, cy - 21), (cx, cy - 6), 13);
        }
    }
    s.draw_band(sf, cx, cy, 28, fg, bg, by0, by1);
}
