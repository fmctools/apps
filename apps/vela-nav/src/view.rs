//! Drawing, against `Surface`: the watch through `&Api`, a host framebuffer in tests.
//!
//! Layout on the round 466 px panel, black like the stock faces: a heading-up map fills it, the route in white
//! around the car over the streets nearby, which fade out away from the route (as Vela's ESP32 display does them).
//! Over the map, in white with a black outline: the time now, the time left big with the distance and arrival, and
//! the road at the top; the next turn big at the bottom (arrow, distance, speed limit) over an arc that fills as
//! the drive goes. Text is Noto Sans (`font`, `fonts`), with the loader's pixel font for a road name in a script
//! those fonts lack.

use crate::font::{Font, poly};
use crate::fonts::{L, S, XL};
use crate::proto::{Model, man};
use crate::sign::{Sign, head};
use crate::map::{self, Fade, Lens, SUB};
use crate::screen::{Run, Screen, Tape};
use cmf_wp2_ui::draw::{disc, ring};
use cmf_wp2_ui::motion::{Q14, cos, isqrt, sin};
use cmf_wp2_ui::text::fitted;
use cmf_wp2_ui::{C, CHAR, Rgb, SIZE, Surface, geom};
use core::fmt::Write;

const BLACK: Rgb = Rgb(0, 0, 0);
const WHITE: Rgb = Rgb(255, 255, 255);
const SHADE: Rgb = Rgb(178, 180, 186);
const GREY: Rgb = Rgb(140, 140, 146);
const TRACK: Rgb = Rgb(58, 58, 62);
const PASSED: Rgb = Rgb(62, 62, 68);
const ACCENT: Rgb = Rgb(255, 160, 0);
const RED: Rgb = Rgb(228, 36, 36);

/// Streets at full strength, beside the route; they fade to black away from it.
const ROAD_MINOR: Rgb = Rgb(0x4A, 0x50, 0x57);
const ROAD_MAJOR: Rgb = Rgb(0x6E, 0x75, 0x7E);
/// The car, heading up.
pub const CAR: (i32, i32) = (C, 278);
/// The progress arc along the bottom edge: radii, and half its span either side of 6 o'clock.
const ARC_R: (i32, i32) = (214, 222);
const ARC_HALF: u32 = 8192; // 45°
/// Map scales the crown steps through, in metres per pixel.
pub const ZOOMS: [i32; 6] = [1, 2, 3, 5, 8, 13];
pub const ZOOM_DEFAULT: usize = 2;

/// Text over the map: a black outline, then the text. Returns the pen position after it.
fn ink(f: &Font, s: &mut impl Surface, x: i32, y: i32, t: &str, c: Rgb) -> i32 {
    f.halo(s, x, y, t, if f.cap > 20 { 3 } else { 2 });
    f.draw(s, x, y, t, c.rgb565(), 0)
}

/// [ink], centred on `cx` and cut with an ellipsis to `max` px.
fn ink_centre(f: &Font, s: &mut impl Surface, cx: i32, y: i32, t: &str, max: i32, c: Rgb) {
    let (t, cut) = f.fit(t, max);
    let w = f.width(t) + if cut { f.width("…") } else { 0 };
    let end = ink(f, s, cx - w / 2, y, t, c);
    if cut {
        ink(f, s, end, y, "…", c);
    }
}

/// The car gliding from where it is drawn to the phone's latest position, over the time the phone takes between
/// updates (about a second), so the map moves and turns smoothly instead of jumping once a second. It runs a
/// little behind the phone for that. A jump of more than `SNAP_M` (a new route, a reroute) is not glided.
pub struct Glide {
    from: Pose,
    to: Pose,
    t0: u32,
    dur: u32,
    last: Option<u32>,
}

const SNAP_M: i32 = 300;

impl Glide {
    pub const fn new() -> Glide {
        let p = Pose { x: 0, y: 0, course: 0 };
        Glide { from: p, to: p, t0: 0, dur: 1, last: None }
    }

    /// A new position from the phone at `now` (ms).
    pub fn target(&mut self, to: Pose, now: u32) {
        if self.last.is_some() && to == self.to {
            return;
        }
        let gap = self.last.map_or(0, |t| now.wrapping_sub(t)).clamp(300, 1500);
        let jump = (to.x - self.to.x).abs().max((to.y - self.to.y).abs()) > SNAP_M * 16;
        self.from = if self.last.is_none() || jump { to } else { self.at(now) };
        (self.to, self.t0, self.dur, self.last) = (to, now, gap, Some(now));
    }

    /// Where to draw the car at `now`.
    pub fn at(&self, now: u32) -> Pose {
        let k = (now.wrapping_sub(self.t0).min(self.dur) as i64 * cmf_wp2_ui::ONE as i64 / self.dur as i64) as i32;
        self.from.toward(self.to, k)
    }

    /// Still on its way.
    pub fn moving(&self, now: u32) -> bool {
        now.wrapping_sub(self.t0) < self.dur && self.from != self.to
    }
}

impl Default for Glide {
    fn default() -> Self {
        Glide::new()
    }
}

/// What the screen is about, besides the model itself.
pub struct Ctx {
    /// The phone has been heard from recently.
    pub live: bool,
    /// Local time of day (hours, minutes), when the watch has it.
    pub clock: Option<(u8, u8)>,
    pub zoom: usize,
    /// Where the car is drawn, when it glides between the phone's updates; else the last state's.
    pub pose: Option<Pose>,
    /// The Home / Work button just tapped, while the phone starts that drive.
    pub pending: Option<u8>,
}

/// The buttons on the screen without a drive: what each asks for, its label, and its top.
pub const BUTTONS: [(u8, &str, i32); 2] = [(crate::proto::P_HOME, "Home", 186), (crate::proto::P_WORK, "Work", 276)];
const BUTTON_W: i32 = 300;
const BUTTON_H: i32 = 76;
const PILL: Rgb = Rgb(40, 40, 46);

