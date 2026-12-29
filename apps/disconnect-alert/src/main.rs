//! Disconnect Alert: toggles the Watch Pro 2 stub's phone-disconnect vibration & notification alert
//! (stub 31+, marker file `d_on`), updates the app widget, and lets the user preview the buzz.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::screen;
    use cmf_look::{self as look, Batch, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET, cmf_wp2_app::MODEL_WP2);

    const FLAG_FILE: &str = "d_on";

    fn is_enabled(api: &Api) -> bool {
        let mut buf = [0u8; 4];
        api.file_read(FLAG_FILE, 0, &mut buf) >= 0
    }

    fn set_enabled(api: &Api, enabled: bool) {
        if enabled {
            let _ = api.file_write(FLAG_FILE, b"1", false);
        } else {
            let _ = api.file_delete(FLAG_FILE);
        }
        update_widget(api, enabled);
    }

    fn update_widget(api: &Api, enabled: bool) {
        api.widget("Disconnect Alert", if enabled { "ON" } else { "OFF" });
    }

    fn sleep_ms(api: &Api, ms: u32) -> bool {
        let deadline = api.now().wrapping_add(ms);
        loop {
            let left = deadline.wrapping_sub(api.now()) as i32;
            if left <= 0 {
                return true;
            }
            if let Some(ev) = api.event(left as u32) {
                if ev.kind == PAUSE || ev.kind == BUTTON {
                    return false;
                }
            }
        }
    }

    fn buzz_short(api: &Api) {
        let _ = api.vibrate(700, 150);
        let _ = sleep_ms(api, 50);
        let _ = api.vibrate(0, 0);
    }

    fn buzz_double_test(api: &Api) {
        // Mirrors the stub's disconnect double-buzz (150ms ON / 250ms OFF / 150ms ON)
        let _ = api.vibrate(850, 150);
        if !sleep_ms(api, 150) {
            let _ = api.vibrate(0, 0);
            return;
        }
        let _ = api.vibrate(0, 0);
        if !sleep_ms(api, 250) {
            return;
        }
        let _ = api.vibrate(850, 150);
        let _ = sleep_ms(api, 150);
        let _ = api.vibrate(0, 0);
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }

        let mut enabled = is_enabled(api);
        let mut accent = look::accent(api);
        update_widget(api, enabled);

        let mut flush = |b: &mut Batch| b.submit(&lv);
        let Ok(s) = screen::build(&mut b, enabled, accent, &mut flush) else {
            return 2;
        };
        if b.submit(&lv).is_err() {
            return 3;
        }

        let mut taps = Taps::new();
        loop {
            let Some(ev) = api.event(u32::MAX) else { continue };
            if matches!(ev.kind, BUTTON | PAUSE) {
                taps.cancel();
            }
            match ev.kind {
                BUTTON => {
                    let _ = api.vibrate(0, 0);
                    update_widget(api, enabled);
                    return 0;
                }
                PAUSE => {
                    let _ = api.vibrate(0, 0);
                }
                CROWN => {
                    if b.knob(s.list).and_then(|_| b.submit(&lv)).is_err() {
                        b.clear();
                    }
                }
                RESUME => {
                    enabled = is_enabled(api);
                    accent = look::accent(api);
                    if screen::sync(&mut b, &s, enabled, accent).is_err() || b.submit(&lv).is_err() {
                        b.clear();
                    }
                }
                _ => {
                    let Some(obj) = taps.event(&ev, api.now()) else { continue };
                    if obj == s.toggle_card {
                        enabled = !enabled;
                        set_enabled(api, enabled);
                        if screen::sync(&mut b, &s, enabled, accent).is_err() || b.submit(&lv).is_err() {
                            b.clear();
                        }
                        buzz_short(api);
                    } else if obj == s.test_card && enabled {
                        buzz_double_test(api);
                    }
                }
            }
        }
    }
}
