#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod settle;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod split;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::press::Press;
    use crate::settle::Settle;
    use crate::split::{BLOB_LEN, Split};
    use crate::view::frame;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// How long the screen stays on after the last change.
    const AWAKE_MS: u32 = 30_000;

    fn draw(api: &'static Api, m: &Split) {
        let mut screen = api;
        frame(&mut screen, m);
        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut m = Split::new();
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        let mut paused = false;
        let mut press = Press::default();
        // the tip and the people are saved once the crown is still, not on every detent
        let mut settle = Settle::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        // the screen stays on until this time, then the watch may dim it as usual
        let mut awake_until: Option<u32> = None;
        let mut redraw = true;
        loop {
            if redraw && !paused {
                draw(api, &m);
                api.keep_screen_on(true);
                awake_until = Some(api.now().wrapping_add(AWAKE_MS));
                redraw = false;
            }
            let wait = match awake_until {
                Some(t) if !paused => t.wrapping_sub(api.now()).min(AWAKE_MS),
                _ => u32::MAX,
            };
            let wait = if paused { wait } else { wait.min(settle.wait(api.now())) };
            let Some(e) = api.event(wait) else {
                if settle.due(api.now()) {
                    api.save(&m.save());
                }
                if let Some(t) = awake_until {
                    if (api.now().wrapping_sub(t) as i32) >= 0 {
                        api.keep_screen_on(false);
                        awake_until = None;
                    }
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    press.cancel();
                    if settle.flush() {
                        api.save(&m.save());
                    }
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    if settle.flush() {
                        api.save(&m.save());
                    }
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    redraw = true;
                }
                TOUCH_DOWN if !paused => press.down(i32::from(e.x), i32::from(e.y)),
                TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                TOUCH_UP if !paused => {
                    if let Some((x, y)) = press.up() {
                        m.tap(x, y);
                        redraw = true;
                    }
                }
                CROWN if !paused => {
                    if m.crown(i32::from(e.delta)) {
                        settle.turned(api.now());
                    }
                    redraw = true;
                }
                _ => {}
            }
        }
    }
}
