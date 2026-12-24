#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod map;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::map::{MapState, View, PRESETS};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};
    use core::fmt::Write;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BLACK: u16 = 0x0000;
    const BG_DARK: u16 = 0x0842;
    const ROAD_DIM: u16 = 0x2126;
    const ROAD_MAIN: u16 = 0x39E9;
    const ROUTE_BLUE: u16 = 0x35FF;
    const GREEN_PILL: u16 = 0x0B88;
    const PILL_DARK: u16 = 0x18E5;
    const WHITE: u16 = 0xFFFF;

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

    fn draw_map(api: &Api, state: &MapState) {
        let w = api.width;
        let h = api.height;
        let cx = (w / 2) as i16;
        let cy = (h / 2) as i16;
        let preset = state.preset();
        let grid_step = (18 + (state.zoom.saturating_sub(12) as i16) * 10).max(20);

        api.rect(0, 0, w, h, BG_DARK);

        let mut gx = cx % grid_step;
        while gx < w as i16 {
            api.rect(gx, 0, 2, h, ROAD_DIM);
            gx += grid_step;
        }
        let mut gy = cy % grid_step;
        while gy < h as i16 {
            api.rect(0, gy, w, 2, ROAD_DIM);
            gy += grid_step;
        }

        api.rect(cx - 52, 0, 6, h, ROAD_MAIN);
        api.rect(0, cy + 44, w, 6, ROAD_MAIN);

        api.rect(cx - 4, 92, 8, (cy - 92) as u16, ROUTE_BLUE);
        api.rect(cx - 4, cy, 8, 92, 0x634C);

        api.rect(cx - 12, cy - 12, 24, 24, WHITE);
        api.rect(cx - 8, cy - 8, 16, 16, ROUTE_BLUE);

        let banner_x = cx - 118;
        api.rect(banner_x, 42, 236, 62, GREEN_PILL);
        let mut top_line = Line::new();
        let rem_turn = preset.dist_m.saturating_sub((state.step_progress as u16) * 2);
        let _ = write!(top_line, "{} m", rem_turn);
        api.text(cx - 48, 50, top_line.as_str(), WHITE);
        api.text(cx - 84, 76, preset.next_turn, WHITE);

        api.rect((w - 64) as i16, cy - 22, 42, 44, PILL_DARK);
        api.text((w - 50) as i16, cy - 10, if state.heading_up { "H" } else { "N" }, ROUTE_BLUE);

        api.rect(22, cy - 22, 42, 44, PILL_DARK);
        let mut zline = Line::new();
        let _ = write!(zline, "Z{}", state.zoom);
        api.text(30, cy - 10, zline.as_str(), WHITE);

        api.rect(cx - 110, (h - 94) as i16, 220, 46, PILL_DARK);
        let mut eta = Line::new();
        let _ = write!(eta, "{}m  {}.{}km", preset.eta_min, preset.rem_tenths_km / 10, preset.rem_tenths_km % 10);
        api.text(cx - 72, (h - 80) as i16, eta.as_str(), WHITE);

        api.show();
    }

    fn draw_menu(api: &Api, state: &MapState) {
        let w = api.width;
        let h = api.height;
        let cx = (w / 2) as i16;

        api.rect(0, 0, w, h, BLACK);
        api.text(cx - 56, 52, "PulseMap", ROUTE_BLUE);

        for (i, preset) in PRESETS.iter().enumerate() {
            let y = 104 + (i as i16) * 58;
            let bg = if i == state.route_idx { GREEN_PILL } else { PILL_DARK };
            api.rect(cx - 112, y, 224, 46, bg);
            api.text(cx - 88, y + 12, preset.name, WHITE);
        }

        api.rect(cx - 72, (h - 88) as i16, 144, 42, ROUTE_BLUE);
        api.text(cx - 38, (h - 76) as i16, "Back", BLACK);
        api.show();
    }

    fn draw(api: &Api, state: &MapState) {
        match state.view {
            View::Map => draw_map(api, state),
            View::Menu => draw_menu(api, state),
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut state = MapState::default();
        let mut last_tick = api.now();
        draw(api, &state);

        loop {
            let Some(event) = api.event(500) else {
                if api.now().wrapping_sub(last_tick) >= 1000 {
                    last_tick = api.now();
                    state.tick();
                    if state.view == View::Map {
                        draw(api, &state);
                    }
                }
                continue;
            };

            match event.kind {
                BUTTON => {
                    if state.view == View::Menu {
                        state.view = View::Map;
                    } else {
                        return 0;
                    }
                }
                CROWN if event.delta != 0 => {
                    if state.view == View::Map {
                        state.adjust_zoom(event.delta.signum() as i32);
                    } else {
                        state.next_route();
                    }
                }
                TOUCH_DOWN => match state.view {
                    View::Map => {
                        if event.y >= (api.height as i16 - 104) {
                            state.view = View::Menu;
                        } else if event.x >= (api.width as i16 - 80) {
                            state.toggle_heading();
                        } else {
                            state.next_route();
                        }
                    }
                    View::Menu => {
                        if event.y >= (api.height as i16 - 96) {
                            state.view = View::Map;
                        } else if event.y >= 104 && event.y < 104 + 4 * 58 {
                            state.route_idx = ((event.y - 104) / 58) as usize;
                            state.step_progress = 0;
                            state.view = View::Map;
                        }
                    }
                },
                PAUSE | RESUME => {}
                _ => continue,
            }
            draw(api, &state);
        }
    }
}