/// The button under a tap at `y`, if any. Only `y` is reliable on this panel, and the buttons are stacked.
pub fn button_at(y: i32) -> Option<u8> {
    BUTTONS.iter().find(|b| y >= b.2 - 6 && y < b.2 + BUTTON_H + 6).map(|b| b.0)
}

/// A house or a briefcase, `fg` on the button's `bg`.
fn place_icon(s: &mut impl Surface, kind: u8, cx: i32, cy: i32, fg: Rgb, bg: Rgb) {
    let (k, b) = (fg.rgb565(), bg.rgb565());
    if kind == crate::proto::P_HOME {
        let house = [
            (cx, cy - 15),
            (cx + 15, cy - 1),
            (cx + 11, cy - 1),
            (cx + 11, cy + 13),
            (cx - 11, cy + 13),
            (cx - 11, cy - 1),
            (cx - 15, cy - 1),
        ];
        poly(s, &house, b, |_| k);
        s.rect(cx - 3, cy + 4, 7, 9, b); // the door
    } else {
        cmf_wp2_ui::draw::rrect(s, cx - 7, cy - 14, 14, 10, 3, fg, bg); // the handle
        cmf_wp2_ui::draw::rrect(s, cx - 3, cy - 10, 6, 7, 1, bg, fg);
        cmf_wp2_ui::draw::rrect(s, cx - 15, cy - 7, 30, 21, 4, fg, bg);
        s.rect(cx - 15, cy + 1, 30, 2, b); // the lid's seam
    }
}

/// The screen without a drive: Home and Work, each a tap away from a drive there.
fn launcher(s: &mut impl Surface, m: &Model, pending: Option<u8>) {
    s.rect(0, 0, SIZE, SIZE, 0);
    L.draw(s, C - L.width("Vela Nav") / 2, 136, "Vela Nav", WHITE.rgb565(), 0);
    for (kind, label, top) in BUTTONS {
        let set = m.places & kind != 0;
        let on = pending == Some(kind);
        let (fill, fg) = if on {
            (WHITE, BLACK)
        } else if set {
            (PILL, WHITE)
        } else {
            (Rgb(24, 24, 28), Rgb(90, 90, 96))
        };
        let x = C - BUTTON_W / 2;
        cmf_wp2_ui::draw::rrect(s, x, top, BUTTON_W, BUTTON_H, BUTTON_H / 2, fill, BLACK);
        let cy = top + BUTTON_H / 2;
        place_icon(s, kind, x + 58, cy, fg, fill);
        let text = if on { "Starting…" } else { label };
        L.draw(s, x + 96, cy + L.cap / 2, text, fg.rgb565(), fill.rgb565());
    }
    let (note, lit) = launcher_note(m);
    let c = if lit { ACCENT } else { GREY };
    match note {
        (one, None) => small(s, 396, one, c),
        (first, Some(second)) => {
            small(s, NOTE_Y.0, first, c);
            small(s, NOTE_Y.1, second, c);
        }
    }
}

/// The baselines of the launcher's two-line note (the round screen narrows below).
const NOTE_Y: (i32, i32) = (382, 410);

/// What the launcher says under the buttons, and whether it is a problem (lit).
fn launcher_note(m: &Model) -> ((&'static str, Option<&'static str>), bool) {
    match m.start {
        crate::proto::START_FAILED => (("Couldn't plan that drive", None), true),
        crate::proto::START_ON_PHONE => (("Tap the alert", Some("on your phone")), true),
        _ if m.places == 0 => (("Set Home and Work", Some("on your phone")), false),
        _ => (("or start a drive", Some("on your phone")), false),
    }
}

/// The car's position (sixteenths of a metre, the route's frame) and heading (1/65536 turns clockwise from north).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub x: i32,
    pub y: i32,
    pub course: u16,
}

impl Pose {
    pub fn of(st: &crate::proto::State) -> Pose {
        Pose { x: st.x.saturating_mul(16), y: st.y.saturating_mul(16), course: st.course }
    }

    /// `k` (0..=ONE) of the way from `self` to `to`, turning the short way round.
    pub fn toward(self, to: Pose, k: i32) -> Pose {
        let k = k.clamp(0, cmf_wp2_ui::ONE) as i64;
        let lerp = |a: i32, b: i32| a + ((b as i64 - a as i64) * k / cmf_wp2_ui::ONE as i64) as i32;
        let turn = to.course.wrapping_sub(self.course) as i16 as i64;
        let course = self.course.wrapping_add((turn * k / cmf_wp2_ui::ONE as i64) as i16 as u16);
        Pose { x: lerp(self.x, to.x), y: lerp(self.y, to.y), course }
    }

    /// The largest change between the two on screen at `mpp` metres a pixel, in sixteenths of a pixel (turning counts
    /// as the move of a point at the screen's edge).
    pub fn moved(self, to: Pose, mpp: i32) -> i32 {
        let d = ((to.x - self.x).abs().max((to.y - self.y).abs()) / mpp.max(1)) as i64;
        let turn = (to.course.wrapping_sub(self.course) as i16 as i64).abs();
        d.max(turn * (C * SUB) as i64 * 6 / 65536) as i32
    }
}

/// A small text buffer for `write!` without a heap.
pub struct Buf {
    b: [u8; 32],
    n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 32], n: 0 }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
}

impl Default for Buf {
    fn default() -> Self {
        Buf::new()
    }
}

impl Write for Buf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let k = s.len().min(self.b.len() - self.n);
        self.b[self.n..self.n + k].copy_from_slice(&s.as_bytes()[..k]);
        self.n += k;
        Ok(())
    }
}

