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
    use crate::model::{BLOB_LEN, Model};
    use crate::press::Press;
    use crate::view::frame;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The screen stays on this long after the last touch or turn.
    const AWAKE_MS: u32 = 30_000;
    /// A new value is saved once the crown has been still this long.
    const SETTLE_MS: u32 = 1000;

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

    fn main(api: &'static Api) -> i32 {
        let mut m = Model::new();
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n > 0 {
            m.load(&blob[..(n as usize).min(BLOB_LEN)]);
        }
        let mut paused = false;
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        // when the value was last turned, while it is not saved yet
        let mut turned: Option<u32> = None;
        let mut awake: Option<u32> = Some(api.now());
        api.keep_screen_on(true);
        draw(api, &m);
        loop {
            let now = api.now();
            let left = |at: Option<u32>, ms: u32| at.map_or(u32::MAX, |t| ms.saturating_sub(now.wrapping_sub(t)));
            let wait = if paused { u32::MAX } else { left(turned, SETTLE_MS).min(left(awake, AWAKE_MS)) };
            let Some(e) = api.event(wait) else {
                let now = api.now();
                if turned.is_some_and(|t| now.wrapping_sub(t) >= SETTLE_MS) {
                    save(api, &m);
                    turned = None;
                }
                if awake.is_some_and(|t| now.wrapping_sub(t) >= AWAKE_MS) {
                    api.keep_screen_on(false);
                    awake = None;
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    press.cancel();
                    if turned.is_some() {
                        save(api, &m);
                    }
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    if turned.take().is_some() {
                        save(api, &m);
                    }
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    draw(api, &m);
                }
                TOUCH_DOWN if !paused => press.down(i32::from(e.x), i32::from(e.y)),
                TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                TOUCH_UP if !paused => {
                    let Some((x, _)) = press.up() else { continue };
                    if m.tap(x) {
                        draw(api, &m);
                    }
                    awake = Some(api.now());
                    api.keep_screen_on(true);
                }
                CROWN if !paused => {
                    if m.turn(i32::from(e.delta)) {
                        turned = Some(api.now());
                        draw(api, &m);
                    }
                    awake = Some(api.now());
                    api.keep_screen_on(true);
                }
                _ => {}
            }
        }
    }
}
