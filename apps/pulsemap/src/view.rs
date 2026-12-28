//! Anti-aliased Samsung Galaxy Watch–style live navigation renderer for PulseMap.
//! Renders against `cmf_wp2_ui::Surface` so host tests and preview renders match the watch framebuffer pixel for pixel.

use crate::font::{poly_half, Font};
use crate::fonts::{L, M, MB, S};
use crate::map::{maneuver_label, Model};
use crate::sign::draw_maneuver;
use cmf_wp2_ui::draw::{arc, disc, line, ring, rrect};
use cmf_wp2_ui::motion::{cos, sin, Q14};
use cmf_wp2_ui::{geom, Rgb, Surface, C, SIZE};
use core::fmt::Write;

// Galaxy Watch / Google Maps Dark AMOLED palette
const BG_MAP: Rgb = Rgb(14, 21, 33);         // #0E1521 deep midnight slate
const BG_BLACK: Rgb = Rgb(5, 8, 15);         // #05080F idle AMOLED backdrop
const RING_SUBTLE: Rgb = Rgb(23, 35, 54);    // #172336 concentric distance rings
const TRACK_RIM: Rgb = Rgb(26, 40, 62);      // #1A283E outer progress ring track
const PROG_FILL: Rgb = Rgb(34, 211, 238);    // #22D3EE bright cyan progress arc
const ROAD_CASE: Rgb = Rgb(24, 34, 52);      // #182234 soft outer street casing
const ROAD_FILL: Rgb = Rgb(62, 79, 107);     // #3E4F6B clean slate-blue streets
const ROUTE_CASE: Rgb = Rgb(10, 68, 134);    // #0A4486 deep blue route casing
const ROUTE_CORE: Rgb = Rgb(52, 168, 255);   // #34A8FF vivid navigation blue-cyan
const ROUTE_PASSED: Rgb = Rgb(54, 72, 99);   // #364863 muted travelled route
const PUCK_HALO: Rgb = Rgb(19, 49, 86);      // #133156 soft radar halo
const PUCK_RING: Rgb = Rgb(42, 114, 204);    // #2A72CC crisp halo border
const PUCK_L: Rgb = Rgb(96, 178, 255);       // #60B2FF left lit facet
const PUCK_R: Rgb = Rgb(31, 107, 235);       // #1F6BEB right shaded facet
const DEST_RED: Rgb = Rgb(244, 63, 94);      // #F43F5E crisp coral-red destination pin

const GREEN_BG: Rgb = Rgb(10, 123, 79);      // #0A7B4F Galaxy Watch nav green
const GREEN_BADGE: Rgb = Rgb(17, 156, 101);  // #119C65 icon circle
const GREEN_EDGE: Rgb = Rgb(36, 184, 125);   // #24B87D crisp top/edge highlight
const GREEN_TXT: Rgb = Rgb(52, 211, 153);    // #34D399 bright emerald ETA minutes

const AMBER_BG: Rgb = Rgb(180, 83, 9);       // #B45309 urgent turn banner
const AMBER_BADGE: Rgb = Rgb(217, 119, 6);   // #D97706
const AMBER_EDGE: Rgb = Rgb(245, 158, 11);   // #F59E0B

const BLUE_BG: Rgb = Rgb(29, 78, 216);       // #1D4ED8 arrived / work button
const BLUE_EDGE: Rgb = Rgb(96, 165, 250);    // #60A5FA

const RED_BG: Rgb = Rgb(175, 28, 28);        // #AF1C1C off-route banner
const RED_BADGE: Rgb = Rgb(220, 38, 38);     // #DC2626
const RED_EDGE: Rgb = Rgb(248, 113, 113);    // #F87171

const PILL_BG: Rgb = Rgb(18, 27, 42);        // #121B2A floating dark glass pill
const PILL_EDGE: Rgb = Rgb(47, 66, 96);      // #2F4260 crisp 1px border
const PILL_SUB: Rgb = Rgb(190, 210, 230);    // #BED2E6 soft secondary text
const WHITE: Rgb = Rgb(255, 255, 255);
const GREY: Rgb = Rgb(148, 163, 184);        // #94A3B8 slate muted text
const LIMIT_RED: Rgb = Rgb(225, 42, 42);     // European speed limit ring

// Idle button geometry (also used for exact touch hit-testing)
pub const IDLE_BTN_Y: i32 = 248;
pub const IDLE_BTN_W: i32 = 152;
pub const IDLE_BTN_H: i32 = 58;
pub const HOME_BTN_X: i32 = C - IDLE_BTN_W - 8;
pub const WORK_BTN_X: i32 = C + 8;

