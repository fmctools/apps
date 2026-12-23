#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod big;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod clock;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::clock::{Date, stamp};
    use crate::model::{BLOB_MAX, Model, Tap};
    use crate::press::Press;
    use crate::view::{frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use companion_rpc::clock::Fetch;
    use cmf_wp2_ui::haptic::{DONE, DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// How often "how long ago" is redrawn.
    const TICK_MS: u32 = 30_000;
    /// The screen stays on this long after the last turn or tap.
    const AWAKE_MS: u32 = 15_000;

    static mut MODEL: Model = Model::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut CLOCK: Fetch = Fetch::new();

    /// Local minutes since 2000; 0 without a clock.
    fn now(api: &Api) -> u32 {
        api.time().map_or(0, |t| {
            stamp(Date { year: t.year, month: t.month, day: t.day }, u16::from(t.hour) * 60 + u16::from(t.minute))
        })
    }

    fn draw(api: &'static Api, m: &Model) {
        let mut screen = api;
        frame(&mut screen, m, now(api));
        api.show();
    }

    fn save(api: &Api, m: &Model, blob: &mut [u8; BLOB_MAX]) {
        let n = m.save(blob);
        api.save(&blob[..n]);
    }

    fn main(api: &'static Api) -> i32 {
        // SAFETY: one app thread; both are only used here
        let (m, blob, clock) = unsafe {
            (&mut *core::ptr::addr_of_mut!(MODEL), &mut *core::ptr::addr_of_mut!(BLOB), &mut *core::ptr::addr_of_mut!(CLOCK))
        };
        // 12 or 24 hours, from the app's settings on the phone; without an answer the last one (or 12) stays
        let mut ids = 0u8;
        clock.start(api.now());
        let n = api.load(blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        let mut motor = Motor::new(api);
        let mut paused = false;
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        api.keep_screen_on(true);
        let mut awake_from = Some(api.now());
        let mut drawn = api.now();
        draw(api, m);
        loop {
            motor.update();
            let t = api.now();
            if !paused {
                if let Some(req) = clock.due(t, &mut ids) {
                    api.send(req.as_bytes());
                }
            }
            let tick = TICK_MS.saturating_sub(t.wrapping_sub(drawn));
            let awake = awake_from.map_or(u32::MAX, |from| AWAKE_MS.saturating_sub(t.wrapping_sub(from)));
            let wait =
                if paused { u32::MAX } else { tick.min(awake).min(motor.wait().unwrap_or(u32::MAX)).min(clock.wait(t)) };
            let Some(e) = api.event(wait) else {
                let t = api.now();
                if awake_from.is_some_and(|from| t.wrapping_sub(from) >= AWAKE_MS) {
                    api.keep_screen_on(false);
                    awake_from = None;
                }
                if t.wrapping_sub(drawn) >= TICK_MS {
                    drawn = t;
                    draw(api, m);
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    press.cancel();
                    motor.off();
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    motor.off();
                    paused = true;
                    continue;
                }
                RESUME => {
                    paused = false;
                    clock.start(api.now());
                }
                MESSAGE => {
                    let mut buf = [0u8; MSG_MAX];
                    let mut changed = false;
                    while let Some(msg) = api.recv(&mut buf) {
                        if let Some(choice) = clock.take(msg) {
                            changed |= core::mem::replace(&mut m.clock, choice) != choice;
                        }
                    }
                    if !changed {
                        continue;
                    }
                    save(api, m, blob);
                    draw(api, m);
                    continue;
                }
                TOUCH_DOWN if !paused => {
                    press.down(i32::from(e.x), i32::from(e.y));
                    continue;
                }
                TOUCH_MOVE => {
                    press.moved(i32::from(e.x), i32::from(e.y));
                    continue;
                }
                TOUCH_UP if !paused => {
                    let Some((x, y)) = press.up() else { continue };
                    let buzz = match m.tap(hit(m, x, y), now(api)) {
                        Tap::Nothing => None,
                        Tap::Asked | Tap::Kept => Some(None),
                        Tap::Logged => Some(Some(DONE)),
                        Tap::Undone | Tap::Removed => Some(Some(TICK)),
                        Tap::Cleared => Some(Some(DOUBLE)),
                    };
                    let Some(buzz) = buzz else { continue };
                    if let Some(p) = buzz {
                        motor.play(p);
                        save(api, m, blob);
                    }
                }
                CROWN if !paused => m.turn(i32::from(e.delta)),
                _ => continue,
            }
            api.keep_screen_on(true);
            awake_from = Some(api.now());
            drawn = api.now();
            draw(api, m);
        }
    }
}
