//! Accent: one accent color for the whole watch. The crown turns through Follow face, the eight colors and the
//! phone's own color (Custom, once set) with a live preview; a crown press (or a tap) sets the one shown, a right swipe leaves. The loader keeps the choice on
//! NAND and every app reads it with `cmf_wp2_app::accent`. The phone sets it too: key `accent` in this app's
//! storage in FMC Companion, applied the next time the app opens.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod phone;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{BLOB_MAX, Model, Wish};
    use crate::phone::Fetch;
    use crate::view;
    use cmf_wp2_app::accent::Accent;
    use cmf_wp2_app::{Api, BUTTON, CROWN, FROM_SWIPE, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{DONE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut FETCH: Fetch = Fetch::new();

    fn draw(api: &'static Api, m: &Model) {
        let mut screen = api;
        view::frame(&mut screen, m);
        api.show();
    }

    fn save(api: &Api, m: &Model) {
        // SAFETY: one app thread
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(BLOB) };
        let n = m.save(blob);
        api.save(&blob[..n]);
    }

    /// An older loader: say so and wait for the way out.
    fn older(api: &'static Api) -> i32 {
        let mut screen = api;
        view::older(&mut screen);
        api.show();
        loop {
            match api.event(u32::MAX) {
                Some(e) if e.kind == BUTTON => return 0,
                Some(e) if e.kind == RESUME => api.show(),
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Ok(accent) = Accent::open(api) else { return older(api) };
        let Ok(now) = accent.get() else { return older(api) };
        // SAFETY: one app thread
        let (blob, fetch) = unsafe { (&mut *core::ptr::addr_of_mut!(BLOB), &mut *core::ptr::addr_of_mut!(FETCH)) };
        let mut m = Model::new(now);
        let n = api.load(blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        // the crown press sets; the right swipe still leaves
        api.own_back(true);
        let mut motor = Motor::new(api);
        let mut paused = false;
        fetch.start(api.now());
        draw(api, &m);
        loop {
            motor.update();
            let now = api.now();
            if !paused && let Some(req) = fetch.due(now) {
                api.send(req.as_bytes());
            }
            let wait = if paused { u32::MAX } else { fetch.wait(now).min(motor.wait().unwrap_or(u32::MAX)) };
            let Some(e) = api.event(wait) else { continue };
            // a palette choice, or the phone's own color
            let set: Option<Wish> = match e.kind {
                BUTTON if e.x == FROM_SWIPE => {
                    motor.off();
                    return 0;
                }
                BUTTON | TOUCH_DOWN if !paused => Some(Wish::Choice(m.at)),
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
                    if let Ok(s) = accent.get() {
                        m.now = s;
                    }
                    fetch.start(api.now());
                    draw(api, &m);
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
                    if from_phone.is_some() {
                        save(api, &m);
                    }
                    from_phone
                }
                CROWN if !paused => {
                    m.turn(i32::from(e.delta).signum());
                    motor.play(TICK);
                    draw(api, &m);
                    None
                }
                _ => None,
            };
            if let Some(wish) = set {
                let done = match wish {
                    Wish::Choice(c) => accent.set(c),
                    Wish::Rgb(c) => accent.set_rgb(c),
                };
                match done {
                    Ok(s) => {
                        m.now = s;
                        motor.play(DONE);
                    }
                    // the first loader with the setting has no custom color: stay on what the watch has
                    Err(_) => m.at = Model::new(m.now).at,
                }
                draw(api, &m);
            }
        }
    }
}
