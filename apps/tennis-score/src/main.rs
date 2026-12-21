#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod score;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::score::{BLOB_LEN, Buzz, Model};
    use crate::view::{Hit, frame, hit};
    use crate::press::Press;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{DONE, DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The screen stays on this long after the last change, so the score is there between points.
    const AWAKE_MS: u32 = 30_000;

    fn draw(api: &'static Api, m: &Model) {
        let mut screen = api;
        frame(&mut screen, &m.score);
        api.show();
    }

    fn save(api: &Api, m: &Model) {
        let mut blob = [0u8; BLOB_LEN];
        let n = m.save(&mut blob);
        api.save(&blob[..n]);
    }

    fn main(api: &'static Api) -> i32 {
        let mut m = Model::new();
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        let mut motor = Motor::new(api);
        let mut paused = false;
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        let mut lit_until = Some(api.now().wrapping_add(AWAKE_MS));
        api.keep_screen_on(true);
        draw(api, &m);
        loop {
            motor.update();
            let now = api.now();
            let lit = lit_until.map_or(u32::MAX, |t| (t.wrapping_sub(now) as i32).max(0) as u32);
            let wait = if paused { u32::MAX } else { lit.min(motor.wait().unwrap_or(u32::MAX)) };
            let Some(e) = api.event(wait) else {
                if lit_until.is_some_and(|t| (api.now().wrapping_sub(t) as i32) >= 0) {
                    api.keep_screen_on(false);
                    lit_until = None;
                }
                continue;
            };
            let changed = match e.kind {
                BUTTON => {
                    press.cancel();
                    motor.off();
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    motor.off();
                    paused = true;
                    false
                }
                RESUME => {
                    paused = false;
                    draw(api, &m);
                    false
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
                    match hit(x, y) {
                        Hit::NewMatch => {
                            m.new_match();
                            motor.play(DOUBLE);
                        }
                        Hit::Nothing => continue,
                        Hit::Point(side) => match m.point(side) {
                            Buzz::None => {}
                            Buzz::Tick => motor.play(TICK),
                            Buzz::Double => motor.play(DOUBLE),
                            Buzz::Done => motor.play(DONE),
                        },
                    }
                    true
                }
                // turning back takes off the last point
                CROWN if !paused && e.delta < 0 => m.undo(),
                _ => false,
            };
            if changed {
                save(api, &m);
                draw(api, &m);
                api.keep_screen_on(true);
                lit_until = Some(api.now().wrapping_add(AWAKE_MS));
            }
        }
    }
}
