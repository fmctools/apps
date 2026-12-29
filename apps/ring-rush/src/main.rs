#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod career;
mod game;
#[cfg(test)]
mod tests;
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::{game::*, view};
    use cmf_wp2_app::{Api, BUTTON, CROWN, FROM_SWIPE, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{DONE, DOUBLE, Motor, Pattern, TICK};
    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    fn main(api: &'static Api) -> i32 {
        // The loader otherwise treats a crown click as an exit request.
        api.own_back(true);
        let mut motor = Motor::new(api);
        let mut screen = api;
        let mut bytes = [0; crate::career::SAVE_LEN];
        let n = api.load(&mut bytes);
        let mut saved = Save::load(bytes.get(..n as usize).unwrap_or_default());
        let mut game = Game::new(
            saved,
            api.now()
                ^ api
                    .time()
                    .map_or(0, |t| t.second as u32 * 1000 + t.minute as u32 * 60000),
        );
        let mut last = None;
        let mut clock = api.now();
        let mut over = clock;
        let mut cue = Cue::Quiet;
        'app: loop {
            motor.update();
            let now = api.now();
            let playing = game.mode == Mode::Play;
            // A short title animation, then sleep until input.
            let intro = game.mode == Mode::Ready && game.save.effects && game.intro < 20000;
            let changed = last.as_ref().is_none_or(|g: &Game| g.mode != game.mode);
            if changed {
                api.keep_screen_on(playing);
                clock = now;
            }
            let tick = playing && now.wrapping_sub(clock) >= 30;
            let animate = intro && now.wrapping_sub(clock) >= 65;
            if animate {
                game.intro += now.wrapping_sub(clock).min(130);
                clock = now;
            }
            if tick {
                // Bound catch-up to 100 ms. Keep fractional steps across frames.
                let elapsed = now.wrapping_sub(clock).min(100);
                clock = now.wrapping_sub(elapsed % STEP);
                for _ in 0..elapsed / STEP {
                    cue = cue.max(game.step());
                    if game.mode == Mode::Over {
                        api.keep_screen_on(false);
                        break;
                    }
                }
            }
            if cue == Cue::End {
                over = now;
            }
            let browsing = last.as_ref().is_some_and(|g| g.selection != game.selection);
            if changed || tick || animate || browsing || saved != game.save {
                view::frame(&mut screen, &game, last.as_ref());
                api.show();
                last = Some(game.clone());
            }
            if saved != game.save {
                saved = game.save;
                api.save(&saved.bytes());
            }
            if game.save.haptics {
                match cue {
                    Cue::Quiet => {}
                    Cue::Star => motor.play(TICK),
                    Cue::Block => motor.play(Pattern::new(&[(350, 55), (0, 0)])),
                    Cue::Boost => motor.play(Pattern::new(&[(500, 35), (0, 0)])),
                    Cue::Hit => motor.play(Pattern::new(&[(900, 115), (0, 0)])),
                    Cue::Milestone => motor.play(DOUBLE),
                    Cue::Core => motor.play(DOUBLE),
                    Cue::End => motor.play(DONE),
                }
            }
            cue = Cue::Quiet;
            let wait = if game.mode == Mode::Play {
                30u32.saturating_sub(api.now().wrapping_sub(clock))
            } else if intro {
                65u32.saturating_sub(api.now().wrapping_sub(clock))
            } else {
                u32::MAX
            };
            let Some(e) = api.event(motor.wait().unwrap_or(wait).min(wait)) else {
                continue;
            };
            match e.kind {
                BUTTON if e.x != FROM_SWIPE && game.click() => {}
                BUTTON => break,
                CROWN => game.crown(e.delta as i32),
                TOUCH_DOWN if game.mode != Mode::Over || api.now().wrapping_sub(over) >= 600 => {
                    cue = game.tap(e.x as i32, e.y as i32);
                }
                PAUSE => {
                    game.pause();
                    motor.off();
                    api.keep_screen_on(false);
                    loop {
                        match api.event(u32::MAX).map(|e| e.kind) {
                            Some(BUTTON) => break 'app,
                            Some(RESUME) => break,
                            _ => {}
                        }
                    }
                    last = None;
                }
                _ => {}
            }
        }
        api.keep_screen_on(false);
        0
    }
}
