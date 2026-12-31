#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod art;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod pulse;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod swarm;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{BLOB_LEN, Game, Record, Step, Tap};
    use crate::press::Press;
    use crate::view::{Seen, frame, hit, update};
    use cmf_wp2_app::{Api, BUTTON, HEART, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// One frame of the swarm.
    const FRAME_MS: u32 = 40;
    /// The swarm has come to rest: one soft pulse.
    const SETTLED: Pattern = Pattern::new(&[(380, 200), (0, 0)]);

    /// The heart sensor and the screen hold, kept in step with what the game wants.
    struct Sensor {
        api: &'static Api,
        heart: bool,
        screen: bool,
    }

    impl Sensor {
        fn follow(&mut self, g: &Game) {
            if g.wants_sensor() != self.heart {
                self.heart = g.wants_sensor();
                self.api.heart_rate(self.heart);
            }
            if g.wants_screen() != self.screen {
                self.screen = g.wants_screen();
                self.api.keep_screen_on(self.screen);
            }
        }

        fn off(&mut self) {
            if self.heart {
                self.api.heart_rate(false);
            }
            self.api.keep_screen_on(false);
            (self.heart, self.screen) = (false, false);
        }
    }

    fn draw(api: &'static Api, g: &Game) -> Option<Seen> {
        let mut screen = api;
        let seen = frame(&mut screen, g);
        api.show();
        seen
    }

    fn seed(api: &Api) -> u32 {
        let clock = api.time().map_or(0, |t| u32::from(t.hour) << 16 | u32::from(t.minute) << 8 | u32::from(t.second));
        api.now().wrapping_mul(2_654_435_761) ^ clock
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; BLOB_LEN + 1];
        let n = api.load(&mut blob);
        let record = if n > 0 { Record::load(&blob[..(n as usize).min(blob.len())]) } else { Record::default() };
        let mut g = Game::new(record, seed(api), api.now());
        let mut motor = Motor::new(api);
        let mut sensor = Sensor { api, heart: false, screen: false };
        let mut press = Press::default();
        let mut paused = false;
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        let mut seen = draw(api, &g);
        let mut next = api.now();
        loop {
            motor.update();
            let now = api.now();
            let frame_in = if seen.is_some() && !paused { (next.wrapping_sub(now) as i32).max(0) as u32 } else { u32::MAX };
            let wait = motor.wait().map_or(frame_in, |m| m.min(frame_in));
            if let Some(e) = api.event(wait) {
                match e.kind {
                    BUTTON => {
                        motor.off();
                        sensor.off();
                        return 0;
                    }
                    PAUSE => {
                        press.cancel();
                        motor.off();
                        g.pause();
                        paused = true;
                    }
                    RESUME => {
                        paused = false;
                        g.resume(api.now());
                        seen = draw(api, &g);
                        next = api.now();
                    }
                    HEART => g.heart(e.x != 0, i32::from(e.delta)),
                    TOUCH_DOWN if !paused => press.down(i32::from(e.x), i32::from(e.y)),
                    TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                    TOUCH_UP if !paused => {
                        let Some((x, y)) = press.up() else { continue };
                        let now = api.now();
                        if g.tap(hit(x, y, &g), now) == Tap::Begin {
                            motor.play(TICK);
                            // the sensor goes on here; a loader without it answers non-zero
                            let on = sensor.heart || api.heart_rate(true) == 0;
                            sensor.heart = on;
                            g.begin(on, now);
                            sensor.follow(&g);
                            seen = draw(api, &g);
                            next = now.wrapping_add(FRAME_MS);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let now = api.now();
            if paused || seen.is_none() || (now.wrapping_sub(next) as i32) < 0 {
                continue; // the motor's deadline, not a frame
            }
            next = now.wrapping_add(FRAME_MS);
            match g.tick(now) {
                Step::Nothing => {}
                Step::Frame => {
                    if let Some(seen) = seen.as_mut() {
                        let mut screen = api;
                        update(&mut screen, &g, seen);
                        api.show();
                    }
                }
                Step::Won => {
                    // on change: the app can be ended without notice
                    api.save(&g.record.save());
                    sensor.follow(&g);
                }
                Step::Screen(settled) => {
                    sensor.follow(&g);
                    if settled {
                        motor.play(SETTLED);
                    }
                    seen = draw(api, &g);
                }
            }
        }
    }
}
