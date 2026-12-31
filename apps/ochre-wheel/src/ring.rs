//! The segmented ring at the rim, drawn a row at a time. `cmf_wp2_ui::draw::arc` walks every pixel of the ring's
//! band for each call, so a ring of six arcs would walk it six times for every frame of a turn. Here a row is cut
//! where the segment edges cross it: the spans between are single rects, only the pixels on an edge are blended,
//! and a turn repaints just the wedges the edges and the marks swept through.

use cmf_wp2_ui::color::{BLACK, Rgb};
use cmf_wp2_ui::draw::Run;
use cmf_wp2_ui::motion::{cos, isqrt, sin};
use cmf_wp2_ui::{C, ONE, Surface};

/// The band, in px from the center of the panel.
pub const R0: i32 = 198;
pub const R1: i32 = 228;
/// The dark gap between two segments, as an angle: about 4.5 px.
const GAP: i32 = 220;
/// A segment's mark lies inside this angle either side of the segment's middle.
const MARK_REACH: i32 = 660;
/// Around a moved edge, this much more is repainted.
const MARGIN: i32 = 120;
/// A turn of more than this repaints the whole ring.
const FAR: i32 = 4000;
/// Coverage steps of an edge pixel.
const LEVELS: i32 = 8;
const Q14: i32 = 1 << 14;
const FAR_OUT: i32 = 1 << 20;
/// An edge that runs nearly along a row is blended this many doubled px each way at most.
const MAX_PAD: i32 = 48;
pub const MAX_COLORS: usize = 6;

/// A wedge from one ray clockwise to another, less than half a turn apart. Rays as Q14 unit vectors.
#[derive(Clone, Copy, Default)]
struct Wedge {
    from: (i32, i32),
    to: (i32, i32),
}

impl Wedge {
    fn new(start: i32, sweep: i32) -> Wedge {
        let (a, b) = (start as u16, (start + sweep) as u16);
        Wedge { from: (cos(a), sin(a)), to: (cos(b), sin(b)) }
    }

    /// Where the wedge lies on the row with doubled y `y2` (odd, so never 0): doubled x from `.0` to `.1`, and how
    /// far each end's blend reaches (0 for an end that is the row's own).
    fn across(&self, y2: i32) -> Option<(i32, i32, i32, i32)> {
        if y2 < 0 {
            let flipped = Wedge { from: (-self.from.0, -self.from.1), to: (-self.to.0, -self.to.1) };
            return flipped.across(-y2).map(|(lo, hi, pad_lo, pad_hi)| (-hi, -lo, pad_hi, pad_lo));
        }
        // below the center angles run from 0 at the right to half a turn at the left
        let at = |(ux, uy): (i32, i32)| ((y2 * ux / uy).clamp(-FAR_OUT, FAR_OUT), (Q14 / uy).min(MAX_PAD) + 2);
        match (self.from.1 > 0, self.to.1 > 0) {
            (true, true) => {
                let ((lo, pad_lo), (hi, pad_hi)) = (at(self.to), at(self.from));
                Some((lo, hi, pad_lo, pad_hi))
            }
            (true, false) => {
                let (hi, pad_hi) = at(self.from);
                Some((-FAR_OUT, hi, 0, pad_hi))
            }
            (false, true) => {
                let (lo, pad_lo) = at(self.to);
                Some((lo, FAR_OUT, pad_lo, 0))
            }
            (false, false) => None,
        }
    }

    /// How much of the pixel at doubled (x2, y2) the wedge covers, 0..=LEVELS.
    fn cover(&self, x2: i32, y2: i32) -> i32 {
        let level = |d: i32| (((d + Q14) * LEVELS + Q14) / (2 * Q14)).clamp(0, LEVELS);
        let past_from = self.from.0 * y2 - self.from.1 * x2;
        let before_to = self.to.1 * x2 - self.to.0 * y2;
        level(past_from).min(level(before_to))
    }
}

/// Doubled x to the pixel column (relative to the center) that holds it.
fn column(x2: i32) -> i32 {
    (x2 - 1).div_euclid(2)
}

/// Pixels right of the center on a row whose doubled x squared is at most `m`.
fn within(m: i32) -> i32 {
    if m < 1 { 0 } else { (isqrt(m) + 1) / 2 }
}