/// Fixed-capacity text formatting buffer without heap allocation.
struct Buf {
    b: [u8; 40],
    n: usize,
}
impl Buf {
    fn new() -> Self {
        Self { b: [0; 40], n: 0 }
    }
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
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

/// Which shortcut button (if any) sits under a touch point on the ready screen.
pub fn idle_button_at(x: i32, y: i32) -> Option<bool> {
    if y >= IDLE_BTN_Y - 10 && y <= IDLE_BTN_Y + IDLE_BTN_H + 10 {
        if x >= HOME_BTN_X - 8 && x <= HOME_BTN_X + IDLE_BTN_W + 8 {
            return Some(true); // Home
        }
        if x >= WORK_BTN_X - 8 && x <= WORK_BTN_X + IDLE_BTN_W + 8 {
            return Some(false); // Work
        }
    }
    None
}

/// Draws a smooth anti-aliased rounded pill/rect with a 1px crisp border over `bg`.
#[allow(clippy::too_many_arguments)]
fn pill_aa(sf: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, r: i32, fill: Rgb, edge: Rgb, bg: Rgb) {
    rrect(sf, x, y, w, h, r, edge, bg);
    if w > 2 && h > 2 {
        rrect(sf, x + 1, y + 1, w - 2, h - 2, (r - 1).max(0), fill, edge);
    }
}

/// Clips a segment to the `[lo, hi]²` box (Cohen–Sutherland).
fn clip_seg(mut a: (i32, i32), mut b: (i32, i32), lo: i32, hi: i32) -> Option<((i32, i32), (i32, i32))> {
    let code = |p: (i32, i32)| {
        (p.0 < lo) as u8 | ((p.0 > hi) as u8) << 1 | ((p.1 < lo) as u8) << 2 | ((p.1 > hi) as u8) << 3
    };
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

/// Checks if a segment approaches the round watch screen (within radius + stroke slack).
fn near_round(a: (i32, i32), b: (i32, i32), slack: i32) -> bool {
    let (ax, ay) = (a.0 as i64 - C as i64, a.1 as i64 - C as i64);
    let (dx, dy) = (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0 { 0 } else { (-(ax * dx + ay * dy)).clamp(0, len2) };
    let (px, py) = (ax * len2 + dx * t, ay * len2 + dy * t);
    let r = (C + slack) as i128;
    px as i128 * px as i128 + py as i128 * py as i128 <= r * r * len2 as i128 * len2 as i128
}

/// Streams rounded quadratic bends along a polyline without allocating memory.
#[derive(Default)]
struct Curve {
    a: (i32, i32),
    b: (i32, i32),
    pen: (i32, i32),
    n: u8,
}
impl Curve {
    fn push(&mut self, p: (i32, i32), emit: &mut impl FnMut((i32, i32), (i32, i32))) {
        match self.n {
            0 => (self.a, self.pen, self.n) = (p, p, 1),
            1 => (self.b, self.n) = (p, 2),
            _ => {
                let (a, b) = (self.a, self.b);
                let m1 = ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
                let m2 = ((b.0 + p.0) / 2, (b.1 + p.1) / 2);
                let q = ((m1.0 + 2 * b.0 + m2.0) / 4, (m1.1 + 2 * b.1 + m2.1) / 4);
                emit(self.pen, m1);
                emit(m1, q);
                emit(q, m2);
                self.pen = m2;
                (self.a, self.b) = (self.b, p);
            }
        }
    }
    fn finish(&mut self, emit: &mut impl FnMut((i32, i32), (i32, i32))) {
        if self.n >= 2 {
            emit(self.pen, self.b);
        }
    }
}

/// Single-frame world-to-screen projection using high-precision Q14 trig from `cmf_wp2_ui::motion`.
struct Projector {
    cx: i32,
    cy: i32,
    s: i32,
    c: i32,
    mpp: i32,
    heading_up: bool,
}
impl Projector {
    fn new(course: u16, mpp: i32, heading_up: bool, puck_y: i32) -> Self {
        Self {
            cx: C,
            cy: puck_y,
            s: sin(course) as i32,
            c: cos(course) as i32,
            mpp: mpp.max(1),
            heading_up,
        }
    }
    #[inline]
    fn project(&self, dx_m: i32, dy_m: i32) -> (i32, i32) {
        const LIM: i64 = 1 << 18;
        let (dx, dy) = (dx_m as i64, dy_m as i64);
        let (rx, ry) = if self.heading_up {
            let (s, c) = (self.s as i64, self.c as i64);
            ((dx * c - dy * s) / Q14 as i64, (dx * s + dy * c) / Q14 as i64)
        } else {
            (dx, dy)
        };
        let sx = self.cx as i64 + (rx / self.mpp as i64).clamp(-LIM, LIM);
        let sy = self.cy as i64 - (ry / self.mpp as i64).clamp(-LIM, LIM);
        (sx as i32, sy as i32)
    }
}

/// Draws a compact hard-edged disc to cover AA cap seams where two polyline segments meet.
fn solid_cap(sf: &mut impl Surface, cx: i32, cy: i32, r: i32, c: u16) {
    if r <= 0 || cx < -r || cx >= SIZE + r || cy < -r || cy >= SIZE + r {
        return;
    }
    for dy in -r..=r {
        let hw = cmf_wp2_ui::motion::isqrt((r * r + r - dy * dy).max(0));
        if hw > 0 {
            sf.rect(cx - hw, cy + dy, hw * 2 + 1, 1, c);
        }
    }
}

/// Draws a round-capped anti-aliased segment clipped cleanly inside the watch face.
fn draw_aa_seg(sf: &mut impl Surface, a: (i32, i32), b: (i32, i32), w: i32, fg: Rgb, bg: Rgb) {
    if !near_round(a, b, w + 4) {
        return;
    }
    if let Some((p0, p1)) = clip_seg(a, b, -w, SIZE + w) {
        line(sf, p0.0, p0.1, p1.0, p1.1, w, fg, bg);
    }
}

/// Draws a smooth glowing anti-aliased 3D two-tone directional navigation chevron.
fn draw_puck(sf: &mut impl Surface, cx: i32, cy: i32, course: u16, heading_up: bool, bg: Rgb) {
    // Soft translucent-look radar halo + crisp ring
    disc(sf, cx, cy, 24, PUCK_HALO, bg);
    ring(sf, cx, cy, 23, 25, PUCK_RING, PUCK_HALO);

    let (s, c) = if heading_up { (0i32, Q14 as i32) } else { (sin(course) as i32, cos(course) as i32) };
    // Output half-pixel coordinates (2 = 1 px) for ultra-smooth diagonal AA.
    let rot_h = |px: i32, py: i32| -> (i32, i32) {
        let rx = (px * 2 * c + py * 2 * s) / Q14 as i32;
        let ry = (-px * 2 * s + py * 2 * c) / Q14 as i32;
        (cx * 2 + rx, cy * 2 - ry)
    };

    // White outer shell
    let outer = [rot_h(0, 16), rot_h(12, -11), rot_h(0, -5), rot_h(-12, -11)];
    poly_half(sf, &outer, PUCK_HALO.rgb565(), |_| WHITE.rgb565());

    // Two-tone 3D blue inner facets (lit left wing, shaded right wing)
    let left_wing = [rot_h(0, 12), rot_h(-8, -8), rot_h(0, -3)];
    let right_wing = [rot_h(0, 12), rot_h(8, -8), rot_h(0, -3)];
    poly_half(sf, &left_wing, WHITE.rgb565(), |_| PUCK_L.rgb565());
    poly_half(sf, &right_wing, WHITE.rgb565(), |_| PUCK_R.rgb565());
}

/// Draws the tiny vector PulseMap route emblem on the idle screen.
fn draw_logo_mark(sf: &mut impl Surface, cx: i32, cy: i32, bg: Rgb) {
    disc(sf, cx, cy, 34, Rgb(14, 26, 46), bg);
    ring(sf, cx, cy, 33, 35, Rgb(35, 62, 102), bg);
    line(sf, cx - 16, cy + 14, cx - 2, cy, 5, Rgb(16, 185, 129), Rgb(14, 26, 46));
    line(sf, cx - 2, cy, cx + 14, cy - 14, 5, PROG_FILL, Rgb(14, 26, 46));
    disc(sf, cx - 16, cy + 14, 5, WHITE, Rgb(14, 26, 46));
    disc(sf, cx - 16, cy + 14, 3, GREEN_TXT, WHITE);
    let arrow = [((cx + 18) * 2, (cy - 18) * 2), ((cx + 14) * 2, (cy - 3) * 2), ((cx + 9) * 2, (cy - 9) * 2), ((cx + 3) * 2, (cy - 14) * 2)];
    poly_half(sf, &arrow, Rgb(14, 26, 46).rgb565(), |_| WHITE.rgb565());
}

/// Draws crisp miniature house / briefcase icons inside the Home and Work pills.
fn draw_shortcut_icon(sf: &mut impl Surface, is_home: bool, ix: i32, cy: i32, fill: Rgb) {
    let f = fill.rgb565();
    let w = WHITE.rgb565();
    if is_home {
        let pts = [(ix, cy - 11), (ix + 12, cy - 1), (ix + 8, cy - 1), (ix + 8, cy + 10), (ix - 8, cy + 10), (ix - 8, cy - 1), (ix - 12, cy - 1)];
        let hp = pts.map(|(x, y)| (x * 2, y * 2));
        poly_half(sf, &hp, f, |_| w);
        sf.rect(ix - 3, cy + 3, 6, 7, f);
    } else {
        rrect(sf, ix - 11, cy - 5, 22, 15, 3, WHITE, fill);
        rrect(sf, ix - 5, cy - 10, 10, 6, 2, WHITE, fill);
        sf.rect(ix - 3, cy - 8, 6, 3, f);
        sf.rect(ix - 11, cy + 1, 22, 2, f);
    }
}

/// Formats turn/remaining distance cleanly: "150 m", "1.2 km", "450 ft", "0.3 mi".
fn format_dist(m: u32, imperial: bool) -> (Buf, Buf) {
    let mut num = Buf::new();
    let mut unit = Buf::new();
    if imperial {
        if m < 161 {
            let ft = ((m * 3281 / 1000) + 25) / 50 * 50;
            let _ = write!(num, "{}", ft);
            let _ = write!(unit, "ft");
        } else {
            let tenths = (m * 100 + 8047) / 16093;
            if tenths < 100 {
                let _ = write!(num, "{}.{}", tenths / 10, tenths % 10);
            } else {
                let _ = write!(num, "{}", (tenths + 5) / 10);
            }
            let _ = write!(unit, "mi");
        }
    } else if m < 1000 {
        let rounded = if m < 100 { m } else { (m / 5) * 5 };
        let _ = write!(num, "{}", rounded);
        let _ = write!(unit, "m");
    } else if m < 10_000 {
        let h = (m + 50) / 100;
        let _ = write!(num, "{}.{}", h / 10, h % 10);
        let _ = write!(unit, "km");
    } else {
        let _ = write!(num, "{}", (m + 500) / 1000);
        let _ = write!(unit, "km");
    }
    (num, unit)
}

/// Formats ETA duration cleanly: "14 min" or "1 h 05".
fn format_eta(sec: u32) -> Buf {
    let mut b = Buf::new();
    let min = (sec + 59) / 60;
    if min < 60 {
        let _ = write!(b, "{} min", min);
    } else {
        let _ = write!(b, "{} h {:02}", min / 60, min % 60);
    }
    b
}

/// Draws text using our antialiased font, falling back to `cmf_wp2_ui::font` if any glyph is missing.
fn draw_road_text(sf: &mut impl Surface, f: &Font, x: i32, y: i32, s: &str, max_w: i32, fg: Rgb, bg: Rgb) {
    if f.covers(s) {
        f.draw_fitted(sf, x, y, s, max_w, fg.rgb565(), bg.rgb565());
    } else {
        cmf_wp2_ui::font::fitted(sf, x, y - f.cap, s, max_w, fg.rgb565());
    }
}

/// Draws a sleek compass button on the right side with an orbiting red north marker.
fn draw_compass(sf: &mut impl Surface, cx: i32, cy: i32, course: u16, heading_up: bool, bg: Rgb) {
    const R: i32 = 25;
    disc(sf, cx, cy, R, PILL_EDGE, bg);
    disc(sf, cx, cy, R - 1, PILL_BG, PILL_EDGE);

    // North points straight up in North-Up, or orbits counter-clockwise by -course in Heading-Up
    let a = if heading_up { 0u16.wrapping_sub(course) } else { 0u16 };
    let (sa, ca) = (sin(a) as i32, cos(a) as i32);
    let rot_h = |px: i32, py: i32| -> (i32, i32) {
        let rx = (px * 2 * ca + py * 2 * sa) / Q14 as i32;
        let ry = (-px * 2 * sa + py * 2 * ca) / Q14 as i32;
        (cx * 2 + rx, cy * 2 - ry)
    };
    let pip = [rot_h(0, 21), rot_h(-5, 13), rot_h(5, 13)];
    poly_half(sf, &pip, PILL_BG.rgb565(), |_| DEST_RED.rgb565());
    if !heading_up {
        let label = "N";
        S.draw(sf, cx - S.width(label) / 2, cy + S.cap / 2 + 2, label, PROG_FILL.rgb565(), PILL_BG.rgb565());
    } else {
        let label = "H";
        S.draw(sf, cx - S.width(label) / 2, cy + S.cap / 2 + 1, label, WHITE.rgb565(), PILL_BG.rgb565());
    }
}

/// Draws a crisp European-style speed limit sign when the phone sends `limit > 0`.
fn draw_speed_limit(sf: &mut impl Surface, cx: i32, cy: i32, limit: u8, bg: Rgb) {
    if limit == 0 {
        return;
    }
    disc(sf, cx, cy, 20, LIMIT_RED, bg);
    disc(sf, cx, cy, 16, WHITE, LIMIT_RED);
    let mut b = Buf::new();
    let _ = write!(b, "{}", limit);
    let s = b.as_str();
    S.draw(sf, cx - S.width(s) / 2, cy + S.cap / 2, s, Rgb(18, 22, 30).rgb565(), WHITE.rgb565());
}

/// Draws an auto-sized scale pill with a crisp horizontal ruler bar underneath.
fn draw_scale_pill(sf: &mut impl Surface, x: i32, cy: i32, mpp: i32, bg: Rgb) {
    let dist_m = mpp * 40;
    let mut b = Buf::new();
    let _ = write!(b, "{} m", dist_m);
    let label = b.as_str();
    let tw = S.width(label);
    let w = (tw + 20).max(58);
    let h = 38;
    let y = cy - h / 2;
    pill_aa(sf, x, y, w, h, 19, PILL_BG, PILL_EDGE, bg);
    S.draw(sf, x + (w - tw) / 2, y + 19, label, PILL_SUB.rgb565(), PILL_BG.rgb565());
    // Miniature scale bar ticks
    let bar_w = w - 24;
    let bx = x + 12;
    let by = y + 27;
    sf.rect(bx, by, bar_w, 2, GREY.rgb565());
    sf.rect(bx, by - 3, 2, 5, GREY.rgb565());
    sf.rect(bx + bar_w - 2, by - 3, 2, 5, GREY.rgb565());
}

/// Draws the idle / Home & Work ready screen.
pub fn draw_idle(sf: &mut impl Surface, live: bool) {
    sf.rect(0, 0, SIZE, SIZE, BG_BLACK.rgb565());
    ring(sf, C, C, 128, 129, RING_SUBTLE, BG_BLACK);
    ring(sf, C, C, 188, 189, Rgb(16, 24, 38), BG_BLACK);
    ring(sf, C, C, 226, 229, TRACK_RIM, BG_BLACK);

    draw_logo_mark(sf, C, 134, BG_BLACK);

    let title = "PulseMap";
    L.draw(sf, C - L.width(title) / 2, 206, title, WHITE.rgb565(), BG_BLACK.rgb565());

    if live {
        let sub = "Ready for route";
        M.centre(sf, C, 232, sub, 280, GREY.rgb565(), BG_BLACK.rgb565());

        // Home pill (emerald green)
        pill_aa(sf, HOME_BTN_X, IDLE_BTN_Y, IDLE_BTN_W, IDLE_BTN_H, 29, GREEN_BG, GREEN_EDGE, BG_BLACK);
        let h_lbl = "Home";
        let hw = 24 + 10 + MB.width(h_lbl);
        let hx = HOME_BTN_X + (IDLE_BTN_W - hw) / 2;
        draw_shortcut_icon(sf, true, hx + 12, IDLE_BTN_Y + IDLE_BTN_H / 2, GREEN_BG);
        MB.draw(sf, hx + 34, IDLE_BTN_Y + IDLE_BTN_H / 2 + MB.cap / 2, h_lbl, WHITE.rgb565(), GREEN_BG.rgb565());

        // Work pill (royal blue)
        pill_aa(sf, WORK_BTN_X, IDLE_BTN_Y, IDLE_BTN_W, IDLE_BTN_H, 29, BLUE_BG, BLUE_EDGE, BG_BLACK);
        let w_lbl = "Work";
        let ww = 24 + 10 + MB.width(w_lbl);
        let wx = WORK_BTN_X + (IDLE_BTN_W - ww) / 2;
        draw_shortcut_icon(sf, false, wx + 12, IDLE_BTN_Y + IDLE_BTN_H / 2, BLUE_BG);
        MB.draw(sf, wx + 34, IDLE_BTN_Y + IDLE_BTN_H / 2 + MB.cap / 2, w_lbl, WHITE.rgb565(), BLUE_BG.rgb565());

        let hint = "Start nav in Vela";
        M.centre(sf, C, 350, hint, 260, GREY.rgb565(), BG_BLACK.rgb565());
    } else {
        let cw = 290;
        let ch = 82;
        let cx0 = C - cw / 2;
        let cy0 = 244;
        pill_aa(sf, cx0, cy0, cw, ch, 26, PILL_BG, PILL_EDGE, BG_BLACK);
        // Subtle pulsing-style status dot
        disc(sf, cx0 + 34, cy0 + 31, 9, Rgb(22, 60, 88), PILL_BG);
        disc(sf, cx0 + 34, cy0 + 31, 5, PROG_FILL, Rgb(22, 60, 88));
        MB.draw(sf, cx0 + 54, cy0 + 37, "Waiting for Vela", WHITE.rgb565(), PILL_BG.rgb565());
        M.draw(sf, cx0 + 54, cy0 + 63, "Open Vela on phone", GREY.rgb565(), PILL_BG.rgb565());
    }
}

/// Draws the dedicated arrived screen when destination is reached.
fn draw_arrived(sf: &mut impl Surface, m: &Model) {
    sf.rect(0, 0, SIZE, SIZE, BG_BLACK.rgb565());
    arc(sf, C, C, 224, 229, 0, 65536, GREEN_TXT, None, BG_BLACK);
    disc(sf, C, 168, 44, Rgb(18, 46, 108), BG_BLACK);
    disc(sf, C, 168, 34, BLUE_BG, Rgb(18, 46, 108));
    draw_maneuver(sf, 13, C, 168, WHITE.rgb565(), BLUE_BG.rgb565());

    let title = "Arrived";
    L.draw(sf, C - L.width(title) / 2, 262, title, WHITE.rgb565(), BG_BLACK.rgb565());

    let road = m.road_str();
    let sub = if !road.is_empty() { road } else { "Destination reached" };
    let (x0, x1) = geom::chord(286, 316, 20);
    if M.covers(sub) {
        M.centre(sf, C, 304, sub, x1 - x0, PILL_SUB.rgb565(), BG_BLACK.rgb565());
    } else {
        cmf_wp2_ui::font::centre(sf, C, 290, sub, PILL_SUB.rgb565());
    }
}

/// Draws the active live street map navigation screen.
pub fn draw_nav(sf: &mut impl Surface, m: &Model) {
    let s = &m.state;
    if s.arrived() {
        draw_arrived(sf, m);
        return;
    }

    let mpp = m.metres_per_px();
    let puck_y = if m.heading_up { C + 36 } else { C };
    let proj = Projector::new(s.course, mpp, m.heading_up, puck_y);

    // 1. Deep AMOLED midnight map base
    sf.rect(0, 0, SIZE, SIZE, BG_MAP.rgb565());

    // 2. Subtle concentric distance rings for spatial depth
    ring(sf, C, puck_y, 76, 77, RING_SUBTLE, BG_MAP);
    ring(sf, C, puck_y, 152, 153, RING_SUBTLE, BG_MAP);

    // 3. Nearby streets from N/G/O with smooth rounded Bézier bends and seamless road casing
    let rscale = m.roads_scale.max(1) as i32;
    let road_w = if mpp <= 2 { 9 } else if mpp <= 5 { 7 } else { 4 };
    let case_w = road_w + 3;
    let draw_casing = mpp <= 5;
    for pass in (if draw_casing { 0 } else { 1 })..2 {
        let (thick, col, edge_bg) = if pass == 0 {
            (case_w, ROAD_CASE, BG_MAP)
        } else {
            (road_w, ROAD_FILL, if draw_casing { ROAD_CASE } else { BG_MAP })
        };
        for li in 0..m.road_line_count {
            let rl = m.road_lines[li];
            let start = rl.start as usize;
            let end = start + rl.len as usize;
            // Draw AA segments first
            let mut curve = Curve::default();
            let mut emit = |a: (i32, i32), b: (i32, i32)| draw_aa_seg(sf, a, b, thick, col, edge_bg);
            for pi in start..end {
                let p = m.road_pts[pi];
                let pt = proj.project(
                    m.roads_ox.wrapping_add(p.x as i32 * rscale).wrapping_sub(s.x),
                    m.roads_oy.wrapping_add(p.y as i32 * rscale).wrapping_sub(s.y),
                );
                curve.push(pt, &mut emit);
            }
            curve.finish(&mut emit);
            // Seal internal bend joints so rounded AA endcaps never leave dark ticks
            if thick >= 5 {
                let jr = (thick - 1) / 2;
                let jc = col.rgb565();
                let mut curve = Curve::default();
                let mut seal = |a: (i32, i32), b: (i32, i32)| {
                    if near_round(a, b, thick + 2) {
                        solid_cap(sf, a.0, a.1, jr, jc);
                        solid_cap(sf, b.0, b.1, jr, jc);
                    }
                };
                for pi in start..end {
                    let p = m.road_pts[pi];
                    let pt = proj.project(
                        m.roads_ox.wrapping_add(p.x as i32 * rscale).wrapping_sub(s.x),
                        m.roads_oy.wrapping_add(p.y as i32 * rscale).wrapping_sub(s.y),
                    );
                    curve.push(pt, &mut seal);
                }
                curve.finish(&mut seal);
            }
        }
    }

    // 4. Dual-layer glowing active route polyline with seamless rounded bends
    let scale = m.route_scale.max(1) as i32;
    let prog = (s.progress as usize).min(m.route_len);
    if m.route_len >= 2 {
        // Travelled segment behind the car (subtle muted slate)
        if prog > 0 {
            let mut curve = Curve::default();
            let mut emit = |a: (i32, i32), b: (i32, i32)| draw_aa_seg(sf, a, b, 6, ROUTE_PASSED, BG_MAP);
            for i in 0..=prog.min(m.route_len - 1) {
                let p = m.route[i];
                let pt = proj.project(
                    (p.x as i32 * scale).wrapping_sub(s.x),
                    (p.y as i32 * scale).wrapping_sub(s.y),
                );
                curve.push(pt, &mut emit);
            }
            curve.finish(&mut emit);
            let mut curve = Curve::default();
            let jc = ROUTE_PASSED.rgb565();
            let mut seal = |a: (i32, i32), b: (i32, i32)| {
                if near_round(a, b, 8) {
                    solid_cap(sf, a.0, a.1, 2, jc);
                    solid_cap(sf, b.0, b.1, 2, jc);
                }
            };
            for i in 0..=prog.min(m.route_len - 1) {
                let p = m.route[i];
                let pt = proj.project(
                    (p.x as i32 * scale).wrapping_sub(s.x),
                    (p.y as i32 * scale).wrapping_sub(s.y),
                );
                curve.push(pt, &mut seal);
            }
            curve.finish(&mut seal);
        }

        // Route ahead: deep blue outer casing + vivid cyan-blue core (sealed joints = zero seams)
        let from = prog.saturating_sub(1);
        for pass in 0..2 {
            let (thick, col, edge_bg) = if pass == 0 {
                (12, ROUTE_CASE, BG_MAP)
            } else {
                (7, ROUTE_CORE, ROUTE_CASE)
            };
            let mut curve = Curve::default();
            let mut emit = |a: (i32, i32), b: (i32, i32)| draw_aa_seg(sf, a, b, thick, col, edge_bg);
            for i in from..m.route_len {
                let p = m.route[i];
                let pt = proj.project(
                    (p.x as i32 * scale).wrapping_sub(s.x),
                    (p.y as i32 * scale).wrapping_sub(s.y),
                );
                curve.push(pt, &mut emit);
            }
            curve.finish(&mut emit);
            let jr = (thick - 1) / 2;
            let jc = col.rgb565();
            let mut curve = Curve::default();
            let mut seal = |a: (i32, i32), b: (i32, i32)| {
                if near_round(a, b, thick + 2) {
                    solid_cap(sf, a.0, a.1, jr, jc);
                    solid_cap(sf, b.0, b.1, jr, jc);
                }
            };
            for i in from..m.route_len {
                let p = m.route[i];
                let pt = proj.project(
                    (p.x as i32 * scale).wrapping_sub(s.x),
                    (p.y as i32 * scale).wrapping_sub(s.y),
                );
                curve.push(pt, &mut seal);
            }
            curve.finish(&mut seal);
        }

        // Destination pin at route end
        let last = m.route[m.route_len - 1];
        let ep = proj.project(
            (last.x as i32 * scale).wrapping_sub(s.x),
            (last.y as i32 * scale).wrapping_sub(s.y),
        );
        if geom::inside(ep.0, ep.1) && ep.1 > 20 && ep.1 < SIZE - 20 {
            disc(sf, ep.0, ep.1, 13, WHITE, BG_MAP);
            disc(sf, ep.0, ep.1, 9, DEST_RED, WHITE);
            disc(sf, ep.0, ep.1, 3, WHITE, DEST_RED);
        }
    }

    // 5. Sleek 3D two-tone navigation chevron puck
    draw_puck(sf, C, puck_y, s.course, m.heading_up, BG_MAP);

    // 6. Outer circular route-progress arc along bezel rim (starts at 12 o'clock)
    let permille = m.progress_permille();
    let sweep = ((permille as u32) * 65536) / 1000;
    arc(sf, C, C, 224, 229, 49152, sweep, PROG_FILL, Some(TRACK_RIM), BG_MAP);
    if sweep > 512 && sweep < 65000 {
        let end_a = 49152u16.wrapping_add(sweep as u16);
        let dx = (226 * cos(end_a)) >> 14;
        let dy = (226 * sin(end_a)) >> 14;
        disc(sf, C + dx, C + dy, 4, WHITE, PROG_FILL);
    }

    // 7. Floating Galaxy Watch top next-turn pill (comfortably inside the cyan rim and below the status bar)
    let (ban_bg, ban_badge, ban_edge) = if s.maneuver == 12 {
        (RED_BG, RED_BADGE, RED_EDGE)
    } else if s.dist_m < 100 {
        (AMBER_BG, AMBER_BADGE, AMBER_EDGE)
    } else {
        (GREEN_BG, GREEN_BADGE, GREEN_EDGE)
    };
    let bw = 268;
    let bh = 68;
    let bx = C - bw / 2;
    let by = 40;
    pill_aa(sf, bx, by, bw, bh, 34, ban_bg, ban_edge, BG_MAP);

    let badge_cx = bx + 35;
    let badge_cy = by + bh / 2;
    disc(sf, badge_cx, badge_cy, 25, ban_badge, ban_bg);
    draw_maneuver(sf, s.maneuver, badge_cx, badge_cy, WHITE.rgb565(), ban_badge.rgb565());

    let text_x = bx + 70;
    let text_max = (bx + bw - 20) - text_x;
    if s.maneuver == 12 {
        L.draw(sf, text_x, by + 35, "Off route", WHITE.rgb565(), ban_bg.rgb565());
        M.draw_fitted(sf, text_x, by + 56, "Rerouting…", text_max, PILL_SUB.rgb565(), ban_bg.rgb565());
    } else {
        let (dnum, dunit) = format_dist(s.dist_m as u32, s.imperial());
        let after = L.draw(sf, text_x, by + 35, dnum.as_str(), WHITE.rgb565(), ban_bg.rgb565());
        MB.draw(sf, after + 5, by + 35, dunit.as_str(), PILL_SUB.rgb565(), ban_bg.rgb565());
        let road = m.road_str();
        let sub = if !road.is_empty() { road } else { maneuver_label(s.maneuver) };
        draw_road_text(sf, &M, text_x, by + 56, sub, text_max, WHITE, ban_bg);
    }

    // 8. Floating left scale pill (+ optional speed limit sign above it)
    draw_speed_limit(sf, 44, C - 48, s.limit, BG_MAP);
    draw_scale_pill(sf, 18, C, mpp, BG_MAP);

    // 9. Floating right compass button (H / N with live rotating north tip)
    draw_compass(sf, SIZE - 44, C, s.course, m.heading_up, BG_MAP);

    // 10. Floating bottom ETA pill (centered green minutes · white distance)
    let ew = 252;
    let eh = 52;
    let ex = C - ew / 2;
    let ey = 358;
    pill_aa(sf, ex, ey, ew, eh, 26, PILL_BG, PILL_EDGE, BG_MAP);

    let eta = format_eta(s.remaining_s as u32);
    let (rnum, runit) = format_dist(s.remaining_10m as u32 * 10, s.imperial());
    let mut rem_full = Buf::new();
    let _ = write!(rem_full, "{} {}", rnum.as_str(), runit.as_str());

    let sep = "·";
    let gap = 10;
    let total_w = MB.width(eta.as_str()) + gap + MB.width(sep) + gap + MB.width(rem_full.as_str());
    let mut tx = C - total_w / 2;
    let ty = ey + eh / 2 + MB.cap / 2;
    tx = MB.draw(sf, tx, ty, eta.as_str(), GREEN_TXT.rgb565(), PILL_BG.rgb565());
    tx = MB.draw(sf, tx + gap, ty, sep, GREY.rgb565(), PILL_BG.rgb565());
    MB.draw(sf, tx + gap, ty, rem_full.as_str(), WHITE.rgb565(), PILL_BG.rgb565());
}

/// Top-level draw entry called by the watch event loop and host tests.
pub fn draw(sf: &mut impl Surface, m: &Model, live: bool) {
    if live && m.has_state && m.state.active() {
        draw_nav(sf, m);
    } else {
        draw_idle(sf, live);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{F_ACTIVE, F_ARRIVED, F_FIX, F_SNAPSHOT};
    use cmf_wp2_ui::Fb;

    fn sample_nav_model(heading_up: bool, maneuver: u8, dist_m: u16, limit: u8, arrived: bool) -> Model {
        let mut m = Model::new();
        m.has_state = true;
        m.synced = true;
        m.heading_up = heading_up;
        m.zoom = 1; // 2 m/px
        m.state.flags = F_ACTIVE | F_FIX | F_SNAPSHOT | if arrived { F_ARRIVED } else { 0 };
        m.state.maneuver = maneuver;
        m.state.dist_m = dist_m;
        m.state.remaining_10m = 5790; // 57.9 km
        m.state.remaining_s = 4380;   // 73 min
        m.state.limit = limit;
        m.state.x = 0;
        m.state.y = 0;
        m.state.course = 4096; // ~22.5 deg NNE
        m.state.progress = 3;
        let name = b"Ring Road Express";
        m.road[..name.len()].copy_from_slice(name);
        m.road_len = name.len();

        // Curved realistic route polyline (heading north then curving right east)
        let route_pts: [(i16, i16); 10] = [
            (-180, -320), (-120, -200), (-50, -90), (0, 0), (45, 110),
            (95, 220), (160, 290), (260, 320), (380, 315), (490, 330),
        ];
        for (i, (x, y)) in route_pts.iter().enumerate() {
            m.route[i] = crate::map::Pt { x: *x, y: *y };
        }
        m.route_len = route_pts.len();
        m.route_scale = 1;

        // Realistic nearby city streets (N/G/O style)
        let streets: [&[(i16, i16)]; 7] = [
            &[(-420, -40), (-160, 40), (80, 120), (320, 200), (480, 250)],
            &[(-340, 260), (-110, 170), (110, 80), (320, -10), (460, -70)],
            &[(-220, -300), (-150, -60), (-80, 180), (-10, 420)],
            &[(170, -280), (240, -60), (290, 160), (360, 420)],
            &[(-380, -210), (-140, -130), (120, -50), (380, 30)],
            &[(-280, 360), (0, 260), (240, 190), (440, 130)],
            &[(-40, -360), (60, -140), (160, 120), (240, 380)],
        ];
        let mut p_idx = 0usize;
        for (li, st) in streets.iter().enumerate() {
            m.road_lines[li] = crate::map::RoadLine { start: p_idx as u16, len: st.len() as u8 };
            for (x, y) in *st {
                m.road_pts[p_idx] = crate::map::Pt { x: *x, y: *y };
                p_idx += 1;
            }
        }
        m.road_line_count = streets.len();
        m.roads_scale = 1;
        m.roads_ox = 0;
        m.roads_oy = 0;
        m
    }

    #[test]
    fn idle_hit_test_matches_button_geometry() {
        assert_eq!(idle_button_at(HOME_BTN_X + 20, IDLE_BTN_Y + 20), Some(true));
        assert_eq!(idle_button_at(WORK_BTN_X + 20, IDLE_BTN_Y + 20), Some(false));
        assert_eq!(idle_button_at(C, 60), None);
    }

    #[test]
    fn renders_without_panic_and_uses_all_states() {
        let mut px = std::vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        draw_idle(&mut fb, false);
        assert!(fb.rects > 0);
        fb.rects = 0;
        draw_idle(&mut fb, true);
        assert!(fb.rects > 0);
        let m = sample_nav_model(true, 6, 152, 50, false);
        fb.rects = 0;
        draw(&mut fb, &m, true);
        assert!(fb.rects > 0);
    }

    #[test]
    #[ignore]
    fn write_preview_ppms() {
        let dir = std::env::var("PULSEMAP_PREVIEW_DIR").unwrap_or_else(|_| "/tmp".into());
        let cases: [(&str, Model, bool); 6] = [
            ("nav_heading", sample_nav_model(true, 6, 152, 50, false), true),
            ("nav_north", sample_nav_model(false, 3, 85, 40, false), true),
            ("nav_offroute", sample_nav_model(true, 12, 0, 50, false), true),
            ("nav_arrived", sample_nav_model(true, 13, 0, 0, true), true),
            ("idle_ready", Model::new(), true),
            ("idle_waiting", Model::new(), false),
        ];
        for (name, m, live) in cases {
            let mut px = std::vec![0u16; (SIZE * SIZE) as usize];
            {
                let mut fb = Fb::new(&mut px);
                draw(&mut fb, &m, live);
            }
            let path = std::format!("{dir}/{name}.ppm");
            let mut out = std::vec::Vec::with_capacity(20 + px.len() * 3);
            use std::io::Write as _;
            let _ = write!(&mut out, "P6\n{SIZE} {SIZE}\n255\n");
            for (i, c) in px.iter().enumerate() {
                let x = (i as i32) % SIZE - C;
                let y = (i as i32) / SIZE - C;
                if x * x + y * y > C * C {
                    out.extend_from_slice(&[0, 0, 0]);
                } else {
                    let r = ((c >> 11) & 0x1F) as u8;
                    let g = ((c >> 5) & 0x3F) as u8;
                    let b = (c & 0x1F) as u8;
                    out.push((r << 3) | (r >> 2));
                    out.push((g << 2) | (g >> 4));
                    out.push((b << 3) | (b >> 2));
                }
            }
            std::fs::write(&path, out).unwrap();
        }
    }
}
