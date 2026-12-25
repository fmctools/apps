//! The map's own drawing: metres to pixels, how streets fade away from the route, and thick antialiased lines.
//! Screen points are in sixteenths of a pixel, so a slow glide moves the map by less than a pixel at a time.

use crate::proto::Model;
use crate::screen::Screen;
use crate::view::{CAR, Pose, clip};
use cmf_wp2_ui::color::blend565;
use cmf_wp2_ui::motion::{cos, isqrt, sin};
use cmf_wp2_ui::{ONE, Rgb, SIZE, Surface};

/// Sixteenths a pixel.
pub const SUB: i32 = 16;
pub type Pt = (i32, i32);

/// Metres to the screen, heading up around the car.
#[derive(Clone, Copy)]
pub struct Lens {
    at: Pose,
    /// The heading's sine and cosine over the scale, Q28: a point costs four multiplications and no division.
    s: i64,
    c: i64,
}

impl Lens {
    pub fn new(at: Pose, mpp: i32) -> Lens {
        let k = |v: i32| ((v << 14) / mpp.max(1)) as i64;
        Lens { at, s: k(sin(at.course)), c: k(cos(at.course)) }
    }

    /// A point in metres on the screen. Far points are clamped (they only feed the clipper).
    pub fn to(&self, p: [i32; 2]) -> Pt {
        const LIM: i64 = 1 << 24;
        // both in sixteenths of a metre
        let near = |d: i64| d.clamp(i32::MIN as i64, i32::MAX as i64);
        let dx = near(p[0] as i64 * SUB as i64 - self.at.x as i64);
        let dy = near(p[1] as i64 * SUB as i64 - self.at.y as i64);
        let right = ((dx * self.c - dy * self.s) >> 28).clamp(-LIM, LIM) as i32;
        let ahead = ((dx * self.s + dy * self.c) >> 28).clamp(-LIM, LIM) as i32;
        (CAR.0 * SUB + SUB / 2 + right, CAR.1 * SUB + SUB / 2 - ahead)
    }
}

/// Where the car is along `line`, on the screen: the index of the first point ahead of it, and the spot on the line.
/// `next` is the phone's index of that point, a hint: the phone goes by the share of the way driven, and the car on the
/// screen glides after the phone's, so the piece nearest the car, a few points either way, is the one it is on.
pub fn split(line: &[[i32; 2]], lens: &Lens, next: usize) -> (usize, Pt) {
    const REACH: usize = 6;
    // squared distance another piece must be nearer by, so a road driven twice keeps the phone's: 2 px
    const NEARER: i64 = (2 * SUB as i64).pow(2);
    let car = (CAR.0 * SUB + SUB / 2, CAR.1 * SUB + SUB / 2);
    let next = next.clamp(1, line.len() - 1);
    let mut best = (i64::MAX, next, car);
    let mut look = |i: usize| {
        let (a, b) = (lens.to(line[i - 1]), lens.to(line[i]));
        let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);
        let (dot, len2) = ((car.0 - a.0) as i64 * dx + (car.1 - a.1) as i64 * dy, dx * dx + dy * dy);
        let k = (dot * 4096 / len2.max(1)).clamp(0, 4096);
        let p = (a.0 + ((dx * k) >> 12) as i32, a.1 + ((dy * k) >> 12) as i32);
        let d = ((p.0 - car.0) as i64).pow(2) + ((p.1 - car.1) as i64).pow(2);
        if best.0 == i64::MAX || d + NEARER < best.0 {
            best = (d, i, p);
        }
    };
    look(next);
    for k in 1..=REACH {
        if next > k {
            look(next - k);
        }
        if next + k < line.len() {
            look(next + k);
        }
    }
    (best.1, best.2)
}

/// Calls `f` with each stretch of the line through `pts`, points on the screen, that is within `m` px of it.
pub fn stretches(pts: impl Iterator<Item = Pt>, m: i32, mut f: impl FnMut(Pt, Pt)) {
    let mut prev: Option<Pt> = None;
    for p in pts {
        if let Some(q) = prev
            && let Some((a, b)) = clip(q, p, -m * SUB, (SIZE + m) * SUB - 1)
        {
            f(a, b);
        }
        prev = Some(p);
    }
}

