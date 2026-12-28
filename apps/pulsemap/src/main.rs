#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod font;
#[rustfmt::skip]
mod fonts;
mod map;
mod sign;
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::map::{Effect, Model, ASK, HOME_CMD, WORK_CMD};
    use crate::view;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    // Model is ~8.5 KiB (512-pt route + 480-pt roads + build buffers): MUST stay off the 8 KiB watch stack!
    static mut MODEL: Model = Model::new();
    static mut BUF: [u8; MSG_MAX] = [0u8; MSG_MAX];

    const ASK_MS: u32 = 3000;
    const STALE_MS: u32 = 6000;

    fn redraw(mut api: &Api, m: &Model, live: bool) {
        view::draw(&mut api, m, live);
        api.show();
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

        redraw(api, m, false);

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
                        redraw(api, m, false);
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
                            if let Some(is_home) = view::idle_button_at(ev.x as i32, ev.y as i32) {
                                let _ = api.send(if is_home { &HOME_CMD } else { &WORK_CMD });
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
