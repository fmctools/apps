//! Full-screen VelaNav-layout navigation renderer in Google Maps Night Mode style.
//! Optimized for silky-smooth, zero-flicker crown zooming on Cortex-M4F:
//! - Every primitive (segments, discs, polygons, SDF turn badges, progress arc, text halos)
//!   is strictly band-clipped to `[by0, by1)` — zero wasted pixel loops across strips.
//! - `draw_seg_fast` renders exact round-capped capsules using single-row `rect` fills +
//!   read-modify-write `blend_run` AA edges: seamless joints with zero second-pass caps.
//! - `ScreenCache` pre-projects road/route coords once per frame with per-line / per-chunk Y bounds.

use crate::font::{poly_half_band, Font};
use crate::fonts::{L, M, XL};
use crate::map::{maneuver_label, Model, ROAD_LINES_MAX, ROAD_PTS_MAX, ROUTE_MAX};
use crate::sign::draw_maneuver;
use cmf_wp2_ui::color::blend565;
use cmf_wp2_ui::draw::rrect;
use cmf_wp2_ui::motion::{cos, isqrt, sin, Q14};
use cmf_wp2_ui::{geom, Rgb, Surface, C, CHAR, ONE, SIZE};
use core::fmt::Write;

// Google Maps Night Navigation palette
const BG_MAP: Rgb = Rgb(24, 32, 43);          // #18202B deep night slate canvas
const BG_SHEET: Rgb = Rgb(30, 35, 41);        // #1E2329 card fill
const BG_IDLE: Rgb = Rgb(18, 23, 30);         // #12171E clean AMOLED launcher
const SHEET_EDGE: Rgb = Rgb(56, 65, 76);      // #38414C subtle card border
const TRACK_BAR: Rgb = Rgb(52, 62, 74);       // #343E4A progress arc track
const HALO_DARK: Rgb = Rgb(10, 14, 20);       // #0A0E14 crisp outline behind map text

const ROAD_CASE: Rgb = Rgb(16, 22, 30);       // #10161E night street border
const ROAD_FILL: Rgb = Rgb(56, 70, 88);       // #384658 calm night streets
const ROUTE_CASE: Rgb = Rgb(21, 62, 126);     // #153E7E deep blue route border
const ROUTE_CORE: Rgb = Rgb(76, 154, 255);    // #4C9AFF vivid route core blue
const ROUTE_PASSED: Rgb = Rgb(80, 96, 114);   // #506072 muted travelled route

const BEAM_BLUE: Rgb = Rgb(66, 133, 244);     // #4285F4 translucent heading beam
const PUCK_BLUE: Rgb = Rgb(26, 115, 232);     // #1A73E8 puck arrowhead blue
const DEST_RED: Rgb = Rgb(234, 67, 53);       // #EA4335 teardrop pin red
const DEST_HOLE: Rgb = Rgb(122, 28, 22);      // #7A1C16 inner pin recess
const SHADOW_BLK: Rgb = Rgb(6, 10, 16);       // #060A10 drop shadow tint

const NAV_GREEN: Rgb = Rgb(14, 129, 73);      // #0E8149 Google Maps emerald
const NAV_GREEN_DARK: Rgb = Rgb(10, 92, 51);  // #0A5C33 "Then" pill
const NAV_GREEN_SUB: Rgb = Rgb(224, 245, 232);// #E0F5E8 crisp sub text
const ETA_MINT: Rgb = Rgb(109, 213, 140);     // #6DD58C night-mode ETA & progress green
const PIN_AMBER: Rgb = Rgb(251, 188, 4);      // #FBBC04 accent amber

const NAV_AMBER: Rgb = Rgb(194, 100, 1);      // #C26401 urgent turn (<100 m)
const NAV_AMBER_DARK: Rgb = Rgb(142, 72, 0);
const NAV_RED: Rgb = Rgb(217, 48, 37);        // #D93025 off-route alert
const NAV_RED_DARK: Rgb = Rgb(160, 30, 22);

const FAB_BG: Rgb = Rgb(34, 41, 50);          // #222932 Material dark FAB
const FAB_EDGE: Rgb = Rgb(70, 82, 96);        // #465260 crisp FAB rim
const WHITE: Rgb = Rgb(255, 255, 255);
const TXT_MAIN: Rgb = Rgb(236, 239, 244);     // #ECEFF4 crisp primary text
const TXT_MUTED: Rgb = Rgb(160, 169, 180);    // #A0A9B4 muted label
const LIMIT_RED: Rgb = Rgb(217, 48, 37);      // #D93025 speed limit ring
const LIMIT_INK: Rgb = Rgb(24, 28, 32);       // #181C20 speed limit digits

/// Bottom edge progress arc radii and half-span either side of 6 o'clock (exact VelaNav framing).
const ARC_R0: i32 = 214;
const ARC_R1: i32 = 222;
const ARC_HALF: u32 = 8192; // 45°

/// Number of route segments grouped per Y-bounds chunk for instant strip culling.
const ROUTE_CHUNK: usize = 16;
const ROUTE_CHUNKS: usize = ROUTE_MAX / ROUTE_CHUNK;

// Idle launcher button geometry (shared with exact touch hit-testing)
pub const IDLE_BTN_Y: i32 = 256;
pub const IDLE_BTN_W: i32 = 172;
pub const IDLE_BTN_H: i32 = 68;
pub const HOME_BTN_X: i32 = C - IDLE_BTN_W - 8;
pub const WORK_BTN_X: i32 = C + 8;

/// Strip height for flicker-free single-write row-band compositing into `Api::pixels`.
/// `466 * 20 * 2 = 18,640 B` -> 24 blits per frame.
pub const STRIP_H: usize = 20;

/// Pre-projected screen coordinates + per-line / per-chunk Y bounds computed once per frame.
pub struct ScreenCache {
    pub route_xy: [(i16, i16); ROUTE_MAX],
    pub road_xy: [(i16, i16); ROAD_PTS_MAX],
    pub road_y: [(i16, i16); ROAD_LINES_MAX],
    pub route_chunk_y: [(i16, i16); ROUTE_CHUNKS],
    pub route_len: usize,
    pub road_pts_len: usize,
    pub mpp: i32,
    pub puck_y: i32,
    pub end_xy: (i32, i32),
    pub has_end: bool,
}

impl ScreenCache {
    pub const fn new() -> Self {
        Self {
            route_xy: [(0, 0); ROUTE_MAX],
            road_xy: [(0, 0); ROAD_PTS_MAX],
            road_y: [(0, 0); ROAD_LINES_MAX],
            route_chunk_y: [(0, 0); ROUTE_CHUNKS],
            route_len: 0,
            road_pts_len: 0,
            mpp: 3,
            puck_y: C + 17,
            end_xy: (0, 0),
            has_end: false,
        }
    }
}

/// Surface supporting true read-modify-write alpha blending over already-drawn map pixels.
pub trait AlphaSurface: Surface {
    fn blend_run(&mut self, x: i32, y: i32, w: i32, fg: u16, alpha_1024: i32);
}

/// Offscreen RGB565 horizontal band surface: composites all layers in SRAM so the watch
/// framebuffer is never blanked and every pixel is written once per frame.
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

impl AlphaSurface for Strip<'_> {
    #[inline]
    fn blend_run(&mut self, x: i32, y: i32, w: i32, fg: u16, alpha_1024: i32) {
        if w <= 0 || alpha_1024 <= 0 || y < self.y0 || y >= self.y0 + self.h {
            return;
        }
        if alpha_1024 >= ONE {
            self.rect(x, y, w, 1, fg);
            return;
        }
        let xa = x.max(0);
        let xb = (x + w).min(SIZE);
        if xb <= xa {
            return;
        }
        let off = ((y - self.y0) * SIZE) as usize;
        for px in &mut self.px[off + xa as usize..off + xb as usize] {
            *px = blend565(*px, fg, alpha_1024);
        }
    }
}

