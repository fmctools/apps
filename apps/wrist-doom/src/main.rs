// wp2_sim: the same device code runs in the host simulator (`make sim APP=watchdoom`)
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod logic;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::logic::{
        decode_best, draw_end, draw_title, encode_best, Game, Gfx, State, EV_HURT, EV_KILL, EV_PICKUP, EV_SHOT, EV_WIN,
        FRAME_MS,
    };
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!(); // needs icon.svg next to Cargo.toml

    const HZ: u16 = 31; // the stock motor PWM frequency

    /// Lets the pure renderer in `logic.rs` draw through the watch's `Api`.
    struct Screen<'a>(&'a Api);

    impl Gfx for Screen<'_> {
        fn rect(&mut self, x: i16, y: i16, w: u16, h: u16, c: u16) {
            self.0.rect(x, y, w, h, c);
        }
        fn text(&mut self, x: i16, y: i16, s: &str, c: u16) {
            self.0.text(x, y, s, c);
        }
    }

    // Wrapping-safe time maths: `now()` wraps after about 50 days.
    fn remaining(t: u32, now: u32) -> u32 {
        (t.wrapping_sub(now) as i32).max(0) as u32
    }
    fn due(t: u32, now: u32) -> bool {
        (now.wrapping_sub(t) as i32) >= 0
    }

    /// Start a short motor pulse. The event loop stops it when `end` is due.
    fn buzz(api: &Api, duty: u16, ms: u32, end: &mut Option<u32>) {
        if api.vibrate(duty, HZ) == 0 {
            *end = Some(api.now().wrapping_add(ms));
        } else {
            api.vibrate(0, HZ); // -4 means locked: clear it and skip this pulse
            *end = None;
        }
    }

    fn feel(api: &Api, ev: u8, end: &mut Option<u32>) {
        if (ev & EV_HURT) != 0 {
            buzz(api, 700, 60, end);
        } else if (ev & (EV_KILL | EV_WIN)) != 0 {
            buzz(api, 650, 120, end);
        } else if (ev & EV_PICKUP) != 0 {
            buzz(api, 300, 30, end);
        } else if (ev & EV_SHOT) != 0 {
            buzz(api, 400, 25, end);
        }
    }

    /// A stock popup covers the app: wait for it to go away. false = the button was pressed.
    fn wait_resume(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    /// Draw a screen and wait for a tap. `min_ms` ignores taps for a moment, so that a tap
    /// aimed at the game does not skip the "you died" screen. false = the button was pressed.
    fn wait_tap(api: &Api, min_ms: u32, redraw: &dyn Fn(&mut Screen<'_>)) -> bool {
        let mut gfx = Screen(api);
        redraw(&mut gfx);
        api.show();
        let t0 = api.now();
        loop {
            let Some(e) = api.event(u32::MAX) else { continue };
            match e.kind {
                BUTTON => return false,
                PAUSE => {
                    if !wait_resume(api) {
                        return false;
                    }
                    redraw(&mut gfx);
                    api.show();
                }
                TOUCH_DOWN if api.now().wrapping_sub(t0) >= min_ms => return true,
                _ => {}
            }
        }
    }

    /// Run one game until it is won or lost. false = the player left with the button.
    fn play(api: &Api, game: &mut Game) -> bool {
        let mut gfx = Screen(api);
        let mut buzz_end: Option<u32> = None;
        game.render(&mut gfx);
        api.show();
        let mut next = api.now().wrapping_add(FRAME_MS);
        loop {
            // Sleep until the next frame, or until a motor pulse has to stop, or until an input arrives.
            let now = api.now();
            let mut wait = remaining(next, now);
            if let Some(t) = buzz_end {
                wait = wait.min(remaining(t, now));
            }
            if let Some(e) = api.event(wait) {
                match e.kind {
                    BUTTON => {
                        api.vibrate(0, HZ);
                        return false;
                    }
                    PAUSE => {
                        api.vibrate(0, HZ);
                        buzz_end = None;
                        if !wait_resume(api) {
                            return false;
                        }
                        game.render(&mut gfx);
                        api.show();
                        next = api.now().wrapping_add(FRAME_MS);
                        continue;
                    }
                    CROWN => game.turn(e.delta as i32),
                    TOUCH_DOWN => {
                        let ev = game.touch(e.x as i32, e.y as i32);
                        feel(api, ev, &mut buzz_end);
                    }
                    _ => {}
                }
            }
            let now = api.now();
            if let Some(t) = buzz_end {
                if due(t, now) {
                    api.vibrate(0, HZ);
                    buzz_end = None;
                }
            }
            if !due(next, now) {
                continue; // an input woke us early: keep waiting for the frame
            }
            next = now.wrapping_add(FRAME_MS);
            let ev = game.step();
            feel(api, ev, &mut buzz_end);
            game.render(&mut gfx);
            api.show();
            if game.state != State::Playing {
                api.vibrate(0, HZ);
                return true;
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        api.rect(0, 0, api.width, api.height, 0x0000); // black = pixels off on the AMOLED

        // saved best time; garbage loads as "none"
        let mut blob = [0u8; 8];
        let len = api.load(&mut blob).max(0) as usize;
        let mut best = if len > 0 && len <= blob.len() { decode_best(&blob[..len]) } else { None };

        if !wait_tap(api, 0, &|g: &mut Screen<'_>| draw_title(g, best)) {
            return 0;
        }
        loop {
            let mut game = Game::new(api.now());
            if !play(api, &mut game) {
                return 0;
            }
            if game.state == State::Won {
                let t = game.time_ms();
                if best.map_or(true, |b| t < b) {
                    best = Some(t);
                    let _ = api.save(&encode_best(t)); // save on change, never per frame
                }
            }
            if !wait_tap(api, 800, &|g: &mut Screen<'_>| draw_end(g, &game, best)) {
                return 0;
            }
        }
    }
}
