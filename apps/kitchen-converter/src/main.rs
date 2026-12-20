#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod conv;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::conv::{BLOB_LEN, Conv};
    use crate::view::{Tap, frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// How long the screen stays on after the last change.
    const AWAKE_MS: u32 = 30_000;

    fn draw(api: &'static Api, m: &Conv) {
        let mut screen = api;
        frame(&mut screen, m);
        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        let mut m = Conv::load(&blob[..n.max(0) as usize]);
        let mut paused = false;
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
            let Some(e) = api.event(wait) else {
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
                    api.keep_screen_on(false);
                    return 0;
                }
                PAUSE => paused = true,
                RESUME => {
                    paused = false;
                    redraw = true;
                }
                TOUCH_DOWN if !paused => {
                    match hit(i32::from(e.x), i32::from(e.y)) {
                        Tap::Nothing => {}
                        Tap::Unit => {
                            m.next_kind();
                            api.save(&m.save());
                        }
                        Tap::Swap => m.swap(),
                    }
                    redraw = true;
                }
                CROWN if !paused => {
                    m.crown(i32::from(e.delta));
                    redraw = true;
                }
                _ => {}
            }
        }
    }
}
