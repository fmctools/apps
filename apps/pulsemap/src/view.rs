//! Samsung Galaxy Watch (Wear OS Google Maps)–style anti-aliased navigation renderer for PulseMap.
//! Renders into a single-write `Strip` SRAM surface (blitted via `Api::pixels`) so zooming never flickers.

use crate::font::{poly_half, Font};
use crate::fonts::{L, M, MB, S};
use crate::map::{maneuver_label, Model};
use crate::sign::draw_maneuver;
use cmf_wp2_ui::color::blend565;
use cmf_wp2_ui::draw::{disc, line, ring, rrect};
use cmf_wp2_ui::motion::{cos, isqrt, sin, Q14};
use cmf_wp2_ui::{geom, Rgb, Surface, C, ONE, SIZE};
use core::fmt::Write;

// Wear OS / Galaxy Watch Google Maps Dark Mode palette
const BG_MAP: Rgb = Rgb(26, 32, 41);          // #1A2029 matte dark slate map canvas
const BG_SHEET: Rgb = Rgb(32, 33, 36);        // #202124 Material dark bottom sheet
const BG_IDLE: Rgb = Rgb(16, 19, 24);         // #101318 pure dark AMOLED launcher surface
const SHEET_EDGE: Rgb = Rgb(56, 61, 69);      // #383D45 crisp bottom-sheet divider
const SHEET_HANDLE: Rgb = Rgb(95, 99, 104);   // #5F6368 grab handle
const TRACK_BAR: Rgb = Rgb(58, 63, 70);       // #3A3F46 progress bar track

const ROAD_CASE: Rgb = Rgb(16, 20, 27);       // #10141B subtle dark street border
const ROAD_FILL: Rgb = Rgb(58, 69, 86);       // #3A4556 calm dark-mode streets
const ROUTE_CASE: Rgb = Rgb(23, 78, 166);     // #174EA6 Google deep blue route border
const ROUTE_CORE: Rgb = Rgb(66, 133, 244);    // #4285F4 Google vivid blue route fill
const ROUTE_PASSED: Rgb = Rgb(78, 89, 106);   // #4E596A travelled path behind puck

const CONE_TINT: Rgb = Rgb(66, 133, 244);     // Google Blue soft heading-beam tint blended over BG_MAP
const PUCK_SHADOW: Rgb = Rgb(14, 18, 25);     // subtle drop shadow under white puck
const PUCK_BLUE: Rgb = Rgb(26, 115, 232);     // #1A73E8 Google Maps puck arrow blue
const DEST_RED: Rgb = Rgb(234, 67, 53);       // #EA4335 Google Maps red pin
const DEST_HOLE: Rgb = Rgb(122, 28, 22);      // #7A1C16 inner pin recess

const NAV_GREEN: Rgb = Rgb(19, 115, 51);      // #137333 Google Maps navigation green
const NAV_GREEN_DARK: Rgb = Rgb(12, 82, 36);  // #0C5224 attached "Then" badge / divider
const NAV_GREEN_SUB: Rgb = Rgb(218, 240, 226);// #DAF0E2 crisp mint-white secondary text
const ETA_MINT: Rgb = Rgb(129, 201, 149);     // #81C995 Google Maps dark-mode ETA mint green

const NAV_AMBER: Rgb = Rgb(176, 96, 0);       // #B06000 urgent turn (<100 m)
const NAV_AMBER_DARK: Rgb = Rgb(128, 69, 0);  // #804500
const NAV_RED: Rgb = Rgb(197, 34, 31);        // #C5221F off-route warning
const NAV_RED_DARK: Rgb = Rgb(142, 24, 22);   // #8E1816

const FAB_BG: Rgb = Rgb(40, 44, 51);          // #282C33 Material dark FAB
const FAB_EDGE: Rgb = Rgb(68, 74, 84);        // #444A54 subtle FAB rim
const WHITE: Rgb = Rgb(255, 255, 255);
const TXT_MAIN: Rgb = Rgb(232, 234, 237);     // #E8EAED Material light text
const TXT_MUTED: Rgb = Rgb(154, 160, 166);    // #9AA0A6 muted subtitle
const LIMIT_RED: Rgb = Rgb(217, 48, 37);      // #D93025 speed limit sign rim
const LIMIT_INK: Rgb = Rgb(32, 33, 36);       // #202124 speed limit digits

const HEADER_H: i32 = 112;                    // curved top green maneuver dome
const SHEET_Y: i32 = 354;                     // curved bottom dark ETA sheet

// Idle launcher button geometry (shared with exact touch hit-testing)
pub const IDLE_BTN_Y: i32 = 246;
pub const IDLE_BTN_W: i32 = 152;
pub const IDLE_BTN_H: i32 = 58;
pub const HOME_BTN_X: i32 = C - IDLE_BTN_W - 8;
pub const WORK_BTN_X: i32 = C + 8;

/// Strip height for flicker-free single-write row-band compositing into `Api::pixels`.
/// `466 * 8 * 2 = 7,456 B` (keeps total watch image comfortably below the 128 KiB limit).
pub const STRIP_H: usize = 8;

/// Offscreen RGB565 horizontal band surface: composites all layers in SRAM so the watch
/// framebuffer is never blanked and every pixel is written exactly once per frame.
pub struct Strip<'a> {
    pub y0: i32,
    pub h: i32,
    pub px: &'a mut [u16],
}

