#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{BLOB_LEN, Model, Rng, Tap};
    use crate::press::Press;
    use crate::view::{frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{ALERT, DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The screen stays on this long after the last touch or turn.
    const AWAKE_MS: u32 = 60_000;

    fn draw(api: &'static Api, m: &Model) {
        let mut screen = api;
        frame(&mut screen, m);
        api.show();
    }

    fn save(api: &Api, m: &Model) {
        let mut blob = [0u8; BLOB_LEN];
        let n = m.save(&mut blob);
        api.save(&blob[..n]);
    }

    fn seed(api: &Api) -> u32 {
        let clock = api.time().map_or(0, |t| u32::from(t.hour) << 16 | u32::from(t.minute) << 8 | u32::from(t.second));
        api.now().wrapping_mul(2_654_435_761) ^ clock
    }

    fn main(api: &'static Api) -> i32 {
        let mut rng = Rng::new(seed(api));
        let mut m = Model::new(&mut rng);
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n > 0 {
            m.load(&blob[..(n as usize).min(BLOB_LEN)]);
        }
        let mut motor = Motor::new(api);
        let mut paused = false;
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        let mut awake: Option<u32> = Some(api.now());
        api.keep_screen_on(true);
        draw(api, &m);
        loop {
            motor.update();
            let now = api.now();
            let awake_left = awake.map_or(u32::MAX, |t| AWAKE_MS.saturating_sub(now.wrapping_sub(t)));
            let wait = if paused { u32::MAX } else { awake_left.min(motor.wait().unwrap_or(u32::MAX)) };
            let Some(e) = api.event(wait) else {
                if awake.is_some_and(|t| api.now().wrapping_sub(t) >= AWAKE_MS) {
                    api.keep_screen_on(false);
                    awake = None;
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    motor.off();
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    motor.off();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    draw(api, &m);
                }
                TOUCH_DOWN if !paused => press.down(i32::from(e.x), i32::from(e.y)),
                TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                TOUCH_UP if !paused => {
                    let Some((x, y)) = press.up() else { continue };
                    awake = Some(api.now());
                    api.keep_screen_on(true);
                    match m.tap(hit(x, y, &m), &mut rng, api.now()) {
                        Tap::Nothing => continue,
                        Tap::Stuck => motor.play(ALERT),
                        Tap::Joined => motor.play(DOUBLE),
                        Tap::Moved => motor.play(TICK),
                        Tap::Asking | Tap::Kept => {
                            draw(api, &m);
                            continue;
                        }
                        Tap::NewGame => {}
                    }
                    save(api, &m);
                    draw(api, &m);
                }
                CROWN if !paused => {
                    awake = Some(api.now());
                    api.keep_screen_on(true);
                    if m.turn(i32::from(e.delta)) {
                        save(api, &m);
                        draw(api, &m);
                    }
                }
                _ => {}
            }
        }
    }
}
