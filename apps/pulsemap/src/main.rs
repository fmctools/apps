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
    use crate::map::{self, Effect, Model, ASK, HOME_CMD, P_HOME, P_WORK, START_FAILED, START_ON_PHONE, WORK_CMD};
    use crate::view::{self, IdleNote, ScreenCache, Strip, STRIP_H};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::SIZE;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    // Model (~8.5 KiB), pre-projected ScreenCache (~4 KiB), and 20-row strip (~18.6 KiB):
    // MUST stay off the 8 KiB watch stack!
    static mut MODEL: Model = Model::new();
    static mut CACHE: ScreenCache = ScreenCache::new();
    static mut BUF: [u8; MSG_MAX] = [0u8; MSG_MAX];
    static mut STRIP: [u16; (SIZE as usize) * STRIP_H] = [0u16; (SIZE as usize) * STRIP_H];

    const ASK_MS: u32 = 3000;
    const STALE_MS: u32 = 6000;
    const START_TIMEOUT_MS: u32 = 12_000;
    const NOTE_MS: u32 = 4000;
    /// Adaptive frame floor (exact VelaNav pattern): heavy frames slow smoothly instead of lagging input.
    const FRAME_MS: u32 = 80;

    fn redraw(api: &Api, m: &Model, cache: &mut ScreenCache, live: bool, note: IdleNote, strip_px: &mut [u16]) {
        if live && m.has_state && m.state.active() && !m.state.arrived() {
            view::prepare_frame(m, cache);
        }
        let bg = view::bg_for(m, live);
        let mut y0 = 0i32;
        while y0 < SIZE {
            let h = (SIZE - y0).min(STRIP_H as i32);
            let len = (h * SIZE) as usize;
            {
                let mut strip = Strip::new(y0, h, strip_px, bg);
                view::draw_band(&mut strip, m, cache, live, note, y0, y0 + h);
            }
            let _ = api.pixels(&strip_px[..len], 0, y0 as i16, SIZE as u16, h as u16);
            y0 += h;
        }
        api.show();
    }

    /// Checks whether a new `NavState` actually changes what appears on screen (avoids wasted redraws).
    fn nav_visual_changed(a: &map::NavState, b: &map::NavState, mpp: i32) -> bool {
        if (a.flags, a.maneuver, a.after, a.limit, a.progress) != (b.flags, b.maneuver, b.after, b.limit, b.progress) {
            return true;
        }
        let round_d = |d: u16| if d < 100 { d } else { (d / 5) * 5 };
        if round_d(a.dist_m) != round_d(b.dist_m)
            || (a.remaining_s + 59) / 60 != (b.remaining_s + 59) / 60
            || a.remaining_10m / 10 != b.remaining_10m / 10
        {
            return true;
        }
        let step = mpp.max(1);
        let moved = (a.x.wrapping_sub(b.x)).abs().max((a.y.wrapping_sub(b.y)).abs()) >= step;
        let turned = (a.course.wrapping_sub(b.course) as i16).abs() >= 364; // ~2 degrees
        moved || turned
    }

    fn main(api: &'static Api) -> i32 {
        // SAFETY: the watch app is single-threaded and these are the only mutable references.
        let m = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        let cache = unsafe { &mut *core::ptr::addr_of_mut!(CACHE) };
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        let strip_px = unsafe { &mut *core::ptr::addr_of_mut!(STRIP) };

        let mut heard: Option<u32> = None;
        let mut asked: Option<u32> = None;
        let mut tries = 0u32;
        let mut live = false;
        let mut want = true;
        let mut screen_on = false;
        let mut dirty = false;
        let mut frame_ms = FRAME_MS;
        let mut pending: Option<(bool, u32)> = None;
        let mut note = IdleNote::None;
        let mut note_at: Option<u32> = None;

        redraw(api, m, cache, false, note, strip_px);
        let mut last_draw = api.now();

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
                        pending = None;
                        note = IdleNote::None;
                        note_at = None;
                        dirty = true;
                    }
                }
            }
            if let Some((_, t0)) = pending {
                if now.wrapping_sub(t0) >= START_TIMEOUT_MS {
                    pending = None;
                    note = IdleNote::OpenPhone;
                    note_at = Some(now);
                    dirty = true;
                }
            } else if let Some(t0) = note_at {
                if now.wrapping_sub(t0) >= NOTE_MS {
                    note = IdleNote::None;
                    note_at = None;
                    dirty = true;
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

            let wait = if dirty {
                frame_ms.saturating_sub(now.wrapping_sub(last_draw)).max(1)
            } else {
                400
            };

            // Drain all queued events before drawing so rapid crown twists coalesce into one zoom frame.
            let mut ev = api.event(wait);
            let mut crown_delta = 0i32;
            while let Some(e) = ev {
                match e.kind {
                    BUTTON => {
                        api.keep_screen_on(false);
                        return 0;
                    }
                    CROWN if e.delta != 0 => {
                        crown_delta -= e.delta.signum() as i32;
                    }
                    TOUCH_DOWN => {
                        if live && m.has_state && m.state.active() {
                            m.heading_up = !m.heading_up;
                            dirty = true;
                        } else if live && pending.is_none() {
                            if let Some(is_home) = view::idle_button_at(e.x as i32, e.y as i32) {
                                let bit = if is_home { P_HOME } else { P_WORK };
                                if m.has_places && m.places & bit == 0 {
                                    note = IdleNote::NotSet;
                                    note_at = Some(api.now());
                                } else {
                                    let action = map::action_cmd(is_home);
                                    let ok = if m.has_places {
                                        api.send(&action) >= 0
                                    } else {
                                        let r1 = api.send(if is_home { &HOME_CMD } else { &WORK_CMD });
                                        if r1 >= 0 {
                                            let _ = api.send(&action);
                                        }
                                        r1 >= 0
                                    };
                                    if ok {
                                        pending = Some((is_home, api.now()));
                                        note = if is_home { IdleNote::StartingHome } else { IdleNote::StartingWork };
                                        note_at = None;
                                    } else {
                                        note = IdleNote::OpenPhone;
                                        note_at = Some(api.now());
                                    }
                                }
                                dirty = true;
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
                        pending = None;
                        note = IdleNote::None;
                        note_at = None;
                        dirty = true;
                    }
                    _ => {}
                }
                ev = api.event(0);
            }
            if crown_delta != 0 {
                let prev = m.zoom;
                m.adjust_zoom(crown_delta);
                if m.zoom != prev && live && m.has_state && m.state.active() {
                    dirty = true;
                }
            }

            while let Some(msg) = api.recv(buf) {
                let prev_state = m.state;
                let was_has = m.has_state;
                let is_state = msg.get(2) == Some(&b'S');
                match m.apply(msg) {
                    Effect::Ignored => continue,
                    Effect::Changed => {
                        if !is_state || !was_has || !live || nav_visual_changed(&prev_state, &m.state, m.metres_per_px()) {
                            dirty = true;
                        }
                    }
                    Effect::Resync => {
                        dirty = true;
                        asked = None;
                    }
                }
                let t = api.now();
                heard = Some(t);
                tries = 0;
                live = true;
                want = !m.synced;
                if m.has_state && m.state.active() && (pending.is_some() || note != IdleNote::None) {
                    pending = None;
                    note = IdleNote::None;
                    note_at = None;
                } else if m.has_places && pending.is_some() {
                    if m.place_status == START_FAILED {
                        pending = None;
                        note = IdleNote::Failed;
                        note_at = Some(t);
                    } else if m.place_status == START_ON_PHONE {
                        pending = None;
                        note = IdleNote::OnPhone;
                        note_at = Some(t);
                    }
                }
            }

            let now = api.now();
            if dirty && now.wrapping_sub(last_draw) >= frame_ms {
                let start = api.now();
                redraw(api, m, cache, live, note, strip_px);
                let took = api.now().wrapping_sub(start);
                frame_ms = (took * 5 / 4).clamp(FRAME_MS, 400);
                last_draw = api.now();
                dirty = false;
            }
        }
    }
}