/// One row of the band: columns are relative to the center.
struct Row<'a, S: Surface> {
    run: Run<'a, S>,
    y2: i32,
    /// The columns the band covers whole, on this side.
    whole: (i32, i32),
    /// The column ranges to paint, in order, not touching; `None` paints all.
    dirty: Option<&'a [(i32, i32)]>,
}

impl<S: Surface> Row<'_, S> {
    /// How much of the pixel the band covers, 0..=LEVELS.
    fn band(&self, x: i32) -> i32 {
        if x >= self.whole.0 && x < self.whole.1 {
            return LEVELS;
        }
        let (x2, y2) = (2 * x + 1, self.y2);
        let q = x2 * x2 + y2 * y2;
        let level = |lo: i32, hi: i32| (((q - lo) * LEVELS + (hi - lo) / 2) / (hi - lo)).clamp(0, LEVELS);
        (LEVELS - level((2 * R1 - 1).pow(2), (2 * R1 + 1).pow(2))).min(level((2 * R0 - 1).pow(2), (2 * R0 + 1).pow(2)))
    }

    fn each(&mut self, x0: i32, x1: i32, mut paint: impl FnMut(&mut Self, i32, i32)) {
        match self.dirty {
            None => paint(self, x0, x1),
            Some(ranges) => {
                for &(lo, hi) in ranges {
                    let (a, b) = (x0.max(lo), x1.min(hi));
                    if a < b {
                        paint(self, a, b);
                    }
                }
            }
        }
    }

    /// Columns `x0..x1` in one color.
    fn fill(&mut self, x0: i32, x1: i32, c: Rgb) {
        self.each(x0, x1, |row, a, b| {
            if c == BLACK {
                row.run.put(C + a, b - a, 0);
                return;
            }
            let w0 = row.whole.0.clamp(a, b);
            let w1 = row.whole.1.clamp(w0, b);
            for x in a..w0 {
                row.run.put(C + x, 1, BLACK.mix(c, row.band(x) * ONE / LEVELS).rgb565());
            }
            row.run.put(C + w0, w1 - w0, c.rgb565());
            for x in w1..b {
                row.run.put(C + x, 1, BLACK.mix(c, row.band(x) * ONE / LEVELS).rgb565());
            }
        });
    }

    /// Columns `x0..x1` where a segment's edge passes: each pixel by how much of it the segment covers.
    fn edge(&mut self, x0: i32, x1: i32, w: &Wedge, c: Rgb) {
        self.each(x0, x1, |row, a, b| {
            for x in a..b {
                let k = w.cover(2 * x + 1, row.y2) * row.band(x);
                row.run.put(C + x, 1, BLACK.mix(c, k * ONE / (LEVELS * LEVELS)).rgb565());
            }
        });
    }
}

/// The angle segment `i` of `n` starts at (its gap comes first), with the ring at `angle`.
fn boundary(angle: u16, i: usize, n: usize) -> i32 {
    i32::from(angle) + (i as i32 * 65536) / n as i32
}

/// The middle of segment `i`: where its mark goes.
pub fn middle(angle: u16, i: usize, n: usize) -> u16 {
    (i32::from(angle) + ((2 * i as i32 + 1) * 32768) / n as i32) as u16
}

