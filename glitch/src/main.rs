#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod app;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod bottle;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod dice;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod dino;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod g2048;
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
    use cmf_wp2_ui::haptic::Motor;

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
        if let Some(p) = o.haptic {
            motor.play(p);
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
        api.keep_screen_on(app.in_game());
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
        let mut next = api.now().wrapping_add(33);
        loop {
            motor.update();
            let now = api.now();
            let p = app.period();
            if p == 0 {
                next = now.wrapping_add(33);
            }
            let left = if p == 0 { u32::MAX } else { (next.wrapping_sub(now) as i32).max(0) as u32 };
            let wait = motor.wait().map_or(left, |m| m.min(left));
            if let Some(e) = api.event(wait) {
                app.seed = app.seed.wrapping_mul(1_664_525).wrapping_add(api.now() ^ (e.x as u32) << 8);
                let o = match e.kind {
                    BUTTON => {
                        if api.abi_minor >= 3 {
                            app.back()
                        } else {
                            motor.off();
                            api.save(&app.blob());
                            return 0;
                        }
                    }
                    PAUSE => {
                        motor.off();
                        api.keep_screen_on(false);
                        api.save(&app.blob());
                        if !paused(api) {
                            return 0;
                        }
                        app.full();
                        next = api.now().wrapping_add(33);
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
