//! Accent: one accent color for the whole watch. The crown turns through Follow face, the eight colors and the
//! phone's own color (Custom, once set) with a live preview; a crown press (or a tap) sets the one shown, a right
//! swipe leaves without setting anything. The loader keeps the choice on NAND and every app reads it with
//! `cmf_wp2_app::accent`. The phone sets it too: key `accent` in this app's storage in FMC Companion, applied the
//! next time the app opens; the app writes back what the watch has (key `on-watch`).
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
    use crate::model::{BLOB_MAX, Model, Wish, on_watch};
    use crate::phone::Fetch;
    use crate::view;
    use cmf_wp2_app::accent::Accent;
    use cmf_wp2_app::{Api, BUTTON, CROWN, FROM_SWIPE, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use companion_rpc::JOINED_MAX;
    use cmf_wp2_ui::haptic::{DONE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut FETCH: Fetch = Fetch::new();
    static mut OUT: [u8; JOINED_MAX] = [0; JOINED_MAX];
    /// A touch that moves more than this, in pixels, is a swipe and sets nothing.
    const TAP_SLOP: i32 = 24;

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
        // where a touch went down, while it may still be a tap
        let mut touch: Option<(i32, i32)> = None;
        fetch.start(api.now());
        draw(api, &m);
        tell_phone(api, fetch, &m, false);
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
                BUTTON if !paused => Some(Wish::Choice(m.at)),
                TOUCH_DOWN => {
                    touch = Some((e.x.into(), e.y.into()));
                    None
                }
                // a tap sets; a touch that moves (a swipe on its way out) does not
                TOUCH_MOVE | TOUCH_UP => {
                    let (x, y): (i32, i32) = (e.x.into(), e.y.into());
                    if let Some((down_x, down_y)) = touch
                        && ((x - down_x).abs() > TAP_SLOP || (y - down_y).abs() > TAP_SLOP)
                    {
                        touch = None;
                    }
                    (e.kind == TOUCH_UP && touch.take().is_some() && !paused).then_some(Wish::Choice(m.at))
                }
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
                let from_phone = e.kind == MESSAGE;
                let done = match wish {
                    Wish::Choice(c) => accent.set(c),
                    Wish::Rgb(c) => accent.set_rgb(c),
                };
                let refused = match done {
                    Ok(s) => {
                        m.now = s;
                        motor.play(DONE);
                        if from_phone {
                            m.applied();
                            save(api, &m);
                        }
                        false
                    }
                    // the first loader with the setting has no custom color: stay on what the watch has, and keep
                    // the phone's value unapplied so an updated loader takes it the next time the app opens
                    Err(_) => {
                        m.at = Model::new(m.now).at;
                        from_phone && matches!(wish, Wish::Rgb(_))
                    }
                };
                draw(api, &m);
                tell_phone(api, fetch, &m, refused);
            }
        }
    }
}
