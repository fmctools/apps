#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod big;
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
    use crate::model::{BLOB_MAX, Model, Press};
    use crate::press;
    use crate::view::{Hit, frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{ALERT, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Outside a rest the screen stays on this long after the last turn or tap; during a rest it stays on.
    const AWAKE_MS: u32 = 20_000;

    struct App {
        api: &'static Api,
        m: Model,
        motor: Motor,
        /// Since when the screen is kept on, outside a rest; `None` once it may go off.
        awake_from: Option<u32>,
    }

    impl App {
        fn draw(&self) {
            let mut screen = self.api;
            frame(&mut screen, &self.m, self.api.now());
            self.api.show();
        }

        fn wake(&mut self) {
            self.api.keep_screen_on(true);
            self.awake_from = Some(self.api.now());
        }

        fn save(&self) {
            let mut blob = [0u8; BLOB_MAX];
            let n = self.m.save(&mut blob);
            self.api.save(&blob[..n]);
        }

        /// The rest ran out: buzz, show it, keep the screen on a while to see it.
        fn check_rest(&mut self) {
            if self.m.finished(self.api.now()) {
                self.motor.play(ALERT);
                self.wake();
                self.draw();
            }
        }

        fn wait(&self) -> u32 {
            let now = self.api.now();
            let awake = self.awake_from.map_or(u32::MAX, |from| AWAKE_MS.saturating_sub(now.wrapping_sub(from)));
            awake.min(self.m.wait(now).unwrap_or(u32::MAX)).min(self.motor.wait().unwrap_or(u32::MAX))
        }

        /// No event came: a second of the rest went by, or the screen may go off.
        fn idle(&mut self) {
            if self.m.resting() {
                self.draw();
            }
            self.check_rest();
            if let Some(from) = self.awake_from {
                if !self.m.resting() && self.api.now().wrapping_sub(from) >= AWAKE_MS {
                    self.api.keep_screen_on(false);
                    self.awake_from = None;
                }
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut app = App { api, m: Model::new(), motor: Motor::new(api), awake_from: None };
        let mut blob = [0u8; BLOB_MAX];
        let n = api.load(&mut blob);
        if n > 0 {
            app.m.load(&blob[..n as usize], api.now());
        }
        app.wake();
        app.draw();
        let mut paused = false;
        let mut finger = press::Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        loop {
            app.motor.update();
            let wait = if paused { u32::MAX } else { app.wait() };
            let Some(e) = api.event(wait) else {
                if !paused {
                    app.idle();
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    finger.cancel();
                    app.motor.off();
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    finger.cancel();
                    app.motor.off();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    app.wake();
                    app.draw();
                    app.check_rest();
                }
                TOUCH_DOWN if !paused => finger.down(i32::from(e.x), i32::from(e.y)),
                TOUCH_MOVE => finger.moved(i32::from(e.x), i32::from(e.y)),
                TOUCH_UP if !paused => {
                    let Some((x, y)) = finger.up() else { continue };
                    app.wake();
                    match hit(x, y) {
                        Hit::Field(f) => app.m.pick(f),
                        Hit::Button => {
                            if app.m.press(api.now()) == Press::SetDone {
                                app.motor.play(TICK);
                            }
                            app.save();
                        }
                    }
                    app.draw();
                }
                CROWN if !paused => {
                    app.wake();
                    if app.m.turn(i32::from(e.delta), api.now()) {
                        app.save();
                    }
                    app.draw();
                }
                _ => {}
            }
        }
    }
}
