#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod ring;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{BLOB_LEN, Model, Screen, Tick};
    use crate::press::Press;
    use crate::view::{frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// A frame while a round runs or the ring glides.
    const FRAME_MS: u32 = 33;
    /// Off a round, the screen stays on this long after the last touch or turn.
    const AWAKE_MS: u32 = 30_000;
    /// The round's end: two short pulses and a long one.
    const ROUND_END: Pattern = Pattern::new(&[(500, 60), (0, 80), (500, 60), (0, 80), (650, 180), (0, 0)]);

    fn seed(api: &Api) -> u32 {
        let clock = api.time().map_or(0, |t| u32::from(t.hour) << 16 | u32::from(t.minute) << 8 | u32::from(t.second));
        api.now().wrapping_mul(2_654_435_761) ^ clock
    }

    /// Writes the bests and the ring size when they differ from what is stored.
    fn keep(api: &Api, m: &Model, kept: &mut [u8; BLOB_LEN]) {
        let blob = m.save();
        if blob != *kept {
            api.save(&blob);
            *kept = blob;
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut m = Model::new();
        let mut blob = [0u8; BLOB_LEN];
        if let Some(stored) = usize::try_from(api.load(&mut blob)).ok().and_then(|n| blob.get(..n)) {
            m.load(stored);
        }
        let mut kept = m.save();
        m.seed(seed(api));
        let mut motor = Motor::new(api);
        let mut press = Press::default();
        // a finger that moves is no tap: older loaders send no moves and lose only that check
        api.touch_moves(true);
        // the ring runs under the clock at the top of the panel
        api.status_bar(false);
        let mut screen = api;
        m.advance(api.now());
        let mut seen = Some(frame(&mut screen, &m, None));
        api.show();
        // a stock popup covers the app between PAUSE and RESUME
        let mut covered = false;
        let mut touched = api.now();
        let mut held = false;
        let mut next = api.now();
        loop {
            motor.update();
            let now = api.now();
            let live = !covered && (m.screen == Screen::Playing || m.gliding());
            let awake_left = AWAKE_MS.saturating_sub(now.wrapping_sub(touched));
            let hold = !covered && (m.screen == Screen::Playing || awake_left > 0);
            if hold != held {
                api.keep_screen_on(hold);
                held = hold;
            }
            let idle = if live { (next.wrapping_sub(now) as i32).max(0) as u32 } else if held { awake_left } else { u32::MAX };
            let event = api.event(idle.min(motor.wait().unwrap_or(u32::MAX)));
            let now = api.now();
            let tick = if covered { Tick::default() } else { m.advance(now) };
            if tick.milestone {
                motor.play(TICK);
            }
            if tick.over {
                motor.play(ROUND_END);
                keep(api, &m, &mut kept);
                touched = now;
            }
            if let Some(e) = event {
                match e.kind {
                    BUTTON => {
                        motor.off();
                        api.keep_screen_on(false);
                        api.status_bar(true);
                        keep(api, &m, &mut kept);
                        return 0;
                    }
                    PAUSE => {
                        press.cancel();
                        motor.off();
                        m.pause();
                        keep(api, &m, &mut kept);
                        covered = true;
                    }
                    RESUME => {
                        covered = false;
                        touched = now;
                        m.advance(now);
                        seen = None;
                    }
                    CROWN if !covered => {
                        m.crown(i32::from(e.delta));
                        touched = now;
                    }
                    TOUCH_DOWN if !covered => press.down(i32::from(e.x), i32::from(e.y)),
                    TOUCH_MOVE => press.moved(i32::from(e.x), i32::from(e.y)),
                    TOUCH_UP if !covered => {
                        if let Some((x, y)) = press.up() {
                            touched = now;
                            if m.tap(hit(x, y, &m), now) {
                                keep(api, &m, &mut kept);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if covered {
                continue;
            }
            let drawn = frame(&mut screen, &m, seen);
            if seen != Some(drawn) {
                api.show();
                seen = Some(drawn);
            }
            if (now.wrapping_sub(next) as i32) >= 0 {
                next = now.wrapping_add(FRAME_MS);
            }
        }
    }
}
