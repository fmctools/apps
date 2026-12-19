#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod clock;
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
    use crate::clock::{Date, stamp};
    use crate::model::{BLOB_MAX, Model, Tap};
    use crate::phone::Fetch;
    use crate::view::{frame, hit};
    use cmf_wp2_app::{Api, BUTTON, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{DONE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut FETCH: Fetch = Fetch::new();

    /// Minutes since 2000, local; 0 without a clock.
    fn minutes(api: &Api) -> i32 {
        api.time().map_or(0, |t| {
            let date = Date { year: t.year, month: t.month, day: t.day };
            stamp(date, u16::from(t.hour) * 60 + u16::from(t.minute)) as i32
        })
    }

    fn draw(api: &'static Api, m: &Model) {
        let mut screen = api;
        frame(&mut screen, m);
        api.show();
    }

    fn save(api: &Api, m: &Model) {
        // SAFETY: one app thread; the buffer is only used here and in main before the loop
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(BLOB) };
        let n = m.save(blob);
        api.save(&blob[..n]);
    }

    fn main(api: &'static Api) -> i32 {
        // SAFETY: one app thread
        let (blob, fetch) = unsafe { (&mut *core::ptr::addr_of_mut!(BLOB), &mut *core::ptr::addr_of_mut!(FETCH)) };
        let mut m = Model::new();
        let n = api.load(blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        if m.freshen(minutes(api)) {
            save(api, &m);
        }
        let mut motor = Motor::new(api);
        let mut paused = false;
        fetch.start(api.now());
        draw(api, &m);
        loop {
            motor.update();
            let now = api.now();
            if !paused {
                if let Some(req) = fetch.due(now) {
                    api.send(req.as_bytes());
                }
            }
            let wait = if paused { u32::MAX } else { fetch.wait(now).min(motor.wait().unwrap_or(u32::MAX)) };
            let Some(e) = api.event(wait) else { continue };
            match e.kind {
                BUTTON => return 0,
                PAUSE => {
                    motor.off();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    if m.freshen(minutes(api)) {
                        save(api, &m);
                    }
                    fetch.start(api.now());
                    draw(api, &m);
                }
                MESSAGE => {
                    let mut buf = [0u8; MSG_MAX];
                    let mut changed = false;
                    while let Some(msg) = api.recv(&mut buf) {
                        if let Some(items) = fetch.take(msg) {
                            changed |= m.set_items(items);
                        }
                    }
                    if changed {
                        save(api, &m);
                        draw(api, &m);
                    }
                }
                TOUCH_DOWN if !paused => {
                    let row = hit(m.items.len(), i32::from(e.y));
                    match m.tap(row, minutes(api)) {
                        Tap::Nothing => continue,
                        Tap::AllSet => motor.play(DONE),
                        Tap::Ticked | Tap::Unticked | Tap::Reset => motor.play(TICK),
                    }
                    save(api, &m);
                    draw(api, &m);
                }
                _ => {}
            }
        }
    }
}
