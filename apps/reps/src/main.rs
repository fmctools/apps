#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod count;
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
    use crate::model::{Buzz, Field, Model, Screen, END_CONFIRM_MS};
    use crate::press::Press;
    use crate::view::{Hit, frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MOTION, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Strong enough to feel mid-squat.
    const REP: Pattern = Pattern::new(&[(800, 70), (0, 0)]);
    const SET_DONE: Pattern = Pattern::new(&[(1000, 260), (0, 120), (1000, 260), (0, 120), (1000, 260), (0, 0)]);
    /// A longer silence between batches than this (the app was behind a popup): the rep under way is dropped.
    const GAP_MS: u32 = 600;

    struct App {
        api: &'static Api,
        m: Model,
        motor: Motor,
        missing: bool,
        batch: Option<u32>,
    }

    impl App {
        fn draw(&self) {
            let mut screen = self.api;
            frame(&mut screen, &self.m, self.missing);
            self.api.show();
        }

        // the sensor and the lit panel only while counting
        fn counting(&mut self, on: bool) {
            self.batch = None;
            self.api.keep_screen_on(on);
            let r = self.api.accelerometer(on);
            if on {
                self.missing = r != 0;
            }
        }

        fn start(&mut self) {
            self.m.start();
            self.counting(true);
        }

        fn stop(&mut self) {
            self.counting(false);
        }

        /// A set ended: the count is saved at once, not only on a clean exit.
        fn set_over(&mut self) {
            self.stop();
            self.api.save(&self.m.encode());
        }

        fn motion(&mut self) -> bool {
            let Some(batch) = self.api.motion() else { return false };
            match self.batch {
                Some(ms) if ms == batch.ms => return false,
                Some(ms) if batch.ms.wrapping_sub(ms) > GAP_MS => self.m.counter.interrupt(),
                _ => {}
            }
            self.batch = Some(batch.ms);
            let mut changed = false;
            for s in batch.samples() {
                match self.m.sample(s.accel) {
                    Some(Buzz::Rep) => self.motor.play(REP),
                    Some(Buzz::SetDone) => {
                        self.motor.play(SET_DONE);
                        self.set_over();
                    }
                    None => continue,
                }
                changed = true;
            }
            changed
        }

        fn tap(&mut self, x: i32, y: i32) -> bool {
            match hit(&self.m, x, y) {
                Some(Hit::Exercise) => self.m.field = Field::Exercise,
                Some(Hit::Target) => self.m.field = Field::Target,
                Some(Hit::Start) | Some(Hit::Next) => self.start(),
                Some(Hit::End) if self.missing => {
                    self.stop();
                    self.m.change();
                }
                Some(Hit::End) => {
                    if self.m.end_tap(self.api.now()) {
                        self.m.finish();
                        self.set_over();
                    }
                }
                Some(Hit::Change) => self.m.change(),
                None => return false,
            }
            true
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; 16];
        let n = api.load(&mut blob).clamp(0, blob.len() as i32) as usize;
        let today = api.time().filter(|t| t.year >= 2024).map(|t| (t.year, t.month, t.day));
        let m = Model::new(&blob[..n], today);
        let loaded = m.encode();
        let mut app = App { api, m, motor: Motor::new(api), missing: false, batch: None };
        app.draw();
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe is no tap
        api.touch_moves(true);
        let mut press = Press::default();
        let mut paused = false;
        loop {
            app.motor.update();
            if app.m.end_lapse(api.now()) {
                app.draw();
            }
            let mut wait = if paused { u32::MAX } else { app.motor.wait().unwrap_or(u32::MAX) };
            if let Some(t) = app.m.end_armed {
                wait = wait.min(END_CONFIRM_MS.saturating_sub(api.now().wrapping_sub(t)).max(1));
            }
            let Some(e) = api.event(wait) else { continue };
            let redraw = match e.kind {
                BUTTON => break,
                PAUSE => {
                    press.cancel();
                    app.motor.off();
                    paused = true;
                    false
                }
                RESUME => {
                    paused = false;
                    app.batch = None;
                    app.m.counter.interrupt();
                    true
                }
                _ if paused => false,
                CROWN => {
                    app.m.crown(e.delta);
                    app.m.screen == Screen::Pick
                }
                TOUCH_DOWN => {
                    press.down(e.x.into(), e.y.into());
                    false
                }
                TOUCH_MOVE => {
                    press.moved(e.x.into(), e.y.into());
                    false
                }
                TOUCH_UP => match press.up(e.x.into(), e.y.into()) {
                    Some((x, y)) => app.tap(x, y),
                    None => false,
                },
                MOTION => app.motion(),
                _ => false,
            };
            if redraw {
                app.draw();
            }
        }
        app.stop();
        app.motor.off();
        if app.m.encode() != loaded {
            api.save(&app.m.encode());
        }
        0
    }
}