impl<'a> Strip<'a> {
    pub fn new(y0: i32, h: i32, px: &'a mut [u16], bg: Rgb) -> Self {
        let len = (SIZE * h) as usize;
        px[..len].fill(bg.rgb565());
        Self { y0, h, px }
    }
}

impl Surface for Strip<'_> {
    #[inline]
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        if w <= 0 || h <= 0 {
            return;
        }
        let ya = y.max(self.y0);
        let yb = (y + h).min(self.y0 + self.h);
        if yb <= ya {
            return;
        }
        let xa = x.max(0);
        let xb = (x + w).min(SIZE);
        if xb <= xa {
            return;
        }
        for row in ya..yb {
            let off = ((row - self.y0) * SIZE) as usize;
            self.px[off + xa as usize..off + xb as usize].fill(c);
        }
    }

    fn text(&mut self, _x: i32, _y: i32, _s: &str, _c: u16) {}
}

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
            return Some(true);
        }
        if x >= WORK_BTN_X - 8 && x <= WORK_BTN_X + IDLE_BTN_W + 8 {
            return Some(false);
        }
    }
    None
}

/// Draws a smooth anti-aliased rounded pill with a 1 px border over `bg`.
#[allow(clippy::too_many_arguments)]
fn pill_aa(sf: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, r: i32, fill: Rgb, edge: Rgb, bg: Rgb) {
    rrect(sf, x, y, w, h, r, edge, bg);
    if w > 2 && h > 2 {
        rrect(sf, x + 1, y + 1, w - 2, h - 2, (r - 1).max(0), fill, edge);
    }
}