const CELL: i32 = 8;
/// Cells across the screen, and in a row of the grid: one more on each side, so spreading needs no edge checks.
const CELLS: usize = (SIZE as usize).div_ceil(CELL as usize);
const ROW: usize = CELLS + 2;
/// Streets are at full strength up to this far from the route, and gone from the second.
const FADE_PX: (i32, i32) = (24, 160);
const SHADES: usize = 16;
/// Steps of a line's soft edge.
const COVER: usize = 8;
type Shade = [u16; COVER + 1];

/// How far each cell of the screen is from the route ahead, in half cells, as the shade of a street there.
pub struct Fade {
    d: [u8; ROW * ROW],
    /// The colours of minor and major streets: by shade, then by how much of a pixel is covered.
    ramp: [[Shade; SHADES]; 2],
}

/// The shade at a distance of `d` half cells: 0 none .. SHADES - 1 full.
const SHADE_AT: [u8; 41] = {
    let mut t = [0u8; 41];
    let (near, far) = FADE_PX;
    let mut d = 0;
    while d < t.len() {
        let px = d as i32 * (CELL / 2);
        t[d] = if px <= near {
            SHADES as u8 - 1
        } else if px >= far {
            0
        } else {
            ((far - px) * (SHADES as i32 - 1) / (far - near)) as u8
        };
        d += 1;
    }
    t
};

fn shade_of(c: u16) -> Shade {
    core::array::from_fn(|k| blend565(0, c, k as i32 * ONE / COVER as i32))
}

impl Fade {
    pub const fn new() -> Fade {
        Fade { d: [255; ROW * ROW], ramp: [[[0; COVER + 1]; SHADES]; 2] }
    }

    fn seed(&mut self, p: Pt) {
        let (x, y) = (p.0 / (SUB * CELL), p.1 / (SUB * CELL));
        if (0..CELLS as i32).contains(&x) && (0..CELLS as i32).contains(&y) {
            self.d[(y as usize + 1) * ROW + x as usize + 1] = 0;
        }
    }

    /// Seeds the car and the route ahead, then spreads: a two-pass chamfer distance, 2 a cell straight and 3
    /// diagonally.
    pub fn build(&mut self, m: &Model, lens: &Lens, colours: [Rgb; 2]) {
        if self.ramp[0][SHADES - 1][COVER] == 0 {
            for (ramp, c) in self.ramp.iter_mut().zip(colours) {
                for (i, v) in ramp.iter_mut().enumerate() {
                    *v = shade_of(Rgb(0, 0, 0).mix(c, i as i32 * ONE / (SHADES as i32 - 1)).rgb565());
                }
            }
        }
        self.d.fill(250);
        self.seed((CAR.0 * SUB, CAR.1 * SUB));
        if m.route_len >= 2 {
            let from = (m.state.progress as usize).clamp(1, m.route_len) - 1;
            stretches(m.route[from..m.route_len].iter().map(|p| lens.to(*p)), 0, |a, b| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let steps = dx.abs().max(dy.abs()) / (CELL * SUB / 2) + 1;
                let (sx, sy) = ((dx << 8) / steps, (dy << 8) / steps);
                for k in 0..=steps {
                    self.seed((a.0 + ((sx * k) >> 8), a.1 + ((sy * k) >> 8)));
                }
            });
        }
        // no distance passes 250 + 3, so plain sums do
        for y in 1..=CELLS {
            let (above, row) = self.d[(y - 1) * ROW..(y + 1) * ROW].split_at_mut(ROW);
            let mut left = 250u8;
            for (v, a) in row[1..=CELLS].iter_mut().zip(above.windows(3)) {
                left = (*v).min(left + 2).min(a[1] + 2).min(a[0].min(a[2]) + 3);
                *v = left;
            }
        }
        for y in (1..=CELLS).rev() {
            let (row, below) = self.d[y * ROW..(y + 2) * ROW].split_at_mut(ROW);
            let mut right = 250u8;
            for (v, b) in row[1..=CELLS].iter_mut().zip(below.windows(3)).rev() {
                right = (*v).min(right + 2).min(b[1] + 2).min(b[0].min(b[2]) + 3);
                *v = right;
            }
        }
    }

    /// The colours of a street at pixel (x, y); `None` where it has faded out.
    fn at(&self, major: bool, x: i32, y: i32) -> Option<&Shade> {
        let (cx, cy) = (x.clamp(0, SIZE - 1) / CELL, y.clamp(0, SIZE - 1) / CELL);
        let d = self.d[(cy as usize + 1) * ROW + cx as usize + 1];
        match SHADE_AT.get(d as usize) {
            None | Some(0) => None,
            Some(&k) => Some(&self.ramp[major as usize][k as usize]),
        }
    }
}

