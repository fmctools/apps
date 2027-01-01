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
    use crate::clock::Date;
    use crate::model::{BLOB_MAX, Model, Tap};
    use crate::phone::Fetch;
    use crate::view::frame;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{DONE, Motor, TICK};
    use cmf_wp2_app::HourFormat;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// How often the screen checks for midnight.
    const TICK_MS: u32 = 60_000;

    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut FETCH: Fetch = Fetch::new();

    fn now_local(api: &Api) -> Option<(Date, u16)> {
        let t = api.time()?;
        let date = Date { year: t.year, month: t.month, day: t.day };
        Some((date, u16::from(t.hour) * 60 + u16::from(t.minute)))
    }

    fn today(api: &Api) -> Date {
        now_local(api).map_or(Date::NONE, |(d, _)| d)
    }

    fn draw(api: &'static Api, m: &Model, day: Date) {
        let mut screen = api;
        frame(&mut screen, m, day);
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
        m.hours = api.hour_format().unwrap_or(HourFormat::Twelve);
        let mut motor = Motor::new(api);
        let mut day = today(api);
        let mut paused = false;
        fetch.start(api.now());
        draw(api, &m, day);
        loop {
            motor.update();
            let now = api.now();
            if !paused {
                if let Some(req) = fetch.due(now) {
                    api.send(req.as_bytes());
                }
            }
            let wait = if paused { u32::MAX } else { fetch.wait(now).min(TICK_MS).min(motor.wait().unwrap_or(u32::MAX)) };
            let Some(e) = api.event(wait) else {
                if !paused && today(api) != day {
                    day = today(api);
                    m.asking = false;
                    draw(api, &m, day);
                }
                continue;
            };
            match e.kind {
                BUTTON => return 0,
                PAUSE => {
                    motor.off();
                    m.asking = false;
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    m.hours = api.hour_format().unwrap_or(HourFormat::Twelve);
                    day = today(api);
                    fetch.start(api.now());
                    draw(api, &m, day);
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
                        draw(api, &m, day);
                    }
                }
                TOUCH_DOWN if !paused => {
                    let Some((date, minute)) = now_local(api) else {
                        // nothing to mark the time with: say so instead of ignoring the tap
                        day = Date::NONE;
                        motor.play(TICK);
                        draw(api, &m, day);
                        continue;
                    };
                    day = date;
                    match m.tap(date, minute) {
                        Tap::Done => {
                            motor.play(DONE);
                            save(api, &m);
                        }
                        Tap::Undone => {
                            motor.play(TICK);
                            save(api, &m);
                        }
                        Tap::Asked => {}
                    }
                    draw(api, &m, day);
                }
                CROWN if !paused => {
                    m.turn(i32::from(e.delta));
                    draw(api, &m, day);
                }
                _ => {}
            }
        }
    }
}
