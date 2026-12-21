//! facet: an analog watch face (`app_features!(FACE)`) whose hours are shapes with as many sides: a dot, a bar, a triangle
//! and so on to the hexagon at 6, then the same six as outlines. Hold a finger on it to change the colours: every tap
//! shows the next ones. The always-on frame is the two hands as outlines in grey.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code, unused_imports))]

mod typeface;

use cmf_wp2_app::{Api, BUTTON, Event, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP, Time};
use cmf_wp2_ui::motion::{Q14, cos, ease_out, sin};
use cmf_wp2_ui::{C, ONE, Rgb, SIZE};
use face_kit::{AOD, Along, FACE, Placed, Row, paint, place};
use typeface::LABELS;

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(run);
// nothing to set it as on the Watch 3 Pro
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(FACE, cmf_wp2_app::MODEL_WP2);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();

/// Host tests only.
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

const fn hex(c: u32) -> Rgb {
    Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

struct Palette {
    name: &'static str,
    hour: Rgb,
    second: Rgb,
    /// the shapes with 1 to 6 sides
    shapes: [Rgb; 6],
}

const fn one(name: &'static str, main: u32, light: u32, deep: u32) -> Palette {
    let (m, l, d) = (hex(main), hex(light), hex(deep));
    Palette { name, hour: m, second: l, shapes: [l, d, m, l, d, m] }
}

/// The number is stored: add at the end.
static PALETTES: [Palette; 6] = [
    Palette {
        name: "CONFETTI",
        hour: hex(0xff7a66),
        second: hex(0xf2be61),
        shapes: [hex(0xa5d6a0), hex(0xffb4a6), hex(0xf2be61), hex(0x90cdff), hex(0xd0bcff), hex(0xff7a66)],
    },
    one("CORAL", 0xff8a75, 0xffd3ca, 0xb8503e),
    one("AMBER", 0xf2b03d, 0xffdea9, 0xa8741a),
    one("MINT", 0x7fd1a4, 0xc6f0d7, 0x3f8a62),
    one("SKY", 0x72bdfc, 0xcce5ff, 0x3474ab),
    one("LAVENDER", 0xbfa3ff, 0xe9ddff, 0x7558b8),
];
const BLACK: Rgb = Rgb(0, 0, 0);
const WHITE: Rgb = hex(0xf8f4ee);
const DIM: Rgb = hex(0x8c8884);

const DAYS: [&str; 7] = ["SUN ", "MON ", "TUE ", "WED ", "THU ", "FRI ", "SAT "];
/// The ring of the shapes, px; how big a shape is, 1/16 px from its middle to a corner.
const RING: i32 = 190;
const BIG: i32 = 16 * 17;
const HOLD_MS: u32 = 500;
const EDIT_MS: u32 = 5_000;
const WAKE_MS: u32 = 700;
const ALL: (i32, i32) = (0, SIZE);

/// An hour's shape: its corners in 1/16 px, how many, filled or an outline.
#[derive(Clone, Copy, Default)]
struct Shape {
    at: (i32, i32),
    corners: [(i32, i32); 6],
    n: usize,
    filled: bool,
    /// the ways its sides look (Q14) and how far off they are, for the filling
    sides: [(i32, i32); 6],
    far: i32,
}

/// The way of `n` of `of` parts of the dial, from 12 o'clock.
fn way(n: i32, of: i32) -> u16 {
    (n * 65536 / of - 16384) as u16
}

fn point(at: (i32, i32), r: i32, a: u16) -> (i32, i32) {
    (at.0 + (r * cos(a) >> 14), at.1 + (r * sin(a) >> 14))
}

impl Shape {
    /// The shape of `hour` (1..=12), a corner of it away from the middle; `k` of [`ONE`] of its size.
    fn new(hour: i32, k: i32) -> Shape {
        let a = way(hour, 12);
        let n = (hour - 1) % 6 + 1;
        let r = match n {
            1 => 0,
            2 => BIG * 3 / 4,
            3 => BIG * 9 / 8,
            _ => BIG,
        } * k / ONE;
        let mut s = Shape { at: point((16 * C, 16 * C), 16 * RING, a), n: n as usize, filled: hour <= 6, ..Shape::default() };
        let turn = 65536 / n;
        for i in 0..s.n {
            s.corners[i] = point(s.at, r, a.wrapping_add((i as i32 * turn) as u16));
            let to = a.wrapping_add((i as i32 * turn + turn / 2) as u16);
            s.sides[i] = (cos(to), sin(to));
        }
        s.far = r * cos((turn / 2) as u16) >> 14;
        s
    }

    fn paint(&self, r: &mut Row, c: Rgb, k: i32) {
        let ((x, y), w) = (self.at, 96 * k / ONE);
        match self.n {
            // a dot or a ring, a bar or a hollow one
            1 | 2 => {
                let ((x0, y0), (x1, y1)) = (self.corners[0], self.corners[self.n - 1]);
                let wide = if self.n == 1 { 2 * 176 } else { 2 * 124 } * k / ONE;
                r.stroke(x0, y0, x1, y1, wide, c, ONE);
                if !self.filled {
                    r.stroke(x0, y0, x1, y1, wide - 150 * k / ONE, BLACK, ONE);
                }
            }
            n => {
                if self.filled {
                    let dy = 16 * r.y - y;
                    if dy.abs() < BIG * 2 {
                        for px in (x - 2 * BIG) / 16..=(x + 2 * BIG) / 16 {
                            let dx = 16 * px - x;
                            if self.sides[..n].iter().all(|&(ux, uy)| dx * ux + dy * uy <= self.far * Q14) {
                                r.mix(px, c, ONE);
                            }
                        }
                    }
                }
                // round corners and soft edges for free
                for i in 0..n {
                    let ((x0, y0), (x1, y1)) = (self.corners[i], self.corners[(i + 1) % n]);
                    r.stroke(x0, y0, x1, y1, if self.filled { w } else { w * 3 / 4 }, c, ONE);
                }
            }
        }
    }
}

/// One moment of the face.
#[derive(Clone, Copy)]
struct Scene {
    t: Time,
    palette: u8,
    /// the wake: how far the hands and the shapes have come, of [`ONE`]
    come: i32,
    edit: bool,
    ambient: bool,
}

/// A hand from `r0` to `r1` px, 1/16 px wide.
fn hand(r: &mut Row, a: u16, r0: i32, r1: i32, w: i32, c: Rgb) {
    let mid = (16 * C, 16 * C);
    let ((x0, y0), (x1, y1)) = (point(mid, 16 * r0, a), point(mid, 16 * r1, a));
    r.stroke(x0, y0, x1, y1, w, c, ONE);
}

impl Scene {
    fn paint(&self, api: &Api) {
        let (t, p) = (&self.t, &PALETTES[usize::from(self.palette)]);
        let (h, m) = (i32::from(t.hour) % 12, i32::from(t.minute));
        let come = |n: i32, of: i32| way(n * self.come / ONE, of);
        let (hour, minute) = (come(h * 60 + m, 720), come(m * 60 + i32::from(t.second), 3600));
        if self.ambient {
            paint(api, 0, SIZE, BLACK, |r| {
                for (a, r0, r1, w) in [(way(h * 60 + m, 720), 0, 98, 416), (way(m, 60), 0, 150, 208)] {
                    hand(r, a, r0, r1, w, Rgb(130, 130, 130));
                    hand(r, a, r0, r1, w - 80, BLACK);
                }
            });
            return api.show();
        }
        let second = come(i32::from(t.second), 60);
        // the hour it is stands out
        let now = (h + 11) % 12 + 1;
        let size = |i: i32| (if i == now { ONE * 5 / 4 } else { ONE }) * self.come / ONE;
        let shapes: [Shape; 12] = core::array::from_fn(|i| Shape::new(i as i32 + 1, size(i as i32 + 1)));
        let mut b = [Placed::default(); 12];
        let day = [b'0' + t.day / 10, b'0' + t.day % 10];
        let day = core::str::from_utf8(if t.day < 10 { &day[1..] } else { &day }).unwrap_or("");
        let words: [&str; 2] = if self.edit { [p.name, ""] } else { [DAYS[usize::from(t.weekday % 7)], day] };
        // where no hand is in the way: above the middle while the hour hand points down
        let y = if (4..=8).contains(&h) && !self.edit { C - 84 } else { C + 84 };
        let text = place(&LABELS, &words, if self.edit { 17 } else { 16 }, 8, Along::Middle(C, y), &mut b);

        paint(api, 0, SIZE, BLACK, |r| {
            for (i, s) in shapes.iter().enumerate() {
                if self.come > ONE / 8 {
                    s.paint(r, p.shapes[i % 6], size(i as i32 + 1));
                }
            }
            r.letters(&LABELS, text, 0, ALL, if self.edit { WHITE } else { DIM }, ONE);
            hand(r, hour, 0, 98, 416, p.hour);
            hand(r, minute, 0, 150, 176, WHITE);
            hand(r, second, -26, 164, 44, p.second);
            r.disc(16 * C, 16 * C, 128, p.second, ONE);
            r.disc(16 * C, 16 * C, 48, BLACK, ONE);
        });
        api.show();
    }
}

fn run(api: &'static Api) -> i32 {
    api.status_bar(false); // the face is the time
    api.touch_moves(true); // a swipe to the cards is no long press
    let mut b = [0; 1];
    let mut palette = if api.load(&mut b) == 1 && usize::from(b[0]) < PALETTES.len() { b[0] } else { 0 };
    let (mut ambient, mut paused, mut wake) = (false, false, true);
    // the finger went down here and has not moved, and when; since when the user edits
    let mut down: Option<((i32, i32), u32)> = None;
    let mut edit: Option<u32> = None;
    loop {
        let t = api.time().unwrap_or_default();
        let mut next = None;
        if !paused {
            let s = Scene { t, palette, come: ONE, edit: edit.is_some(), ambient };
            if wake && !ambient {
                let start = api.now();
                while next.is_none() && api.now().wrapping_sub(start) < WAKE_MS {
                    let ms = api.now().wrapping_sub(start);
                    Scene { come: ease_out((ms * ONE as u32 / WAKE_MS) as i32), ..s }.paint(api);
                    next = api.event(5);
                }
            }
            s.paint(api);
            wake = false;
        }
        // until the next second, the next minute in the always-on frame, the end of a long press or of the editing
        let now = api.time().unwrap_or_default();
        let rest = 1000 - u32::from(now.millis).min(999);
        let mut wait = match (paused, ambient) {
            (true, _) => u32::MAX,
            (_, true) if now.minute == t.minute => (59 - u32::from(now.second).min(59)) * 1000 + rest,
            (_, false) if now.second == t.second => rest,
            _ => 0,
        };
        let left = |since: u32, ms: u32| ms.saturating_sub(api.now().wrapping_sub(since));
        if let Some((_, at)) = down {
            wait = wait.min(left(at, HOLD_MS));
        }
        let e = next.or_else(|| api.event(wait));
        if down.is_some_and(|(_, at)| left(at, HOLD_MS) == 0) && !matches!(e, Some(Event { kind: TOUCH_UP | TOUCH_MOVE, .. })) {
            (down, edit) = (None, Some(api.now()));
            api.vibrate(400, 180);
            api.event(25);
            api.vibrate(0, 180);
        }
        let mut done = edit.is_some_and(|at| left(at, EDIT_MS) == 0);
        if let Some(e) = e {
            let (x, y) = (i32::from(e.x), i32::from(e.y));
            match e.kind {
                BUTTON if edit.is_none() => return 0, // from the Apps menu; as the face the button stays with the watch
                BUTTON => done = true,
                TOUCH_DOWN if edit.is_some() => (palette, edit) = ((palette + 1) % PALETTES.len() as u8, Some(api.now())),
                TOUCH_DOWN => down = Some(((x, y), api.now())),
                TOUCH_MOVE if down.is_some_and(|((x0, y0), _)| (x - x0).abs() + (y - y0).abs() > 24) => down = None,
                TOUCH_UP => down = None,
                AOD => (ambient, wake, down, done) = (e.delta != 0, e.delta == 0, None, true),
                PAUSE => (paused, down, done) = (true, None, true),
                RESUME => (paused, wake) = (false, true),
                _ => {}
            }
        }
        if done && edit.take().is_some() {
            api.save(&[palette]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_sides_as_the_hour() {
        let n = |h| (Shape::new(h, ONE).n, Shape::new(h, ONE).filled);
        assert_eq!((n(1), n(3), n(6)), ((1, true), (3, true), (6, true)));
        assert_eq!((n(7), n(9), n(12)), ((1, false), (3, false), (6, false)));
    }

    #[test]
    fn shapes_stay_on_the_dial_and_apart() {
        for h in 1..=12 {
            let s = Shape::new(h, ONE * 5 / 4);
            for &(x, y) in &s.corners[..s.n] {
                let (dx, dy) = (x / 16 - C, y / 16 - C);
                assert!(dx * dx + dy * dy < 226 * 226, "{h}");
            }
        }
    }

    #[test]
    fn the_dial_starts_at_12() {
        assert_eq!((way(0, 60), way(15, 60), way(30, 60), way(9, 12)), (49152, 0, 16384, 32768));
    }
}
