#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod app;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod bottle;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod chess;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod dice;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod dino;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod g2048;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod flappy;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod sudoku;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod gfx;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod snake;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod sprites;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod ttt;
#[cfg(test)]
mod shots;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::app::{App, Out};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Pattern, Player, HZ};

    /// The SDK `Motor` plus a strength scale in percent (the hub's haptic setting; 0 = off). Duty is clamped to 1000.
    struct Motor {
        api: &'static Api,
        pub player: Player,
        pct: u32,
    }

    impl Motor {
        fn new(api: &'static Api) -> Self {
            Motor { api, player: Player::default(), pct: 100 }
        }
        fn play(&mut self, p: Pattern) {
            if self.pct == 0 {
                return;
            }
            self.player.start(p, self.api.now());
            self.update();
        }
        fn update(&mut self) {
            if let Some(d) = self.player.poll(self.api.now()) {
                self.set(d);
            }
        }
        fn wait(&self) -> Option<u32> {
            self.player.wait(self.api.now())
        }
        fn off(&mut self) {
            self.player.stop();
            self.set(0);
        }
        fn set(&self, duty: u16) {
            let d = (duty as u32 * self.pct / 100).min(1000) as u16;
            if self.api.vibrate(d, HZ) != 0 {
                self.api.vibrate(0, HZ);
            }
        }
    }

    impl Drop for Motor {
        fn drop(&mut self) {
            self.off();
        }
    }

    /// No input for this long: stop ticking and let the screen sleep (the loader keeps a running app alive across
    /// screen-off and sends no PAUSE for it, so an animating game would otherwise burn battery behind a dark panel).
    const IDLE_MS: u32 = 90_000;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    // true on RESUME, false on BUTTON
    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn seed(api: &Api) -> u32 {
        let t = api.time().map_or(0, |t| (t.minute as u32 * 60 + t.second as u32) * 1000 + t.millis as u32);
        api.now().wrapping_mul(2_654_435_761) ^ t
    }

    fn apply(api: &Api, app: &mut App, motor: &mut Motor, mut screen: &Api, o: Out) -> bool {
        motor.pct = crate::app::HAP_PCT[app.hap as usize % 4];
        if let Some(p) = o.haptic {
            // one short pulse per event, never stacked: a tick that arrives while a pattern still plays is dropped
            if !(p == cmf_wp2_ui::haptic::TICK && motor.player.busy()) {
                motor.play(p);
            }
        }
        if o.save {
            api.save(&app.blob());
        }
        if o.exit {
            return true;
        }
        if o.redraw {
            app.draw(&mut screen);
            api.show();
        }
        false
    }

    fn main(api: &'static Api) -> i32 {
        let screen: &Api = api;
        let mut motor = Motor::new(api); // dropped on return: the motor goes off
        api.own_back(true); // BUTTON is "back": game -> hub, hub -> leave (ABI 1.3; older loaders just leave)
        let mut blob = [0u8; 64];
        let n = api.load(&mut blob).max(0) as usize;
        let mut app = App::new(&blob[..n.min(64)]);
        app.seed = seed(api);
        {
            let mut s = screen;
            app.draw(&mut s);
        }
        api.show();
        motor.pct = crate::app::HAP_PCT[app.hap as usize % 4];
        let mut next = api.now().wrapping_add(33);
        let mut last_in = api.now();
        let mut kept = false;
        loop {
            motor.update();
            let now = api.now();
            let since = now.wrapping_sub(last_in);
            let idle = since >= IDLE_MS;
            let awake = app.in_game() && !idle;
            if awake != kept {
                kept = awake;
                api.keep_screen_on(awake);
            }
            let p = if idle { 0 } else { app.period() };
            if p == 0 {
                next = now.wrapping_add(33);
            }
            let tick_left = if p == 0 { u32::MAX } else { (next.wrapping_sub(now) as i32).max(0) as u32 };
            // wake once at the idle deadline so the screen lock is released even in a game that never ticks
            let idle_left = if app.in_game() && !idle { IDLE_MS - since } else { u32::MAX };
            let left = tick_left.min(idle_left);
            let wait = motor.wait().map_or(left, |m| m.min(left));
            if let Some(e) = api.event(wait) {
                if matches!(e.kind, TOUCH_DOWN | TOUCH_UP | CROWN) {
                    if idle {
                        next = api.now().wrapping_add(33);
                    }
                    last_in = api.now();
                }
                app.seed = app.seed.wrapping_mul(1_664_525).wrapping_add(api.now() ^ (e.x as u32) << 8);
                let o = match e.kind {
                    BUTTON => {
                        if api.abi_minor >= 3 {
                            // the back swipe (x = 1, loader 3 on) is ignored inside a game; the crown press (x = 0) leaves
                            if app.in_game() && e.x == 1 {
                                Out::default()
                            } else {
                                app.back()
                            }
                        } else {
                            motor.off();
                            api.save(&app.blob());
                            return 0;
                        }
                    }
                    PAUSE => {
                        motor.off();
                        api.keep_screen_on(false);
                        kept = false;
                        api.save(&app.blob());
                        if !paused(api) {
                            return 0;
                        }
                        app.full();
                        next = api.now().wrapping_add(33);
                        last_in = api.now();
                        Out { redraw: true, ..Out::default() }
                    }
                    TOUCH_DOWN => app.touch(e.x as i32, e.y as i32, true),
                    TOUCH_UP => app.touch(e.x as i32, e.y as i32, false),
                    CROWN => app.crown(e.delta as i32),
                    _ => continue,
                };
                if apply(api, &mut app, &mut motor, screen, o) {
                    api.keep_screen_on(false);
                    return 0;
                }
                continue;
            }
            let now = api.now();
            if p == 0 || !due(now, next) {
                continue;
            }
            let mut o = app.tick();
            o.redraw = true;
            next = next.wrapping_add(p);
            if due(now, next) {
                next = now.wrapping_add(p);
            }
            if apply(api, &mut app, &mut motor, screen, o) {
                return 0;
            }
        }
    }
}
