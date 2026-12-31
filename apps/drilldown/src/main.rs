#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod levels;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod polar;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{BLOB_LEN, Game, Screen, Step, decode, encode};
    use crate::press::Press;
    use crate::view::{frame, on_button};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{DONE, DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// One game tick.
    const FRAME_MS: u32 = 33;
    /// After a slow frame, catch up at most this many ticks; beyond that the game slows down instead of jumping.
    const CATCH_UP: u32 = 3;
    /// With no ball in play the screen is held on this long after the last tap or crown turn.
    const AWAKE_MS: u32 = 30_000;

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

    /// Stores the best score if this game has raised it.
    fn keep(api: &Api, game: &mut Game, stored: &mut u32) {
        game.bank();
        if game.best != *stored {
            *stored = game.best;
            api.save(&encode(game.best)); // on change: the app can be ended without notice
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut screen = api;
        let mut motor = Motor::new(api); // dropped on return: the motor goes off
        let mut blob = [0u8; BLOB_LEN + 1];
        let n = api.load(&mut blob);
        let mut stored = if n > 0 { decode(&blob[..(n as usize).min(blob.len())]) } else { 0 };
        let mut game = Game::new(stored);
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        let mut seen = Some(frame(&mut screen, &game, None));
        api.show();
        let mut next = api.now().wrapping_add(FRAME_MS);
        let mut awake = Some(api.now().wrapping_add(AWAKE_MS));
        api.keep_screen_on(true);
        loop {
            motor.update();
            let now = api.now();
            let live = game.screen == Screen::Live;
            if !live && awake.is_some_and(|at| due(now, at)) {
                api.keep_screen_on(false);
                awake = None;
            }
            let until = |at: u32| (at.wrapping_sub(now) as i32).max(0) as u32;
            let left = if game.moving() { until(next) } else { awake.map_or(u32::MAX, until) };
            let wait = motor.wait().map_or(left, |m| m.min(left));
            if let Some(e) = api.event(wait) {
                let now = api.now();
                let was_moving = game.moving();
                let mut acted = false;
                match e.kind {
                    BUTTON => {
                        motor.off();
                        api.keep_screen_on(false);
                        keep(api, &mut game, &mut stored);
                        return 0;
                    }
                    PAUSE => {
                        press.cancel();
                        motor.off();
                        api.keep_screen_on(false);
                        game.pause();
                        keep(api, &mut game, &mut stored);
                        if !paused(api) {
                            return 0;
                        }
                        game.resume(api.now());
                        seen = Some(frame(&mut screen, &game, None));
                        api.show();
                        acted = true;
                    }
                    TOUCH_DOWN => {
                        press.down(i32::from(e.x), i32::from(e.y));
                        if game.screen == Screen::Live {
                            // a back swipe can end the app with no BUTTON, and it starts with this touch
                            keep(api, &mut game, &mut stored);
                        }
                    }
                    TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                    TOUCH_UP => {
                        if let Some((x, y)) = press.up() {
                            acted = true; // any tap keeps the screen on a while longer
                            if game.tap(on_button(x, y, game.screen), now) {
                                seen = Some(frame(&mut screen, &game, seen));
                                api.show();
                            }
                        }
                    }
                    CROWN => acted = game.crown(i32::from(e.delta)),
                    _ => {}
                }
                if acted {
                    let now = api.now();
                    awake = Some(now.wrapping_add(AWAKE_MS));
                    api.keep_screen_on(true);
                    if !was_moving {
                        next = now; // waking up from a still screen: the next tick is due now
                    }
                }
                continue;
            }
            let now = api.now();
            if !game.moving() || !due(now, next) {
                continue; // the motor's or the screen's deadline, not a tick
            }
            for _ in 0..CATCH_UP {
                match game.step(now) {
                    Step::Nothing => {}
                    Step::LostBall => motor.play(TICK),
                    Step::ChartCleared | Step::AllCleared => motor.play(DOUBLE),
                    Step::GameOver => motor.play(DONE),
                }
                next = next.wrapping_add(FRAME_MS);
                if !game.moving() || !due(now, next) {
                    break;
                }
            }
            if due(now, next) {
                next = now.wrapping_add(FRAME_MS);
            }
            if game.best != stored {
                keep(api, &mut game, &mut stored);
            }
            seen = Some(frame(&mut screen, &game, seen));
            api.show();
            if game.screen != Screen::Live {
                awake = Some(now.wrapping_add(AWAKE_MS));
            }
        }
    }
}