#[cfg(test)]
impl AlphaSurface for cmf_wp2_ui::Fb<'_> {
    #[inline]
    fn blend_run(&mut self, x: i32, y: i32, w: i32, fg: u16, alpha_1024: i32) {
        if w <= 0 || alpha_1024 <= 0 || y < 0 || y >= SIZE {
            return;
        }
        if alpha_1024 >= ONE {
            self.rect(x, y, w, 1, fg);
            return;
        }
        let xa = x.max(0);
        let xb = (x + w).min(SIZE);
        if xb <= xa {
            return;
        }
        let off = (y * SIZE) as usize;
        for px in &mut self.px[off + xa as usize..off + xb as usize] {
            *px = blend565(*px, fg, alpha_1024);
        }
    }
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

/// Band-clipped smooth disc with 1 px translucent AA rim (seamless over any map pixels).
fn disc_band(sf: &mut impl AlphaSurface, cx: i32, cy: i32, r: i32, fg: Rgb, by0: i32, by1: i32) {
    if r <= 0 {
        return;
    }
    let ya = (cy - r).max(by0);
    let yb = (cy + r + 1).min(by1);
    if yb <= ya {
        return;
    }
    let c = fg.rgb565();
    let r2 = r * r + r;
    for y in ya..yb {
        let dy = y - cy;
        let hw = isqrt((r2 - dy * dy).max(0));
        if hw > 0 {
            sf.rect(cx - hw, y, hw * 2 + 1, 1, c);
            sf.blend_run(cx - hw - 1, y, 1, c, 440);
            sf.blend_run(cx + hw + 1, y, 1, c, 440);
        } else {
            sf.rect(cx, y, 1, 1, c);
        }
    }
}

/// Band-clipped ring drawn via row-wise horizontal spans.
#[allow(clippy::too_many_arguments)]
fn ring_band(sf: &mut impl AlphaSurface, cx: i32, cy: i32, r0: i32, r1: i32, fg: Rgb, by0: i32, by1: i32) {
    let ya = (cy - r1).max(by0);
    let yb = (cy + r1 + 1).min(by1);
    if yb <= ya {
        return;
    }
    let c = fg.rgb565();
    let (r0_2, r1_2) = (r0 * r0, r1 * r1 + r1);
    for y in ya..yb {
        let dy = y - cy;
        let dy2 = dy * dy;
        let xo = isqrt((r1_2 - dy2).max(0));
        if xo <= 0 {
            continue;
        }
        if dy2 >= r0_2 {
            sf.rect(cx - xo, y, xo * 2 + 1, 1, c);
        } else {
            let xi = isqrt((r0_2 - dy2).max(0));
            let w = xo - xi + 1;
            if w > 0 {
                sf.rect(cx - xo, y, w, 1, c);
                sf.rect(cx + xi, y, w, 1, c);
            }
        }
    }
}

/// Draws a smooth anti-aliased rounded pill with a 1 px border over `bg`.
#[allow(clippy::too_many_arguments)]
fn pill_aa(sf: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, r: i32, fill: Rgb, edge: Rgb, bg: Rgb) {
    rrect(sf, x, y, w, h, r, edge, bg);
    if w > 2 && h > 2 {
        rrect(sf, x + 1, y + 1, w - 2, h - 2, (r - 1).max(0), fill, edge);
    }
}

/// Draws a soft translucent circular drop shadow over whatever map pixels sit underneath.
fn blend_shadow_disc(sf: &mut impl AlphaSurface, cx: i32, cy: i32, r: i32, max_alpha: i32, by0: i32, by1: i32) {
    let ya = (cy - r).max(by0);
    let yb = (cy + r + 1).min(by1);
    if yb <= ya {
        return;
    }
    let sh = SHADOW_BLK.rgb565();
    let r2 = (r * r).max(1);
    for y in ya..yb {
        let dy = y - cy;
        let hw = isqrt((r2 - dy * dy).max(0));
        if hw > 0 {
            let a = (max_alpha * (r2 - dy * dy)) / r2;
            sf.blend_run(cx - hw, y, hw * 2 + 1, sh, a.clamp(0, ONE));
        }
    }
}

/// Clips a segment to `[x0, x1] × [y0, y1]` (Cohen–Sutherland), used only for segments far off-screen.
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

/// Projects world offset `(dx_m, dy_m)` to slope-preserving `(i16, i16)` screen coordinates.
#[inline]
fn project_i16(dx_m: i32, dy_m: i32, s: i32, c: i32, mpp: i32, heading_up: bool, puck_y: i32) -> (i16, i16) {
    let (dx, dy) = (dx_m as i64, dy_m as i64);
    let (rx, ry) = if heading_up {
        let (s, c) = (s as i64, c as i64);
        ((dx * c - dy * s) / Q14 as i64, (dx * s + dy * c) / Q14 as i64)
    } else {
        (dx, dy)
    };
    let mut ox = rx / mpp as i64;
    let mut oy = -ry / mpp as i64;
    const MAX_COORD: i64 = 16_000;
    let m = ox.abs().max(oy.abs());
    if m > MAX_COORD {
        ox = ox * MAX_COORD / m;
        oy = oy * MAX_COORD / m;
    }
    ((C as i64 + ox) as i16, (puck_y as i64 + oy) as i16)
}

/// Computes all projected road and route points + per-line/chunk Y bounds ONCE per frame.
pub fn prepare_frame(m: &Model, cache: &mut ScreenCache) {
    let st = &m.state;
    let mpp = m.metres_per_px().max(1);
    let puck_y = if m.heading_up { C + 17 } else { C };
    let (s, c) = (sin(st.course) as i32, cos(st.course) as i32);

    cache.mpp = mpp;
    cache.puck_y = puck_y;
    let rscale = m.route_scale.max(1) as i32;
    let rlen = m.route_len.min(ROUTE_MAX);
    cache.route_len = rlen;
    for i in 0..rlen {
        let p = m.route[i];
        cache.route_xy[i] = project_i16(
            (p.x as i32 * rscale).wrapping_sub(st.x),
            (p.y as i32 * rscale).wrapping_sub(st.y),
            s,
            c,
            mpp,
            m.heading_up,
            puck_y,
        );
    }
    // Precompute Y bounds per 16-segment route chunk for instant strip skipping.
    if rlen >= 2 {
        let n_chunks = (rlen - 1).div_ceil(ROUTE_CHUNK);
        for ci in 0..n_chunks.min(ROUTE_CHUNKS) {
            let start = ci * ROUTE_CHUNK;
            let end = (start + ROUTE_CHUNK + 1).min(rlen);
            let mut mn = cache.route_xy[start].1;
            let mut mx = mn;
            for i in start + 1..end {
                let y = cache.route_xy[i].1;
                mn = mn.min(y);
                mx = mx.max(y);
            }
            cache.route_chunk_y[ci] = (mn, mx);
        }
        let ep = cache.route_xy[rlen - 1];
        cache.end_xy = (ep.0 as i32, ep.1 as i32);
        cache.has_end = geom::inside(ep.0 as i32, ep.1 as i32);
    } else {
        cache.has_end = false;
    }

    let nscale = m.roads_scale.max(1) as i32;
    let mut max_pt = 0usize;
    for li in 0..m.road_line_count {
        let rl = m.road_lines[li];
        max_pt = max_pt.max(rl.start as usize + rl.len as usize);
    }
    let rplen = max_pt.min(ROAD_PTS_MAX);
    cache.road_pts_len = rplen;
    for i in 0..rplen {
        let p = m.road_pts[i];
        cache.road_xy[i] = project_i16(
            m.roads_ox.wrapping_add(p.x as i32 * nscale).wrapping_sub(st.x),
            m.roads_oy.wrapping_add(p.y as i32 * nscale).wrapping_sub(st.y),
            s,
            c,
            mpp,
            m.heading_up,
            puck_y,
        );
    }
    for li in 0..m.road_line_count.min(ROAD_LINES_MAX) {
        let rl = m.road_lines[li];
        let start = rl.start as usize;
        let end = (start + rl.len as usize).min(rplen);
        if end < start + 2 {
            cache.road_y[li] = (i16::MAX, i16::MIN);
            continue;
        }
        let mut mn = cache.road_xy[start].1;
        let mut mx = mn;
        for i in start + 1..end {
            let y = cache.road_xy[i].1;
            mn = mn.min(y);
            mx = mx.max(y);
        }
        cache.road_y[li] = (mn, mx);
    }
}

