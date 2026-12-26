#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

//! Fall alert: watches the accelerometer while the app is open; after a hard fall the watch buzzes and asks "Are
//! you OK?" for 30 s, and if nobody taps, FMC Companion on the phone sends a web request to a service the user picked
//! (detect.rs, flow.rs, phone.rs).

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod detect;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod flow;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod phone;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::detect::Detector;
    use crate::flow::{BUZZ_MS, Do, Flow, Guard, Stage};
    use crate::phone::{Kind, Phone};
    use crate::view;
    use cmf_wp2_app::{Api, BUTTON, MOTION, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{ALERT, Motor};
    use cmf_wp2_ui::{C, font};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Batches come every 200 ms; more than this between two = samples were lost.
    const GAP_MS: u32 = 400;

    static mut PHONE: Phone = Phone::new();

    fn draw(api: &'static Api, flow: &Flow, phone: &Phone) {
        let mut s = api;
        view::frame(&mut s, flow.stage, flow.left_s(api.now()), phone.note(), phone.alerting());
        api.show();
    }

    fn too_old(api: &'static Api) -> i32 {
        let mut s = api;
        cmf_wp2_ui::Surface::rect(&mut s, 0, 0, cmf_wp2_ui::SIZE, cmf_wp2_ui::SIZE, 0);
        font::centre(&mut s, C, 210, "App Loader too old", 0xFFFF);
        api.show();
        loop {
            if let Some(e) = api.event(u32::MAX) {
                if e.kind == BUTTON {
                    return 0;
                }
            }
        }
    }

    fn act(d: Do, phone: &mut Phone, now: u32) {
        match d {
            Do::Alert { test } => phone.post(if test { Kind::Test } else { Kind::Fall }, now),
            Do::Cancel => phone.cancel(now),
            Do::AllClear => phone.post(Kind::Ok, now),
        }
    }

    fn main(api: &'static Api) -> i32 {
        if api.accelerometer(true) != 0 {
            return too_old(api);
        }
        let phone = unsafe { &mut *core::ptr::addr_of_mut!(PHONE) };
        let mut det = Detector::new();
        let mut flow = Flow::default();
        let mut guard = Guard::default();
        let mut motor = Motor::new(api);
        let mut last_batch: Option<u32> = None;
        let mut buzzed = 0u32;
        let mut paused = false;
        let mut dirty = true;
        let mut shown = phone.note();
        phone.start(api.now());
        let mut buf = [0u8; MSG_MAX];
        loop {
            let now = api.now();
            while let Some(m) = api.recv(&mut buf) {
                phone.take(m, now);
            }
            phone.due(now, |m| api.send(m) != -11);
            if let Some(d) = flow.tick(now) {
                act(d, phone, now);
                dirty = true;
            }
            guard.seen(flow.stage, now);
            let asking = matches!(flow.stage, Stage::Ask { .. });
            if asking && !paused && now.wrapping_sub(buzzed) >= BUZZ_MS && !motor.player.busy() {
                motor.play(ALERT);
                buzzed = now;
                dirty = true; // the countdown's next second
            }
            motor.update();
            if phone.note() != shown {
                shown = phone.note();
                dirty = true;
            }
            if dirty && !paused {
                api.keep_screen_on(flow.stage != Stage::Watch);
                draw(api, &flow, phone);
                dirty = false;
            }
            let wait = phone.wait(now).min(flow.wait(now)).min(motor.wait().unwrap_or(u32::MAX));
            let Some(e) = api.event(wait) else { continue };
            let now = api.now();
            match e.kind {
                MOTION => {
                    let Some(m) = api.motion() else { continue };
                    if last_batch == Some(m.ms) {
                        continue;
                    }
                    if last_batch.is_some_and(|t| m.ms.wrapping_sub(t) > GAP_MS) {
                        det.gap();
                    }
                    last_batch = Some(m.ms);
                    let mut fell = false;
                    for s in m.samples() {
                        fell |= det.feed(s.accel);
                    }
                    if fell && flow.fall(now) {
                        phone.cancel(now); // a test in progress
                        buzzed = now.wrapping_sub(BUZZ_MS);
                        dirty = true;
                        guard.seen(flow.stage, now);
                    }
                }
                TOUCH_DOWN if !paused => {
                    let (timer, counts) = flow.touch(&mut guard, now);
                    if let Some(d) = timer {
                        act(d, phone, now);
                        dirty = true;
                    }
                    if !counts {
                        continue;
                    }
                    let on = view::on_button(i32::from(e.x), i32::from(e.y));
                    match flow.stage {
                        Stage::Watch if on => flow.test(now),
                        // anywhere on the question counts
                        Stage::Ask { .. } => {
                            if let Some(d) = flow.ok() {
                                act(d, phone, now);
                            }
                            motor.off();
                        }
                        Stage::Alerted { .. } if on => {
                            if let Some(d) = flow.ok() {
                                act(d, phone, now);
                            }
                        }
                        _ => {}
                    }
                    if flow.stage == Stage::Watch {
                        buzzed = 0;
                    }
                    guard.seen(flow.stage, now);
                    dirty = true;
                }
                BUTTON => {
                    if flow.stage == Stage::Watch {
                        motor.off();
                        api.keep_screen_on(false);
                        return 0;
                    }
                    // the crown while asking or alerted is "I'm OK", never a silent exit
                    if let Some(d) = flow.ok() {
                        act(d, phone, now);
                    }
                    guard.seen(flow.stage, now);
                    motor.off();
                    dirty = true;
                }
                PAUSE => {
                    paused = true;
                    motor.off();
                    det.gap();
                }
                RESUME => {
                    paused = false;
                    last_batch = None;
                    if flow.stage == Stage::Watch && !phone.alerting() {
                        phone.start(now);
                    }
                    dirty = true;
                }
                _ => {}
            }
        }
    }
}
