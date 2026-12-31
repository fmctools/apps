#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP3);
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg(any(test,target_os = "none", wp2_sim))]
mod screen;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{encode_click, encode_move, encode_scroll, Gesture, OxygenModel};
    use crate::screen::{
        build_main_view, build_settings_view, format_sens, init_fonts, refresh_main_status,
        set_toggle_style, MainView, SettingsView, CLICKED, VALUE_CHANGED,
    };
    use cmf_wp2_app::lv::{Batch, Lv, Obj};
    use cmf_wp2_app::{Api, BUTTON, CROWN, LV, MOTION, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const HZ: u16 = 31;
    const TICK_MS: u32 = 20;

    enum ActiveScreen {
        Main(MainView),
        Settings(SettingsView),
    }

    fn buzz(api: &Api, tick_off: &mut Option<u32>) {
        if api.vibrate(280, HZ) == 0 {
            *tick_off = Some(api.now().wrapping_add(TICK_MS));
        } else {
            api.vibrate(0, HZ);
        }
    }

    fn show_main(b: &mut Batch, lv: &Lv, model: &OxygenModel, old_root: Option<Obj>) -> Option<ActiveScreen> {
        let mut flush = |batch: &mut Batch| batch.submit(lv);
        if let Some(r) = old_root {
            b.del(r).ok()?;
        }
        let view = build_main_view(b, &mut flush, model).ok()?;
        b.submit(lv).ok()?;
        Some(ActiveScreen::Main(view))
    }

    fn show_settings(b: &mut Batch, lv: &Lv, model: &OxygenModel, old_root: Option<Obj>) -> Option<ActiveScreen> {
        let mut flush = |batch: &mut Batch| batch.submit(lv);
        if let Some(r) = old_root {
            b.del(r).ok()?;
        }
        let view = build_settings_view(b, &mut flush, model).ok()?;
        b.submit(lv).ok()?;
        Some(ActiveScreen::Settings(view))
    }

    fn save_settings(api: &Api, model: &OxygenModel) {
        let blob = model.serialize_settings();
        let _ = api.save(&blob);
    }

    fn update_sens_ui(b: &mut Batch, lv: &Lv, sv: &SettingsView, sens: u8, update_slider: bool) {
        let mut sbuf = [0u8; 24];
        let slen = format_sens(sens, &mut sbuf);
        let txt = core::str::from_utf8(&sbuf[..slen]).unwrap_or("Sensitivity");
        let _ = b.text(sv.sens_lbl, txt);
        if update_slider {
            let _ = b.value(sv.sens_slider, sens as i32, false);
        }
        let _ = b.submit(lv);
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else {
            return -22;
        };
        let Some(mut b) = Batch::new() else {
            return -1;
        };

        let mut model = OxygenModel::new();
        let mut load_buf = [0u8; 16];
        let n = api.load(&mut load_buf);
        if n > 0 {
            model.deserialize_settings(&load_buf[..n as usize]);
        }

        model.gyro_ok = api.gyroscope(true) == 0;
        api.keep_screen_on(!model.paused);

        if init_fonts(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return -1;
        }
        let Some(mut active) = show_main(&mut b, &lv, &model, None) else {
            return -1;
        };

        let mut pending_dx: i16 = 0;
        let mut pending_dy: i16 = 0;
        let mut tick_off: Option<u32> = None;

        loop {
            let wait = tick_off.map_or(u32::MAX, |t| (t.wrapping_sub(api.now()) as i32).max(0) as u32);
            let Some(e) = api.event(wait) else {
                api.vibrate(0, HZ);
                tick_off = None;
                continue;
            };
            match e.kind {
                BUTTON => break,
                PAUSE => {
                    api.vibrate(0, HZ);
                    tick_off = None;
                    let _ = api.gyroscope(false);
                    api.keep_screen_on(false);
                    loop {
                        match api.event(u32::MAX).map(|ev| ev.kind) {
                            Some(RESUME) => {
                                let in_main = matches!(active, ActiveScreen::Main(_));
                                model.gyro_ok = if in_main && !model.paused {
                                    api.gyroscope(true) == 0
                                } else {
                                    false
                                };
                                api.keep_screen_on(in_main && !model.paused);
                                break;
                            }
                            Some(BUTTON) => return 0,
                            _ => {}
                        }
                    }
                }
                CROWN if !model.paused => {
                    buzz(api, &mut tick_off);
                    let pkt = encode_scroll(e.delta);
                    let linked = api.send(&pkt) == 0;
                    if linked != model.host_linked {
                        model.host_linked = linked;
                        if let ActiveScreen::Main(mv) = active {
                            let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                        }
                    }
                }
                MOTION if !model.paused => {
                    if let Some(m) = api.motion() {
                        if m.gyro != model.gyro_ok {
                            model.gyro_ok = m.gyro;
                        }
                        let now = api.now();
                        let mut clicked = None;
                        for s in m.samples() {
                            if let Some(g) = model.detect_gesture(s.accel, s.gyro, now) {
                                clicked = Some(g);
                                pending_dx = 0;
                                pending_dy = 0;
                                break;
                            }
                            let (dx, dy) = model.integrate_gyro(s.gyro);
                            pending_dx = pending_dx.saturating_add(dx);
                            pending_dy = pending_dy.saturating_add(dy);
                        }
                        if let Some(g) = clicked {
                            buzz(api, &mut tick_off);
                            let btn = match g {
                                Gesture::LeftClick => 1,
                                Gesture::RightClick => 2,
                            };
                            let pkt = encode_click(btn, true);
                            let linked = api.send(&pkt) == 0;
                            if linked != model.host_linked {
                                model.host_linked = linked;
                                if let ActiveScreen::Main(mv) = active {
                                    let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                                }
                            }
                        } else if pending_dx != 0 || pending_dy != 0 {
                            let pkt = encode_move(pending_dx, pending_dy);
                            let rc = api.send(&pkt);
                            if rc == 0 {
                                pending_dx = 0;
                                pending_dy = 0;
                            }
                            let linked = rc == 0 || rc == -11;
                            if linked != model.host_linked {
                                model.host_linked = linked;
                                if let ActiveScreen::Main(mv) = active {
                                    let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                                }
                            }
                        }
                    }
                }
                LV => {
                    let target = Obj(e.x as u16);
                    match active {
                        ActiveScreen::Main(mv) if e.y == CLICKED => {
                            if target == mv.left_btn && !model.paused {
                                buzz(api, &mut tick_off);
                                let pkt = encode_click(1, true);
                                model.host_linked = api.send(&pkt) == 0;
                                let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                            } else if target == mv.middle_btn && mv.middle_btn.0 != 0 && !model.paused {
                                buzz(api, &mut tick_off);
                                let pkt = encode_click(3, true);
                                model.host_linked = api.send(&pkt) == 0;
                                let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                            } else if target == mv.right_btn && !model.paused {
                                buzz(api, &mut tick_off);
                                let pkt = encode_click(2, true);
                                model.host_linked = api.send(&pkt) == 0;
                                let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                            } else if target == mv.pause_btn {
                                buzz(api, &mut tick_off);
                                model.paused = !model.paused;
                                let _ = api.gyroscope(!model.paused);
                                api.keep_screen_on(!model.paused);
                                pending_dx = 0;
                                pending_dy = 0;
                                let _ = refresh_main_status(&mut b, &mv, &model).and_then(|_| b.submit(&lv));
                            } else if target == mv.settings_btn {
                                buzz(api, &mut tick_off);
                                let _ = api.gyroscope(false);
                                api.keep_screen_on(false);
                                if let Some(next) = show_settings(&mut b, &lv, &model, Some(mv.root)) {
                                    active = next;
                                }
                            }
                        }
                        ActiveScreen::Settings(sv) => {
                            if target == sv.sens_slider && e.y == VALUE_CHANGED {
                                model.set_sensitivity(e.delta as i32);
                                update_sens_ui(&mut b, &lv, &sv, model.sensitivity, false);
                            } else if target == sv.sens_minus && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.set_sensitivity(model.sensitivity as i32 - 5);
                                update_sens_ui(&mut b, &lv, &sv, model.sensitivity, true);
                            } else if target == sv.sens_plus && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.set_sensitivity(model.sensitivity as i32 + 5);
                                update_sens_ui(&mut b, &lv, &sv, model.sensitivity, true);
                            } else if target == sv.mid_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.show_middle = !model.show_middle;
                                let _ = set_toggle_style(&mut b, sv.mid_btn, sv.mid_lbl, model.show_middle)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.hint_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.show_crown_hint = !model.show_crown_hint;
                                let _ = set_toggle_style(&mut b, sv.hint_btn, sv.hint_lbl, model.show_crown_hint)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.gest_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.gestures = !model.gestures;
                                let _ = set_toggle_style(&mut b, sv.gest_btn, sv.gest_lbl, model.gestures)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.swap_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.swap_xy = !model.swap_xy;
                                let _ = set_toggle_style(&mut b, sv.swap_btn, sv.swap_lbl, model.swap_xy)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.inv_x_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.invert_x = !model.invert_x;
                                let _ = set_toggle_style(&mut b, sv.inv_x_btn, sv.inv_x_lbl, model.invert_x)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.inv_y_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.invert_y = !model.invert_y;
                                let _ = set_toggle_style(&mut b, sv.inv_y_btn, sv.inv_y_lbl, model.invert_y)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.pause_toggle_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                model.show_pause = !model.show_pause;
                                let _ = set_toggle_style(&mut b, sv.pause_toggle_btn, sv.pause_toggle_lbl, model.show_pause)
                                    .and_then(|_| b.submit(&lv));
                            } else if target == sv.back_btn && e.y == CLICKED {
                                buzz(api, &mut tick_off);
                                save_settings(api, &model);
                                model.gyro_ok = if !model.paused { api.gyroscope(true) == 0 } else { false };
                                api.keep_screen_on(!model.paused);
                                if let Some(next) = show_main(&mut b, &lv, &model, Some(sv.root)) {
                                    active = next;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        api.vibrate(0, HZ);
        let _ = api.gyroscope(false);
        api.keep_screen_on(false);
        0
    }
}

#[cfg(any(test,wp2_sim))]
cmf_look::glyph_slots!(1);