/// Floor division for signed integers (towards -∞).
#[inline]
fn div_floor(a: i64, b: i64) -> i64 {
    let q = a / b;
    if (a ^ b) < 0 && a % b != 0 { q - 1 } else { q }
}

/// Exact band-clipped round-capped capsule rasterizer with 1 px translucent AA edges.
/// Eliminates redundant cross-strip `cmf_wp2_ui::draw::line()` calls and eliminates second-pass joint caps.
#[inline]
fn draw_seg_fast(sf: &mut impl AlphaSurface, mut a: (i32, i32), mut b: (i32, i32), w: i32, fg: Rgb, by0: i32, by1: i32) {
    let r = w / 2;
    let pad = r + 1;
    if a.1.max(b.1) + pad < by0 || a.1.min(b.1) - pad >= by1 {
        return;
    }
    if a.0.max(b.0) + pad < 0 || a.0.min(b.0) - pad >= SIZE {
        return;
    }
    let margin = pad + 4;
    if a.0 < -margin || a.0 > SIZE + margin || a.1 < -margin || a.1 > SIZE + margin
        || b.0 < -margin || b.0 > SIZE + margin || b.1 < -margin || b.1 > SIZE + margin
    {
        let Some((p0, p1)) = clip_box(a, b, -margin, -margin, SIZE + margin, SIZE + margin) else {
            return;
        };
        a = p0;
        b = p1;
    }
    if a.1 > b.1 {
        core::mem::swap(&mut a, &mut b);
    }
    let ya = (a.1 - pad).max(by0);
    let yb = (b.1 + pad + 1).min(by1);
    if yb <= ya {
        return;
    }
    let c = fg.rgb565();
    let r2 = r * r + r;
    let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);

    if dy == 0 {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        for y in ya..yb {
            let oy = y - a.1;
            let oy2 = oy * oy;
            if oy2 <= r2 {
                let hw = isqrt((r2 - oy2).max(0));
                let lx = x0 - hw;
                let rx = x1 + hw;
                sf.rect(lx, y, rx - lx + 1, 1, c);
                sf.blend_run(lx - 1, y, 1, c, 380);
                sf.blend_run(rx + 1, y, 1, c, 380);
            }
        }
        return;
    }

    let len = isqrt((dx * dx + dy * dy) as i32) as i64;
    if len == 0 {
        disc_band(sf, a.0, a.1, r, fg, by0, by1);
        return;
    }
    let half_wl = (w as i64 * len) / 2;
    for y in ya..yb {
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;

        // Union endpoint disc A
        let dya = y - a.1;
        let dya2 = dya * dya;
        if dya2 <= r2 {
            let hw = isqrt((r2 - dya2).max(0));
            lo = lo.min(a.0 - hw);
            hi = hi.max(a.0 + hw);
        }
        // Union endpoint disc B
        let dyb = y - b.1;
        let dyb2 = dyb * dyb;
        if dyb2 <= r2 {
            let hw = isqrt((r2 - dyb2).max(0));
            lo = lo.min(b.0 - hw);
            hi = hi.max(b.0 + hw);
        }
        // Intersect perpendicular stroke strip with the two normal half-planes at A and B
        let base = a.0 as i64 * dy + dya as i64 * dx;
        let mut slo = div_floor(base - half_wl + dy - 1, dy);
        let mut shi = div_floor(base + half_wl, dy);
        if dx > 0 {
            let nlo = div_floor(a.0 as i64 * dx - dya as i64 * dy + dx - 1, dx);
            let nhi = div_floor(b.0 as i64 * dx - dyb as i64 * dy, dx);
            slo = slo.max(nlo);
            shi = shi.min(nhi);
        } else if dx < 0 {
            let adx = -dx;
            let nlo = div_floor(b.0 as i64 * adx + dyb as i64 * dy + adx - 1, adx);
            let nhi = div_floor(a.0 as i64 * adx + dya as i64 * dy, adx);
            slo = slo.max(nlo);
            shi = shi.min(nhi);
        } else if y < a.1 || y > b.1 {
            slo = 1;
            shi = 0;
        }
        if slo <= shi {
            lo = lo.min(slo as i32);
            hi = hi.max(shi as i32);
        }
        if lo <= hi {
            sf.rect(lo, y, hi - lo + 1, 1, c);
            sf.blend_run(lo - 1, y, 1, c, 360);
            sf.blend_run(hi + 1, y, 1, c, 360);
        }
    }
}

