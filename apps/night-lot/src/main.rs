#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod maze;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod physics;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod tilt;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(test)]
mod plan;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{BLOB_LEN, Buzz, Fx, Game, Screen, TICK_MS};
    use crate::press::Press;
    use crate::view::{Seen, frame, hit, update};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MOTION, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// After a slow frame, catch up at most this many ticks; beyond that the game slows down instead of jumping.
    const CATCH_UP: u32 = 3;
    /// Under the lamp: two short pulses and a longer, softer one.
    const LAMP_BUZZ: Pattern = Pattern::new(&[(400, 30), (0, 80), (400, 30), (0, 80), (600, 160), (0, 0)]);

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    struct App {
        api: &'static Api,
        game: Game,
        motor: Motor,
        seen: Seen,
        /// What the watch was last asked for: the screen held on, the motion sensor.
        hold: bool,
        motion: bool,
        /// The sensor batch last used: the same clock value twice is the same batch.
        batch: Option<u32>,
        /// When the next tick of play is due.
        next: u32,
    }

    impl App {
        fn draw(&mut self) {
            let mut screen = self.api;
            self.seen = frame(&mut screen, &self.game);
            self.api.show();
        }

        /// Carries out what the game asked for, then brings the screen hold and the sensor in line with its state.
        fn apply(&mut self, fx: Fx) {
            let was_play = self.hold;
            match fx.buzz {
                Buzz::None => {}
                Buzz::Wall => self.motor.play(TICK),
                Buzz::Lamp => self.motor.play(LAMP_BUZZ),
            }
            if fx.save {
                // on change: the app can be ended without notice
                let blob = self.game.save();
                self.api.save(&blob);
            }
            if fx.redraw {
                self.draw();
            }
            // tilting is no touch: the panel is held on while the ball is in play and let go everywhere else
            if self.hold != self.game.holds_screen() {
                self.hold = !self.hold;
                self.api.keep_screen_on(self.hold);
            }
            if self.motion != self.game.wants_motion() {
                self.motion = !self.motion;
                self.api.accelerometer(self.motion);
                self.batch = None;
            }
            if self.hold && !was_play {
                self.next = self.api.now().wrapping_add(TICK_MS);
            }
        }

        fn samples(&mut self) {
            let Some(m) = self.api.motion() else { return };
            if self.batch == Some(m.ms) {
                return;
            }
            self.batch = Some(m.ms);
            let mut batch = [[0i16; 3]; cmf_wp2_app::MOTION_SAMPLES];
            let n = m.samples().len();
            for (to, from) in batch.iter_mut().zip(m.samples()) {
                *to = from.accel;
            }
            let fx = self.game.samples(&batch[..n], self.api.now());
            self.apply(fx);
        }

        /// The ticks of play that are due, then the ball and the clock where they changed.
        fn play(&mut self) {
            let now = self.api.now();
            if self.game.screen != Screen::Play || !due(now, self.next) {
                return;
            }
            for _ in 0..CATCH_UP {
                let fx = self.game.tick(now);
                self.next = self.next.wrapping_add(TICK_MS);
                let ended = fx.redraw;
                self.apply(fx);
                if ended {
                    return;
                }
                if !due(now, self.next) {
                    break;
                }
            }
            if due(now, self.next) {
                self.next = now.wrapping_add(TICK_MS);
            }
            let mut screen = self.api;
            if update(&mut screen, &self.game, &mut self.seen) {
                self.api.show();
            }
        }

        fn quit(&mut self) -> i32 {
            self.motor.off();
            self.api.accelerometer(false);
            self.api.keep_screen_on(false);
            0
        }
    }

    fn main(api: &'static Api) -> i32 {
        // an older loader has no motion for apps: say so, on a screen that sleeps like any other
        let sensor = api.accelerometer(true) == 0;
        api.accelerometer(false);
        let mut game = Game::new(sensor);
        let mut blob = [0u8; BLOB_LEN + 1];
        let n = api.load(&mut blob);
        game.load(if n > 0 { &blob[..(n as usize).min(blob.len())] } else { &[] });
        let mut app = App { api, game, motor: Motor::new(api), seen: Seen::default(), hold: false, motion: false, batch: None, next: 0 };
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe is no tap
        api.touch_moves(true);
        let mut press = Press::default();
        let mut covered = false;
        app.draw();
        loop {
            app.motor.update();
            let now = api.now();
            let tick = if app.game.screen == Screen::Play && !covered { (app.next.wrapping_sub(now) as i32).max(0) as u32 } else { u32::MAX };
            let wait = app.motor.wait().map_or(tick, |m| m.min(tick));
            if let Some(e) = api.event(wait) {
                match e.kind {
                    BUTTON => return app.quit(),
                    PAUSE => {
                        press.cancel();
                        app.motor.off();
                        covered = true;
                        let fx = app.game.covered();
                        app.apply(fx);
                    }
                    RESUME => {
                        covered = false;
                        // play never goes straight on: it was paused, and the pause screen waits for a tap
                        app.draw();
                    }
                    MOTION if !covered => app.samples(),
                    CROWN if !covered => {
                        let fx = app.game.crown(e.delta);
                        app.apply(fx);
                    }
                    TOUCH_DOWN if !covered => press.down(i32::from(e.x), i32::from(e.y)),
                    TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                    TOUCH_UP if !covered => {
                        if let Some((x, y)) = press.up() {
                            let fx = app.game.tap(hit(x, y, &app.game), api.now());
                            app.apply(fx);
                        }
                    }
                    _ => {}
                }
            }
            if !covered {
                app.play();
            }
        }
    }
}