/// The streets around, under the route: minor 3 px, major 5 px, shaded by how far they are from the route.
pub fn roads(s: &mut Screen, m: &Model, fade: &Fade, lens: &Lens) {
    let r = m.roads();
    for l in &r.lines[..r.n_lines] {
        let w = if l.major { 5 } else { 3 };
        stretches(r.line(l).map(|p| lens.to(p)), w, |a, b| band(s, a, b, w, |x, y| fade.at(l.major, x, y)));
    }
}

/// The route's points `pts` as a line `w` px wide, its bends rounded.
pub fn route(s: &mut Screen, pts: impl Iterator<Item = Pt>, w: i32, c: Rgb) {
    let shade = shade_of(c.rgb565());
    let mut prev: Option<(Pt, Pt)> = None;
    stretches(pts, w, |a, b| {
        band(s, a, b, w, |_, _| Some(&shade));
        if let Some((p, q)) = prev
            && q == a
        {
            // Pieces are cut along pixel rows or columns, so a slight bend leaves no notch; a sharper one is filled
            // with a dot the width of the line.
            let (u, v) = ((a.0 - p.0, a.1 - p.1), (b.0 - a.0, b.1 - a.1));
            let steep = |d: Pt| d.0.abs() > d.1.abs();
            let long = |d: Pt| d.0.abs().max(d.1.abs()) as i64;
            let cross = (u.0 as i64 * v.1 as i64 - u.1 as i64 * v.0 as i64).abs();
            if steep(u) != steep(v)
                || cross * 16 > long(u) * long(v)
                || u.0 as i64 * v.0 as i64 + (u.1 as i64 * v.1 as i64) < 0
            {
                dot(s, a, w, &shade);
            }
        }
        prev = Some((a, b));
    });
}

/// A line `w` px wide from `a` to `b` with soft edges, in the colours `shade` gives for a pixel, asked every 8 px
/// along it. Drawn a row at a time when it is nearer upright, else a column at a time, so each piece is one short run
/// across the line; a piece ends on a whole row or column, where the next one starts.
fn band<'c>(s: &mut Screen, a: Pt, b: Pt, w: i32, shade: impl Fn(i32, i32) -> Option<&'c Shade>) {
    let cols = (b.0 - a.0).abs() > (b.1 - a.1).abs();
    // u across, v along
    let (mut a, mut b) = if cols { ((a.1, a.0), (b.1, b.0)) } else { (a, b) };
    if a.1 > b.1 {
        (a, b) = (b, a);
    }
    let (du, dv) = (b.0 - a.0, b.1 - a.1);
    // the rows (columns) whose middle is in the piece
    let (v0, v1) = (((a.1 + 7) >> 4).max(0), ((b.1 + 7) >> 4).min(SIZE));
    if dv == 0 || v0 >= v1 {
        return;
    }
    // in 1/4096 px from here: half the width as cut along a row, the middle at the first row, its step a row
    let wide = w * SUB * 128 * isqrt(du * du + dv * dv) / dv;
    let slope = (du << 16) / dv;
    let mut mid = (a.0 << 8) + ((slope * (v0 * SUB + SUB / 2 - a.1)) >> 8);
    let step = slope >> 4;
    let mut v = v0;
    while v < v1 {
        // to the next cell of the fade grid, in one colour
        let end = ((v | 7) + 1).min(v1);
        let u = mid >> 12;
        if let Some(c) = if cols { shade(v, u) } else { shade(u, v) } {
            piece(s, cols, v..end, mid - wide, mid + wide, step, c);
        }
        mid += step * (end - v);
        v = end;
    }
}