/// Clips a segment to `[x0, x1] × [y0, y1]` (Cohen–Sutherland).
fn clip_box(mut a: (i32, i32), mut b: (i32, i32), x0: i32, y0: i32, x1: i32, y1: i32) -> Option<((i32, i32), (i32, i32))> {
    let code = |p: (i32, i32)| {
        (p.0 < x0) as u8 | ((p.0 > x1) as u8) << 1 | ((p.1 < y0) as u8) << 2 | ((p.1 > y1) as u8) << 3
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
        let (ax, ay, bx, by) = (a.0 as i64, a.1 as i64, b.0 as i64, b.1 as i64);
        let p = if out & 8 != 0 {
            (ax + (bx - ax) * (y1 as i64 - ay) / (by - ay), y1 as i64)
        } else if out & 4 != 0 {
            (ax + (bx - ax) * (y0 as i64 - ay) / (by - ay), y0 as i64)
        } else if out & 2 != 0 {
            (x1 as i64, ay + (by - ay) * (x1 as i64 - ax) / (bx - ax))
        } else {
            (x0 as i64, ay + (by - ay) * (x0 as i64 - ax) / (bx - ax))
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

/// Single-frame world-to-screen projection using Q14 trig.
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

/// Compact hard-edged disc clipped to `[by0, by1)` to seal AA cap seams at polyline bends.
fn solid_cap_band(sf: &mut impl Surface, cx: i32, cy: i32, r: i32, c: u16, by0: i32, by1: i32) {
    if r <= 0 || cx < -r || cx >= SIZE + r || cy + r < by0 || cy - r >= by1 {
        return;
    }
    let ya = (cy - r).max(by0);
    let yb = (cy + r + 1).min(by1);
    for y in ya..yb {
        let dy = y - cy;
        let hw = isqrt((r * r + r - dy * dy).max(0));
        if hw > 0 {
            sf.rect(cx - hw, y, hw * 2 + 1, 1, c);
        }
    }
}

/// Round-capped AA segment clipped consistently to the screen box (fast-rejected outside `[by0, by1)`).
#[allow(clippy::too_many_arguments)]
fn draw_aa_seg_band(sf: &mut impl Surface, a: (i32, i32), b: (i32, i32), w: i32, fg: Rgb, bg: Rgb, by0: i32, by1: i32) {
    let slack = w + 2;
    if a.1.max(b.1) + slack < by0 || a.1.min(b.1) - slack >= by1 {
        return;
    }
    if !near_round(a, b, w + 4) {
        return;
    }
    if let Some((p0, p1)) = clip_box(a, b, -slack, -slack, SIZE + slack, SIZE + slack) {
        line(sf, p0.0, p0.1, p1.0, p1.1, w, fg, bg);
    }
}

/// Iconic Google Maps red teardrop destination pin with crisp white border.
fn draw_dest_pin(sf: &mut impl Surface, x: i32, tip_y: i32, bg: Rgb, scale: i32) {
    let r = (10 * scale) / 10;
    let cy = tip_y - (18 * scale) / 10;
    let hw = (r * 96) / 100;
    let join_y = cy + (r * 40) / 100;
    let white_tri = [((x - hw - 2) * 2, join_y * 2), ((x + hw + 2) * 2, join_y * 2), (x * 2, (tip_y + 2) * 2)];
    poly_half(sf, &white_tri, bg.rgb565(), |_| WHITE.rgb565());
    disc(sf, x, cy, r + 2, WHITE, bg);
    let rhw = (r * 86) / 100;
    let red_tri = [((x - rhw) * 2, join_y * 2), ((x + rhw) * 2, join_y * 2), (x * 2, (tip_y - 2) * 2)];
    poly_half(sf, &red_tri, WHITE.rgb565(), |_| DEST_RED.rgb565());
    disc(sf, x, cy, r, DEST_RED, WHITE);
    // Cover the AA seam where the lower triangle meets the circle interior
    let inner_tri = [((x - rhw + 1) * 2, (join_y - 1) * 2), ((x + rhw - 1) * 2, (join_y - 1) * 2), (x * 2, (tip_y - 3) * 2)];
    poly_half(sf, &inner_tri, DEST_RED.rgb565(), |_| DEST_RED.rgb565());
    disc(sf, x, cy, (r * 38) / 100, DEST_HOLE, DEST_RED);
}

/// Signature Google Maps navigation puck: soft curved forward heading beam + white disc + solid blue arrow.
fn draw_puck(sf: &mut impl Surface, cx: i32, cy: i32, course: u16, heading_up: bool, bg: Rgb) {
    let (s, c) = if heading_up { (0i32, Q14 as i32) } else { (sin(course) as i32, cos(course) as i32) };
    // Forward heading unit vector on screen (up = (0, -1) when heading_up or course == 0)
    let fx = s;
    let fy = -c;
    // Smooth curved circular sector beam (r = 46 px, half-angle ~30 deg -> cos >= 0.866)
    const BEAM_R: i32 = 46;
    let beam_c = CONE_TINT.rgb565();
    let bg_c = bg.rgb565();
    for dy in -BEAM_R..=BEAM_R {
        let y = cy + dy;
        let reach = isqrt((BEAM_R * BEAM_R - dy * dy).max(0));
        let mut run_x = cx - reach;
        let mut run_len = 0i32;
        let mut run_c = 0u16;
        for dx in -reach..=reach {
            let d2 = dx * dx + dy * dy;
            if d2 < 18 * 18 || d2 > BEAM_R * BEAM_R {
                continue;
            }
            let d = isqrt(d2).max(1);
            // dot product against forward heading in Q14
            let dot = (dx * fx + dy * fy) / d;
            // Fade softly outside half-angle (~30°: cos=14189) and near outer tip
            if dot > 13600 {
                let ang_k = ((dot - 13600) * 1024 / (Q14 - 13600)).clamp(0, 1024);
                let rad_k = (((BEAM_R - d) * 1024) / 26).clamp(0, 1024);
                let alpha = (ang_k * rad_k) / 1024;
                if alpha > 90 {
                    let col = blend565(bg_c, beam_c, (alpha * 7) / 10);
                    let px = cx + dx;
                    if run_len > 0 && px == run_x + run_len && col == run_c {
                        run_len += 1;
                    } else {
                        if run_len > 0 {
                            sf.rect(run_x, y, run_len, 1, run_c);
                        }
                        run_x = px;
                        run_len = 1;
                        run_c = col;
                    }
                }
            }
        }
        if run_len > 0 {
            sf.rect(run_x, y, run_len, 1, run_c);
        }
    }

    let rot_h = |px: i32, py: i32| -> (i32, i32) {
        let rx = (px * 2 * c + py * 2 * s) / Q14 as i32;
        let ry = (-px * 2 * s + py * 2 * c) / Q14 as i32;
        (cx * 2 + rx, cy * 2 - ry)
    };

    // Subtle drop shadow under white disc
    disc(sf, cx, cy + 2, 20, PUCK_SHADOW, bg);
    // Crisp white circular puck
    disc(sf, cx, cy, 19, WHITE, bg);
    // Solid Google Blue navigation arrowhead centered inside the white circle
    let arrow = [rot_h(0, 12), rot_h(9, -8), rot_h(0, -3), rot_h(-9, -8)];
    poly_half(sf, &arrow, WHITE.rgb565(), |_| PUCK_BLUE.rgb565());
}

/// Miniature turn arrow for the attached "Then" sub-pill under the green header.
fn draw_mini_arrow(sf: &mut impl Surface, m: u8, cx: i32, cy: i32, fg: Rgb, bg: Rgb) {
    match m {
        2 | 3 | 4 | 8 => {
            line(sf, cx + 3, cy + 5, cx + 3, cy - 1, 2, fg, bg);
            line(sf, cx + 3, cy - 1, cx - 4, cy - 1, 2, fg, bg);
            line(sf, cx - 5, cy - 1, cx - 2, cy - 4, 2, fg, bg);
            line(sf, cx - 5, cy - 1, cx - 2, cy + 2, 2, fg, bg);
        }
        5 | 6 | 7 | 9 => {
            line(sf, cx - 3, cy + 5, cx - 3, cy - 1, 2, fg, bg);
            line(sf, cx - 3, cy - 1, cx + 4, cy - 1, 2, fg, bg);
            line(sf, cx + 5, cy - 1, cx + 2, cy - 4, 2, fg, bg);
            line(sf, cx + 5, cy - 1, cx + 2, cy + 2, 2, fg, bg);
        }
        10 => {
            line(sf, cx + 3, cy + 5, cx + 3, cy - 3, 2, fg, bg);
            line(sf, cx + 3, cy - 3, cx - 3, cy - 3, 2, fg, bg);
            line(sf, cx - 3, cy - 3, cx - 3, cy + 4, 2, fg, bg);
        }
        11 => ring(sf, cx, cy, 4, 6, fg, bg),
        _ => {
            line(sf, cx, cy + 5, cx, cy - 4, 2, fg, bg);
            line(sf, cx, cy - 5, cx - 4, cy - 1, 2, fg, bg);
            line(sf, cx, cy - 5, cx + 4, cy - 1, 2, fg, bg);
        }
    }
}

/// Circular emblem shown on the idle screen matching the new circular PulseMap icon.
fn draw_logo_mark(sf: &mut impl Surface, cx: i32, cy: i32, bg: Rgb) {
    disc(sf, cx, cy, 34, Rgb(26, 35, 48), bg);
    ring(sf, cx, cy, 33, 35, Rgb(56, 74, 98), bg);
    line(sf, cx - 16, cy + 14, cx + 10, cy - 8, 6, ROUTE_CASE, Rgb(26, 35, 48));
    line(sf, cx - 16, cy + 14, cx + 10, cy - 8, 3, ROUTE_CORE, ROUTE_CASE);
    disc(sf, cx - 16, cy + 14, 5, WHITE, Rgb(26, 35, 48));
    disc(sf, cx - 16, cy + 14, 3, ETA_MINT, WHITE);
    draw_dest_pin(sf, cx + 13, cy - 2, Rgb(26, 35, 48), 7);
    disc(sf, cx - 2, cy + 2, 11, WHITE, Rgb(26, 35, 48));
    let arrow = [((cx - 2) * 2, (cy - 5) * 2), ((cx + 3) * 2, (cy + 7) * 2), ((cx - 2) * 2, (cy + 4) * 2), ((cx - 7) * 2, (cy + 7) * 2)];
    poly_half(sf, &arrow, WHITE.rgb565(), |_| PUCK_BLUE.rgb565());
}

/// Miniature house / briefcase icon inside the Home and Work buttons.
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

/// Formats turn or remaining distance: "150 m", "1.2 km", "450 ft", "0.3 mi".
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

/// Formats ETA duration: "14 min" or "1 h 05".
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

/// Draws text using baked Liberation Sans, falling back to `cmf_wp2_ui::font` if any glyph is missing.
fn draw_road_text(sf: &mut impl Surface, f: &Font, x: i32, y: i32, s: &str, max_w: i32, fg: Rgb, bg: Rgb) {
    if f.covers(s) {
        f.draw_fitted(sf, x, y, s, max_w, fg.rgb565(), bg.rgb565());
    } else {
        cmf_wp2_ui::font::fitted(sf, x, y - f.cap, s, max_w, fg.rgb565());
    }
}

/// Material dark circular compass button with classic two-tone red-north / white-south needle.
fn draw_compass(sf: &mut impl Surface, cx: i32, cy: i32, course: u16, heading_up: bool, bg: Rgb) {
    const R: i32 = 24;
    let edge = if heading_up { FAB_EDGE } else { ROUTE_CORE };
    disc(sf, cx, cy, R, edge, bg);
    disc(sf, cx, cy, R - 1, FAB_BG, edge);

    let a = if heading_up { 0u16.wrapping_sub(course) } else { 0u16 };
    let (sa, ca) = (sin(a) as i32, cos(a) as i32);
    let rot_h = |px: i32, py: i32| -> (i32, i32) {
        let rx = (px * 2 * ca + py * 2 * sa) / Q14 as i32;
        let ry = (-px * 2 * sa + py * 2 * ca) / Q14 as i32;
        (cx * 2 + rx, cy * 2 - ry)
    };
    // North diamond half (red) and South diamond half (white)
    let n_tri = [rot_h(0, 14), rot_h(-5, 0), rot_h(5, 0)];
    let s_tri = [rot_h(0, -14), rot_h(-5, 0), rot_h(5, 0)];
    poly_half(sf, &n_tri, FAB_BG.rgb565(), |_| DEST_RED.rgb565());
    poly_half(sf, &s_tri, FAB_BG.rgb565(), |_| TXT_MAIN.rgb565());
    disc(sf, cx, cy, 2, FAB_BG, TXT_MAIN);
}

/// Crisp Google Maps-style circular speed limit sign.
fn draw_speed_limit(sf: &mut impl Surface, cx: i32, cy: i32, limit: u8, bg: Rgb) {
    if limit == 0 {
        return;
    }
    disc(sf, cx, cy, 20, LIMIT_RED, bg);
    disc(sf, cx, cy, 16, WHITE, LIMIT_RED);
    let mut b = Buf::new();
    let _ = write!(b, "{}", limit);
    let s = b.as_str();
    S.draw(sf, cx - S.width(s) / 2, cy + S.cap / 2, s, LIMIT_INK.rgb565(), WHITE.rgb565());
}

/// Compact map scale bracket pill.
fn draw_scale_pill(sf: &mut impl Surface, x: i32, cy: i32, mpp: i32, bg: Rgb) {
    let dist_m = mpp * 40;
    let mut b = Buf::new();
    let _ = write!(b, "{} m", dist_m);
    let label = b.as_str();
    let tw = S.width(label);
    let w = (tw + 18).max(56);
    let h = 34;
    let y = cy - h / 2;
    pill_aa(sf, x, y, w, h, 17, FAB_BG, FAB_EDGE, bg);
    S.draw(sf, x + (w - tw) / 2, y + 17, label, TXT_MAIN.rgb565(), FAB_BG.rgb565());
    let bar_w = w - 22;
    let bx = x + 11;
    let by = y + 24;
    sf.rect(bx, by, bar_w, 2, TXT_MUTED.rgb565());
    sf.rect(bx, by - 3, 2, 4, TXT_MUTED.rgb565());
    sf.rect(bx + bar_w - 2, by - 3, 2, 4, TXT_MUTED.rgb565());
}

/// Background color for pre-clearing each offscreen `Strip` in SRAM.
pub fn bg_for(m: &Model, live: bool) -> Rgb {
    if live && m.has_state && m.state.active() && !m.state.arrived() {
        BG_MAP
    } else {
        BG_IDLE
    }
}

/// Draws the idle Wear OS "Search & Go"–inspired launcher screen within band `[by0, by1)`.
pub fn draw_idle_band(sf: &mut impl Surface, live: bool, by0: i32, by1: i32) {
    if by0 < 172 && by1 > 96 {
        draw_logo_mark(sf, C, 134, BG_IDLE);
    }
    if by0 < 214 && by1 > 176 {
        let title = "PulseMap";
        L.draw(sf, C - L.width(title) / 2, 206, title, TXT_MAIN.rgb565(), BG_IDLE.rgb565());
    }
    if live {
        if by0 < 240 && by1 > 212 {
            M.centre(sf, C, 231, "Ready for route", 280, TXT_MUTED.rgb565(), BG_IDLE.rgb565());
        }
        if by0 < IDLE_BTN_Y + IDLE_BTN_H + 2 && by1 > IDLE_BTN_Y - 2 {
            // Home button (Google Blue pill)
            pill_aa(sf, HOME_BTN_X, IDLE_BTN_Y, IDLE_BTN_W, IDLE_BTN_H, 29, PUCK_BLUE, Rgb(94, 162, 255), BG_IDLE);
            let h_lbl = "Home";
            let hw = 24 + 10 + MB.width(h_lbl);
            let hx = HOME_BTN_X + (IDLE_BTN_W - hw) / 2;
            draw_shortcut_icon(sf, true, hx + 12, IDLE_BTN_Y + IDLE_BTN_H / 2, PUCK_BLUE);
            MB.draw(sf, hx + 34, IDLE_BTN_Y + IDLE_BTN_H / 2 + MB.cap / 2, h_lbl, WHITE.rgb565(), PUCK_BLUE.rgb565());

            // Work button (Material dark charcoal pill)
            pill_aa(sf, WORK_BTN_X, IDLE_BTN_Y, IDLE_BTN_W, IDLE_BTN_H, 29, FAB_BG, FAB_EDGE, BG_IDLE);
            let w_lbl = "Work";
            let ww = 24 + 10 + MB.width(w_lbl);
            let wx = WORK_BTN_X + (IDLE_BTN_W - ww) / 2;
            draw_shortcut_icon(sf, false, wx + 12, IDLE_BTN_Y + IDLE_BTN_H / 2, FAB_BG);
            MB.draw(sf, wx + 34, IDLE_BTN_Y + IDLE_BTN_H / 2 + MB.cap / 2, w_lbl, TXT_MAIN.rgb565(), FAB_BG.rgb565());
        }
        if by0 < 362 && by1 > 330 {
            M.centre(sf, C, 348, "Start nav in Vela", 260, TXT_MUTED.rgb565(), BG_IDLE.rgb565());
        }
    } else {
        let cw = 290;
        let ch = 80;
        let cx0 = C - cw / 2;
        let cy0 = 246;
        if by0 < cy0 + ch + 2 && by1 > cy0 - 2 {
            pill_aa(sf, cx0, cy0, cw, ch, 26, BG_SHEET, SHEET_EDGE, BG_IDLE);
            disc(sf, cx0 + 34, cy0 + 30, 8, Rgb(24, 58, 108), BG_SHEET);
            disc(sf, cx0 + 34, cy0 + 30, 4, ROUTE_CORE, Rgb(24, 58, 108));
            MB.draw(sf, cx0 + 54, cy0 + 36, "Waiting for Vela", TXT_MAIN.rgb565(), BG_SHEET.rgb565());
            M.draw(sf, cx0 + 54, cy0 + 62, "Open Vela on phone", TXT_MUTED.rgb565(), BG_SHEET.rgb565());
        }
    }
}

/// Draws the full idle screen across a framebuffer surface.
#[allow(dead_code)]
pub fn draw_idle(sf: &mut impl Surface, live: bool) {
    sf.rect(0, 0, SIZE, SIZE, BG_IDLE.rgb565());
    draw_idle_band(sf, live, 0, SIZE);
}

/// Draws the arrived screen with Google Maps teardrop pin inside band `[by0, by1)`.
fn draw_arrived_band(sf: &mut impl Surface, m: &Model, by0: i32, by1: i32) {
    if by0 < 224 && by1 > 106 {
        disc(sf, C, 166, 46, Rgb(62, 26, 26), BG_IDLE);
        draw_dest_pin(sf, C, 197, Rgb(62, 26, 26), 17);
    }
    if by0 < 276 && by1 > 236 {
        let title = "Arrived";
        L.draw(sf, C - L.width(title) / 2, 268, title, TXT_MAIN.rgb565(), BG_IDLE.rgb565());
    }
    if by0 < 318 && by1 > 282 {
        let road = m.road_str();
        let sub = if !road.is_empty() { road } else { "Destination reached" };
        let (x0, x1) = geom::chord(286, 316, 22);
        if M.covers(sub) {
            M.centre(sf, C, 306, sub, x1 - x0, TXT_MUTED.rgb565(), BG_IDLE.rgb565());
        } else {
            cmf_wp2_ui::font::centre(sf, C, 292, sub, TXT_MUTED.rgb565());
        }
    }
    if by0 < 394 && by1 > 346 {
        pill_aa(sf, C - 68, 350, 136, 42, 21, NAV_GREEN, NAV_GREEN_DARK, BG_IDLE);
        M.centre(sf, C, 378, "Done", 112, WHITE.rgb565(), NAV_GREEN.rgb565());
    }
}

/// Draws the active Google Maps Wear OS clone navigation screen within band `[by0, by1)`.
/// Caller must pre-fill `sf` with `bg_for(m, true)`.
pub fn draw_nav_band(sf: &mut impl Surface, m: &Model, by0: i32, by1: i32) {
    let s = &m.state;
    if s.arrived() {
        draw_arrived_band(sf, m, by0, by1);
        return;
    }

    let mpp = m.metres_per_px();
    let puck_y = if m.heading_up { C + 28 } else { C };
    let proj = Projector::new(s.course, mpp, m.heading_up, puck_y);

    // 1. Map layers (skipped completely inside top header and bottom sheet bands!)
    if by0 < SHEET_Y && by1 > HEADER_H {
        // 1a. Nearby streets from N/G/O with calm dark-mode casing and sealed Bézier bends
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
                let mut curve = Curve::default();
                let mut emit = |a: (i32, i32), b: (i32, i32)| draw_aa_seg_band(sf, a, b, thick, col, edge_bg, by0, by1);
                for pi in start..end {
                    let p = m.road_pts[pi];
                    let pt = proj.project(
                        m.roads_ox.wrapping_add(p.x as i32 * rscale).wrapping_sub(s.x),
                        m.roads_oy.wrapping_add(p.y as i32 * rscale).wrapping_sub(s.y),
                    );
                    curve.push(pt, &mut emit);
                }
                curve.finish(&mut emit);
                if thick >= 5 {
                    let jr = (thick - 1) / 2;
                    let jc = col.rgb565();
                    let mut curve = Curve::default();
                    let mut seal = |a: (i32, i32), b: (i32, i32)| {
                        if a.1.max(b.1) + jr + 2 < by0 || a.1.min(b.1) - jr - 2 >= by1 {
                            return;
                        }
                        if near_round(a, b, thick + 2) {
                            solid_cap_band(sf, a.0, a.1, jr, jc, by0, by1);
                            solid_cap_band(sf, b.0, b.1, jr, jc, by0, by1);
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

        // 1b. Active route polyline (muted grey behind, vivid Google Blue ahead)
        let scale = m.route_scale.max(1) as i32;
        let prog = (s.progress as usize).min(m.route_len);
        if m.route_len >= 2 {
            if prog > 0 {
                let mut curve = Curve::default();
                let mut emit = |a: (i32, i32), b: (i32, i32)| draw_aa_seg_band(sf, a, b, 7, ROUTE_PASSED, BG_MAP, by0, by1);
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
                    if a.1.max(b.1) + 5 < by0 || a.1.min(b.1) - 5 >= by1 {
                        return;
                    }
                    if near_round(a, b, 9) {
                        solid_cap_band(sf, a.0, a.1, 3, jc, by0, by1);
                        solid_cap_band(sf, b.0, b.1, 3, jc, by0, by1);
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

            let from = prog.saturating_sub(1);
            for pass in 0..2 {
                let (thick, col, edge_bg) = if pass == 0 {
                    (13, ROUTE_CASE, BG_MAP)
                } else {
                    (8, ROUTE_CORE, ROUTE_CASE)
                };
                let mut curve = Curve::default();
                let mut emit = |a: (i32, i32), b: (i32, i32)| draw_aa_seg_band(sf, a, b, thick, col, edge_bg, by0, by1);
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
                    if a.1.max(b.1) + jr + 2 < by0 || a.1.min(b.1) - jr - 2 >= by1 {
                        return;
                    }
                    if near_round(a, b, thick + 2) {
                        solid_cap_band(sf, a.0, a.1, jr, jc, by0, by1);
                        solid_cap_band(sf, b.0, b.1, jr, jc, by0, by1);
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

            // Google Maps red teardrop destination pin
            let last = m.route[m.route_len - 1];
            let ep = proj.project(
                (last.x as i32 * scale).wrapping_sub(s.x),
                (last.y as i32 * scale).wrapping_sub(s.y),
            );
            if geom::inside(ep.0, ep.1) && ep.1 > HEADER_H + 10 && ep.1 < SHEET_Y - 4 && ep.1 + 4 >= by0 && ep.1 - 30 < by1 {
                draw_dest_pin(sf, ep.0, ep.1, BG_MAP, 10);
            }
        }

        // 1c. Signature Google Maps white puck + blue arrowhead + heading beam
        if puck_y + 52 >= by0 && puck_y - 52 < by1 {
            draw_puck(sf, C, puck_y, s.course, m.heading_up, BG_MAP);
        }

        // 1d. Floating left speed limit badge + compact scale bracket
        if by0 < 218 && by1 > 170 {
            draw_speed_limit(sf, 44, 194, s.limit, BG_MAP);
        }
        if by0 < 268 && by1 > 224 {
            draw_scale_pill(sf, 18, 246, mpp, BG_MAP);
        }

        // 1e. Floating right Material compass FAB
        if by0 < 264 && by1 > 208 {
            draw_compass(sf, SIZE - 42, 236, s.course, m.heading_up, BG_MAP);
        }
    }

    // 2. Full-bleed curved top maneuver header (Google Maps Green / Amber / Red)
    let (hdr_bg, hdr_dark) = if s.maneuver == 12 {
        (NAV_RED, NAV_RED_DARK)
    } else if s.dist_m < 100 {
        (NAV_AMBER, NAV_AMBER_DARK)
    } else {
        (NAV_GREEN, NAV_GREEN_DARK)
    };
    if by0 < HEADER_H + 3 {
        let ya = by0.max(0);
        let yb = by1.min(HEADER_H);
        if yb > ya {
            sf.rect(0, ya, SIZE, yb - ya, hdr_bg.rgb565());
        }
        // Subtle 2 px bottom lip + 3 px soft drop shadow over the map
        sf.rect(0, HEADER_H - 2, SIZE, 2, hdr_dark.rgb565());
        let sh1 = blend565(BG_MAP.rgb565(), Rgb(8, 12, 18).rgb565(), ONE * 3 / 5);
        let sh2 = blend565(BG_MAP.rgb565(), Rgb(8, 12, 18).rgb565(), ONE / 4);
        sf.rect(0, HEADER_H, SIZE, 1, sh1);
        sf.rect(0, HEADER_H + 1, SIZE, 1, sh2);
        sf.rect(0, HEADER_H + 2, SIZE, 1, BG_MAP.rgb565());

        // Bare crisp white turn arrow on left (y stays strictly clear of top 30 px status bar)
        if by0 < 92 && by1 > 44 {
            draw_maneuver(sf, s.maneuver, 118, 69, WHITE.rgb565(), hdr_bg.rgb565());
        }

        let tx = 148;
        let max_w = 228;
        if s.maneuver == 12 {
            if by0 < 76 && by1 > 38 {
                L.draw(sf, tx, 68, "Off route", WHITE.rgb565(), hdr_bg.rgb565());
            }
            if by0 < 102 && by1 > 74 {
                M.draw_fitted(sf, tx, 94, "Rerouting…", max_w, NAV_GREEN_SUB.rgb565(), hdr_bg.rgb565());
            }
        } else {
            if by0 < 76 && by1 > 38 {
                let (dnum, dunit) = format_dist(s.dist_m as u32, s.imperial());
                let after = L.draw(sf, tx, 68, dnum.as_str(), WHITE.rgb565(), hdr_bg.rgb565());
                MB.draw(sf, after + 5, 68, dunit.as_str(), NAV_GREEN_SUB.rgb565(), hdr_bg.rgb565());
            }
            if by0 < 102 && by1 > 74 {
                let road = m.road_str();
                let sub = if !road.is_empty() { road } else { maneuver_label(s.maneuver) };
                draw_road_text(sf, &M, tx, 94, sub, max_w, NAV_GREEN_SUB, hdr_bg);
            }
        }
    }

    // 2b. Attached "Then [arrow]" sub-badge when Vela sends a real immediate follow-up maneuver
    let show_then = s.maneuver != 12 && s.after != 0 && s.after != 13 && s.after_m > 0 && s.after_m <= 300;
    if show_then && by0 < HEADER_H + 32 && by1 >= HEADER_H {
        let tw = 100;
        let th = 28;
        let tx0 = C - tw / 2;
        rrect(sf, tx0, HEADER_H - 1, tw, th, 11, hdr_dark, BG_MAP);
        sf.rect(tx0, HEADER_H - 1, tw, 10, hdr_dark.rgb565());
        M.draw(sf, tx0 + 16, HEADER_H + 19, "Then", NAV_GREEN_SUB.rgb565(), hdr_dark.rgb565());
        draw_mini_arrow(sf, s.after, tx0 + 78, HEADER_H + 13, WHITE, hdr_dark);
    }

    // 3. Full-bleed curved dark bottom ETA sheet (Wear OS Google Maps One UI)
    if by1 > SHEET_Y - 1 {
        let ya = by0.max(SHEET_Y);
        let yb = by1.min(SIZE);
        if yb > ya {
            sf.rect(0, ya, SIZE, yb - ya, BG_SHEET.rgb565());
        }
        // Subtle 1 px top edge and live trip-progress bar along top rim of bottom sheet
        sf.rect(0, SHEET_Y, SIZE, 1, SHEET_EDGE.rgb565());
        let (px0, px1) = geom::chord(SHEET_Y, SHEET_Y + 4, 0);
        let span = px1 - px0;
        let fill_w = (span * m.progress_permille()) / 1000;
        sf.rect(px0, SHEET_Y + 1, span, 3, TRACK_BAR.rgb565());
        if fill_w > 0 {
            sf.rect(px0, SHEET_Y + 1, fill_w, 3, ETA_MINT.rgb565());
        }

        // Tiny Material sheet grab handle
        if by0 < 372 && by1 > 362 {
            rrect(sf, C - 18, 364, 36, 4, 2, SHEET_HANDLE, BG_SHEET);
        }

        // Centered bold ETA row: Mint-green ETA · crisp remaining distance
        if by0 < 410 && by1 > 372 {
            let eta = format_eta(s.remaining_s as u32);
            let (rnum, runit) = format_dist(s.remaining_10m as u32 * 10, s.imperial());
            let mut rem_full = Buf::new();
            let _ = write!(rem_full, "{} {}", rnum.as_str(), runit.as_str());

            let sep = "·";
            let gap = 10;
            let total_w = MB.width(eta.as_str()) + gap + MB.width(sep) + gap + MB.width(rem_full.as_str());
            let mut x = C - total_w / 2;
            let ty = 398;
            x = MB.draw(sf, x, ty, eta.as_str(), ETA_MINT.rgb565(), BG_SHEET.rgb565());
            x = MB.draw(sf, x + gap, ty, sep, TXT_MUTED.rgb565(), BG_SHEET.rgb565());
            MB.draw(sf, x + gap, ty, rem_full.as_str(), TXT_MAIN.rgb565(), BG_SHEET.rgb565());
        }

        // Compact honest status caption inside the bottom curve
        if by0 < 436 && by1 > 408 {
            let sub = if s.maneuver == 12 {
                "Off route"
            } else if (s.remaining_10m as u32) * 10 <= 200 {
                "Arriving soon"
            } else if m.heading_up {
                "Heading up"
            } else {
                "North up"
            };
            M.centre(sf, C, 424, sub, 220, TXT_MUTED.rgb565(), BG_SHEET.rgb565());
        }
    }
}

/// Draws the active navigation screen across a full framebuffer surface.
#[allow(dead_code)]
pub fn draw_nav(sf: &mut impl Surface, m: &Model) {
    sf.rect(0, 0, SIZE, SIZE, bg_for(m, true).rgb565());
    draw_nav_band(sf, m, 0, SIZE);
}

/// Renders one horizontal band `[by0, by1)` of the active screen into a `Strip`.
pub fn draw_band(sf: &mut impl Surface, m: &Model, live: bool, by0: i32, by1: i32) {
    if live && m.has_state && m.state.active() {
        draw_nav_band(sf, m, by0, by1);
    } else {
        draw_idle_band(sf, live, by0, by1);
    }
}

/// Top-level full-frame draw entry used by host tests and preview renders.
#[allow(dead_code)]
pub fn draw(sf: &mut impl Surface, m: &Model, live: bool) {
    sf.rect(0, 0, SIZE, SIZE, bg_for(m, live).rgb565());
    draw_band(sf, m, live, 0, SIZE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{F_ACTIVE, F_ARRIVED, F_FIX, F_SNAPSHOT};
    use cmf_wp2_ui::Fb;

    fn sample_nav_model(heading_up: bool, maneuver: u8, dist_m: u16, limit: u8, arrived: bool, after: u8, after_m: u16) -> Model {
        let mut m = Model::new();
        m.has_state = true;
        m.synced = true;
        m.heading_up = heading_up;
        m.zoom = 1; // 2 m/px
        m.state.flags = F_ACTIVE | F_FIX | F_SNAPSHOT | if arrived { F_ARRIVED } else { 0 };
        m.state.maneuver = maneuver;
        m.state.dist_m = dist_m;
        m.state.after = after;
        m.state.after_m = after_m;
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

        let route_pts: [(i16, i16); 10] = [
            (-180, -320), (-120, -200), (-50, -90), (0, 0), (45, 110),
            (95, 220), (160, 290), (260, 320), (380, 315), (490, 330),
        ];
        for (i, (x, y)) in route_pts.iter().enumerate() {
            m.route[i] = crate::map::Pt { x: *x, y: *y };
        }
        m.route_len = route_pts.len();
        m.route_scale = 1;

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
    fn strip_render_matches_full_frame() {
        for (name, m, live) in [
            ("nav_heading", sample_nav_model(true, 6, 152, 50, false, 3, 120), true),
            ("nav_north", sample_nav_model(false, 3, 85, 40, false, 0, 0), true),
            ("nav_offroute", sample_nav_model(true, 12, 0, 50, false, 0, 0), true),
            ("nav_arrived", sample_nav_model(true, 13, 0, 0, true, 0, 0), true),
            ("idle_ready", Model::new(), true),
            ("idle_waiting", Model::new(), false),
        ] {
            let mut full = std::vec![0u16; (SIZE * SIZE) as usize];
            draw(&mut Fb::new(&mut full), &m, live);

            let mut banded = std::vec![0u16; (SIZE * SIZE) as usize];
            let mut strip_px = std::vec![0u16; (SIZE as usize) * STRIP_H];
            let bg = bg_for(&m, live);
            let mut y0 = 0i32;
            while y0 < SIZE {
                let h = (SIZE - y0).min(STRIP_H as i32);
                {
                    let mut st = Strip::new(y0, h, &mut strip_px, bg);
                    draw_band(&mut st, &m, live, y0, y0 + h);
                }
                let dst = (y0 * SIZE) as usize;
                let len = (h * SIZE) as usize;
                banded[dst..dst + len].copy_from_slice(&strip_px[..len]);
                y0 += h;
            }
            let diff = full.iter().zip(banded.iter()).filter(|(a, b)| a != b).count();
            assert_eq!(diff, 0, "{name}: {diff} pixels differ between strip and full render");
        }
    }

    #[test]
    #[ignore]
    fn write_preview_ppms() {
        let dir = std::env::var("PULSEMAP_PREVIEW_DIR").unwrap_or_else(|_| "/tmp".into());
        let cases: [(&str, Model, bool); 6] = [
            ("gmaps_heading", sample_nav_model(true, 6, 152, 50, false, 3, 120), true),
            ("gmaps_north", sample_nav_model(false, 3, 85, 40, false, 0, 0), true),
            ("gmaps_offroute", sample_nav_model(true, 12, 0, 50, false, 0, 0), true),
            ("gmaps_arrived", sample_nav_model(true, 13, 0, 0, true, 0, 0), true),
            ("gmaps_ready", Model::new(), true),
            ("gmaps_waiting", Model::new(), false),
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
