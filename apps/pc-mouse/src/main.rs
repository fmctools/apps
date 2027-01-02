#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

//! PC Mouse: the watch is a trackpad for a PC. A swipe moves the pointer, a tap is a left click, a still hold
//! starts a drag, the LMB / RMB buttons click, the arrow buttons and the crown scroll. `gesture.rs` turns touches
//! into commands, `phone.rs` sends them through FMC Companion to the PC server (an `https://` address set on the
//! phone), `view.rs` draws the screen.

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod gesture;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod phone;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::gesture::{Btn, CROWN_NOTCHES, Gestures};
    use crate::phone::{Act, Item, Phone, Status};
    use crate::view::{self, State};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::color::WHITE;
    use cmf_wp2_ui::haptic::{DOUBLE, Motor, TICK};
    use cmf_wp2_ui::{C, font};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    static mut PHONE: Phone = Phone::new();
    static mut GEST: Gestures = Gestures::new();

    /// A loader without touch moves (older than ABI 1.2 / op 0x20): no drags can be followed, so the app says so
    /// and leaves.
    fn too_old(api: &'static Api) -> i32 {
        let mut s = api;
        cmf_wp2_ui::Surface::rect(&mut s, 0, 0, cmf_wp2_ui::SIZE, cmf_wp2_ui::SIZE, 0);
        font::centre(&mut s, C, 180, "Update the", WHITE.rgb565());
        font::centre(&mut s, C, 206, "App Loader", WHITE.rgb565());
        font::centre(&mut s, C, 252, "for touch moves", 0x8C71);
        api.show();
        loop {
            if let Some(e) = api.event(u32::MAX)
                && e.kind == BUTTON
            {
                return 0;
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        // Touch moves: -22 on a loader that has none. (The simulator does not model the call and answers -95,
        // but feeds TOUCH_MOVE from its script, so anything else goes on.)
        if api.touch_moves(true) == -22 {
            return too_old(api);
        }
        // The app owns "back": the whole screen is a touchpad, so the stock right-swipe drag (which starts at the
        // left rim) must not take the finger. Only the crown press leaves.
        api.own_back(true);
        api.swipe_back(false);

        let phone = unsafe { &mut *core::ptr::addr_of_mut!(PHONE) };
        let gest = unsafe { &mut *core::ptr::addr_of_mut!(GEST) };
        let mut motor = Motor::new(api);
        let mut buf = [0u8; MSG_MAX];
        let mut last_frame: Option<(Status, u8, bool, [bool; 4])> = None;
        let mut last_dot: Option<((i32, i32), bool, bool)> = None;
        phone.reload(api.now());
        loop {
            let now = api.now();
            while let Some(m) = api.recv(&mut buf) {
                phone.take(m, now);
            }
            phone.due(now, |m| api.send(m) != -11);

            // Timers: a still hold starts a drag, a held scroll button repeats.
            if let Some(item) = gest.tick(now) {
                if matches!(item.act, Some(Act::Down(_))) {
                    motor.play(DOUBLE);
                }
                phone.push(item, now);
            }
            motor.update();

            let state = State {
                status: phone.status(),
                gain: phone.gain(),
                dragging: gest.dragging(),
                touching: gest.touching_pad(),
                dot: gest.dot(),
                pressed: Btn::ALL.map(|b| gest.pressed(b, now)),
            };
            let fk = view::frame_key(&state);
            if last_frame != Some(fk) {
                let mut s = api;
                view::frame(&mut s, &state);
                api.show();
                last_frame = Some(fk);
                last_dot = Some(view::dot_key(&state));
            } else {
                let dk = view::dot_key(&state);
                if last_dot != Some(dk) {
                    let mut s = api;
                    if let Some((old, _, _)) = last_dot {
                        view::erase_dot(&mut s, old);
                    }
                    view::draw_dot(&mut s, state.dot, state.touching, state.dragging);
                    api.show();
                    last_dot = Some(dk);
                }
            }

            let wait = phone.wait(now).min(gest.wait(now)).min(motor.wait().unwrap_or(u32::MAX));
            let Some(e) = api.event(wait) else {
                continue;
            };
            let now = api.now();
            match e.kind {
                TOUCH_DOWN => {
                    if let Some(item) = gest.down(i32::from(e.x), i32::from(e.y), now) {
                        motor.play(TICK);
                        phone.push(item, now);
                    }
                }
                TOUCH_MOVE => {
                    if let Some(item) = gest.moved(i32::from(e.x), i32::from(e.y), i32::from(phone.gain())) {
                        phone.push(item, now);
                    }
                }
                TOUCH_UP => {
                    if let Some(item) = gest.up(now) {
                        motor.play(TICK);
                        phone.push(item, now);
                    }
                }
                CROWN if e.delta != 0 => {
                    // The crown is the fine scroll wheel: one wheel step per detent, up for a turn up.
                    phone.push(Item::act(Act::Scroll(i16::from(e.delta.signum()) * CROWN_NOTCHES)), now);
                }
                BUTTON => {
                    // The crown press (swipe_back(false) drops the swipe's BUTTON): let go of a held drag, best
                    // effort, and leave at once.
                    motor.off();
                    if let Some(item) = gest.interrupt() {
                        phone.farewell(item, |m| api.send(m) != -11);
                    }
                    return 0;
                }
                PAUSE => {
                    motor.off();
                    // A drag held across the popup must let go: the stub still delivers what is queued, even
                    // without the reply.
                    if let Some(item) = gest.interrupt() {
                        phone.farewell(item, |m| api.send(m) != -11);
                    }
                    loop {
                        match api.event(u32::MAX).map(|e| e.kind) {
                            Some(RESUME) => break,
                            Some(BUTTON) => return 0,
                            _ => {}
                        }
                    }
                    last_frame = None;
                    last_dot = None;
                    phone.reload(api.now());
                }
                RESUME => {
                    last_frame = None;
                    last_dot = None;
                    phone.reload(api.now());
                }
                _ => {}
            }
        }
    }
}