/// Stamps crisp white forward-direction chevrons along an active route segment.
fn draw_route_chevrons(sf: &mut impl AlphaSurface, a: (i32, i32), b: (i32, i32), by0: i32, by1: i32) {
    if a.1.max(b.1) + 10 < by0 || a.1.min(b.1) - 10 >= by1 {
        return;
    }
    if a.0.max(b.0) < 30 || a.0.min(b.0) > SIZE - 30 {
        return;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 < 46 * 46 {
        return;
    }
    let len = isqrt(len2);
    let (fx, fy) = ((dx * 256) / len, (dy * 256) / len);
    let (nx, ny) = (-fy, fx);
    let mut dist = 30;
    while dist + 18 < len {
        let cx = a.0 + (dx * dist) / len;
        let cy = a.1 + (dy * dist) / len;
        if cy + 10 >= by0 && cy - 10 < by1 && cx > 36 && cx < SIZE - 36 && cy > 112 && cy < 328 {
            let tip = (cx + (fx * 4) / 256, cy + (fy * 4) / 256);
            let wl = (cx - (fx * 3) / 256 + (nx * 4) / 256, cy - (fy * 3) / 256 + (ny * 4) / 256);
            let wr = (cx - (fx * 3) / 256 - (nx * 4) / 256, cy - (fy * 3) / 256 - (ny * 4) / 256);
            draw_seg_fast(sf, wl, tip, 3, WHITE, by0, by1);
            draw_seg_fast(sf, wr, tip, 3, WHITE, by0, by1);
        }
        dist += 62;
    }
}

/// Iconic Google Maps red teardrop destination pin with crisp white border, band-clipped.
fn draw_dest_pin(sf: &mut impl AlphaSurface, x: i32, tip_y: i32, bg: Rgb, scale: i32, by0: i32, by1: i32) {
    let r = (10 * scale) / 10;
    let cy = tip_y - (18 * scale) / 10;
    if tip_y + 3 < by0 || cy - r - 3 >= by1 {
        return;
    }
    let hw = (r * 96) / 100;
    let join_y = cy + (r * 40) / 100;
    let white_tri = [((x - hw - 2) * 2, join_y * 2), ((x + hw + 2) * 2, join_y * 2), (x * 2, (tip_y + 2) * 2)];
    poly_half_band(sf, &white_tri, bg.rgb565(), by0, by1, |_| WHITE.rgb565());
    disc_band(sf, x, cy, r + 2, WHITE, by0, by1);
    let rhw = (r * 86) / 100;
    let red_tri = [((x - rhw) * 2, join_y * 2), ((x + rhw) * 2, join_y * 2), (x * 2, (tip_y - 2) * 2)];
    poly_half_band(sf, &red_tri, WHITE.rgb565(), by0, by1, |_| DEST_RED.rgb565());
    disc_band(sf, x, cy, r, DEST_RED, by0, by1);
    let inner_tri = [((x - rhw + 1) * 2, (join_y - 1) * 2), ((x + rhw - 1) * 2, (join_y - 1) * 2), (x * 2, (tip_y - 3) * 2)];
    poly_half_band(sf, &inner_tri, DEST_RED.rgb565(), by0, by1, |_| DEST_RED.rgb565());
    disc_band(sf, x, cy, (r * 38) / 100, DEST_HOLE, by0, by1);
}

/// Google Maps navigation puck with fast `isqrt`-free translucent blue forward beam.
fn draw_puck(sf: &mut impl AlphaSurface, cx: i32, cy: i32, course: u16, heading_up: bool, by0: i32, by1: i32) {
    let (s, c) = if heading_up { (0i32, Q14 as i32) } else { (sin(course) as i32, cos(course) as i32) };
    let fx = (s * 128) >> 14;
    let fy = (-c * 128) >> 14;

    const BEAM_R: i32 = 64;
    const BEAM_R2: i32 = BEAM_R * BEAM_R;
    const HOLE_R2: i32 = 22 * 22;
    let ya = (cy - BEAM_R).max(by0);
    let yb = (cy + BEAM_R + 1).min(by1);
    let beam_c = BEAM_BLUE.rgb565();
    for y in ya..yb {
        let dy = y - cy;
        let dy2 = dy * dy;
        let reach = isqrt((BEAM_R2 - dy2).max(0));
        let mut run_x = cx - reach;
        let mut run_len = 0i32;
        let mut run_a = 0i32;
        for dx in -reach..=reach {
            let d2 = dx * dx + dy2;
            if d2 < HOLE_R2 || d2 > BEAM_R2 {
                continue;
            }
            let dot = dx * fx + dy * fy;
            if dot > 0 && dot * dot >= 11_000 * d2 {
                let a = if d2 < 850 {
                    460
                } else if d2 < 1300 {
                    370
                } else if d2 < 1850 {
                    280
                } else if d2 < 2500 {
                    200
                } else if d2 < 3250 {
                    130
                } else {
                    70
                };
                let px = cx + dx;
                if run_len > 0 && px == run_x + run_len && a == run_a {
                    run_len += 1;
                } else {
                    if run_len > 0 {
                        sf.blend_run(run_x, y, run_len, beam_c, run_a);
                    }
                    run_x = px;
                    run_len = 1;
                    run_a = a;
                }
            }
        }
        if run_len > 0 {
            sf.blend_run(run_x, y, run_len, beam_c, run_a);
        }
    }

    if cy + 29 < by0 || cy - 27 >= by1 {
        return;
    }
    blend_shadow_disc(sf, cx, cy + 3, 24, 520, by0, by1);
    disc_band(sf, cx, cy, 22, WHITE, by0, by1);

    let rot_h = |px: i32, py: i32| -> (i32, i32) {
        let rx = (px * 2 * c + py * 2 * s) / Q14 as i32;
        let ry = (-px * 2 * s + py * 2 * c) / Q14 as i32;
        (cx * 2 + rx, cy * 2 - ry)
    };
    let arrow = [rot_h(0, 14), rot_h(10, -9), rot_h(0, -4), rot_h(-10, -9)];
    poly_half_band(sf, &arrow, WHITE.rgb565(), by0, by1, |_| PUCK_BLUE.rgb565());
}

/// Bold miniature turn arrow for the compact "Then" follow-up badge.
fn draw_mini_arrow(sf: &mut impl AlphaSurface, m: u8, cx: i32, cy: i32, fg: Rgb, by0: i32, by1: i32) {
    match m {
        2 | 3 | 4 | 8 => {
            draw_seg_fast(sf, (cx + 3, cy + 6), (cx + 3, cy - 2), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx + 3, cy - 2), (cx - 5, cy - 2), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx - 6, cy - 2), (cx - 2, cy - 6), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx - 6, cy - 2), (cx - 2, cy + 2), 3, fg, by0, by1);
        }
        5 | 6 | 7 | 9 => {
            draw_seg_fast(sf, (cx - 3, cy + 6), (cx - 3, cy - 2), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx - 3, cy - 2), (cx + 5, cy - 2), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx + 6, cy - 2), (cx + 2, cy - 6), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx + 6, cy - 2), (cx + 2, cy + 2), 3, fg, by0, by1);
        }
        10 => {
            draw_seg_fast(sf, (cx + 3, cy + 6), (cx + 3, cy - 4), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx + 3, cy - 4), (cx - 3, cy - 4), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx - 3, cy - 4), (cx - 3, cy + 5), 3, fg, by0, by1);
        }
        11 => ring_band(sf, cx, cy, 4, 7, fg, by0, by1),
        _ => {
            draw_seg_fast(sf, (cx, cy + 6), (cx, cy - 4), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx, cy - 6), (cx - 4, cy - 1), 3, fg, by0, by1);
            draw_seg_fast(sf, (cx, cy - 6), (cx + 4, cy - 1), 3, fg, by0, by1);
        }
    }
}

/// Crisp circular 4-color Maps pin emblem for the launcher screen matching `icon.svg`.
fn draw_logo_mark(sf: &mut impl AlphaSurface, cx: i32, cy: i32, by0: i32, by1: i32) {
    disc_band(sf, cx, cy, 42, Rgb(228, 234, 242), by0, by1);
    disc_band(sf, cx, cy, 40, WHITE, by0, by1);
    let r = 18;
    let py = cy - 5;
    let tip = cy + 26;
    let tri = [((cx - r + 2) * 2, (py + 7) * 2), ((cx + r - 2) * 2, (py + 7) * 2), (cx * 2, tip * 2)];
    poly_half_band(sf, &tri, WHITE.rgb565(), by0, by1, |_| NAV_GREEN.rgb565());
    let r2 = r * r;
    let dy0 = (-r).max(by0 - py);
    let dy1 = r.min(by1 - 1 - py);
    for dy in dy0..=dy1 {
        let hw = isqrt((r2 - dy * dy).max(0));
        for dx in -hw..=hw {
            let col = if dy > 6 || (dy > 0 && dx * 3 > dy + 14) {
                NAV_GREEN
            } else if dy < -2 && dx < 4 {
                DEST_RED
            } else if dx < 0 {
                PIN_AMBER
            } else {
                PUCK_BLUE
            };
            sf.rect(cx + dx, py + dy, 1, 1, col.rgb565());
        }
    }
    disc_band(sf, cx, py, 8, WHITE, by0, by1);
    let arrow = [(cx * 2, (py - 6) * 2), ((cx + 5) * 2, (py + 5) * 2), (cx * 2, (py + 2) * 2), ((cx - 5) * 2, (py + 5) * 2)];
    poly_half_band(sf, &arrow, WHITE.rgb565(), by0, by1, |_| PUCK_BLUE.rgb565());
}

