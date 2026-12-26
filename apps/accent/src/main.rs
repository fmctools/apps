//! Accent: one accent color for the whole watch. A list of Follow face, the eight colors and the phone's own color
//! (Custom, once set), titled in the color the watch has; a tap on a row sets it. The loader keeps the choice on NAND
//! and every app reads it with `cmf_wp2_app::accent`. The phone sets it too: key `accent` in this app's storage in
//! FMC Companion, applied the next time the app opens; the app writes back what the watch has (key `on-watch`).
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg(target_os = "none")]
cmf_wp2_app::bitmaps!();
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod phone;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// the one button glyph the app shows: the older loader's alert
cmf_look::glyph_slots!(1);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{BLOB_MAX, Model, Wish, on_watch};
    use crate::phone::Fetch;
    use crate::view::{self, View};
    use cmf_look::{self as look, Batch, Lv, LvError, Taps};
    use cmf_wp2_app::accent::Accent;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME};
    use cmf_wp2_ui::haptic::{DONE, Motor};
    use companion_rpc::JOINED_MAX;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut FETCH: Fetch = Fetch::new();
    static mut OUT: [u8; JOINED_MAX] = [0; JOINED_MAX];

    fn save(api: &Api, m: &Model) {
        // SAFETY: one app thread
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(BLOB) };
        let n = m.save(blob);
        api.save(&blob[..n]);
    }

    /// Tells FMC Companion what the watch has; `refused` when the loader would not take the phone's custom color.
    fn tell_phone(api: &Api, fetch: &mut Fetch, m: &Model, refused: bool) {
        let mut value = [0u8; 32];
        let n = on_watch(&m.now, refused, &mut value);
        // SAFETY: one app thread
        let out = unsafe { &mut *core::ptr::addr_of_mut!(OUT) };
        if let Some(msg) = fetch.on_watch(&value[..n], out) {
            api.send(msg.as_bytes());
        }
    }

    /// The list for what the watch has now, in its accent.
    fn build(api: &Api, lv: &Lv, b: &mut Batch, m: &Model) -> Result<View, LvError> {
        View::new(b, m, look::accent(api), &mut |b: &mut Batch| b.submit(lv))
    }

    /// The title's color and the rows' values after the setting changed, in place; the whole list when its rows
    /// changed (Custom came).
    fn show(api: &Api, lv: &Lv, b: &mut Batch, view: &mut Option<View>, m: &Model) {
        match view {
            Some(v) if v.rows == m.rows() => {
                if v.update(b, m, look::accent(api)).and_then(|_| b.submit(lv)).is_err() {
                    b.clear();
                }
            }
            _ => rebuild(api, lv, b, view, m),
        }
    }

    /// The list again: the title's color and the rows' values follow the setting.
    fn rebuild(api: &Api, lv: &Lv, b: &mut Batch, view: &mut Option<View>, m: &Model) {
        b.clear();
        if let Some(old) = view.take()
            && old.close(b).and_then(|_| b.submit(lv)).is_err()
        {
            b.clear();
        }
        *view = build(api, lv, b, m).ok();
        if view.is_none() {
            b.clear();
        }
    }

    /// An older loader: say so and wait for the way out.
    fn older(api: &Api, lv: &Lv, b: &mut Batch) -> i32 {
        if view::older(b).and_then(|_| b.submit(lv)).is_err() {
            return 2;
        }
        loop {
            if let Some(e) = api.event(u32::MAX)
                && e.kind == BUTTON
            {
                return 0;
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let Ok(accent) = Accent::open(api) else { return older(api, &lv, &mut b) };
        let Ok(now) = accent.get() else { return older(api, &lv, &mut b) };
        // SAFETY: one app thread
        let (blob, fetch) = unsafe { (&mut *core::ptr::addr_of_mut!(BLOB), &mut *core::ptr::addr_of_mut!(FETCH)) };
        let mut m = Model::new(now);
        let n = api.load(blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        let mut view = None;
        rebuild(api, &lv, &mut b, &mut view, &m);
        let mut motor = Motor::new(api);
        let mut taps = Taps::new();
        let mut paused = false;
        fetch.start(api.now());
        tell_phone(api, fetch, &m, false);
        loop {
            motor.update();
            let now = api.now();
            if !paused && let Some(req) = fetch.due(now) {
                api.send(req.as_bytes());
            }
            let wait = if paused { u32::MAX } else { fetch.wait(now).min(motor.wait().unwrap_or(u32::MAX)) };
            let Some(e) = api.event(wait) else { continue };
            if matches!(e.kind, BUTTON | PAUSE) {
                taps.cancel();
            }
            // a palette choice, or the phone's own color
            let set: Option<Wish> = match e.kind {
                BUTTON => {
                    motor.off();
                    return 0;
                }
                PAUSE => {
                    motor.off();
                    paused = true;
                    None
                }
                RESUME => {
                    paused = false;
                    // the phone or a face editor may have changed it meanwhile
                    if let Ok(s) = accent.get()
                        && s != m.now
                    {
                        m.now = s;
                        rebuild(api, &lv, &mut b, &mut view, &m);
                    }
                    fetch.start(api.now());
                    None
                }
                MESSAGE => {
                    let mut buf = [0u8; MSG_MAX];
                    let mut from_phone = None;
                    while let Some(msg) = api.recv(&mut buf) {
                        if let Some(v) = fetch.take(msg) {
                            from_phone = m.from_phone(v).or(from_phone);
                        }
                    }
                    from_phone
                }
                // the list scrolls by itself and sends none: the loader took the crown as the app opened, give it back
                CROWN => {
                    if let Some(v) = &view
                        && b.knob(v.list).and_then(|_| b.submit(&lv)).is_err()
                    {
                        b.clear();
                    }
                    None
                }
                _ if paused => None,
                _ => {
                    let tapped = taps.event(&e, api.now());
                    tapped.and_then(|o| view.as_ref()?.choice(o)).map(Wish::Choice)
                }
            };
            if let Some(wish) = set {
                let from_phone = e.kind == MESSAGE;
                let done = match wish {
                    Wish::Choice(c) => accent.set(c),
                    Wish::Rgb(c) => accent.set_rgb(c),
                };
                // the first loader with the setting has no custom color: stay on what the watch has, and keep the
                // phone's value unapplied so an updated loader takes it the next time the app opens
                let refused = match done {
                    Ok(s) => {
                        motor.play(DONE);
                        if from_phone {
                            m.applied();
                            save(api, &m);
                        }
                        if s != m.now {
                            m.now = s;
                            show(api, &lv, &mut b, &mut view, &m);
                            taps.screen_changed(api.now());
                        }
                        false
                    }
                    Err(_) => from_phone && matches!(wish, Wish::Rgb(_)),
                };
                tell_phone(api, fetch, &m, refused);
            }
        }
    }
}
