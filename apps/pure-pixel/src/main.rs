//! pixel-overlap: Pixel-style 2x2 overlapping digital watch face (`app_features!(FACE)`)
//! with crisp 8x-supersampled outlined Always-On Display (instant tear-free switch),
//! long-press palette switcher with tap-to-confirm checkmark pill, and live layered
//! animated Google Weather (`set-4`) icons at left-middle powered by FMC Companion RPC.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code, unused_imports))]

mod digits;
mod weather;
mod weather_icons;

#[cfg(wp2_sim)]
use cmf_wp2_app::CROWN;
use cmf_wp2_app::{Api, BUTTON, Event, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP, Time};
use cmf_wp2_ui::{ONE, Rgb, SIZE};
use digits::paint_digit;
use face_kit::{AOD, Row, paint, paint_box};
use weather::{SAVE_LEN, WeatherClient, WeatherData, decode_state, encode_state, paint_temp};
use weather_icons::{WeatherIcon, paint_weather_icon};

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(run);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(face_kit::FACE, cmf_wp2_app::MODEL_WP2);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();

/// Host tests only.
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

const fn hex(c: u32) -> Rgb {
    Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

const BLACK: Rgb = Rgb(0, 0, 0);

/// Four-slot digit colors: [hour_tens, hour_ones, min_tens, min_ones].
struct Palette {
    colors: [Rgb; 4],
    accent: Rgb,
}

/// Palette 0 matches the original `pixel_overlap_3f260drl3w.bin` warm taupe colors verbatim.
static PALETTES: [Palette; 6] = [
    // 0: Original Warm Taupe
    Palette {
        colors: [hex(0xD5C2B4), hex(0xAC9D94), hex(0xF6EEE6), hex(0xA4958B)],
        accent: hex(0xD5C2B4),
    },
    // 1: Material Sage
    Palette {
        colors: [hex(0xB8D8BA), hex(0x88AA8C), hex(0xE8F5E9), hex(0x7E9F83)],
        accent: hex(0xB8D8BA),
    },
    // 2: Material Ocean
    Palette {
        colors: [hex(0xA8CCF0), hex(0x789EC4), hex(0xE3F2FD), hex(0x7096BC)],
        accent: hex(0xA8CCF0),
    },
    // 3: Material Coral
    Palette {
        colors: [hex(0xF2B8AA), hex(0xC48A7C), hex(0xFDEAE5), hex(0xBC8274)],
        accent: hex(0xF2B8AA),
    },
    // 4: Material Lavender
    Palette {
        colors: [hex(0xD2C0F5), hex(0xA08EC4), hex(0xF1EAFF), hex(0x9886BC)],
        accent: hex(0xD2C0F5),
    },
    // 5: Pure Monochrome
    Palette {
        colors: [hex(0xCCCCCC), hex(0x999999), hex(0xFFFFFF), hex(0x8C8C8C)],
        accent: hex(0xCCCCCC),
    },
];

// Exact Pixel Overlap 2x2 coordinates from pixel_overlap_3f260drl3w.bin
const H1_POS: (i32, i32) = (198, 52);  // z=0 (behind hour tens)
const H0_POS: (i32, i32) = (79, 52);   // z=1
const M0_POS: (i32, i32) = (79, 213);  // z=2
const M1_POS: (i32, i32) = (209, 213); // z=3 (topmost)

// Tight bounding boxes for fast, tear-free single-frame switches
const CLOCK_BOX: (i32, i32, i32, i32) = (78, 50, 392, 408);
const WEATHER_X: i32 = 16;
const WEATHER_Y: i32 = 195;
const TEMP_CX: i32 = 40;
const TEMP_Y: i32 = 250;
const WEATHER_BOX: (i32, i32, i32, i32) = (10, 188, 72, 268);
const EDIT_BOX: (i32, i32, i32, i32) = (140, 396, 326, 464);

// Interaction & animation timing
const HOLD_MS: u32 = 1_500;
const EDIT_MS: u32 = 8_000;
const ANIM_FRAME_MS: u32 = 100; // 10 FPS smooth weather icon animation

#[derive(Clone, Copy)]
struct Scene {
    t: Time,
    palette: u8,
    ambient: bool,
    edit: bool,
    weather: WeatherData,
    icon_override: Option<WeatherIcon>,
    phase: u16,
}

impl Scene {
    fn paint_digits_row(&self, r: &mut Row) {
        let p = &PALETTES[usize::from(self.palette)];
        let h = self.t.hour % 24;
        let m = self.t.minute % 60;
        let fill = if self.ambient { 0 } else { ONE };
        paint_digit(r, h % 10, H1_POS.0, H1_POS.1, p.colors[1], fill);
        paint_digit(r, h / 10, H0_POS.0, H0_POS.1, p.colors[0], fill);
        paint_digit(r, m / 10, M0_POS.0, M0_POS.1, p.colors[2], fill);
        paint_digit(r, m % 10, M1_POS.0, M1_POS.1, p.colors[3], fill);
    }

    fn paint_weather_row(&self, r: &mut Row) {
        if self.ambient {
            return;
        }
        let icon = self.icon_override.unwrap_or_else(|| self.weather.icon(self.t.hour));
        paint_weather_icon(r, icon, WEATHER_X, WEATHER_Y, self.phase);
        if self.weather.valid || self.icon_override.is_some() {
            let p = &PALETTES[usize::from(self.palette)];
            let temp = if self.weather.valid { self.weather.temp_c() } else { 28 };
            paint_temp(r, TEMP_CX, TEMP_Y, temp, p.accent);
        }
    }

    /// Palette edit UI at bottom: 6 palette dots (y=412) + rounded checkmark confirm pill (y=424..456).
    fn paint_edit_ui(&self, r: &mut Row) {
        if !self.edit {
            return;
        }
        let n = PALETTES.len() as i32;
        let step = 18;
        let x0 = SIZE / 2 - (n - 1) * step / 2;
        for i in 0..PALETTES.len() {
            let cx = x0 + (i as i32) * step;
            let active = i == usize::from(self.palette);
            let rad = if active { 16 * 5 } else { 16 * 3 };
            let col = if active { PALETTES[i].colors[2] } else { PALETTES[i].colors[1] };
            r.disc(16 * cx, 16 * 405, rad, col, ONE);
        }
        // Large, easy-to-tap confirm pill with bold checkmark
        let pill_col = PALETTES[usize::from(self.palette)].colors[2];
        r.round(173, 416, 120, 44, 22, pill_col);
        r.stroke(16 * 218, 16 * 438, 16 * 229, 16 * 448, 76, BLACK, ONE);
        r.stroke(16 * 229, 16 * 448, 16 * 249, 16 * 428, 76, BLACK, ONE);
    }

    fn paint_full(&self, api: &Api) {
        paint(api, 0, SIZE, BLACK, |r| {
            self.paint_digits_row(r);
            self.paint_weather_row(r);
            self.paint_edit_ui(r);
        });
        api.show();
    }

    fn paint_fast(&self, api: &Api, clear_edit: bool) {
        paint_box(api, WEATHER_BOX, BLACK, |r| {
            self.paint_weather_row(r);
        });
        paint_box(api, CLOCK_BOX, BLACK, |r| {
            self.paint_digits_row(r);
        });
        if self.edit || clear_edit {
            paint_box(api, EDIT_BOX, BLACK, |r| {
                self.paint_edit_ui(r);
            });
        }
        api.show();
    }

    fn paint_weather_only(&self, api: &Api) {
        if self.ambient {
            return;
        }
        paint_box(api, WEATHER_BOX, BLACK, |r| {
            self.paint_weather_row(r);
        });
        api.show();
    }
}

fn buzz(api: &Api, ms: u32) {
    api.vibrate(400, 180);
    api.event(ms);
    api.vibrate(0, 180);
}

fn run(api: &'static Api) -> i32 {
    api.status_bar(false);
    api.touch_moves(true);

    let mut save_buf = [0u8; SAVE_LEN];
    let n = api.load(&mut save_buf);
    let (mut palette, cached_weather) = if n > 0 {
        decode_state(&save_buf[..n as usize], PALETTES.len())
    } else {
        (0, WeatherData::EMPTY)
    };

    let mut wc = WeatherClient::new();
    wc.data = cached_weather;
    wc.ask_now(api.now());

    let (mut ambient, mut paused) = (false, false);
    let mut down: Option<((i32, i32), u32)> = None;
    let mut edit: Option<u32> = None;
    let mut last_hm: (u8, u8) = (255, 255);
    let mut full_clear = true;
    let mut dirty = true;
    let mut clear_edit = false;
    let mut msg_buf = [0u8; MSG_MAX];

    #[cfg(wp2_sim)]
    let mut sim_slot: usize = 2;

    loop {
        let now_ms = api.now();
        let t = api.time().unwrap_or_default();

        if !paused && !ambient {
            while let Some(req) = wc.poll(now_ms) {
                if api.send(&req) == -11 {
                    break;
                }
            }
        }

        let phase = ((now_ms / 16).wrapping_mul(230) & 0xFFFF) as u16;

        #[cfg(wp2_sim)]
        let icon_override = if sim_slot < WeatherIcon::COUNT {
            Some(WeatherIcon::from_index(sim_slot))
        } else {
            None
        };
        #[cfg(not(wp2_sim))]
        let icon_override: Option<WeatherIcon> = None;

        if !paused {
            let hm = (t.hour, t.minute);
            if hm != last_hm {
                dirty = true;
                last_hm = hm;
            }

            let scene = Scene {
                t,
                palette,
                ambient,
                edit: edit.is_some(),
                weather: wc.data,
                icon_override,
                phase,
            };

            if full_clear {
                scene.paint_full(api);
                full_clear = false;
                dirty = false;
                clear_edit = false;
            } else if dirty {
                scene.paint_fast(api, clear_edit);
                dirty = false;
                clear_edit = false;
            } else if !ambient {
                scene.paint_weather_only(api);
            }
        }

        let now_t = api.time().unwrap_or_default();
        let rest_sec = 1000 - u32::from(now_t.millis).min(999);
        let to_next_min = (59 - u32::from(now_t.second).min(59)) * 1000 + rest_sec;

        let mut wait = match (paused, ambient) {
            (true, _) => u32::MAX,
            (_, true) if now_t.minute == t.minute => to_next_min,
            (_, true) => 0,
            (_, false) => ANIM_FRAME_MS.min(wc.wait(api.now())),
        };

        let left = |since: u32, ms: u32| ms.saturating_sub(api.now().wrapping_sub(since));
        if let Some((_, at)) = down {
            wait = wait.min(left(at, HOLD_MS));
        }
        if let Some(at) = edit {
            wait = wait.min(left(at, EDIT_MS));
        }

        let e = api.event(wait);

        if down.is_some_and(|(_, at)| left(at, HOLD_MS) == 0)
            && !matches!(e, Some(Event { kind: TOUCH_UP | TOUCH_MOVE, .. }))
        {
            (down, edit, dirty) = (None, Some(api.now()), true);
            buzz(api, 25);
        }

        let mut done = edit.is_some_and(|at| left(at, EDIT_MS) == 0);
        let mut confirmed_tap = false;
        let mut save_needed = false;

        if let Some(e) = e {
            let (x, y) = (i32::from(e.x), i32::from(e.y));
            match e.kind {
                BUTTON if edit.is_none() => return 0,
                BUTTON => done = true,
                #[cfg(wp2_sim)]
                CROWN => {
                    let total = WeatherIcon::COUNT + 1;
                    if e.delta > 0 {
                        sim_slot = (sim_slot + 1) % total;
                    } else if e.delta < 0 {
                        sim_slot = (sim_slot + total - 1) % total;
                    }
                    ambient = sim_slot == WeatherIcon::COUNT;
                    dirty = true;
                }
                TOUCH_DOWN if edit.is_some() => {
                    // Tap large bottom checkmark pill -> confirm & save; tap anywhere above -> cycle palette
                    if y >= 394 && (130..=336).contains(&x) {
                        done = true;
                        confirmed_tap = true;
                    } else {
                        palette = (palette + 1) % PALETTES.len() as u8;
                        edit = Some(api.now());
                        dirty = true;
                    }
                }
                // Only start a 1.5s hold inside the central zone so edge swipes never trigger edit mode
                TOUCH_DOWN if (70..=396).contains(&x) && (70..=396).contains(&y) => {
                    down = Some(((x, y), api.now()));
                }
                TOUCH_DOWN => {}
                TOUCH_MOVE if down.is_some_and(|((x0, y0), _)| (x - x0).abs() + (y - y0).abs() > 14) => {
                    down = None;
                }
                TOUCH_UP => down = None,
                AOD => {
                    ambient = e.delta != 0;
                    down = None;
                    done = true;
                    dirty = true;
                    if !ambient {
                        api.status_bar(false);
                    }
                }
                PAUSE => {
                    paused = true;
                    down = None;
                    done = true;
                }
                RESUME => {
                    paused = false;
                    full_clear = true;
                    dirty = true;
                    api.status_bar(false);
                    wc.ask_now(api.now());
                }
                MESSAGE => {
                    let cur_hour = api.time().map_or(12, |tm| tm.hour);
                    while let Some(m) = api.recv(&mut msg_buf) {
                        if wc.take(m, api.now(), cur_hour) {
                            save_needed = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if done && edit.take().is_some() {
            dirty = true;
            clear_edit = true;
            save_needed = true;
            if confirmed_tap {
                buzz(api, 18);
            }
        }
        if save_needed {
            let encoded = encode_state(palette, &wc.data);
            api.save(&encoded);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_maps_day_night_and_very_hot() {
        let hot_day = WeatherData { temp_deci: 380, wmo_code: 0, night: false, valid: true };
        assert_eq!(hot_day.icon(14), WeatherIcon::VeryHot);

        let warm_day = WeatherData { temp_deci: 280, wmo_code: 0, night: false, valid: true };
        assert_eq!(warm_day.icon(14), WeatherIcon::ClearDay);

        let clear_night = WeatherData { temp_deci: 360, wmo_code: 0, night: true, valid: true };
        assert_eq!(clear_night.icon(22), WeatherIcon::ClearNight);

        let storm_night = WeatherData { temp_deci: 220, wmo_code: 95, night: true, valid: true };
        assert_eq!(storm_night.icon(23), WeatherIcon::IsolatedScatteredThunderstormsNight);

        let snow_day = WeatherData { temp_deci: -20, wmo_code: 73, night: false, valid: true };
        assert_eq!(snow_day.icon(10), WeatherIcon::ScatteredSnowShowersDay);
    }

    #[test]
    fn state_round_trip_preserves_palette_and_weather() {
        let w = WeatherData { temp_deci: 285, wmo_code: 61, night: true, valid: true };
        let enc = encode_state(3, &w);
        let (p, dec) = decode_state(&enc, PALETTES.len());
        assert_eq!(p, 3);
        assert_eq!(dec, w);
        assert_eq!(dec.temp_c(), 29);
    }

    #[test]
    fn digit_and_weather_tables_are_well_formed() {
        for g in &digits::GLYPHS {
            let end_row = usize::from(g.rows) + usize::from(g.h);
            assert!(end_row < digits::ROWS.len());
            assert!(usize::from(digits::ROWS[end_row]) <= digits::RUNS.len());
        }
        for ic in &weather_icons::LAYERS {
            let end_row = usize::from(ic.rows) + usize::from(ic.h);
            assert!(end_row < weather_icons::ROWS.len());
            assert!(usize::from(weather_icons::ROWS[end_row]) <= weather_icons::RUNS.len());
        }
    }
}