/// "350 m", "1.2 km", "14 km"; "500 ft", "0.3 mi", "12 mi".
pub fn distance(m: u32, imperial: bool) -> Buf {
    let mut b = Buf::new();
    let _ = if imperial {
        if m < 161 {
            write!(b, "{} ft", (m * 3281 / 1000 + 25) / 50 * 50)
        } else {
            let tenths = (m * 100 + 8047) / 16093; // m / 160.93, rounded
            if tenths < 100 {
                write!(b, "{}.{} mi", tenths / 10, tenths % 10)
            } else {
                write!(b, "{} mi", (tenths + 5) / 10)
            }
        }
    } else if m < 1000 {
        write!(b, "{} m", if m < 100 { m / 5 * 5 } else { m / 10 * 10 })
    } else if m < 10_000 {
        let h = (m + 50) / 100;
        write!(b, "{}.{} km", h / 10, h % 10)
    } else {
        write!(b, "{} km", (m + 500) / 1000)
    };
    b
}

/// "14 min", "1 h 05".
pub fn duration(s: u32) -> Buf {
    let mut b = Buf::new();
    let min = (s + 30) / 60;
    let _ = if min < 60 { write!(b, "{} min", min) } else { write!(b, "{} h {:02}", min / 60, min % 60) };
    b
}

/// "66+ km", "18+ h 12": a "+" after the first number when the phone sent a field's largest value.
pub fn at_least(b: Buf, clamped: bool) -> Buf {
    if !clamped {
        return b;
    }
    let t = b.as_str();
    let end = t.find(' ').unwrap_or(t.len());
    let mut out = Buf::new();
    let _ = write!(out, "{}+{}", &t[..end], &t[end..]);
    out
}

