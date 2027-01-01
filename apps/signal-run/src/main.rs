#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod tone;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{BLOB_LEN, Cue, Draw, Game, Out, Record};
    use crate::press::Press;
    use crate::tone::{self, BUZZ, BYTES, MISS, RATE_KHZ};
    use crate::view::{board, frame, hit};
    use cmf_wp2_app::{Api, BUTTON, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Off a game, the screen stays on this long after the last tap.
    const AWAKE_MS: u32 = 60_000;

    /// The loader reads PCM from the app block, not the stack.
    static mut PCM: [u8; BYTES] = [0; BYTES];

    /// The speaker, while Sound is on. A watch without one (the Watch 3 Pro, an older loader) answers non-zero.
    struct Speaker {
        api: &'static Api,
        open: bool,
    }

    impl Speaker {
        fn set(&mut self, on: bool) {
            if on && !self.open {
                self.open = self.api.audio_open(RATE_KHZ) == 0;
            } else if !on && self.open {
                self.api.audio_close();
                self.open = false;
            }
        }

        fn bell(&mut self, lamp: u8) {
            if !self.open {
                return;
            }
            // a tone still playing is cut, so the new one starts on time
            if self.api.audio_queued() > 0 {
                self.api.audio_close();
                self.api.audio_open(RATE_KHZ);
            }
            let pcm = unsafe { &mut *core::ptr::addr_of_mut!(PCM) };
            tone::bell(lamp, pcm);
            self.api.audio_write(pcm);
        }
    }

    fn draw(api: &'static Api, g: &Game, whole: bool) {
        let mut screen = api;
        if whole { frame(&mut screen, g) } else { board(&mut screen, g) }
        api.show();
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
        let mut speaker = Speaker { api, open: false };
        // Sound is offered only when the speaker opens; it stays open while Sound is on
        speaker.set(true);
        g.audio = speaker.open;
        speaker.set(g.record.sound);
        let mut motor = Motor::new(api);
        let mut press = Press::default();
        let mut paused = false;
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        let mut awake = api.now();
        let mut screen_on = true;
        api.keep_screen_on(true);
        draw(api, &g, true);
        loop {
            motor.update();
            let now = api.now();
            let mut wait = motor.wait().unwrap_or(u32::MAX);
            if !paused {
                wait = wait.min(g.wait(now).unwrap_or(u32::MAX));
                if screen_on && !g.playing() {
                    wait = wait.min(AWAKE_MS.saturating_sub(now.wrapping_sub(awake)));
                }
            }
            let out: Out = match api.event(wait) {
                Some(e) => match e.kind {
                    BUTTON => {
                        motor.off();
                        speaker.set(false);
                        api.keep_screen_on(false);
                        return 0;
                    }
                    PAUSE => {
                        press.cancel();
                        motor.off();
                        g.pause();
                        paused = true;
                        continue;
                    }
                    RESUME => {
                        paused = false;
                        g.resume(api.now());
                        draw(api, &g, true);
                        continue;
                    }
                    TOUCH_DOWN if !paused => {
                        press.down(i32::from(e.x), i32::from(e.y));
                        continue;
                    }
                    TOUCH_MOVE => {
                        press.moved(i32::from(e.x), i32::from(e.y));
                        continue;
                    }
                    TOUCH_UP if !paused => {
                        let Some((x, y)) = press.up() else { continue };
                        awake = api.now();
                        g.tap(hit(x, y, &g), awake)
                    }
                    _ => continue,
                },
                None if paused => continue,
                None => g.tick(api.now()),
            };
            match out.cue {
                Cue::Nothing => {}
                Cue::Tick => motor.play(TICK),
                Cue::Miss => motor.play(MISS),
                Cue::Lamp(l) => {
                    motor.play(BUZZ[l as usize]);
                    speaker.bell(l);
                }
            }
            if out.save {
                api.save(&g.record.save());
                speaker.set(g.record.sound);
            }
            match out.draw {
                Draw::Nothing => {}
                Draw::Board => draw(api, &g, false),
                Draw::Screen => draw(api, &g, true),
            }
            let want = g.playing() || api.now().wrapping_sub(awake) < AWAKE_MS;
            if want != screen_on {
                screen_on = want;
                api.keep_screen_on(want);
            }
        }
    }
}