/// Paints the ring with its first segment starting at `angle`, one segment per color. `from`: the angle the ring
/// on screen was painted at; then only what a turn from there changed is painted. Marks are the caller's: they go
/// on after this, each time.
pub fn draw(s: &mut impl Surface, angle: u16, palette: &[Rgb], from: Option<u16>) {
    let n = palette.len().min(MAX_COLORS);
    if n == 0 {
        return;
    }
    let mut segments = [Wedge::default(); MAX_COLORS];
    for (i, seg) in segments.iter_mut().enumerate().take(n) {
        let start = boundary(angle, i, n) + GAP / 2;
        *seg = Wedge::new(start, boundary(angle, i + 1, n) - GAP / 2 - start);
    }
    // what a turn changed: the wedge each gap swept through and the one each mark did
    let mut swept = [Wedge::default(); 2 * MAX_COLORS];
    let turned = from.map(|old| i32::from(angle.wrapping_sub(old) as i16)).filter(|d| d.abs() <= FAR);
    if let Some(d) = turned {
        if d == 0 {
            return;
        }
        let back = d.min(0) - d;
        for i in 0..n {
            swept[2 * i] = Wedge::new(boundary(angle, i, n) + back - GAP / 2 - MARGIN, d.abs() + GAP + 2 * MARGIN);
            swept[2 * i + 1] = Wedge::new(i32::from(middle(angle, i, n)) + back - MARK_REACH, d.abs() + 2 * MARK_REACH);
        }
    }
    let (lo_in, hi_in) = ((2 * R0 - 1).pow(2), (2 * R0 + 1).pow(2));
    let (lo_out, hi_out) = ((2 * R1 - 1).pow(2), (2 * R1 + 1).pow(2));
    for y in C - R1 - 1..=C + R1 {
        let y2 = 2 * (y - C) + 1;
        let yy = y2 * y2;
        let reach = within(hi_out - yy - 1);
        if reach == 0 {
            continue;
        }
        let hole = within(lo_in - yy);
        let whole = (within(hi_in - yy - 1), within(lo_out - yy));
        // the swept wedges on this row, as column ranges in order
        let mut ranges = [(0, 0); 2 * MAX_COLORS];
        let mut count = 0;
        if turned.is_some() {
            for w in &swept[..2 * n] {
                if let Some((lo, hi, _, _)) = w.across(y2) {
                    let (lo, hi) = (column(lo) - 1, column(hi) + 2);
                    if hi > -reach && lo < reach {
                        ranges[count] = (lo, hi);
                        count += 1;
                    }
                }
            }
            if count == 0 {
                continue;
            }
            ranges[..count].sort_unstable();
            let mut kept = 0;
            for i in 1..count {
                if ranges[i].0 <= ranges[kept].1 {
                    ranges[kept].1 = ranges[kept].1.max(ranges[i].1);
                } else {
                    kept += 1;
                    ranges[kept] = ranges[i];
                }
            }
            count = kept + 1;
        }
        // the segments on this row, left to right: the columns an edge may touch and the ones well inside
        let mut spans = [(0, 0, 0, 0, 0usize); MAX_COLORS];
        let mut found = 0;
        for (i, seg) in segments[..n].iter().enumerate() {
            if let Some((lo, hi, pad_lo, pad_hi)) = seg.across(y2) {
                let inner = (column(lo + pad_lo) + 1, column(hi - pad_hi));
                spans[found] = (column(lo - pad_lo), column(hi + pad_hi) + 1, inner.0, inner.1, i);
                found += 1;
            }
        }
        spans[..found].sort_unstable();
        for (a, b, whole) in [(-reach, -hole, (-whole.1, -whole.0)), (hole, reach, whole)] {
            if a >= b {
                continue;
            }
            let mut row = Row { run: Run::new(s, y, false), y2, whole, dirty: turned.map(|_| &ranges[..count]) };
            let mut at = a;
            for &(touch0, touch1, in0, in1, i) in &spans[..found] {
                let (t0, t1) = (touch0.clamp(at, b), touch1.clamp(at, b));
                if t0 >= t1 {
                    continue;
                }
                let i0 = in0.clamp(t0, t1);
                let i1 = in1.clamp(i0, t1);
                row.fill(at, t0, BLACK);
                row.edge(t0, i0, &segments[i], palette[i]);
                row.fill(i0, i1, palette[i]);
                row.edge(i1, t1, &segments[i], palette[i]);
                at = t1;
            }
            row.fill(at, b, BLACK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Count, Fb, SIZE, geom};

    const PIGMENTS: [Rgb; 6] = [Rgb(200, 80, 40), Rgb(220, 160, 60), Rgb(240, 230, 210), Rgb(100, 140, 100), Rgb(50, 120, 200), Rgb(140, 80, 170)];

    fn painted(angle: u16, n: usize) -> Vec<u16> {
        let mut px = vec![0x1234u16; (SIZE * SIZE) as usize];
        draw(&mut Fb::new(&mut px), angle, &PIGMENTS[..n], None);
        px
    }

    fn at(px: &[u16], r: i32, angle: u16) -> u16 {
        let x = C + ((2 * r * cos(angle) / Q14) - 1).div_euclid(2);
        let y = C + ((2 * r * sin(angle) / Q14) - 1).div_euclid(2);
        px[(y * SIZE + x) as usize]
    }

    #[test]
    fn the_band_is_a_ring_inside_the_panel() {
        for (angle, n) in [(0u16, 4usize), (40960, 4), (1234, 5), (60000, 6)] {
            let px = painted(angle, n);
            let mut colored = 0;
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let v = px[(y * SIZE + x) as usize];
                    let (dx, dy) = (2 * (x - C) + 1, 2 * (y - C) + 1);
                    let d2 = dx * dx + dy * dy;
                    if v != 0x1234 {
                        assert!(geom::inside(x, y), "{angle} {n}: ({x},{y}) is off the panel");
                        assert!(d2 > (2 * R0 - 1).pow(2) && d2 < (2 * R1 + 1).pow(2), "({x},{y}) is off the band");
                    } else {
                        assert!(d2 < (2 * R0 + 1).pow(2) || d2 > (2 * R1 - 1).pow(2), "{angle} {n}: ({x},{y}) not painted");
                    }
                    colored += u32::from(v != 0x1234 && v != 0);
                }
            }
            // all of the band but the gaps
            let band = 3.14159 * f64::from(R1 * R1 - R0 * R0);
            assert!(f64::from(colored) > band * 0.95 && f64::from(colored) < band * 1.04, "{colored} of {band}");
        }
    }

    #[test]
    fn each_segment_has_its_color() {
        for n in 4..=6usize {
            for angle in [0u16, 1, 9000, 16384, 32767, 32768, 40000, 49152, 65535] {
                let px = painted(angle, n);
                for (i, pigment) in PIGMENTS[..n].iter().enumerate() {
                    for part in [1, 4, 7] {
                        let a = (boundary(angle, i, n) + part * (65536 / n as i32) / 8) as u16;
                        for r in [R0 + 3, (R0 + R1) / 2, R1 - 3] {
                            assert_eq!(at(&px, r, a), pigment.rgb565(), "{n} colors at {angle}: segment {i}, part {part}, r {r}");
                        }
                    }
                    // the gap before it is dark
                    assert_eq!(at(&px, (R0 + R1) / 2, boundary(angle, i, n) as u16), 0, "{n} {angle} {i}");
                }
            }
        }
    }

    #[test]
    fn a_turn_repaints_only_what_changed_and_ends_the_same() {
        for n in 4..=6usize {
            let mut angle = 40960u16;
            let mut px = painted(angle, n);
            for (k, turn) in [900i32, 910, 600, 320, -1500, 15, -1, 2730, 3999, -3999, 4500, -20000, 7].iter().cycle().take(60).enumerate() {
                let next = (i32::from(angle) + turn + k as i32 * 37) as u16;
                let mut fb = Fb::new(&mut px);
                draw(&mut fb, next, &PIGMENTS[..n], Some(angle));
                let rects = fb.rects;
                let fresh = painted(next, n);
                let wrong = px.iter().zip(&fresh).position(|(a, b)| a != b);
                assert_eq!(wrong.map(|i| (i as i32 % SIZE, i as i32 / SIZE)), None, "{n} colors, {angle} to {next}");
                let mut whole = Count::default();
                draw(&mut whole, next, &PIGMENTS[..n], None);
                assert!(rects <= whole.rects, "{rects} {}", whole.rects);
                angle = next;
            }
        }
    }

    // `cargo test -p ochre-wheel ring_costs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ring_costs() {
        for n in 4..=6usize {
            let mut whole = Count::default();
            draw(&mut whole, 40960, &PIGMENTS[..n], None);
            let mut part = Count::default();
            draw(&mut part, 40960 + 900, &PIGMENTS[..n], Some(40960));
            let mut arcs = Count::default();
            for (i, pigment) in PIGMENTS[..n].iter().enumerate() {
                let start = boundary(40960, i, n) + GAP / 2;
                cmf_wp2_ui::draw::arc(&mut arcs, C, C, R0, R1, start as u16, (65536 / n as i32 - GAP) as u32, *pigment, None, BLACK);
            }
            println!("{n} colors: whole {} rects {} px, a third of a step {} rects {} px, arcs {} rects", whole.rects, whole.px, part.rects, part.px, arcs.rects);
        }
    }

    #[test]
    fn a_frame_of_a_turn_is_cheap() {
        for n in 4..=6usize {
            let mut whole = Count::default();
            draw(&mut whole, 40960, &PIGMENTS[..n], None);
            assert!(whole.rects < 7000, "{n}: {}", whole.rects);
            // a detent is drawn in three or four frames
            let mut part = Count::default();
            draw(&mut part, 40960 + 900, &PIGMENTS[..n], Some(40960));
            assert!(part.rects * 2 < whole.rects, "{n}: {} of {}", part.rects, whole.rects);
            let mut none = Count::default();
            draw(&mut none, 40960, &PIGMENTS[..n], Some(40960));
            assert_eq!(none.rects, 0);
        }
    }
}
