#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod chords;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::chords::{decode, encode, tap_steps, turned};
    use crate::press::Press;
    use crate::view::frame;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Both hands are on the guitar: the screen stays on this long after the last touch.
    const AWAKE_MS: u32 = 120_000;
    /// The chord is saved once the crown has been still this long, not on every step.
    const SETTLE_MS: u32 = 1000;

    struct App {
        api: &'static Api,
        pick: usize,
        saved: usize,
        touched: u32,
        awake: bool,
    }

    impl App {
        fn draw(&self) {
            let mut screen = self.api;
            frame(&mut screen, self.pick);
            self.api.show();
        }

        fn save(&mut self) {
            if self.saved != self.pick {
                self.api.save(&encode(self.pick));
                self.saved = self.pick;
            }
        }

        fn touch(&mut self) {
            self.touched = self.api.now();
            self.awake = true;
            self.api.keep_screen_on(true);
        }

        fn rest(&mut self) {
            self.save();
            self.awake = false;
            self.api.keep_screen_on(false);
        }

        // how long to sleep when nothing happens
        fn wait(&self) -> u32 {
            let since = self.api.now().wrapping_sub(self.touched);
            if self.saved != self.pick {
                SETTLE_MS.saturating_sub(since)
            } else if self.awake {
                AWAKE_MS.saturating_sub(since)
            } else {
                u32::MAX
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; 16];
        let n = api.load(&mut blob);
        let pick = if n > 0 { decode(&blob[..n as usize]) } else { 0 };
        let mut app = App { api, pick, saved: pick, touched: 0, awake: false };
        app.touch();
        app.draw();
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe does not turn the chord
        api.touch_moves(true);
        let mut press = Press::default();
        let mut paused = false;
        loop {
            let wait = if paused { u32::MAX } else { app.wait() };
            let Some(e) = api.event(wait) else {
                if app.saved != app.pick {
                    app.save();
                } else if app.awake && app.wait() == 0 {
                    app.rest();
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    app.rest();
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    app.rest();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    app.touch();
                    app.draw();
                }
                TOUCH_DOWN if !paused => press.down(e.x.into(), e.y.into()),
                TOUCH_MOVE => press.moved(e.x.into(), e.y.into()),
                TOUCH_UP | CROWN if !paused => {
                    let steps = match e.kind {
                        CROWN => i32::from(e.delta),
                        _ => match press.up(e.x.into(), e.y.into()) {
                            Some((x, _)) => tap_steps(x),
                            None => continue,
                        },
                    };
                    app.pick = turned(app.pick, steps);
                    app.touch();
                    app.draw();
                }
                _ => {}
            }
        }
    }
}