/// The time of day `s` seconds after `clock`, "17:05" or "5:05 pm".
pub fn arrival(clock: (u8, u8), s: u32, h24: bool) -> Buf {
    let total = (clock.0 as u32 * 60 + clock.1 as u32 + (s + 30) / 60) % (24 * 60);
    let (h, m) = (total / 60, total % 60);
    let mut b = Buf::new();
    let _ = if h24 {
        write!(b, "{:02}:{:02}", h, m)
    } else {
        write!(b, "{}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, m, if h < 12 { "am" } else { "pm" })
    };
    b
}

/// Cohen–Sutherland: the part of a segment inside `[lo, hi]²`, or `None`.
pub fn clip(mut a: (i32, i32), mut b: (i32, i32), lo: i32, hi: i32) -> Option<((i32, i32), (i32, i32))> {
    let code =
        |p: (i32, i32)| (p.0 < lo) as u8 | ((p.0 > hi) as u8) << 1 | ((p.1 < lo) as u8) << 2 | ((p.1 > hi) as u8) << 3;
    let (mut ca, mut cb) = (code(a), code(b));
    for _ in 0..8 {
        if ca | cb == 0 {
            return Some((a, b));
        }
        if ca & cb != 0 {
            return None;
        }
        let out = if ca != 0 { ca } else { cb };
        let (x0, y0, x1, y1) = (a.0 as i64, a.1 as i64, b.0 as i64, b.1 as i64);
        let p = if out & 8 != 0 {
            (x0 + (x1 - x0) * (hi as i64 - y0) / (y1 - y0), hi as i64)
        } else if out & 4 != 0 {
            (x0 + (x1 - x0) * (lo as i64 - y0) / (y1 - y0), lo as i64)
        } else if out & 2 != 0 {
            (hi as i64, y0 + (y1 - y0) * (hi as i64 - x0) / (x1 - x0))
        } else {
            (lo as i64, y0 + (y1 - y0) * (lo as i64 - x0) / (x1 - x0))
        };
        let p = (p.0 as i32, p.1 as i32);
        if out == ca {
            (a, ca) = (p, code(p));
        } else {
            (b, cb) = (p, code(p));
        }
    }
    None
}

/// Direction `a` (turns, clockwise from up) as a screen vector of length `r`.
fn dir(a: u16, r: i32) -> (i32, i32) {
    ((r * sin(a)) >> 14, -(r * cos(a)) >> 14)
}

/// A maneuver icon in a box of radius `r` around (cx, cy): thick strokes with round ends, like a road sign.
pub fn icon(s: &mut impl Surface, code: u8, cx: i32, cy: i32, r: i32, c: Rgb) {
    let w = (r * 2 / 7).max(4);
    let mut g = Sign::new(w);
    g.halo = 3;
    let hl = r * 3 / 5; // arrowhead length
    // a stem up from the bottom that bends towards `a` at `elbow` below the centre
    // (the stem leans away from the turn by `lean` so the whole sign sits centred)
    let turn = |g: &mut Sign, a: u16, elbow: i32, len: i32, lean: i32, hl: i32| {
        let sh = dir(a, len - hl / 2);
        let x = cx - lean;
        let e = (x, cy + elbow);
        let tip = (x + dir(a, len).0, e.1 + dir(a, len).1);
        g.seg((x, cy + r), e).seg(e, (x + sh.0, e.1 + sh.1)).tri(head(tip, a, hl));
    };
    let gentle = |g: &mut Sign, a: u16, elbow: i32| turn(g, a, elbow, r, dir(a, r * 2 / 5).0 / 2, hl);
    let sharp = |g: &mut Sign, a: u16| turn(g, a, -r * 3 / 4, r * 13 / 10, dir(a, r).0 * 7 / 10, r / 2);
    // a right angle with a round bend: up, then `sign` (1 right, -1 left)
    let square = |g: &mut Sign, sign: i32| {
        let rho = r * 3 / 5;
        let (x, y) = (cx - sign * r / 2, cy - r / 3);
        let tip = (cx + sign * r, y);
        let start = if sign > 0 { 0x8000 } else { 0 };
        g.seg((x, cy + r), (x, y + rho))
            .arc((x + sign * rho, y + rho), rho, start, sign * 0x4000, 6)
            .seg((x + sign * rho, y), (tip.0 - sign * hl / 2, y))
            .tri(head(tip, if sign > 0 { 0x4000 } else { 0xC000 }, hl));
    };
    match code {
        man::CONTINUE => {
            g.seg((cx, cy + r), (cx, cy - r + hl / 2)).tri(head((cx, cy - r), 0, hl));
        }
        man::SLIGHT_LEFT => gentle(&mut g, 0xE000, 0),
        man::SLIGHT_RIGHT => gentle(&mut g, 0x2000, 0),
        man::LEFT => square(&mut g, -1),
        man::RIGHT => square(&mut g, 1),
        man::SHARP_LEFT => sharp(&mut g, 0xA000),
        man::SHARP_RIGHT => sharp(&mut g, 0x6000),
        man::KEEP_LEFT => gentle(&mut g, 0xF000, r / 4),
        man::KEEP_RIGHT => gentle(&mut g, 0x1000, r / 4),
        man::UTURN => {
            let (rx, top) = (r / 2, cy - r / 4);
            g.seg((cx + rx, cy + r), (cx + rx, top))
                .arc((cx, top), rx, 0, -0x8000, 10)
                .seg((cx - rx, top), (cx - rx, cy + r - hl / 2))
                .tri(head((cx - rx, cy + r), 0x8000, hl));
        }
        man::ROUNDABOUT => {
            let rr = r * 2 / 5;
            g.ring((cx, cy), rr)
                .seg((cx, cy + r), (cx, cy + rr))
                .seg((cx, cy - rr), (cx, cy - r - 4 + r / 4))
                .tri(head((cx, cy - r - 4), 0, r / 2));
        }
        man::ARRIVE => {
            let pin = cy - r / 4;
            let k = RED.rgb565();
            poly(s, &[(cx - r / 2 + 1, pin + r / 6), (cx + r / 2 - 1, pin + r / 6), (cx, cy + r)], 0, |_| k);
            disc(s, cx, pin, r / 2, RED, BLACK);
            disc(s, cx, pin, r / 5, WHITE, RED);
        }
        man::OFF_ROUTE => {
            disc(s, cx, cy, r + 3, BLACK, BLACK);
            ring(s, cx, cy, r - w, r, ACCENT, BLACK);
            let k = ACCENT.rgb565();
            s.rect(cx - w / 2, cy - r / 2, w, r * 2 / 3, k);
            s.rect(cx - w / 2, cy + r / 3, w, w, k);
        }
        _ => {}
    }
    let m = w + 6 + g.halo;
    g.draw(s, cx - r - m, cy - r - m, cx + r + m, cy + r + m, c.rgb565(), 0);
}

/// The car: a chevron pointing up, lit on its left face, with a black rim so it reads over the white route. It lies
/// mostly behind the car's position, over road already driven, so the turn just ahead stays in sight.
fn car(s: &mut impl Surface, fix: bool) {
    let (x, y) = CAR;
    let shape = |k: i32| [(x, y - 10 - k), (x + 13 + k, y + 18 + k), (x, y + 11 + k / 2), (x - 13 - k, y + 18 + k)];
    poly(s, &shape(3), 0, |_| 0);
    let (lit, dark) = if fix { (WHITE.rgb565(), SHADE.rgb565()) } else { (GREY.rgb565(), TRACK.rgb565()) };
    poly(s, &shape(0), 0, |px| if px < x { lit } else { dark });
}

fn limit_badge(s: &mut impl Surface, limit: u8, x: i32, y: i32) {
    disc(s, x, y, 31, RED, BLACK);
    disc(s, x, y, 24, WHITE, RED);
    let mut b = Buf::new();
    let _ = write!(b, "{}", limit);
    let t = b.as_str();
    L.draw(s, x - L.width(t) / 2, y + L.cap / 2, t, 0, WHITE.rgb565());
}

/// How wide a text line with its baseline at `y` may be, from what the circle leaves there.
fn room(f: &crate::font::Font, y: i32, margin: i32) -> i32 {
    let (x0, x1) = geom::chord(y - f.cap, y + f.descent / 2, margin);
    x1 - x0
}

/// A line of small text centred at baseline `y`; a road name in a script the font lacks falls back to the
/// loader's font (ASCII and Cyrillic).
fn small(s: &mut impl Surface, y: i32, t: &str, c: Rgb) {
    if S.covers(t) {
        ink_centre(&S, s, C, y, t, room(&S, y, 14), c);
    } else {
        let (_, cells) = geom::text_box(y - S.cap, 14);
        let n = cmf_wp2_ui::text::chars(t).min(cells);
        fitted(s, C - n as i32 * CHAR / 2, y - S.cap, t, n, c.rgb565());
    }
}

fn message(s: &mut impl Surface, title: &str, sub: &str) {
    s.rect(0, 0, SIZE, SIZE, 0);
    L.draw(s, C - L.width(title) / 2, C - 4, title, WHITE.rgb565(), 0);
    small(s, C + 38, sub, GREY);
}

/// What the line at the top says: the time left, the distance left, and the arrival when the watch knows the time.
fn left(m: &Model, clock: Option<(u8, u8)>) -> (Buf, Buf, Option<Buf>) {
    let st = &m.state;
    let rem = st.remaining_s as u32;
    let far = st.remaining_s == crate::proto::CLAMPED;
    let left = at_least(duration(rem), far);
    let mut rest = Buf::new();
    let dist = distance(st.remaining_10m as u32 * 10, st.imperial());
    let _ = write!(rest, " · {}", at_least(dist, st.remaining_10m == crate::proto::CLAMPED).as_str());
    // past the field's range the arrival time would be a guess
    let eta = clock.filter(|_| !far).map(|c| arrival(c, rem, st.clock24()));
    (left, rest, eta)
}

/// "5 min" / "1 h 05" big, its numbers white and its units grey; the distance and the arrival beside it.
fn header(s: &mut impl Surface, m: &Model, clock: Option<(u8, u8)>) {
    let (left, rest, eta) = left(m, clock);
    let y = 88;
    let max = room(&L, y, 4);
    let mut w = L.width(left.as_str()) + S.width(rest.as_str());
    let eta_w = eta.as_ref().map_or(0, |e| S.width(" · ") + S.width(e.as_str()));
    let show_eta = w + eta_w <= max;
    if show_eta {
        w += eta_w;
    }
    let mut x = C - w / 2;
    for (k, word) in left.as_str().split(' ').enumerate() {
        if k > 0 {
            x += L.width(" ");
        }
        let digits = word.starts_with(|c: char| c.is_ascii_digit());
        x = ink(&L, s, x, y, word, if digits { WHITE } else { GREY });
    }
    x = ink(&S, s, x, y, rest.as_str(), GREY);
    if let (true, Some(e)) = (show_eta, &eta) {
        x = ink(&S, s, x, y, " · ", GREY);
        ink(&S, s, x, y, e.as_str(), WHITE);
    }
}

/// The share of the route behind the car, 0..=ONE, from the road distance left and the route line's length.
pub fn done(m: &Model) -> i32 {
    let total = m.length_m();
    if total == 0 {
        return 0;
    }
    let left = (m.state.remaining_10m as i64 * 10).min(total);
    ((total - left) * cmf_wp2_ui::ONE as i64 / total) as i32
}

/// The arc along the bottom, `k` (0..=ONE) of it filled from its left end.
fn progress(s: &mut impl Surface, k: i32) {
    let (r0, r1) = ARC_R;
    let span = 2 * ARC_HALF;
    let fill = span * k.clamp(0, cmf_wp2_ui::ONE) as u32 / cmf_wp2_ui::ONE as u32;
    // the direction the fill has come to: what is clockwise of it (towards the left end) is filled
    let at = (0x4000 + ARC_HALF - fill) as u16;
    let (ux, uy) = (cos(at), sin(at));
    // only the rows and columns the arc is in: a quarter of the ring, whose ends lie on the diagonals
    for y in r0 * 7 / 10..=r1 {
        let mut run: Option<(i32, u16)> = None;
        for x in -y..=y + 1 {
            // how much of the pixel the ring covers, in sixteenths, from the distance to the centre
            let d2 = x * x + y * y;
            let c = if x > y || d2 < (r0 - 1) * (r0 - 1) || d2 > (r1 + 1) * (r1 + 1) {
                0
            } else {
                let d = isqrt(d2 << 8);
                let cover = (d - r0 * 16).min(r1 * 16 - d) + 8;
                let lit = ((ux * y - uy * x + Q14 / 2) >> 4).clamp(0, cmf_wp2_ui::ONE);
                BLACK.mix(TRACK.mix(WHITE, if fill > 0 { lit } else { 0 }), cover.clamp(0, 16) * 64).rgb565()
            };
            if run.is_none_or(|r| r.1 != c) {
                if let Some((from, c)) = run
                    && c != 0
                {
                    s.rect(C + from, C + y, x - from, 1, c);
                }
                run = Some((x, c));
            }
        }
    }
    let rm = (r0 + r1) / 2;
    let end = |a: u32| {
        (
            (C as i64 + rm as i64 * cos(a as u16) as i64 / Q14 as i64) as i32,
            (C as i64 + rm as i64 * sin(a as u16) as i64 / Q14 as i64) as i32,
        )
    };
    let (l, rgt) = (end(0x4000 + ARC_HALF), end(0x4000 - ARC_HALF));
    disc(s, l.0, l.1, (r1 - r0) / 2, if fill > 0 { WHITE } else { TRACK }, BLACK);
    disc(s, rgt.0, rgt.1, (r1 - r0) / 2, if fill >= span { WHITE } else { TRACK }, BLACK);
}

/// The baseline of the distance to the next turn.
const TURN_Y: i32 = 378;
const TURN_ICON_W: i32 = 72;

/// The distance to the next turn, and where the arrow with it starts and it ends: the two are centred together.
fn turn_line(m: &Model) -> (Buf, i32, i32) {
    let st = &m.state;
    let d = at_least(distance(st.dist_m as u32, st.imperial()), st.dist_m == crate::proto::CLAMPED);
    let (num, unit) = d.as_str().split_once(' ').unwrap_or((d.as_str(), ""));
    let w = TURN_ICON_W + 22 + XL.width(num) + 8 + L.width(unit);
    (d, C - w / 2, C - w / 2 + w)
}

/// The next turn's arrow, big at the bottom; the one after it small when it comes quickly.
fn turn_icons(s: &mut impl Surface, m: &Model) {
    let st = &m.state;
    if st.maneuver == man::OFF_ROUTE {
        return icon(s, man::OFF_ROUTE, C - 96, TURN_Y - 28, 30, ACCENT);
    }
    let (_, x, end) = turn_line(m);
    icon(s, st.maneuver, x + TURN_ICON_W / 2, TURN_Y - XL.cap / 2, 34, WHITE);
    if soon_after(m) {
        icon(s, st.after, end + 26, TURN_Y - L.cap - 30, 13, GREY);
    }
}

fn soon_after(m: &Model) -> bool {
    m.state.after != man::NONE && m.state.after_m <= 300
}

/// The distance to the next turn and its unit, beside the arrow.
fn turn(s: &mut impl Surface, m: &Model) {
    if m.state.maneuver == man::OFF_ROUTE {
        ink(&L, s, C - 50, TURN_Y - 26, "Off route", ACCENT);
        ink(&S, s, C - 50, TURN_Y + 8, "Rerouting…", GREY);
        return;
    }
    let (d, x, _) = turn_line(m);
    let (num, unit) = d.as_str().split_once(' ').unwrap_or((d.as_str(), ""));
    let after = ink(&XL, s, x + TURN_ICON_W + 22, TURN_Y, num, WHITE);
    ink(&L, s, after + 8, TURN_Y, unit, GREY);
}

/// What lies over the map, in drawing order. Each piece is recorded on the tape when what it shows changes, and played
/// back every frame: drawing it takes far longer than its pixels.
const PIECES: usize = 8;

/// What piece `i` shows, as a hash that is never 0.
fn piece_key(i: usize, m: &Model, clock: Option<(u8, u8)>) -> u32 {
    let st = &m.state;
    let mut h = 0x811c_9dc5u32;
    let mut add = |b: &[u8]| b.iter().for_each(|&b| h = (h ^ b as u32).wrapping_mul(0x0100_0193));
    match i {
        0 => add(&[st.fix() as u8]),
        1 => add(&[st.limit]),
        2 => clock.iter().for_each(|c| add(&[c.0, c.1, st.clock24() as u8])),
        3 => {
            let (left, rest, eta) = left(m, clock);
            add(left.as_str().as_bytes());
            add(rest.as_str().as_bytes());
            eta.iter().for_each(|e| add(e.as_str().as_bytes()));
        }
        4 => add(m.text().as_bytes()),
        5 => {
            let (_, x, end) = turn_line(m);
            add(&[st.maneuver, if soon_after(m) { st.after } else { 0 }, x as u8, end as u8]);
        }
        6 if st.maneuver == man::OFF_ROUTE => add(b"off"),
        6 => add(turn_line(m).0.as_str().as_bytes()),
        _ => add(&done(m).to_le_bytes()),
    }
    h.max(1)
}

fn piece(i: usize, s: &mut Screen, m: &Model, clock: Option<(u8, u8)>) {
    let st = &m.state;
    match i {
        0 => car(s, st.fix()),
        1 if st.limit > 0 => limit_badge(s, st.limit, 388, 282),
        1 => {}
        2 => {
            if let Some(c) = clock {
                let now = arrival(c, 0, st.clock24());
                ink(&S, s, C - S.width(now.as_str()) / 2, 38, now.as_str(), GREY);
            }
        }
        3 => header(s, m, clock),
        4 => small(s, 120, m.text(), WHITE),
        5 => turn_icons(s, m),
        6 => turn(s, m),
        _ => progress(s, done(m)),
    }
}

/// What a drive keeps from frame to frame.
pub struct Cache {
    pub fade: Fade,
    tape: Tape<PIECES>,
}

/// Runs the tape wants room for, `PIECES` times the largest piece (the test drives' largest is under 3 000).
pub const TAPE_RUNS: usize = PIECES * 4096;

impl Cache {
    pub const fn new() -> Cache {
        Cache { fade: Fade::new(), tape: Tape::new() }
    }
}

impl Default for Cache {
    fn default() -> Self {
        Cache::new()
    }
}

/// The pieces over the map, from the tape in `runs`; without room for one they are drawn anew. At most one piece is
/// recorded a frame once all are there, so a second's changes do not land on one frame.
fn pieces(s: &mut Screen, m: &Model, clock: Option<(u8, u8)>, tape: &mut Tape<PIECES>, runs: &mut [Run]) {
    let mut recorded = false;
    for i in 0..PIECES {
        if runs.is_empty() {
            piece(i, s, m, clock);
            continue;
        }
        let (key, was) = (piece_key(i, m, clock), tape.key[i]);
        if key != was && (was == 0 || !recorded) {
            recorded = true;
            if !tape.record(runs, i, key, |s| piece(i, s, m, clock)) {
                tape.key[i] = 0;
                piece(i, s, m, clock);
                continue;
            }
        }
        s.play(tape.piece(runs, i));
    }
}

/// The whole screen. `runs` is room for the tape; empty, everything is drawn anew.
pub fn draw(s: &mut Screen, m: &Model, ctx: &Ctx, cache: &mut Cache, runs: &mut [Run]) {
    let st = &m.state;
    if !m.has_state || !ctx.live {
        return message(s, "Vela Nav", if m.has_state { "Phone out of reach" } else { "Waiting for your phone…" });
    }
    if !st.active() {
        return launcher(s, m, ctx.pending);
    }
    if st.arrived() {
        s.rect(0, 0, SIZE, SIZE, 0);
        icon(s, man::ARRIVE, C, 168, 46, RED);
        L.draw(s, C - L.width("Arrived") / 2, 268, "Arrived", WHITE.rgb565(), 0);
        small(s, 308, m.text(), GREY);
        return;
    }
    let lens = Lens::new(ctx.pose.unwrap_or(Pose::of(st)), ZOOMS[ctx.zoom.min(ZOOMS.len() - 1)]);
    s.clear();
    if m.roads().n_lines > 0 {
        cache.fade.build(m, &lens, [ROAD_MINOR, ROAD_MAJOR]);
        map::roads(s, m, &cache.fade, &lens);
    }
    if m.route_len >= 2 {
        let line = &m.route[..m.route_len];
        // the line changes from passed to ahead under the car, wherever the glide has it
        let (next, here) = map::split(line, &lens, st.progress as usize);
        let on_screen = |p: &[i32; 2]| lens.to(*p);
        map::route(s, line[..next].iter().map(on_screen).chain([here]), 10, PASSED);
        map::route(s, core::iter::once(here).chain(line[next..].iter().map(on_screen)), 16, WHITE);
        let end = lens.to(line[line.len() - 1]);
        let end = (end.0 >> 4, end.1 >> 4);
        if geom::inside(end.0, end.1) {
            disc(s, end.0, end.1, 13, BLACK, WHITE);
            disc(s, end.0, end.1, 9, RED, BLACK);
        }
    }
    pieces(s, m, ctx.clock, &mut cache.tape, runs);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::enc::{route, state};
    use crate::proto::{F_ACTIVE, F_CLOCK24, F_FIX, State};
    use std::boxed::Box;
    use std::vec;

    fn at(s: &Screen, x: i32, y: i32) -> u16 {
        let Screen::Px(px) = s else { unreachable!() };
        px[(y * SIZE + x) as usize]
    }

    #[test]
    fn formats() {
        assert_eq!(distance(347, false).as_str(), "340 m");
        assert_eq!(distance(42, false).as_str(), "40 m");
        assert_eq!(distance(1249, false).as_str(), "1.2 km");
        assert_eq!(distance(9960, false).as_str(), "10.0 km");
        assert_eq!(distance(23_600, false).as_str(), "24 km");
        assert_eq!(distance(100, true).as_str(), "350 ft");
        assert_eq!(distance(500, true).as_str(), "0.3 mi");
        assert_eq!(distance(40_000, true).as_str(), "25 mi");
        assert_eq!(duration(840).as_str(), "14 min");
        assert_eq!(duration(3900).as_str(), "1 h 05");
        assert_eq!(arrival((23, 50), 1200, true).as_str(), "00:10");
        assert_eq!(arrival((12, 5), 0, false).as_str(), "12:05 pm");
        assert_eq!(arrival((0, 59), 60, false).as_str(), "1:00 am");
    }

    #[test]
    fn heading_up() {
        let to = |p, x: i32, y: i32, course, mpp| {
            let (x, y) = Lens::new(Pose { x: x * 16, y: y * 16, course }, mpp).to(p);
            (x >> 4, y >> 4)
        };
        // heading east (a quarter turn): a point 100 m east is straight ahead, one 100 m south is to the right
        assert_eq!(to([100, 0], 0, 0, 0x4000, 1), (CAR.0, CAR.1 - 100));
        assert_eq!(to([0, -100], 0, 0, 0x4000, 1), (CAR.0 + 100, CAR.1));
        assert_eq!(to([0, 100], 0, 0, 0, 2), (CAR.0, CAR.1 - 50));
        // far away does not overflow
        assert!(to([2_000_000_000, -2_000_000_000], -100_000_000, 100_000_000, 0x2000, 1).0 > SIZE);
    }

    #[test]
    fn clipping() {
        assert_eq!(clip((10, 10), (20, 20), 0, 100), Some(((10, 10), (20, 20))));
        assert_eq!(clip((-50, -50), (-10, -10), 0, 100), None);
        assert_eq!(clip((-100, 50), (200, 50), 0, 100), Some(((0, 50), (100, 50))));
    }

    fn model() -> Box<Model> {
        let mut m = Box::new(Model::new());
        let pts: vec::Vec<[i32; 2]> =
            (0..60).map(|i| if i < 30 { [0, i * 20] } else { [(i - 29) * 20, 580] }).collect();
        let (msgs, seq) = route(0, 1, &pts);
        msgs.iter().for_each(|x| {
            m.apply(x);
        });
        let st = State {
            flags: F_ACTIVE | F_FIX | F_CLOCK24,
            maneuver: man::RIGHT,
            dist_m: 180,
            remaining_10m: 120,
            remaining_s: 300,
            limit: 50,
            x: 0,
            y: 400,
            progress: 21,
            ..State::default()
        };
        m.apply(&state(seq, &st));
        m.apply(&crate::proto::enc::msg(b'T', seq.wrapping_add(1), b"Bannerghatta Main Road"));
        m
    }

    #[test]
    fn draws_a_drive() {
        let m = model();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Screen::Px(&mut px);
        draw(
            &mut fb,
            &m,
            &Ctx { live: true, clock: Some((17, 0)), zoom: ZOOM_DEFAULT, pose: None, pending: None },
            &mut Box::new(Cache::new()), &mut []
        );
        // the route ahead passes above the car, the car is drawn, the turn goes right of the centre
        assert_eq!(at(&fb, CAR.0, CAR.1 - 50), WHITE.rgb565());
        // the car: lit left face, shaded right face, a black rim above its tip
        assert_eq!(at(&fb, CAR.0 - 4, CAR.1 + 6), WHITE.rgb565());
        assert_eq!(at(&fb, CAR.0 + 4, CAR.1 + 6), SHADE.rgb565());
        assert_eq!(at(&fb, CAR.0, CAR.1 - 11), 0);
        // and the route is in sight right in front of it
        assert_eq!(at(&fb, CAR.0, CAR.1 - 15), WHITE.rgb565());
        assert_eq!(at(&fb, 388, 262), WHITE.rgb565()); // limit badge, above its digits
        assert_eq!(at(&fb, 388, 282 - 28), RED.rgb565());
        // 1.2 km left of a 1.18 km line: nothing done yet, the arc is all track
        assert_eq!(done(&m), 0);
        assert_eq!(at(&fb, C, C + 218), TRACK.rgb565());
        // nothing lit outside the circle
        for y in 0..SIZE {
            for x in 0..SIZE {
                if !geom::inside(x, y) {
                    assert_eq!(at(&fb, x, y), 0, "lit at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn streets_fade_away_from_the_route() {
        let mut m = model();
        // the route runs north at x 0; a street crosses it east-west at y 500, and one runs north far to the east
        let lines = vec![(false, vec![[-600, 500], [600, 500]]), (true, vec![[500, 300], [500, 700]])];
        // the model's run used seq 0..=5
        let (msgs, _) = crate::proto::enc::roads(6, 1, [0, 400], &lines);
        msgs.iter().for_each(|x| {
            m.apply(x);
        });
        assert_eq!(m.roads().n_lines, 2);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Screen::Px(&mut px);
        let mut fade = Box::new(Cache::new());
        draw(&mut fb, &m, &Ctx { live: true, clock: None, zoom: ZOOM_DEFAULT, pose: None, pending: None }, &mut fade, &mut []);
        // 100 m ahead of the car at 3 m/px: the cross street, full strength beside the route, gone 200 px away
        let y = CAR.1 - 100 / 3;
        assert_eq!(at(&fb, C + 30, y), ROAD_MINOR.rgb565());
        assert_eq!(at(&fb, C - 220, y), 0);
    }

    #[test]
    fn the_car_glides_the_short_way_round() {
        let a = Pose { x: 0, y: 0, course: 65000 };
        let b = Pose { x: 100, y: -40, course: 500 };
        let half = a.toward(b, 512);
        assert_eq!((half.x, half.y), (50, -20));
        // 65000 -> 500 turns through north (1036 units), not back round the whole compass
        assert_eq!(half.course, 65000u16.wrapping_add(518));
        assert_eq!(a.toward(b, 1024), b);
        assert_eq!(a.toward(b, 0), a);
        assert!(a.moved(b, 3) >= 33);
        assert_eq!(a.moved(a, 3), 0);
    }

    #[test]
    fn the_glide_follows_the_updates() {
        let mut g = Glide::new();
        let p = |x, course| Pose { x, y: 0, course };
        g.target(p(0, 0), 1000);
        assert_eq!(g.at(1000), p(0, 0)); // the first one is where it is
        g.target(p(20, 1000), 2000);
        assert!(g.moving(2400));
        assert_eq!(g.at(2500), p(10, 500)); // half way through the second between updates
        assert_eq!(g.at(3000), p(20, 1000));
        assert!(!g.moving(3000));
        // an update arriving mid-glide starts from where the car is drawn, not where it was going
        g.target(p(40, 1000), 3000);
        g.target(p(60, 1000), 3500);
        assert_eq!(g.at(3500).x, 30);
        // a reroute far away is not glided across the map
        g.target(p(50_000, 0), 4000);
        assert_eq!(g.at(4000), p(50_000, 0));
    }

    #[test]
    fn without_a_drive_home_and_work_are_buttons() {
        let mut m = Box::new(Model::new());
        m.apply(&state(0, &State { flags: F_CLOCK24, ..State::default() }));
        m.apply(&crate::proto::enc::msg(b'P', 1, &[crate::proto::P_HOME, 0]));
        assert_eq!(m.places, crate::proto::P_HOME);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Screen::Px(&mut px);
        let ctx = |pending| Ctx { live: true, clock: None, zoom: ZOOM_DEFAULT, pose: None, pending };
        draw(&mut fb, &m, &ctx(None), &mut Box::new(Cache::new()), &mut []);
        let (home, work) = (BUTTONS[0].2 + 4, BUTTONS[1].2 + 4);
        assert_eq!(at(&fb, C, home), PILL.rgb565()); // Home is set
        assert_ne!(at(&fb, C, work), PILL.rgb565()); // Work is not: dimmed
        drop(fb);
        let mut fb = Screen::Px(&mut px);
        draw(&mut fb, &m, &ctx(Some(crate::proto::P_HOME)), &mut Box::new(Cache::new()), &mut []);
        assert_eq!(at(&fb, C, home), WHITE.rgb565()); // tapped: lit while the phone starts it
        assert_eq!(button_at(BUTTONS[0].2 + 30), Some(crate::proto::P_HOME));
        assert_eq!(button_at(BUTTONS[1].2 + 30), Some(crate::proto::P_WORK));
        assert_eq!(button_at(60), None);
        assert!(L.covers("Home Work Starting…"));
    }

    #[test]
    fn the_arc_fills_with_the_drive() {
        let mut m = model();
        assert_eq!(m.length_m(), 1180);
        m.state.remaining_10m = 59;
        assert_eq!(done(&m), 512);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Screen::Px(&mut px);
        progress(&mut fb, 512);
        // half full: white left of 6 o'clock, track right of it
        assert_eq!(at(&fb, C - 40, C + 214), WHITE.rgb565());
        assert_eq!(at(&fb, C + 40, C + 214), TRACK.rgb565());
    }

    #[test]
    fn launcher_notes_fit_their_line() {
        let mut m = Box::new(Model::new());
        for (start, places) in [(crate::proto::START_FAILED, 3), (crate::proto::START_ON_PHONE, 3), (0, 0), (0, 3)] {
            (m.start, m.places) = (start, places);
            let ((first, second), _) = launcher_note(&m);
            let y = if second.is_some() { NOTE_Y.0 } else { 396 };
            assert!(S.covers(first) && S.width(first) <= room(&S, y, 14), "{first}");
            if let Some(t) = second {
                assert!(S.covers(t) && S.width(t) <= room(&S, NOTE_Y.1, 14), "{t}");
            }
        }
    }

    #[test]
    fn a_field_at_its_largest_reads_as_at_least() {
        assert_eq!(at_least(distance(65_535, false), true).as_str(), "66+ km");
        assert_eq!(at_least(distance(655_350, true), true).as_str(), "407+ mi");
        assert_eq!(at_least(duration(65_535), true).as_str(), "18+ h 12");
        assert_eq!(at_least(distance(420, false), false).as_str(), "420 m");
    }

    #[test]
    fn the_phone_asking_for_a_tap_says_so() {
        let mut m = Box::new(Model::new());
        m.apply(&state(0, &State { flags: F_CLOCK24, ..State::default() }));
        m.apply(&crate::proto::enc::msg(b'P', 1, &[crate::proto::P_HOME, crate::proto::START_ON_PHONE]));
        assert_eq!(m.start, crate::proto::START_ON_PHONE);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Screen::Px(&mut px);
        let ctx = Ctx { live: true, clock: None, zoom: ZOOM_DEFAULT, pose: None, pending: None };
        draw(&mut fb, &m, &ctx, &mut Box::new(Cache::new()), &mut []);
        assert!((NOTE_Y.0 - 18..NOTE_Y.1).any(|y| (0..SIZE).any(|x| at(&fb, x, y) == ACCENT.rgb565())), "the note is lit");
    }

    #[test]
    fn every_icon_stays_in_its_box() {
        for code in 0..=13 {
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut fb = Screen::Px(&mut px);
            icon(&mut fb, code, C, C, 32, WHITE);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if at(&fb, x, y) != 0 {
                        assert!((x - C).abs() <= 40 && (y - C).abs() <= 40, "icon {code} at {x},{y}");
                    }
                }
            }
        }
    }

    /// What recording each piece over the map costs: the runs it takes and host time, for comparing them.
    /// `cargo test -p vela-nav piece_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn piece_cost() {
        let m = model();
        let mut runs = vec![Run::default(); TAPE_RUNS];
        let mut tape = Tape::<PIECES>::new();
        for i in 0..PIECES {
            let t = std::time::Instant::now();
            for _ in 0..50 {
                assert!(tape.record(&mut runs, i, 1, |s| piece(i, s, &m, Some((17, 0)))));
            }
            std::println!("piece {i}: {} runs, {} us", tape.piece(&runs, i).len(), t.elapsed().as_micros() / 50);
        }
    }
}
