#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod count;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::count::{BLOB_LEN, Count, Did};
    use crate::view::{frame, hit};
    use crate::press::Press;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The screen stays on this long after the last change.
    const AWAKE_MS: u32 = 20_000;
    /// The count is saved once the crown has been still this long.
    const SETTLE_MS: u32 = 1000;

    fn draw(api: &'static Api, c: &Count) {
        let mut screen = api;
        frame(&mut screen, c);
        api.show();
    }

    fn save(api: &Api, c: &Count) {
        let mut blob = [0u8; BLOB_LEN];
        let n = c.save(&mut blob);
        api.save(&blob[..n]);
    }

    /// Whether `at` has passed.
    fn due(api: &Api, at: Option<u32>) -> bool {
        at.is_some_and(|t| (api.now().wrapping_sub(t) as i32) >= 0)
    }

    /// Milliseconds from `now` to `at`, 0 once it has passed.
    fn left(now: u32, at: Option<u32>) -> u32 {
        at.map_or(u32::MAX, |t| (t.wrapping_sub(now) as i32).max(0) as u32)
    }

    fn main(api: &'static Api) -> i32 {
        let mut c = Count::new();
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n > 0 {
            c.load(&blob[..n as usize]);
        }
        let mut motor = Motor::new(api);
        let mut paused = false;
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        let mut lit_until = Some(api.now().wrapping_add(AWAKE_MS));
        let mut save_at: Option<u32> = None;
        api.keep_screen_on(true);
        draw(api, &c);
        loop {
            motor.update();
            let now = api.now();
            let wait = if paused {
                u32::MAX
            } else {
                let timers = left(now, lit_until).min(left(now, save_at)).min(left(now, c.ask_ends()));
                timers.min(motor.wait().unwrap_or(u32::MAX))
            };
            let Some(e) = api.event(wait) else {
                if c.expire(api.now()) {
                    draw(api, &c);
                }
                if due(api, save_at) {
                    save(api, &c);
                    save_at = None;
                }
                if due(api, lit_until) {
                    api.keep_screen_on(false);
                    lit_until = None;
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    press.cancel();
                    motor.off();
                    if save_at.is_some() {
                        save(api, &c);
                    }
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    motor.off();
                    if save_at.take().is_some() {
                        save(api, &c);
                    }
                    c.asked = None;
                    paused = true;
                    continue;
                }
                RESUME => {
                    paused = false;
                    draw(api, &c);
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
                    let Some(t) = hit(&c, x, y) else {
                        // a tap on no target still takes back "Sure?"
                        if c.asked.take().is_some() {
                            draw(api, &c);
                        }
                        continue;
                    };
                    match c.tap(t, api.now()) {
                        Did::Nothing => continue,
                        Did::Shown => {}
                        Did::Row(end) => {
                            motor.play(if end { DOUBLE } else { TICK });
                            save(api, &c);
                            save_at = None;
                        }
                        Did::Changed => {
                            save(api, &c);
                            save_at = None;
                        }
                    }
                }
                CROWN if !paused => {
                    c.turn(i32::from(e.delta));
                    save_at = Some(api.now().wrapping_add(SETTLE_MS));
                }
                _ => continue,
            }
            draw(api, &c);
            api.keep_screen_on(true);
            lit_until = Some(api.now().wrapping_add(AWAKE_MS));
        }
    }
}
