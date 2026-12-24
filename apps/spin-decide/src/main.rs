#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod logic;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::logic::{Feedback, Game};
    use crate::view::frame;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{ALERT, DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const FRAME_MS: u32 = 45;

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    fn seed(api: &Api) -> u32 {
        let t = api
            .time()
            .map_or(0, |t| (t.minute as u32 * 60 + t.second as u32) * 1000 + t.millis as u32);
        api.now().wrapping_mul(2_654_435_761) ^ t
    }

    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn play_fb(motor: &mut Motor, fb: Feedback) {
        match fb {
            Feedback::None => {}
            Feedback::Tap | Feedback::Tick => motor.play(TICK),
            Feedback::Land => motor.play(DOUBLE),
            Feedback::Bang => motor.play(ALERT),
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut screen = api;
        let mut motor = Motor::new(api);
        let mut game = Game::new(seed(api));
        let (mut seen, _) = frame(&mut screen, &game, None);
        api.show();

        let mut last_tick = api.now();
        let mut next_frame = last_tick.wrapping_add(FRAME_MS);
        let mut dirty = false;

        loop {
            motor.update();
            let now = api.now();
            let animating = game.rolling;
            let frame_wait = if dirty {
                0
            } else if animating {
                (next_frame.wrapping_sub(now) as i32).max(0) as u32
            } else {
                u32::MAX
            };
            let wait = motor.wait().map_or(frame_wait, |m| m.min(frame_wait));
            let mut force_draw = dirty;

            if let Some(first) = api.event(wait) {
                let mut cur = Some(first);
                while let Some(e) = cur {
                    let ev_now = api.now();
                    match e.kind {
                        BUTTON => return 0,
                        PAUSE => {
                            motor.off();
                            if !paused(api) {
                                return 0;
                            }
                            let res_now = api.now();
                            last_tick = res_now;
                            next_frame = res_now.wrapping_add(FRAME_MS);
                            let (s, _) = frame(&mut screen, &game, None);
                            seen = s;
                            api.show();
                            dirty = false;
                            break;
                        }
                        CROWN if e.delta != 0 => {
                            let fb = game.crown(e.delta);
                            play_fb(&mut motor, fb);
                            if fb != Feedback::None {
                                dirty = true;
                                force_draw = true;
                            }
                        }
                        TOUCH_DOWN => {
                            let fb = game.tap(e.x as i32, e.y as i32);
                            play_fb(&mut motor, fb);
                            if fb != Feedback::None {
                                last_tick = ev_now;
                                dirty = true;
                                force_draw = true;
                            }
                        }
                        _ => {}
                    }
                    cur = api.event(0);
                }
            }

            let now = api.now();
            let animating_now = game.rolling;
            if animating_now && due(now, next_frame) {
                let dt = now.wrapping_sub(last_tick);
                last_tick = now;
                if animating && dt > 0 {
                    let fb = game.tick(dt);
                    play_fb(&mut motor, fb);
                    dirty = true;
                }
            } else if !animating_now {
                last_tick = now;
            }

            if (dirty || animating_now) && (force_draw || due(now, next_frame)) {
                let (next_seen, drew) = frame(&mut screen, &game, Some(seen));
                seen = next_seen;
                if drew {
                    api.show();
                }
                dirty = false;
                let stepped = next_frame.wrapping_add(FRAME_MS);
                next_frame = if due(now, stepped) {
                    now.wrapping_add(FRAME_MS)
                } else {
                    stepped
                };
            }
        }
    }
}
