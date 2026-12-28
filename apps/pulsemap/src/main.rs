#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod map;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::map::{
        maneuver_label, sin_cos_256, Effect, Model, ASK, HOME_CMD, WORK_CMD,
    };
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use core::fmt::Write;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    // Model is ~8.5 KiB (512-pt route + 480-pt roads + build buffers): MUST stay off the 8 KiB watch stack!
    static mut MODEL: Model = Model::new();
    static mut BUF: [u8; MSG_MAX] = [0u8; MSG_MAX];

    const ASK_MS: u32 = 3000;
    const STALE_MS: u32 = 6000;

    // Galaxy Watch AMOLED Google Maps-inspired RGB565 palette
    const BG_MAP: u16 = 0x10A4;        // deep slate navy (#101420)
    const RING_DIM: u16 = 0x1927;      // subtle range ring
    const ROAD_CASING: u16 = 0x2168;   // dark outer street casing
    const ROAD_FILL: u16 = 0x52CE;     // crisp visible street grey (#525973)
    const ROUTE_CASE: u16 = 0x024D;    // deep sky outer route casing
    const ROUTE_CORE: u16 = 0x3DFD;    // bright cyan-blue route core
    const ROUTE_PASSED: u16 = 0x5B2E;  // muted blue-grey travelled path
    const PUCK_HALO: u16 = 0x1292;     // translucent-look blue halo
    const PUCK_BLUE: u16 = 0x1C7F;     // vivid navigation blue
    const GREEN_BG: u16 = 0x0B88;      // Galaxy Watch nav green
    const GREEN_LIGHT: u16 = 0x14CB;   // icon badge inside turn pill
    const GREEN_TEXT: u16 = 0x4FE9;    // bright green ETA minutes
    const AMBER_BG: u16 = 0xC360;
    const AMBER_LIGHT: u16 = 0xDA41;
    const BLUE_BG: u16 = 0x1A5F;
    const BLUE_LIGHT: u16 = 0x2B9F;
    const PILL_BG: u16 = 0x18E6;       // floating glass pill background
    const PILL_EDGE: u16 = 0x39E9;     // crisp 1px pill border
    const WHITE: u16 = 0xFFFF;
    const GREY: u16 = 0x9CD3;

    struct Line {
        buf: [u8; 40],
        len: usize,
    }
    impl Line {
        fn new() -> Self {
            Self { buf: [0; 40], len: 0 }
        }
        fn as_str(&self) -> &str {
            core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
        }
    }
    impl Write for Line {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let n = s.len().min(self.buf.len() - self.len);
            self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
            self.len += n;
            Ok(())
        }
    }

    // Fast integer square root for rounded corners and circles
    fn isqrt(n: i32) -> i32 {
        if n <= 0 {
            return 0;
        }
        let mut x = n;
        let mut y = (x + 1) / 2;
        while y < x {
            x = y;
            y = (x + n / x) / 2;
        }
        x
    }

    // Smooth filled rounded rectangle using horizontal scanlines
    fn fill_rrect(api: &Api, x: i16, y: i16, w: u16, h: u16, r: u16, color: u16) {
        let r = r.min(w / 2).min(h / 2) as i32;
        let wi = w as i32;
        let hi = h as i32;
        if r <= 0 {
            api.rect(x, y, w, h, color);
            return;
        }
        // Center body
        api.rect(x, y + r as i16, w, (hi - 2 * r) as u16, color);
        // Rounded top and bottom caps
        for dy in 0..r {
            let off = r - dy;
            let span = isqrt(r * r - off * off);
            let inset = r - span;
            let lw = (wi - 2 * inset).max(0) as u16;
            if lw > 0 {
                api.rect(x + inset as i16, y + dy as i16, lw, 1, color);
                api.rect(x + inset as i16, y + (hi - 1 - dy) as i16, lw, 1, color);
            }
        }
    }

    // Rounded pill with subtle 1px border highlight
    fn fill_pill(api: &Api, x: i16, y: i16, w: u16, h: u16, r: u16, bg: u16, edge: u16) {
        fill_rrect(api, x, y, w, h, r, edge);
        if w > 2 && h > 2 {
            fill_rrect(api, x + 1, y + 1, w - 2, h - 2, r.saturating_sub(1), bg);
        }
    }

    // Smooth filled circle
    fn fill_circle(api: &Api, cx: i16, cy: i16, r: i16, color: u16) {
        let ri = r as i32;
        for dy in -ri..=ri {
            let dx = isqrt(ri * ri - dy * dy);
            if dx > 0 {
                api.rect(cx - dx as i16, cy + dy as i16, (dx * 2) as u16, 1, color);
            }
        }
    }

    // Thin circular ring (dotted/clean radar feel)
    fn draw_ring(api: &Api, cx: i16, cy: i16, r: i32, color: u16) {
        let mut x = r;
        let mut y = 0i32;
        let mut err = 1 - x;
        while x >= y {
            let pts = [
                (cx + x as i16, cy + y as i16),
                (cx + y as i16, cy + x as i16),
                (cx - y as i16, cy + x as i16),
                (cx - x as i16, cy + y as i16),
                (cx - x as i16, cy - y as i16),
                (cx - y as i16, cy - x as i16),
                (cx + y as i16, cy - x as i16),
                (cx + x as i16, cy - y as i16),
            ];
            for (px, py) in pts {
                if px >= 0 && px < api.width as i16 && py >= 0 && py < api.height as i16 {
                    api.rect(px, py, 1, 1, color);
                }
            }
            y += 1;
            if err < 0 {
                err += 2 * y + 1;
            } else {
                x -= 1;
                err += 2 * (y - x) + 1;
            }
        }
    }

    // Solid line segment with rounded joint caps
    fn draw_seg(api: &Api, x0: i16, y0: i16, x1: i16, y1: i16, thick: u16, color: u16) {
        let w = api.width as i16;
        let h = api.height as i16;
        if w <= 0 || h <= 0 {
            return;
        }
        if (x0 < -16 && x1 < -16)
            || (x0 >= w + 16 && x1 >= w + 16)
            || (y0 < -16 && y1 < -16)
            || (y0 >= h + 16 && y1 >= h + 16)
        {
            return;
        }
        let step_px = if thick >= 6 { 2 } else { 1 };
        let dx = (x1 - x0).saturating_abs();
        let dy = (y1 - y0).saturating_abs();
        let steps = (dx.max(dy) / step_px).clamp(1, 240) as i32;
        let half = (thick / 2) as i16;
        for i in 0..=steps {
            let x = x0 + ((x1 - x0) as i32 * i / steps) as i16;
            let y = y0 + ((y1 - y0) as i32 * i / steps) as i16;
            if x >= -half && x < w + half && y >= -half && y < h + half {
                api.rect(x - half, y - half, thick, thick, color);
            }
        }
        if thick >= 6 {
            fill_circle(api, x0, y0, half, color);
            fill_circle(api, x1, y1, half, color);
        }
    }

    // Crisp vector turn arrow icon inside the green top banner
    fn draw_maneuver_icon(api: &Api, cx: i16, cy: i16, m: u8, color: u16) {
        match m {
            // Left / Slight left / Sharp left
            2 | 3 | 4 | 8 => {
                api.rect(cx + 2, cy - 2, 4, 14, color);
                api.rect(cx - 8, cy - 4, 14, 4, color);
                draw_seg(api, cx - 10, cy - 2, cx - 3, cy - 9, 3, color);
                draw_seg(api, cx - 10, cy - 2, cx - 3, cy + 5, 3, color);
            }
            // Right / Slight right / Sharp right
            5 | 6 | 7 | 9 => {
                api.rect(cx - 6, cy - 2, 4, 14, color);
                api.rect(cx - 6, cy - 4, 14, 4, color);
                draw_seg(api, cx + 10, cy - 2, cx + 3, cy - 9, 3, color);
                draw_seg(api, cx + 10, cy - 2, cx + 3, cy + 5, 3, color);
            }
            // U-Turn
            10 => {
                api.rect(cx + 4, cy - 6, 4, 18, color);
                api.rect(cx - 6, cy - 8, 14, 4, color);
                api.rect(cx - 6, cy - 6, 4, 12, color);
                draw_seg(api, cx - 4, cy + 8, cx - 10, cy + 2, 3, color);
                draw_seg(api, cx - 4, cy + 8, cx + 2, cy + 2, 3, color);
            }
            // Roundabout
            11 => {
                draw_ring(api, cx, cy, 8, color);
                draw_ring(api, cx, cy, 7, color);
                api.rect(cx - 2, cy - 13, 4, 6, color);
                api.rect(cx - 2, cy + 7, 4, 6, color);
            }
            // Arrived pin
            13 => {
                fill_circle(api, cx, cy - 3, 7, color);
                fill_circle(api, cx, cy - 3, 3, BLUE_LIGHT);
                draw_seg(api, cx - 4, cy + 2, cx, cy + 11, 3, color);
                draw_seg(api, cx + 4, cy + 2, cx, cy + 11, 3, color);
            }
            // Straight / default
            _ => {
                api.rect(cx - 2, cy - 8, 4, 20, color);
                draw_seg(api, cx, cy - 10, cx - 7, cy - 2, 3, color);
                draw_seg(api, cx, cy - 10, cx + 7, cy - 2, 3, color);
            }
        }
    }

    // Sleek Galaxy Watch navigation puck: halo + white-bordered blue directional triangle
    fn draw_puck(api: &Api, cx: i16, cy: i16, sin_c: i32, cos_c: i32, heading_up: bool) {
        // Soft circular radar halo
        fill_circle(api, cx, cy, 20, PUCK_HALO);
        draw_ring(api, cx, cy, 20, ROUTE_CASE);

        // Rotate arrow points by +course in North-Up, or straight up in Heading-Up
        let (s, c) = if heading_up { (0i32, 256i32) } else { (sin_c, cos_c) };
        let rot = |px: i32, py: i32| -> (i16, i16) {
            let rx = (px * c + py * s) / 256;
            let ry = (-px * s + py * c) / 256;
            (cx + rx as i16, cy - ry as i16)
        };
        let tip = rot(0, 14);
        let left = rot(-10, -10);
        let notch = rot(0, -4);
        let right = rot(10, -10);

        // White crisp outline
        draw_seg(api, tip.0, tip.1, left.0, left.1, 5, WHITE);
        draw_seg(api, tip.0, tip.1, right.0, right.1, 5, WHITE);
        draw_seg(api, left.0, left.1, notch.0, notch.1, 5, WHITE);
        draw_seg(api, right.0, right.1, notch.0, notch.1, 5, WHITE);
        // Vivid blue fill
        draw_seg(api, tip.0, tip.1, left.0, left.1, 3, PUCK_BLUE);
        draw_seg(api, tip.0, tip.1, right.0, right.1, 3, PUCK_BLUE);
        draw_seg(api, tip.0, tip.1, notch.0, notch.1, 5, PUCK_BLUE);
        fill_circle(api, cx, cy, 4, PUCK_BLUE);
    }

    fn project(
        dx_m: i32,
        dy_m: i32,
        m_per_px: i32,
        sin_c: i32,
        cos_c: i32,
        heading_up: bool,
        cx: i16,
        cy: i16,
    ) -> (i16, i16) {
        let (rx, ry) = if heading_up {
            (
                (dx_m * cos_c - dy_m * sin_c) / 256,
                (dx_m * sin_c + dy_m * cos_c) / 256,
            )
        } else {
            (dx_m, dy_m)
        };
        let mpp = m_per_px.max(1);
        let sx = cx as i32 + rx / mpp;
        let sy = cy as i32 - ry / mpp;
        (sx.clamp(-1200, 1600) as i16, sy.clamp(-1200, 1600) as i16)
    }

    fn draw_idle(api: &Api, live: bool) {
        let w = api.width;
        let h = api.height;
        if w < 160 || h < 160 {
            return;
        }
        let cx = (w / 2) as i16;
        let cy = (h / 2) as i16;

        api.rect(0, 0, w, h, BG_MAP);
        draw_ring(api, cx, cy, 130, RING_DIM);
        draw_ring(api, cx, cy, 78, RING_DIM);

        api.text(cx - 56, cy - 88, "PulseMap", ROUTE_CORE);
        if live {
            api.text(cx - 88, cy - 48, "Ready for route", WHITE);
            fill_pill(api, cx - 108, cy + 4, 100, 48, 24, GREEN_BG, GREEN_LIGHT);
            api.text(cx - 84, cy + 18, "Home", WHITE);
            fill_pill(api, cx + 8, cy + 4, 100, 48, 24, BLUE_BG, BLUE_LIGHT);
            api.text(cx + 34, cy + 18, "Work", WHITE);
            api.text(cx - 102, cy + 82, "Start nav in Vela", GREY);
        } else {
            fill_pill(api, cx - 122, cy - 30, 244, 68, 26, PILL_BG, PILL_EDGE);
            api.text(cx - 94, cy - 16, "Waiting for Vela", WHITE);
            api.text(cx - 94, cy + 10, "Open Vela on phone", GREY);
        }
        api.show();
    }

    fn draw_nav(api: &Api, m: &Model) {
        let w = api.width;
        let h = api.height;
        if w < 160 || h < 160 {
            return;
        }
        let cx = (w / 2) as i16;
        let mid_y = (h / 2) as i16;
        // Forward-bias camera in Heading-Up mode so more of the route ahead is visible
        let puck_y = if m.heading_up { mid_y + 38 } else { mid_y };
        let s = &m.state;
        let mpp = m.metres_per_px();
        let (sin_c, cos_c) = sin_cos_256(s.course);

        api.rect(0, 0, w, h, BG_MAP);

        // Subtle AMOLED concentric distance rings for depth
        draw_ring(api, cx, puck_y, 70, RING_DIM);
        draw_ring(api, cx, puck_y, 140, RING_DIM);

        // Nearby streets from N/G/O (with dark casing + bright street fill)
        let rscale = m.roads_scale.max(1) as i32;
        for pass in 0..2 {
            let (thick, col) = if pass == 0 { (6, ROAD_CASING) } else { (4, ROAD_FILL) };
            for li in 0..m.road_line_count {
                let line = m.road_lines[li];
                let start = line.start as usize;
                let end = start + line.len as usize;
                for pi in start..end.saturating_sub(1) {
                    let p0 = m.road_pts[pi];
                    let p1 = m.road_pts[pi + 1];
                    let (x0, y0) = project(
                        m.roads_ox.wrapping_add(p0.x as i32 * rscale).wrapping_sub(s.x),
                        m.roads_oy.wrapping_add(p0.y as i32 * rscale).wrapping_sub(s.y),
                        mpp,
                        sin_c,
                        cos_c,
                        m.heading_up,
                        cx,
                        puck_y,
                    );
                    let (x1, y1) = project(
                        m.roads_ox.wrapping_add(p1.x as i32 * rscale).wrapping_sub(s.x),
                        m.roads_oy.wrapping_add(p1.y as i32 * rscale).wrapping_sub(s.y),
                        mpp,
                        sin_c,
                        cos_c,
                        m.heading_up,
                        cx,
                        puck_y,
                    );
                    draw_seg(api, x0, y0, x1, y1, thick, col);
                }
            }
        }

        // Dual-layer cased active route polyline (outer deep blue + inner bright cyan)
        let scale = m.route_scale.max(1) as i32;
        let prog = (s.progress as usize).min(m.route_len);
        for pass in 0..2 {
            for i in 0..m.route_len.saturating_sub(1) {
                let a = m.route[i];
                let b = m.route[i + 1];
                let (x0, y0) = project(
                    (a.x as i32 * scale).wrapping_sub(s.x),
                    (a.y as i32 * scale).wrapping_sub(s.y),
                    mpp,
                    sin_c,
                    cos_c,
                    m.heading_up,
                    cx,
                    puck_y,
                );
                let (x1, y1) = project(
                    (b.x as i32 * scale).wrapping_sub(s.x),
                    (b.y as i32 * scale).wrapping_sub(s.y),
                    mpp,
                    sin_c,
                    cos_c,
                    m.heading_up,
                    cx,
                    puck_y,
                );
                let passed = i + 1 < prog;
                let (thick, col) = if pass == 0 {
                    (11, if passed { ROAD_CASING } else { ROUTE_CASE })
                } else {
                    (6, if passed { ROUTE_PASSED } else { ROUTE_CORE })
                };
                draw_seg(api, x0, y0, x1, y1, thick, col);
            }
        }

        // Sleek circular halo + directional navigation chevron puck
        draw_puck(api, cx, puck_y, sin_c, cos_c, m.heading_up);

        // Top Galaxy Watch-style rounded next-turn pill with vector arrow icon
        let (banner_bg, badge_bg) = if s.arrived() {
            (BLUE_BG, BLUE_LIGHT)
        } else if s.dist_m < 100 && s.maneuver != 13 {
            (AMBER_BG, AMBER_LIGHT)
        } else {
            (GREEN_BG, GREEN_LIGHT)
        };
        let bx = cx - 134;
        let by = 34;
        fill_pill(api, bx, by, 268, 68, 30, banner_bg, badge_bg);
        fill_circle(api, bx + 36, by + 34, 24, badge_bg);
        draw_maneuver_icon(api, bx + 36, by + 34, if s.arrived() { 13 } else { s.maneuver }, WHITE);

        let mut dline = Line::new();
        if s.arrived() {
            let _ = write!(dline, "Arrived");
        } else if s.imperial() {
            let ft = (s.dist_m as u32 * 328) / 100;
            let _ = write!(dline, "{} ft", ft);
        } else if s.dist_m >= 1000 {
            let _ = write!(dline, "{}.{} km", s.dist_m / 1000, (s.dist_m % 1000) / 100);
        } else {
            let _ = write!(dline, "{} m", s.dist_m);
        }
        api.text(bx + 70, by + 13, dline.as_str(), WHITE);
        let road = m.road_str();
        let sub = if !road.is_empty() {
            let mut end = road.len().min(16);
            while end > 0 && !road.is_char_boundary(end) {
                end -= 1;
            }
            &road[..end]
        } else {
            maneuver_label(s.maneuver)
        };
        api.text(bx + 70, by + 38, sub, WHITE);

        // Right floating rounded orientation pill (H / N)
        let rx = w.saturating_sub(66) as i16;
        fill_pill(api, rx, mid_y - 22, 44, 44, 22, PILL_BG, PILL_EDGE);
        api.text(rx + 16, mid_y - 9, if m.heading_up { "H" } else { "N" }, ROUTE_CORE);

        // Left floating scale indicator bar
        let scale_m = mpp * 40;
        let mut sline = Line::new();
        let _ = write!(sline, "{}m", scale_m);
        fill_pill(api, 18, mid_y - 20, 62, 40, 20, PILL_BG, PILL_EDGE);
        api.text(28, mid_y - 8, sline.as_str(), GREY);

        // Bottom rounded ETA pill with green minutes + white distance
        let eta_y = h.saturating_sub(92) as i16;
        fill_pill(api, cx - 122, eta_y, 244, 48, 24, PILL_BG, PILL_EDGE);
        let min = (s.remaining_s as u32 + 59) / 60;
        let rem_m = s.remaining_10m as u32 * 10;
        let mut mline = Line::new();
        let _ = write!(mline, "{} min", min);
        api.text(cx - 96, eta_y + 15, mline.as_str(), GREEN_TEXT);
        let mut eline = Line::new();
        if s.imperial() {
            let tenths_mi = (rem_m * 62) / 10000;
            let _ = write!(eline, "{}.{} mi", tenths_mi / 10, tenths_mi % 10);
        } else {
            let _ = write!(eline, "{}.{} km", rem_m / 1000, (rem_m % 1000) / 100);
        }
        api.text(cx + 8, eta_y + 15, eline.as_str(), WHITE);

        api.show();
    }

    fn redraw(api: &Api, m: &Model, live: bool) {
        if live && m.has_state && m.state.active() {
            draw_nav(api, m);
        } else {
            draw_idle(api, live);
        }
    }

    fn main(api: &'static Api) -> i32 {
        // SAFETY: the watch app is single-threaded and these are the only mutable references.
        let m = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };

        let mut heard: Option<u32> = None;
        let mut asked: Option<u32> = None;
        let mut tries = 0u32;
        let mut live = false;
        let mut want = true;
        let mut screen_on = false;

        draw_idle(api, false);

        loop {
            let now = api.now();
            if live {
                if let Some(h) = heard {
                    if now.wrapping_sub(h) > STALE_MS {
                        live = false;
                        m.on_disconnect();
                        asked = None;
                        tries = 0;
                        want = true;
                        draw_idle(api, false);
                    }
                }
            }
            let on = live && m.has_state && m.state.active();
            if on != screen_on {
                screen_on = on;
                api.keep_screen_on(on);
            }
            if want && asked.map_or(true, |a| now.wrapping_sub(a) >= (ASK_MS << tries.min(4)).min(60_000)) {
                let _ = api.send(&ASK);
                asked = Some(now);
                tries = tries.saturating_add(1);
            }

            let mut dirty = false;
            if let Some(ev) = api.event(400) {
                match ev.kind {
                    BUTTON => {
                        api.keep_screen_on(false);
                        return 0;
                    }
                    CROWN if ev.delta != 0 => {
                        m.adjust_zoom(-ev.delta.signum() as i32);
                        if live && m.has_state && m.state.active() {
                            dirty = true;
                        }
                    }
                    TOUCH_DOWN => {
                        if live && m.has_state && m.state.active() {
                            m.heading_up = !m.heading_up;
                            dirty = true;
                        } else if live {
                            let cx = (api.width / 2) as i16;
                            if ev.x < cx {
                                let _ = api.send(&HOME_CMD);
                            } else {
                                let _ = api.send(&WORK_CMD);
                            }
                        }
                    }
                    PAUSE => {
                        screen_on = false;
                        api.keep_screen_on(false);
                    }
                    RESUME => {
                        live = false;
                        m.on_disconnect();
                        asked = None;
                        tries = 0;
                        want = true;
                        dirty = true;
                    }
                    _ => {}
                }
            }

            while let Some(msg) = api.recv(buf) {
                match m.apply(msg) {
                    Effect::Ignored => continue,
                    Effect::Changed => dirty = true,
                    Effect::Resync => {
                        dirty = true;
                        asked = None;
                    }
                }
                heard = Some(api.now());
                tries = 0;
                live = true;
                want = !m.synced;
            }

            if dirty {
                redraw(api, m, live);
            }
        }
    }
}