/// The rows (columns) `vs` of a line, at most 8, in one colour: [across] for each, `lo` and `hi` moving by `step`. Nearly
/// all of a map's lines go through here, so a piece that is whole on the panel is checked once, not once a row.
#[inline(always)]
fn piece(s: &mut Screen, cols: bool, vs: core::ops::Range<i32>, mut lo: i32, mut hi: i32, step: i32, c: &Shade) {
    let n = vs.end - vs.start;
    let h = half(vs.start).min(half(vs.end - 1));
    let drift = step * (n - 1);
    let (from, to) = ((lo + drift.min(0)) >> 12, (hi + drift.max(0)) >> 12);
    if let Screen::Px(px) = s
        && px.len() == (SIZE * SIZE) as usize
        && from >= SIZE / 2 - h
        && to < SIZE / 2 + h
        && lo < hi
    {
        let (su, sv) = if cols { (SIZE as isize, 1) } else { (1, SIZE as isize) };
        let full = c[COVER];
        // SAFETY: rows `vs` are on the panel (their half chord is at least h > 0), and `from..=to`, which holds every
        // pixel below, is within the chord of the first and the last of them, so of all: each offset is under SIZE * SIZE.
        unsafe {
            let mut row = px.as_mut_ptr().offset(vs.start as isize * sv);
            for _ in 0..n {
                let mut p = row.offset((lo >> 12) as isize * su);
                let last = row.offset((hi >> 12) as isize * su);
                // a soft end only ever lightens what is there: where lines cross or meet it leaves no dark seam
                let a = c[((4096 - (lo & 4095)) >> 9) as usize];
                if *p < a {
                    *p = a;
                }
                p = p.offset(su);
                while p < last {
                    *p = full;
                    p = p.offset(su);
                }
                let b = c[((hi & 4095) >> 9) as usize];
                if *last < b {
                    *last = b;
                }
                row = row.offset(sv);
                lo += step;
                hi += step;
            }
        }
        return;
    }
    for v in vs {
        across(s, cols, v, lo, hi, c);
        lo += step;
        hi += step;
    }
}

/// A round dot `w` px across.
fn dot(s: &mut Screen, c: Pt, w: i32, shade: &Shade) {
    let r = w * SUB / 2;
    for y in ((c.1 - r) >> 4).max(0)..=((c.1 + r) >> 4).min(SIZE - 1) {
        let dy = y * SUB + SUB / 2 - c.1;
        let h = isqrt(((r * r - dy * dy).max(0)) << 8) << 4; // 1/4096 px
        across(s, false, y, (c.0 << 8) - h, (c.0 << 8) + h, shade);
    }
}

/// One run across a line: from `lo` to `hi` (1/4096 px) in row `v`, or in column `v`, with soft ends, on the round
/// panel only (the circle is the same for rows and columns).
fn across(s: &mut Screen, cols: bool, v: i32, lo: i32, hi: i32, c: &Shade) {
    let h = half(v);
    let (min, max) = (SIZE / 2 - h, SIZE / 2 + h);
    let (i0, i1) = (lo >> 12, hi >> 12);
    if i1 < min || i0 >= max || lo >= hi {
        return;
    }
    let first = ((4096 - (lo & 4095)) >> 9) as usize;
    let last = ((hi & 4095) >> 9) as usize;
    let (from, to) = ((i0 + 1).max(min), i1.min(max));
    if let Screen::Px(px) = s {
        let (at, su) = if cols { (v, SIZE) } else { (v * SIZE, 1) };
        // a soft end only ever lightens what is there: where lines cross or meet it leaves no dark seam
        for (u, k) in [(i0, first), (i1, last)] {
            if (min..max).contains(&u)
                && let Some(p) = px.get_mut((at + u * su) as usize)
            {
                *p = (*p).max(c[k]);
            }
        }
        let mut i = (at + from * su) as usize;
        for _ in from..to {
            if let Some(p) = px.get_mut(i) {
                *p = c[COVER];
            }
            i += su as usize;
        }
    } else {
        let mut put = |from: i32, n: i32, c: u16| {
            if cols { s.rect(v, from, 1, n, c) } else { s.rect(from, v, n, 1, c) }
        };
        for (u, k) in [(i0, first), (i1, last)] {
            if (min..max).contains(&u) && k > 0 {
                put(u, 1, c[k]);
            }
        }
        put(from, to - from, c[COVER]);
    }
}

/// [geom::half] of every row, worked out once: the panel's circle, asked for by every run.
static HALF: [u8; SIZE as usize] = {
    let mut t = [0u8; SIZE as usize];
    let c = SIZE / 2;
    let mut y = 0;
    let mut h = 0;
    while y < SIZE {
        let d = 2 * y + 1 - SIZE;
        let room = c * c - d * d / 4;
        while (h + 1) * (h + 1) <= room {
            h += 1;
        }
        while h * h > room {
            h -= 1;
        }
        t[y as usize] = h as u8;
        y += 1;
    }
    t
};

