#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod level;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::level::{BLOB, Filter, Level, Mode, NUDGE, Zero, mode, off, raw};
    use crate::press::Press;
    use crate::view::{Shown, View, button_hit};
    use cmf_wp2_app::{Api, BUTTON, MOTION, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{self, Motor, Pattern};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Tilting is no touch: the panel stays lit this long after the last tap or real movement.
    const AWAKE_MS: u32 = 60_000;
    /// "Too far off to zero" stays up this long.
    const REFUSED_MS: u32 = 2_000;
    /// Level: two short pulses.
    const LEVEL_BUZZ: Pattern = haptic::DOUBLE;

    struct App {
        api: &'static Api,
        view: View,
        filter: Filter,
        zero: Zero,
        level: Level,
        mode: Option<Mode>,
        motor: Motor,
        /// When the panel was last asked to stay lit, and the reading then.
        woke: u32,
        anchor: [i32; 2],
        /// The reading at the last batch, for the stillness check.
        last: [i32; 2],
        awake: bool,
        /// When the Zero button was refused.
        refused: Option<u32>,
    }

    impl App {
        fn wake(&mut self) {
            self.woke = self.api.now();
            if !self.awake {
                self.awake = true;
                self.api.keep_screen_on(true);
            }
        }

        fn idle(&mut self) {
            if self.awake && self.api.now().wrapping_sub(self.woke) > AWAKE_MS {
                self.awake = false;
                self.api.keep_screen_on(false);
            }
        }

        /// The current mode and its raw angles, once there is a sample.
        fn reading(&self) -> Option<(Mode, [i32; 2])> {
            let m = self.mode?;
            Some((m, raw(self.filter.get()?, m)))
        }

        /// Draws the reading; `batch`: a new batch of samples came in, so the level check advances too.
        fn frame(&mut self, batch: bool) {
            let Some((m, r)) = self.reading() else { return };
            let angle = self.zero.apply(m, r);
            let off = off(m, angle);
            if batch {
                let moved = (angle[0] - self.last[0]).abs().max((angle[1] - self.last[1]).abs());
                self.last = angle;
                if self.level.update(off, moved) {
                    self.motor.play(LEVEL_BUZZ);
                }
            } else {
                // a tap or a resume: the colour follows at once, the buzz waits for the batches
                self.level.on = off <= crate::level::LEVEL;
            }
            let moved = (angle[0] - self.anchor[0]).abs().max((angle[1] - self.anchor[1]).abs());
            if moved > NUDGE {
                self.anchor = angle;
                self.wake();
            }
            self.refused = self.refused.filter(|&t| self.api.now().wrapping_sub(t) < REFUSED_MS);
            let now = Shown { mode: m, angle, off, level: self.level.on, zeroed: self.zero.is_set(m), refused: self.refused.is_some() };
            let mut screen = self.api;
            self.view.draw(&mut screen, now);
            self.api.show();
        }

        fn samples(&mut self) {
            let Some(batch) = self.api.motion() else { return };
            for s in batch.samples() {
                self.filter.push(s.accel);
            }
            let Some(g) = self.filter.get() else { return };
            let m = mode(g, self.mode);
            if self.mode != Some(m) {
                self.mode = Some(m);
                self.level = Level::default();
                self.wake();
            }
            self.frame(true);
        }

        /// A tap: only the button acts, Zero or, once zeroed, Reset.
        fn tap(&mut self, x: i32, y: i32) {
            self.wake();
            if !button_hit(x, y) {
                return;
            }
            let Some((m, r)) = self.reading() else { return };
            if self.zero.is_set(m) {
                self.zero.clear(m);
            } else if !self.zero.set(m, r) {
                self.refused = Some(self.api.now());
                self.motor.play(haptic::TICK);
                self.frame(false);
                return;
            }
            self.refused = None;
            self.api.save(&self.zero.encode());
            self.level = Level::default();
            self.motor.play(haptic::TICK);
            self.frame(false);
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; BLOB + 1];
        let n = api.load(&mut blob);
        let zero = if n > 0 { Zero::decode(&blob[..n as usize]) } else { Zero::default() };
        let mut app = App {
            api,
            view: View::default(),
            filter: Filter::default(),
            zero,
            level: Level::default(),
            mode: None,
            motor: Motor::new(api),
            woke: 0,
            anchor: [0, 0],
            last: [0, 0],
            awake: false,
            refused: None,
        };
        let mut screen = api;
        if api.accelerometer(true) != 0 {
            // nothing moves on this screen: the panel sleeps as it would anywhere
            app.view.message(&mut screen, "Update the App Loader");
            api.show();
            loop {
                if api.event(u32::MAX).is_some_and(|e| e.kind == BUTTON) {
                    return 0;
                }
            }
        }
        app.wake();
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe is no tap
        api.touch_moves(true);
        let mut press = Press::default();
        app.view.message(&mut screen, "Hold still");
        api.show();
        loop {
            app.motor.update();
            let Some(e) = api.event(app.motor.wait().unwrap_or(1000)) else {
                app.idle();
                continue;
            };
            match e.kind {
                MOTION => {
                    app.samples();
                    app.idle();
                }
                TOUCH_DOWN => {
                    app.wake();
                    press.down(i32::from(e.x), i32::from(e.y));
                }
                TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                TOUCH_UP => {
                    if let Some((x, y)) = press.up(i32::from(e.x), i32::from(e.y)) {
                        app.tap(x, y);
                    }
                }
                PAUSE => {
                    press.cancel();
                    app.motor.off();
                    loop {
                        match api.event(u32::MAX).map(|e| e.kind) {
                            Some(RESUME) => break,
                            Some(BUTTON) => return quit(&mut app),
                            _ => {}
                        }
                    }
                    app.view.invalidate();
                    app.wake();
                    app.frame(false);
                }
                BUTTON => return quit(&mut app),
                _ => {}
            }
        }
    }

    fn quit(app: &mut App) -> i32 {
        app.motor.off();
        app.api.accelerometer(false);
        app.api.keep_screen_on(false);
        0
    }
}
