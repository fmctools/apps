#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod big;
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
    use crate::model::{BLOB_MAX, Model};
    use crate::press::Press;
    use crate::view::{frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The screen stays on this long after the last turn or tap, for reading next to the stove.
    const AWAKE_MS: u32 = 60_000;

    fn draw(api: &'static Api, m: &Model) {
        let mut screen = api;
        frame(&mut screen, m);
        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut m = Model::new();
        let mut blob = [0u8; BLOB_MAX];
        let n = api.load(&mut blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        api.keep_screen_on(true);
        let mut awake_from = api.now();
        let mut awake = true;
        draw(api, &m);
        loop {
            let wait = if awake { AWAKE_MS.saturating_sub(api.now().wrapping_sub(awake_from)) } else { u32::MAX };
            let Some(e) = api.event(wait) else {
                if awake && api.now().wrapping_sub(awake_from) >= AWAKE_MS {
                    api.keep_screen_on(false);
                    awake = false;
                }
                continue;
            };
            let steps = match e.kind {
                BUTTON => {
                    press.cancel();
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    awake = false;
                    continue;
                }
                RESUME => {
                    draw(api, &m);
                    0
                }
                TOUCH_DOWN => {
                    press.down(i32::from(e.x), i32::from(e.y));
                    continue;
                }
                TOUCH_MOVE => {
                    press.moved(i32::from(e.x), i32::from(e.y));
                    continue;
                }
                TOUCH_UP => match press.up() {
                    Some((x, _)) => hit(x),
                    None => continue,
                },
                CROWN => i32::from(e.delta),
                _ => continue,
            };
            api.keep_screen_on(true);
            awake_from = api.now();
            awake = true;
            if steps != 0 {
                m.step(steps);
                let n = m.save(&mut blob);
                api.save(&blob[..n]);
                draw(api, &m);
            }
        }
    }
}