fn half(v: i32) -> i32 {
    HALF.get(v as usize).map_or(0, |&h| h as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::geom;
    use std::vec;

    #[test]
    fn the_circle_is_the_panels() {
        for y in 0..SIZE {
            assert_eq!(half(y), geom::half(y), "{y}");
        }
    }

    #[test]
    fn a_line_is_as_wide_as_asked_whatever_its_angle() {
        for (a, b) in
            [((233, 60), (233, 400)), ((60, 233), (400, 233)), ((100, 100), (350, 350)), ((90, 330), (380, 150))]
        {
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let k = |p: Pt| (p.0 * SUB + 8, p.1 * SUB + 8);
            let shade = shade_of(0xffff);
            band(&mut Screen::Px(&mut px), k(a), k(b), 16, |_, _| Some(&shade));
            let lit: i64 = px.iter().map(|&p| ((p >> 5) & 63) as i64).sum::<i64>() / 63;
            let len = isqrt((b.0 - a.0).pow(2) + (b.1 - a.1).pow(2)) as i64;
            assert!((lit - 16 * len).abs() < 16 * len / 25, "{a:?} {b:?}: {lit} px, not {}", 16 * len);
        }
    }

    #[test]
    fn a_bend_leaves_no_hole() {
        let lens = Lens::new(Pose { x: 0, y: 0, course: 0 }, 1);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let line = [[0, -50], [0, 60], [90, 60], [20, 130]];
        route(&mut Screen::Px(&mut px), line.iter().map(|p| lens.to(*p)), 16, Rgb(255, 255, 255));
        for p in [[0, 0], [0, 60], [45, 60], [90, 60], [55, 95]] {
            let (x, y) = lens.to(p);
            for (dx, dy) in [(0, 0), (4, 0), (-4, 0), (0, 4), (0, -4)] {
                assert_eq!(px[((y / SUB + dy) * SIZE + x / SUB + dx) as usize], 0xffff, "{p:?} {dx},{dy}");
            }
        }
    }

    #[test]
    fn a_glide_of_less_than_a_pixel_shows() {
        let shot = |x: i32| {
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let lens = Lens::new(Pose { x, y: 0, course: 0 }, 3);
            route(&mut Screen::Px(&mut px), [[0, -50], [0, 60]].iter().map(|p| lens.to(*p)), 16, Rgb(255, 255, 255));
            px
        };
        assert!(shot(0) != shot(12), "a quarter of a pixel (0.75 m at 3 m/px) moved nothing");
    }

    #[test]
    fn the_line_changes_colour_at_the_car() {
        let line = [[0, 0], [0, 100], [100, 100]];
        let car = (CAR.0 * SUB + SUB / 2, CAR.1 * SUB + SUB / 2);
        let near = |p: Pt| (p.0 - car.0).abs() <= 2 && (p.1 - car.1).abs() <= 2;
        let at = |x: i32, y: i32| Lens::new(Pose { x: x * 16, y: y * 16, course: 0 }, 1);
        // half way up the first piece
        let (next, p) = split(&line, &at(0, 50), 1);
        assert!(next == 1 && near(p), "{next} {p:?}");
        // the phone is past the corner already, the car on the screen is not there yet
        let (next, p) = split(&line, &at(0, 90), 2);
        assert!(next == 1 && near(p), "{next} {p:?}");
        // the phone's index lags: the car is round the corner already
        let (next, p) = split(&line, &at(40, 100), 1);
        assert!(next == 2 && near(p), "{next} {p:?}");
        // a road driven out and back: the way the phone says
        let twice = [[0, 0], [0, 100], [0, 0]];
        assert_eq!((split(&twice, &at(0, 50), 1).0, split(&twice, &at(0, 50), 2).0), (1, 2));
        // beside the road: the nearest spot on it; before its start and past its end: the ends
        assert_eq!(split(&line, &at(8, 50), 1).0, 1);
        assert_eq!(split(&line, &at(0, -20), 1).1, at(0, -20).to([0, 0]));
        assert_eq!(split(&line, &at(150, 100), 9), (2, at(150, 100).to([100, 100])));
    }
}