/// House / briefcase icon inside the Home and Work buttons.
fn draw_shortcut_icon(sf: &mut impl Surface, is_home: bool, ix: i32, cy: i32, fill: Rgb, by0: i32, by1: i32) {
    let f = fill.rgb565();
    let w = WHITE.rgb565();
    if is_home {
        let pts = [(ix, cy - 13), (ix + 14, cy - 1), (ix + 10, cy - 1), (ix + 10, cy + 12), (ix - 10, cy + 12), (ix - 10, cy - 1), (ix - 14, cy - 1)];
        let hp = pts.map(|(x, y)| (x * 2, y * 2));
        poly_half_band(sf, &hp, f, by0, by1, |_| w);
        sf.rect(ix - 3, cy + 4, 6, 8, f);
    } else {
        rrect(sf, ix - 13, cy - 6, 26, 18, 3, WHITE, fill);
        rrect(sf, ix - 6, cy - 12, 12, 7, 2, WHITE, fill);
        sf.rect(ix - 3, cy - 9, 6, 3, f);
        sf.rect(ix - 13, cy + 1, 26, 2, f);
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

/// Draws haloed road/label text using baked `M`, falling back to built-in `cmf_wp2_ui::text` (0 B cost!).
#[allow(clippy::too_many_arguments)]
fn draw_road_halo(sf: &mut impl Surface, f: &Font, cx: i32, y: i32, s: &str, max_w: i32, fg: Rgb, by0: i32, by1: i32) {
    if f.covers(s) {
        f.centre_halo(sf, cx, y, s, max_w, 2, fg.rgb565(), HALO_DARK.rgb565(), by0, by1);
    } else {
        let cells = (max_w / CHAR).max(1) as usize;
        let n = cmf_wp2_ui::text::chars(s).min(cells);
        cmf_wp2_ui::text::fitted(sf, cx - n as i32 * CHAR / 2, y - f.cap, s, n, fg.rgb565());
    }
}

/// Material dark circular compass FAB with soft shadow and rotating red/white needle, band-clipped.
fn draw_compass(sf: &mut impl AlphaSurface, cx: i32, cy: i32, course: u16, heading_up: bool, by0: i32, by1: i32) {
    const R: i32 = 26;
    blend_shadow_disc(sf, cx, cy + 3, R + 2, 460, by0, by1);
    let edge = if heading_up { FAB_EDGE } else { ROUTE_CORE };
    disc_band(sf, cx, cy, R, edge, by0, by1);
    disc_band(sf, cx, cy, R - 2, FAB_BG, by0, by1);

    let a = if heading_up { 0u16.wrapping_sub(course) } else { 0u16 };
    let (sa, ca) = (sin(a) as i32, cos(a) as i32);
    let rot_h = |px: i32, py: i32| -> (i32, i32) {
        let rx = (px * 2 * ca + py * 2 * sa) / Q14 as i32;
        let ry = (-px * 2 * sa + py * 2 * ca) / Q14 as i32;
        (cx * 2 + rx, cy * 2 - ry)
    };
    let n_tri = [rot_h(0, 16), rot_h(-5, 0), rot_h(5, 0)];
    let s_tri = [rot_h(0, -16), rot_h(-5, 0), rot_h(5, 0)];
    poly_half_band(sf, &n_tri, FAB_BG.rgb565(), by0, by1, |_| DEST_RED.rgb565());
    poly_half_band(sf, &s_tri, FAB_BG.rgb565(), by0, by1, |_| TXT_MAIN.rgb565());
    disc_band(sf, cx, cy, 2, FAB_BG, by0, by1);
}

/// Big VelaNav-style speed limit sign with soft drop shadow, band-clipped.
fn draw_speed_limit(sf: &mut impl AlphaSurface, cx: i32, cy: i32, limit: u8, by0: i32, by1: i32) {
    if limit == 0 {
        return;
    }
    blend_shadow_disc(sf, cx, cy + 3, 31, 460, by0, by1);
    disc_band(sf, cx, cy, 29, LIMIT_RED, by0, by1);
    disc_band(sf, cx, cy, 22, WHITE, by0, by1);
    let mut b = Buf::new();
    let _ = write!(b, "{}", limit);
    let s = b.as_str();
    let f = if limit < 100 { &L } else { &M };
    f.draw(sf, cx - f.width(s) / 2, cy + f.cap / 2, s, LIMIT_INK.rgb565(), WHITE.rgb565());
}

/// Minimal zoom pips + tiny scale caption tucked under the compass FAB.
fn draw_zoom_indicator(sf: &mut impl AlphaSurface, cx: i32, cy: i32, mpp: i32, zoom: u8, by0: i32, by1: i32) {
    if by0 <= cy + 5 && by1 >= cy - 5 {
        let active = zoom.min(5) as i32;
        let sx = cx - 25;
        for i in 0..6 {
            let px = sx + i * 10;
            let (rad, col) = if i == active { (4, ROUTE_CORE) } else { (2, FAB_EDGE) };
            disc_band(sf, px, cy, rad, col, by0, by1);
        }
    }
    if by0 < cy + 34 && by1 > cy + 4 {
        let mut b = Buf::new();
        let _ = write!(b, "{}m", mpp * 40);
        M.centre_halo(sf, cx, cy + 28, b.as_str(), 72, 2, TXT_MUTED.rgb565(), HALO_DARK.rgb565(), by0, by1);
    }
}

/// Ultra-fast zero-trig band-clipped bottom bezel progress arc (±45° around 6 o'clock).
fn draw_progress_arc(sf: &mut impl AlphaSurface, permille: i32, by0: i32, by1: i32) {
    let ya = (C + 148).max(by0);
    let yb = (C + ARC_R1 + 2).min(by1);
    if yb <= ya {
        return;
    }
    let p = permille.clamp(0, 1000);
    // Split ray angle from left (-45°) to right (+45°): tan(theta) = sin(theta)/cos(theta) * 1024
    let theta = (0x4000u32 + ARC_HALF - (2 * ARC_HALF * p as u32 / 1000)) as u16;
    let cut_cos = cos(theta) as i32;
    let cut_sin = sin(theta) as i32; // > 0 across entire bottom arc
    let (r0_2, r1_2) = (ARC_R0 * ARC_R0, ARC_R1 * ARC_R1 + ARC_R1);
    let mint = ETA_MINT.rgb565();
    let track = TRACK_BAR.rgb565();

    for y in ya..yb {
        let dy = y - C;
        let dy2 = dy * dy;
        let xo = isqrt((r1_2 - dy2).max(0)).min(dy);
        if xo <= 0 {
            continue;
        }
        let xi = if dy2 < r0_2 { isqrt((r0_2 - dy2).max(0)) } else { 0 };
        // On the bottom arc, pixels strictly left of ray `(cut_cos, cut_sin)` are filled.
        let cut_dx = if p == 0 {
            i32::MIN
        } else if p >= 1000 {
            i32::MAX
        } else {
            ((dy as i64 * cut_cos as i64) / cut_sin.max(1) as i64) as i32
        };

        // Emit left arc span [-xo, -xi] and right span [xi, xo], split cleanly at cut_dx
        fn emit_span(sf: &mut impl Surface, y: i32, a: i32, b: i32, cut_dx: i32, mint: u16, track: u16) {
            if b < a {
                return;
            }
            if cut_dx >= b {
                sf.rect(C + a, y, b - a + 1, 1, mint);
            } else if cut_dx < a {
                sf.rect(C + a, y, b - a + 1, 1, track);
            } else {
                sf.rect(C + a, y, cut_dx - a + 1, 1, mint);
                sf.rect(C + cut_dx + 1, y, b - cut_dx, 1, track);
            }
        }
        if xi == 0 {
            emit_span(sf, y, -xo, xo, cut_dx, mint, track);
        } else {
            emit_span(sf, y, -xo, -xi, cut_dx, mint, track);
            emit_span(sf, y, xi, xo, cut_dx, mint, track);
        }
    }

    // Rounded end caps at ±45°
    let rm = (ARC_R0 + ARC_R1) / 2;
    let d = (rm * 11585) >> 14; // rm * sin(45°)
    let cap_r = (ARC_R1 - ARC_R0) / 2;
    disc_band(sf, C - d, C + d, cap_r, if p > 0 { ETA_MINT } else { TRACK_BAR }, by0, by1);
    disc_band(sf, C + d, C + d, cap_r, if p >= 1000 { ETA_MINT } else { TRACK_BAR }, by0, by1);
}

/// Background color for pre-clearing each offscreen `Strip` in SRAM.
pub fn bg_for(m: &Model, live: bool) -> Rgb {
    if live && m.has_state && m.state.active() && !m.state.arrived() {
        BG_MAP
    } else {
        BG_IDLE
    }
}

/// Status feedback shown under the Home / Work pills on the ready screen.
#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum IdleNote {
    None,
    StartingHome,
    StartingWork,
    OpenPhone,
    NotSet,
    Failed,
    OnPhone,
}

/// Draws the clean Google Maps–style dark launcher screen within band `[by0, by1)`.
pub fn draw_idle_band(sf: &mut impl AlphaSurface, m: &Model, live: bool, note: IdleNote, by0: i32, by1: i32) {
    if by0 < 164 && by1 > 74 {
        draw_logo_mark(sf, C, 118, by0, by1);
    }
    if by0 < 220 && by1 > 170 {
        let title = "PulseMap";
        L.draw(sf, C - L.width(title) / 2, 206, title, TXT_MAIN.rgb565(), BG_IDLE.rgb565());
    }
    if live {
        if by0 < 248 && by1 > 218 {
            M.centre(sf, C, 238, "Ready for route", 300, TXT_MUTED.rgb565(), BG_IDLE.rgb565());
        }
        if by0 < IDLE_BTN_Y + IDLE_BTN_H + 2 && by1 > IDLE_BTN_Y - 2 {
            let home_set = !m.has_places || m.places & crate::map::P_HOME != 0;
            let work_set = !m.has_places || m.places & crate::map::P_WORK != 0;
            let (h_fill, h_edge) = if !home_set {
                (Rgb(48, 56, 68), FAB_EDGE)
            } else if note == IdleNote::StartingHome {
                (PUCK_BLUE, WHITE)
            } else {
                (PUCK_BLUE, Rgb(94, 162, 255))
            };
            let (w_fill, w_edge) = if !work_set {
                (Rgb(48, 56, 68), FAB_EDGE)
            } else if note == IdleNote::StartingWork {
                (NAV_GREEN, WHITE)
            } else {
                (NAV_GREEN, ETA_MINT)
            };

            pill_aa(sf, HOME_BTN_X, IDLE_BTN_Y, IDLE_BTN_W, IDLE_BTN_H, 34, h_fill, h_edge, BG_IDLE);
            let h_lbl = "Home";
            let hw = 28 + 10 + L.width(h_lbl);
            let hx = HOME_BTN_X + (IDLE_BTN_W - hw) / 2;
            draw_shortcut_icon(sf, true, hx + 14, IDLE_BTN_Y + IDLE_BTN_H / 2, h_fill, by0, by1);
            L.draw(sf, hx + 38, IDLE_BTN_Y + IDLE_BTN_H / 2 + L.cap / 2, h_lbl, WHITE.rgb565(), h_fill.rgb565());

            pill_aa(sf, WORK_BTN_X, IDLE_BTN_Y, IDLE_BTN_W, IDLE_BTN_H, 34, w_fill, w_edge, BG_IDLE);
            let w_lbl = "Work";
            let ww = 28 + 10 + L.width(w_lbl);
            let wx = WORK_BTN_X + (IDLE_BTN_W - ww) / 2;
            draw_shortcut_icon(sf, false, wx + 14, IDLE_BTN_Y + IDLE_BTN_H / 2, w_fill, by0, by1);
            L.draw(sf, wx + 38, IDLE_BTN_Y + IDLE_BTN_H / 2 + L.cap / 2, w_lbl, WHITE.rgb565(), w_fill.rgb565());
        }
        if by0 < 380 && by1 > 346 {
            let (msg, col) = match note {
                IdleNote::None => ("Start nav in Vela", TXT_MUTED),
                IdleNote::StartingHome => ("Starting Home…", ETA_MINT),
                IdleNote::StartingWork => ("Starting Work…", ETA_MINT),
                IdleNote::OpenPhone => ("Open Vela on phone", PIN_AMBER),
                IdleNote::NotSet => ("Set in phone app", PIN_AMBER),
                IdleNote::Failed => ("Could not start", DEST_RED),
                IdleNote::OnPhone => ("Tap alert on phone", ROUTE_CORE),
            };
            M.centre(sf, C, 370, msg, 300, col.rgb565(), BG_IDLE.rgb565());
        }
    } else {
        let cw = 356;
        let ch = 98;
        let cx0 = C - cw / 2;
        let cy0 = 248;
        if by0 < cy0 + ch + 2 && by1 > cy0 - 2 {
            pill_aa(sf, cx0, cy0, cw, ch, 28, BG_SHEET, SHEET_EDGE, BG_IDLE);
            disc_band(sf, cx0 + 28, cy0 + 34, 9, Rgb(24, 58, 108), by0, by1);
            disc_band(sf, cx0 + 28, cy0 + 34, 4, ROUTE_CORE, by0, by1);
            L.draw(sf, cx0 + 48, cy0 + 42, "Waiting for Vela", TXT_MAIN.rgb565(), BG_SHEET.rgb565());
            M.draw(sf, cx0 + 48, cy0 + 74, "Open Vela on phone", TXT_MUTED.rgb565(), BG_SHEET.rgb565());
        }
    }
}

/// Draws the arrived screen with seamless red teardrop pin inside band `[by0, by1)`.
fn draw_arrived_band(sf: &mut impl AlphaSurface, m: &Model, by0: i32, by1: i32) {
    if by0 < 232 && by1 > 88 {
        ring_band(sf, C, 158, 66, 68, Rgb(86, 36, 34), by0, by1);
        disc_band(sf, C, 158, 54, Rgb(62, 26, 26), by0, by1);
        draw_dest_pin(sf, C, 194, Rgb(62, 26, 26), 20, by0, by1);
    }
    if by0 < 284 && by1 > 236 {
        let title = "Arrived";
        L.draw(sf, C - L.width(title) / 2, 274, title, TXT_MAIN.rgb565(), BG_IDLE.rgb565());
    }
    if by0 < 328 && by1 > 286 {
        let road = m.road_str();
        let sub = if !road.is_empty() { road } else { "Destination reached" };
        let (x0, x1) = geom::chord(290, 324, 22);
        if M.covers(sub) {
            M.centre(sf, C, 314, sub, x1 - x0, TXT_MUTED.rgb565(), BG_IDLE.rgb565());
        } else {
            let cells = ((x1 - x0) / CHAR).max(1) as usize;
            let n = cmf_wp2_ui::text::chars(sub).min(cells);
            cmf_wp2_ui::text::fitted(sf, C - n as i32 * CHAR / 2, 298, sub, n, TXT_MUTED.rgb565());
        }
    }
    if by0 < 404 && by1 > 340 {
        pill_aa(sf, C - 86, 344, 172, 56, 28, NAV_GREEN, ETA_MINT, BG_IDLE);
        L.centre(sf, C, 382, "Done", 140, WHITE.rgb565(), NAV_GREEN.rgb565());
    }
}

/// Draws the full-screen VelaNav-layout navigation UI in Google Maps Night Mode style.
/// Caller must invoke `prepare_frame(m, cache)` once per frame before iterating strips.
pub fn draw_nav_band(sf: &mut impl AlphaSurface, m: &Model, cache: &ScreenCache, by0: i32, by1: i32) {
    let s = &m.state;
    if s.arrived() {
        draw_arrived_band(sf, m, by0, by1);
        return;
    }

    let mpp = cache.mpp;
    let puck_y = cache.puck_y;

    // 1. Nearby streets with per-line Y-bounds culling and band-clipped fast capsules
    let road_w = if mpp <= 2 { 10 } else if mpp <= 5 { 7 } else { 4 };
    let draw_casing = mpp <= 5;
    for pass in (if draw_casing { 0 } else { 1 })..2 {
        let (thick, col) = if pass == 0 { (road_w + 3, ROAD_CASE) } else { (road_w, ROAD_FILL) };
        let pad = thick / 2 + 2;
        for li in 0..m.road_line_count.min(ROAD_LINES_MAX) {
            let (mn_y, mx_y) = cache.road_y[li];
            if mx_y as i32 + pad < by0 || mn_y as i32 - pad >= by1 {
                continue;
            }
            let rl = m.road_lines[li];
            let start = rl.start as usize;
            let end = (start + rl.len as usize).min(cache.road_pts_len);
            for pi in start..end.saturating_sub(1) {
                let p0 = cache.road_xy[pi];
                let p1 = cache.road_xy[pi + 1];
                let a = (p0.0 as i32, p0.1 as i32);
                let b = (p1.0 as i32, p1.1 as i32);
                if (a.0 - b.0).abs() + (a.1 - b.1).abs() < 2 {
                    continue;
                }
                draw_seg_fast(sf, a, b, thick, col, by0, by1);
            }
        }
    }

    // 2. Active route polyline with 16-segment chunk Y-bounds culling
    let rlen = cache.route_len;
    if rlen >= 2 {
        let prog = (s.progress as usize).min(rlen - 1);
        let n_chunks = (rlen - 1).div_ceil(ROUTE_CHUNK).min(ROUTE_CHUNKS);
        if prog > 0 {
            for ci in 0..n_chunks {
                let cs = ci * ROUTE_CHUNK;
                if cs >= prog {
                    break;
                }
                let (mn_y, mx_y) = cache.route_chunk_y[ci];
                if (mx_y as i32) + 7 < by0 || (mn_y as i32) - 7 >= by1 {
                    continue;
                }
                let ce = (cs + ROUTE_CHUNK).min(prog);
                for i in cs..ce {
                    let a = (cache.route_xy[i].0 as i32, cache.route_xy[i].1 as i32);
                    let b = (cache.route_xy[i + 1].0 as i32, cache.route_xy[i + 1].1 as i32);
                    if (a.0 - b.0).abs() + (a.1 - b.1).abs() < 2 {
                        continue;
                    }
                    draw_seg_fast(sf, a, b, 9, ROUTE_PASSED, by0, by1);
                }
            }
        }

        let from = prog.saturating_sub(1);
        let start_chunk = from / ROUTE_CHUNK;
        for pass in 0..2 {
            let (thick, col) = if pass == 0 { (18, ROUTE_CASE) } else { (11, ROUTE_CORE) };
            let pad = thick / 2 + 2;
            for ci in start_chunk..n_chunks {
                let (mn_y, mx_y) = cache.route_chunk_y[ci];
                if (mx_y as i32) + pad < by0 || (mn_y as i32) - pad >= by1 {
                    continue;
                }
                let cs = (ci * ROUTE_CHUNK).max(from);
                let ce = (ci * ROUTE_CHUNK + ROUTE_CHUNK).min(rlen - 1);
                for i in cs..ce {
                    let a = (cache.route_xy[i].0 as i32, cache.route_xy[i].1 as i32);
                    let b = (cache.route_xy[i + 1].0 as i32, cache.route_xy[i + 1].1 as i32);
                    if (a.0 - b.0).abs() + (a.1 - b.1).abs() < 2 {
                        continue;
                    }
                    draw_seg_fast(sf, a, b, thick, col, by0, by1);
                }
            }
        }

        for ci in (prog / ROUTE_CHUNK)..n_chunks {
            let (mn_y, mx_y) = cache.route_chunk_y[ci];
            if (mx_y as i32) + 10 < by0 || (mn_y as i32) - 10 >= by1 {
                continue;
            }
            let cs = (ci * ROUTE_CHUNK).max(prog);
            let ce = (ci * ROUTE_CHUNK + ROUTE_CHUNK).min(rlen - 1);
            for i in cs..ce {
                let a = (cache.route_xy[i].0 as i32, cache.route_xy[i].1 as i32);
                let b = (cache.route_xy[i + 1].0 as i32, cache.route_xy[i + 1].1 as i32);
                draw_route_chevrons(sf, a, b, by0, by1);
            }
        }

        if cache.has_end {
            let ep = cache.end_xy;
            if ep.1 > 92 && ep.1 < 330 && ep.1 + 9 >= by0 && ep.1 - 38 < by1 {
                blend_shadow_disc(sf, ep.0, ep.1 + 1, 8, 420, by0, by1);
                draw_dest_pin(sf, ep.0, ep.1, BG_MAP, 12, by0, by1);
            }
        }
    }

    // 3. Signature white circular navigation puck + fast blue heading beam
    if puck_y + 68 >= by0 && puck_y - 68 < by1 {
        draw_puck(sf, C, puck_y, s.course, m.heading_up, by0, by1);
    }

    // 4. Floating side controls (compass + zoom pips left, big VelaNav speed limit sign right)
    if by0 < 262 && by1 > 196 {
        draw_compass(sf, 50, 226, s.course, m.heading_up, by0, by1);
    }
    draw_zoom_indicator(sf, 50, 268, mpp, m.zoom, by0, by1);
    if by0 < 276 && by1 > 202 {
        draw_speed_limit(sf, SIZE - 52, 236, s.limit, by0, by1);
    }

    // 5. Floating VelaNav-style TOP HUD (ETA · remaining dist + road name, clear of status bar y=4..26)
    if by0 < 78 && by1 > 34 {
        let eta = format_eta(s.remaining_s as u32);
        let (rnum, runit) = format_dist(s.remaining_10m as u32 * 10, s.imperial());
        let mut rem_full = Buf::new();
        let _ = write!(rem_full, "{} {}", rnum.as_str(), runit.as_str());
        let sep = " · ";
        let w = L.width(eta.as_str()) + M.width(sep) + M.width(rem_full.as_str());
        let mut x = C - w / 2;
        let ty = 66;
        x = L.draw_halo(sf, x, ty, eta.as_str(), 2, ETA_MINT.rgb565(), HALO_DARK.rgb565(), by0, by1);
        x = M.draw_halo(sf, x, ty, sep, 2, TXT_MUTED.rgb565(), HALO_DARK.rgb565(), by0, by1);
        M.draw_halo(sf, x, ty, rem_full.as_str(), 2, TXT_MAIN.rgb565(), HALO_DARK.rgb565(), by0, by1);
    }
    if by0 < 110 && by1 > 74 {
        let road = m.road_str();
        let sub = if s.maneuver == 12 {
            "Rerouting…"
        } else if !road.is_empty() {
            road
        } else {
            maneuver_label(s.maneuver)
        };
        let (x0, x1) = geom::chord(78, 106, 18);
        draw_road_halo(sf, &M, C, 98, sub, x1 - x0, TXT_MAIN, by0, by1);
    }

    // 5b. Compact floating "Then [arrow]" pill when Vela sends a real immediate follow-up turn
    let (badge_bg, badge_dark) = if s.maneuver == 12 {
        (NAV_RED, NAV_RED_DARK)
    } else if s.dist_m < 100 {
        (NAV_AMBER, NAV_AMBER_DARK)
    } else {
        (NAV_GREEN, NAV_GREEN_DARK)
    };
    let show_then = s.maneuver != 12 && s.after != 0 && s.after != 13 && s.after_m > 0 && s.after_m <= 300;
    if show_then && by0 < 142 && by1 > 108 {
        let tw = 104;
        let th = 28;
        let tx0 = C - tw / 2;
        pill_aa(sf, tx0, 110, tw, th, 14, badge_dark, badge_bg, BG_MAP);
        M.draw(sf, tx0 + 16, 130, "Then", NAV_GREEN_SUB.rgb565(), badge_dark.rgb565());
        draw_mini_arrow(sf, s.after, tx0 + 82, 124, WHITE, by0, by1);
    }

    // 6. Hero VelaNav-scale BOTTOM TURN DISPLAY (Google Maps emerald/amber/red circle badge + 74 px dist)
    if by0 < 406 && by1 > 316 {
        let ty = 384;
        if s.maneuver == 12 {
            let r = 30;
            let total_w = r * 2 + 14 + L.width("Off route");
            let x0 = C - total_w / 2;
            let bcx = x0 + r;
            let bcy = 358;
            blend_shadow_disc(sf, bcx, bcy + 3, r + 3, 520, by0, by1);
            disc_band(sf, bcx, bcy, r + 2, HALO_DARK, by0, by1);
            disc_band(sf, bcx, bcy, r, badge_bg, by0, by1);
            draw_maneuver(sf, s.maneuver, bcx, bcy, WHITE.rgb565(), badge_bg.rgb565(), by0, by1);
            L.draw_halo(sf, x0 + r * 2 + 14, 368, "Off route", 2, WHITE.rgb565(), HALO_DARK.rgb565(), by0, by1);
        } else {
            let (dnum, dunit) = format_dist(s.dist_m as u32, s.imperial());
            let r = 35;
            let (gap, ugap) = (14, 7);
            let total_w = r * 2 + gap + XL.width(dnum.as_str()) + ugap + L.width(dunit.as_str());
            let x0 = C - total_w / 2;
            let bcx = x0 + r;
            let bcy = ty - XL.cap / 2;
            blend_shadow_disc(sf, bcx, bcy + 3, r + 3, 520, by0, by1);
            disc_band(sf, bcx, bcy, r + 2, HALO_DARK, by0, by1);
            disc_band(sf, bcx, bcy, r, badge_bg, by0, by1);
            draw_maneuver(sf, s.maneuver, bcx, bcy, WHITE.rgb565(), badge_bg.rgb565(), by0, by1);
            let after = XL.draw_halo(sf, x0 + r * 2 + gap, ty, dnum.as_str(), 3, WHITE.rgb565(), HALO_DARK.rgb565(), by0, by1);
            L.draw_halo(sf, after + ugap, ty, dunit.as_str(), 2, NAV_GREEN_SUB.rgb565(), HALO_DARK.rgb565(), by0, by1);
        }
    }

    // 7. Ultra-fast mint-green VelaNav-style bottom bezel progress arc
    draw_progress_arc(sf, m.progress_permille(), by0, by1);
}

/// Renders one horizontal band `[by0, by1)` of the active screen into a `Strip`.
pub fn draw_band(sf: &mut impl AlphaSurface, m: &Model, cache: &ScreenCache, live: bool, note: IdleNote, by0: i32, by1: i32) {
    if live && m.has_state && m.state.active() {
        draw_nav_band(sf, m, cache, by0, by1);
    } else {
        draw_idle_band(sf, m, live, note, by0, by1);
    }
}

/// Top-level full-frame draw entry used by host tests and preview renders.
#[cfg(test)]
#[allow(dead_code)]
pub fn draw(sf: &mut impl AlphaSurface, m: &Model, live: bool, note: IdleNote) {
    let mut cache = ScreenCache::new();
    prepare_frame(m, &mut cache);
    sf.rect(0, 0, SIZE, SIZE, bg_for(m, live).rgb565());
    draw_band(sf, m, &cache, live, note, 0, SIZE);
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
        m.state.remaining_10m = 210; // 2.1 km
        m.state.remaining_s = 540;   // 9 min
        m.state.limit = limit;
        m.state.x = 0;
        m.state.y = 0;
        m.state.course = 4096;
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
        for (name, m, live, note) in [
            ("nav_heading", sample_nav_model(true, 6, 152, 50, false, 3, 120), true, IdleNote::None),
            ("nav_north", sample_nav_model(false, 3, 85, 40, false, 0, 0), true, IdleNote::None),
            ("nav_offroute", sample_nav_model(true, 12, 0, 50, false, 0, 0), true, IdleNote::None),
            ("nav_arrived", sample_nav_model(true, 13, 0, 0, true, 0, 0), true, IdleNote::None),
            ("idle_ready", Model::new(), true, IdleNote::StartingHome),
            ("idle_waiting", Model::new(), false, IdleNote::None),
        ] {
            let mut full = std::vec![0u16; (SIZE * SIZE) as usize];
            draw(&mut Fb::new(&mut full), &m, live, note);

            let mut cache = ScreenCache::new();
            prepare_frame(&m, &mut cache);
            let mut banded = std::vec![0u16; (SIZE * SIZE) as usize];
            let mut strip_px = std::vec![0u16; (SIZE as usize) * STRIP_H];
            let bg = bg_for(&m, live);
            let mut y0 = 0i32;
            while y0 < SIZE {
                let h = (SIZE - y0).min(STRIP_H as i32);
                {
                    let mut st = Strip::new(y0, h, &mut strip_px, bg);
                    draw_band(&mut st, &m, &cache, live, note, y0, y0 + h);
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
        let cases: [(&str, Model, bool, IdleNote); 6] = [
            ("v6_heading", sample_nav_model(true, 6, 152, 50, false, 3, 120), true, IdleNote::None),
            ("v6_north", sample_nav_model(false, 3, 85, 40, false, 0, 0), true, IdleNote::None),
            ("v6_offroute", sample_nav_model(true, 12, 0, 50, false, 0, 0), true, IdleNote::None),
            ("v6_arrived", sample_nav_model(true, 13, 0, 0, true, 0, 0), true, IdleNote::None),
            ("v6_ready", Model::new(), true, IdleNote::StartingHome),
            ("v6_waiting", Model::new(), false, IdleNote::None),
        ];
        for (name, m, live, note) in cases {
            let mut px = std::vec![0u16; (SIZE * SIZE) as usize];
            {
                let mut fb = Fb::new(&mut px);
                draw(&mut fb, &m, live, note);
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
