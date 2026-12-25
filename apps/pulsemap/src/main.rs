#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod map;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::map::{
        action_packet, maneuver_label, sin_cos_256, Effect, Model, ASK, P_HOME, P_WORK,
    };
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use core::fmt::Write;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const ASK_MS: u32 = 3000;
    const STALE_MS: u32 = 6000;

    const BG_DARK: u16 = 0x0842;
    const ROAD_MINOR: u16 = 0x2126;
    const ROAD_MAJOR: u16 = 0x422A;
    const ROUTE_BLUE: u16 = 0x35FF;
    const ROUTE_PASSED: u16 = 0x528A;
    const GREEN_PILL: u16 = 0x0B88;
    const AMBER_PILL: u16 = 0xC360;
    const BLUE_PILL: u16 = 0x1A5F;
    const PILL_DARK: u16 = 0x18E5;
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
            // Rotate world vector by -course so heading points straight up (-Y on screen)
            (
                (dx_m * cos_c - dy_m * sin_c) / 256,
                (dx_m * sin_c + dy_m * cos_c) / 256,
            )
        } else {
            (dx_m, dy_m)
        };
        let sx = cx as i32 + rx / m_per_px;
        let sy = cy as i32 - ry / m_per_px;
        (sx.clamp(-600, 1000) as i16, sy.clamp(-600, 1000) as i16)
    }

    fn draw_seg(api: &Api, x0: i16, y0: i16, x1: i16, y1: i16, thick: u16, color: u16) {
        let w = api.width as i16;
        let h = api.height as i16;
        if (x0 < 0 && x1 < 0) || (x0 >= w && x1 >= w) || (y0 < 0 && y1 < 0) || (y0 >= h && y1 >= h) {
            return;
        }
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let steps = (dx.max(dy) / (thick.max(2) as i16)).clamp(1, 24);
        let half = (thick / 2) as i16;
        for i in 0..=steps {
            let x = x0 + ((x1 - x0) as i32 * i as i32 / steps as i32) as i16;
            let y = y0 + ((y1 - y0) as i32 * i as i32 / steps as i32) as i16;
            if x >= -half && x < w && y >= -half && y < h {
                api.rect(x - half, y - half, thick, thick, color);
            }
        }
    }

    fn draw_idle(api: &Api, m: &Model, live: bool) {
        let w = api.width;
        let h = api.height;
        let cx = (w / 2) as i16;
        let cy = (h / 2) as i16;

        api.rect(0, 0, w, h, BG_DARK);
        api.text(cx - 56, cy - 82, "PulseMap", ROUTE_BLUE);
        if live {
            api.text(cx - 88, cy - 42, "Ready for route", WHITE);
            if m.place_flags & P_HOME != 0 {
                api.rect(cx - 104, cy + 4, 96, 46, GREEN_PILL);
                api.text(cx - 82, cy + 16, "Home", WHITE);
            }
            if m.place_flags & P_WORK != 0 {
                api.rect(cx + 8, cy + 4, 96, 46, BLUE_PILL);
                api.text(cx + 32, cy + 16, "Work", WHITE);
            }
            api.text(cx - 102, cy + 78, "Start nav in Vela", GREY);
        } else {
            api.text(cx - 96, cy - 16, "Waiting for Vela", WHITE);
            api.text(cx - 96, cy + 16, "Open Vela on phone", GREY);
        }
        api.show();
    }

    fn draw_nav(api: &Api, m: &Model) {
        let w = api.width;
        let h = api.height;
        let cx = (w / 2) as i16;
        let cy = (h / 2) as i16;
        let s = &m.state;
        let mpp = m.metres_per_px();
        let (sin_c, cos_c) = sin_cos_256(s.course);

        api.rect(0, 0, w, h, BG_DARK);

        // Nearby streets from G/H/J (rotated in Heading-Up mode)
        for li in 0..m.road_line_count {
            let line = m.road_lines[li];
            let color = if line.major { ROAD_MAJOR } else { ROAD_MINOR };
            let thick = if line.major { 4 } else { 2 };
            let start = line.start as usize;
            let end = start + line.len as usize;
            for pi in start..end.saturating_sub(1) {
                let p0 = m.road_pts[pi];
                let p1 = m.road_pts[pi + 1];
                let (x0, y0) = project(
                    m.roads_ox + p0.x as i32 - s.x,
                    m.roads_oy + p0.y as i32 - s.y,
                    mpp,
                    sin_c,
                    cos_c,
                    m.heading_up,
                    cx,
                    cy,
                );
                let (x1, y1) = project(
                    m.roads_ox + p1.x as i32 - s.x,
                    m.roads_oy + p1.y as i32 - s.y,
                    mpp,
                    sin_c,
                    cos_c,
                    m.heading_up,
                    cx,
                    cy,
                );
                draw_seg(api, x0, y0, x1, y1, thick, color);
            }
        }

        // Route polyline from B/R/E
        let scale = m.route_scale.max(1) as i32;
        let prog = (s.progress as usize).min(m.route_len);
        for i in 0..m.route_len.saturating_sub(1) {
            let a = m.route[i];
            let b = m.route[i + 1];
            let (x0, y0) = project(
                a.x as i32 * scale - s.x,
                a.y as i32 * scale - s.y,
                mpp,
                sin_c,
                cos_c,
                m.heading_up,
                cx,
                cy,
            );
            let (x1, y1) = project(
                b.x as i32 * scale - s.x,
                b.y as i32 * scale - s.y,
                mpp,
                sin_c,
                cos_c,
                m.heading_up,
                cx,
                cy,
            );
            let col = if i + 1 < prog { ROUTE_PASSED } else { ROUTE_BLUE };
            draw_seg(api, x0, y0, x1, y1, 6, col);
        }

        // Position puck (with heading tip in North-Up mode)
        api.rect(cx - 11, cy - 11, 22, 22, WHITE);
        api.rect(cx - 7, cy - 7, 14, 14, ROUTE_BLUE);
        let (hx, hy) = project(0, mpp * 18, mpp, sin_c, cos_c, m.heading_up, cx, cy);
        if m.heading_up {
            api.rect(cx - 4, cy - 22, 8, 8, WHITE);
        } else {
            api.rect(hx - 4, hy - 4, 8, 8, WHITE);
        }

        // Top Galaxy Watch-style turn banner
        let banner_col = if s.arrived() {
            BLUE_PILL
        } else if s.dist_m < 100 && s.maneuver != 13 {
            AMBER_PILL
        } else {
            GREEN_PILL
        };
        api.rect(cx - 122, 38, 244, 62, banner_col);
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
        api.text(cx - 52, 46, dline.as_str(), WHITE);
        let road = m.road_str();
        let sub = if !road.is_empty() {
            if road.len() > 22 { &road[..22] } else { road }
        } else {
            maneuver_label(s.maneuver)
        };
        api.text(cx - 96, 72, sub, WHITE);

        // Right orientation toggle pill (H = Heading-Up, N = North-Up)
        api.rect((w - 64) as i16, cy - 22, 42, 44, PILL_DARK);
        api.text((w - 49) as i16, cy - 10, if m.heading_up { "H" } else { "N" }, ROUTE_BLUE);

        // Bottom ETA pill
        api.rect(cx - 114, (h - 94) as i16, 228, 46, PILL_DARK);
        let mut eta = Line::new();
        let min = (s.remaining_s + 59) / 60;
        let rem_m = s.remaining_10m as u32 * 10;
        if s.imperial() {
            let tenths_mi = (rem_m * 62) / 10000;
            let _ = write!(eta, "{}m  {}.{}mi", min, tenths_mi / 10, tenths_mi % 10);
        } else {
            let _ = write!(eta, "{}m  {}.{}km", min, rem_m / 1000, (rem_m % 1000) / 100);
        }
        api.text(cx - 82, (h - 80) as i16, eta.as_str(), WHITE);

        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut m = Model::new();
        let mut heard: Option<u32> = None;
        let mut asked: Option<u32> = None;
        let mut live = false;
        let mut want = true;
        let mut buf = [0u8; MSG_MAX];

        draw_idle(api, &m, false);

        loop {
            let now = api.now();
            if live {
                if let Some(h) = heard {
                    if now.wrapping_sub(h) > STALE_MS {
                        live = false;
                        m.reset_seq();
                        asked = None;
                        want = true;
                        draw_idle(api, &m, false);
                    }
                }
            }
            if want && asked.map_or(true, |a| now.wrapping_sub(a) >= ASK_MS) {
                let _ = api.send(&ASK);
                asked = Some(now);
            }

            let Some(ev) = api.event(400) else {
                let mut dirty = false;
                while let Some(msg) = api.recv(&mut buf) {
                    match m.apply(msg) {
                        Effect::Ignored => continue,
                        Effect::Changed => dirty = true,
                        Effect::Resync => {
                            dirty = true;
                            asked = None;
                        }
                    }
                    heard = Some(api.now());
                    live = true;
                    want = !m.synced;
                }
                if dirty {
                    if m.has_state && m.state.active() {
                        draw_nav(api, &m);
                    } else {
                        draw_idle(api, &m, live);
                    }
                }
                continue;
            };

            let mut dirty = false;
            match ev.kind {
                BUTTON => return 0,
                CROWN if ev.delta != 0 => {
                    m.adjust_zoom(-ev.delta.signum() as i32);
                    dirty = true;
                }
                TOUCH_DOWN => {
                    if m.has_state && m.state.active() {
                        m.heading_up = !m.heading_up;
                        dirty = true;
                    } else if live {
                        let cx = (api.width / 2) as i16;
                        if ev.x < cx && (m.place_flags & P_HOME != 0) {
                            let _ = api.send(&action_packet(P_HOME));
                        } else if ev.x >= cx && (m.place_flags & P_WORK != 0) {
                            let _ = api.send(&action_packet(P_WORK));
                        }
                    }
                }
                PAUSE => {}
                RESUME => {
                    m.reset_seq();
                    asked = None;
                    want = true;
                    dirty = true;
                }
                _ => {}
            }

            while let Some(msg) = api.recv(&mut buf) {
                match m.apply(msg) {
                    Effect::Ignored => continue,
                    Effect::Changed => dirty = true,
                    Effect::Resync => {
                        dirty = true;
                        asked = None;
                    }
                }
                heard = Some(api.now());
                live = true;
                want = !m.synced;
            }

            if dirty {
                if m.has_state && m.state.active() {
                    draw_nav(api, &m);
                } else {
                    draw_idle(api, &m, live);
                }
            }
        }
    }
}
