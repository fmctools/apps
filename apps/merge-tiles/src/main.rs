#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{BLOB_LEN, Board1, Rng};
    use crate::press::{Swipe, Swipes};
    use crate::view::{self, View};
    use cmf_wp2_app::{Api, BUTTON, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// An animation frame.
    const FRAME_MS: u32 = 20;
    /// The screen stays on this long after the last touch.
    const AWAKE_MS: u32 = 60_000;

    fn seed(api: &Api) -> u32 {
        let clock = api.time().map_or(0, |t| {
            u32::from(t.hour) << 16 | u32::from(t.minute) << 8 | u32::from(t.second)
        });
        api.now().wrapping_mul(2_654_435_761) ^ clock
    }

    fn save(api: &Api, board: &Board1) {
        let mut blob = [0u8; BLOB_LEN];
        board.save(&mut blob);
        api.save(&blob);
    }

    fn main(api: &'static Api) -> i32 {
        let mut rng = Rng::new(seed(api));
        let mut board = Board1::new();
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n <= 0 || !board.load(&blob[..(n as usize).min(BLOB_LEN)]) {
            board.deal(&mut rng);
        }
        let mut shown = View::still(board.cells, board.score, board.best(), board.stuck());
        let mut motor = Motor::new(api);
        let mut swipes = Swipes::default();
        // the finger's path, so a swipe is read as the way it went
        api.touch_moves(true);
        // the board is swiped in every direction, so the stock back swipe must not take a touch: only the crown
        // press leaves the app. The loader still stops a hung app with the swipe.
        api.own_back(true);
        api.swipe_back(false);
        let mut awake: Option<u32> = Some(api.now());
        api.keep_screen_on(true);

        let mut screen = api;
        view::frame(&mut screen, &shown);
        api.show();

        loop {
            motor.update();
            let animating = shown.settling();
            let wait = if animating {
                FRAME_MS
            } else if awake.is_none() {
                u32::MAX
            } else {
                awake.map_or(u32::MAX, |t| AWAKE_MS.saturating_sub(api.now().wrapping_sub(t)))
            };
            let Some(e) = api.event(wait) else {
                if animating {
                    shown.advance(FRAME_MS);
                    if !shown.settling() {
                        shown.settle();
                    }
                    let mut screen = api;
                    view::frame(&mut screen, &shown);
                    api.show();
                } else if awake.is_some_and(|t| api.now().wrapping_sub(t) >= AWAKE_MS) {
                    api.keep_screen_on(false);
                    awake = None;
                }
                continue;
            };
            let mut redraw = false;
            match e.kind {
                BUTTON => {
                    motor.off();
                    api.keep_screen_on(false);
                    save(api, &board);
                    return 0;
                }
                PAUSE => {
                    swipes.cancel();
                    motor.off();
                    match pause(api) {
                        true => redraw = true,
                        false => {
                            api.keep_screen_on(false);
                            save(api, &board);
                            return 0;
                        }
                    }
                }
                RESUME => redraw = true,
                TOUCH_DOWN => swipes.down(i32::from(e.x), i32::from(e.y)),
                TOUCH_MOVE => swipes.moved(i32::from(e.x), i32::from(e.y)),
                TOUCH_UP => {
                    let swipe = swipes.up(i32::from(e.x), i32::from(e.y));
                    awake = Some(api.now());
                    api.keep_screen_on(true);
                    match swipe {
                        // a swipe moves the tiles the way it went
                        Some(s) if !shown.stuck => {
                            let m = board.play(dir_of(s), &mut rng);
                            if m.idle() {
                                // that way is blocked: land the slide and say so, but keep the move
                                shown.settle();
                                motor.play(TICK);
                            } else {
                                save(api, &board);
                                motor.play(if m.won { DOUBLE } else { TICK });
                                shown = View::moving(board.score, board.best(), &m);
                            }
                            redraw = true;
                        }
                        // a tap when nothing can move starts over
                        None if shown.stuck => {
                            board.deal(&mut rng);
                            shown = View::still(board.cells, board.score, board.best(), false);
                            save(api, &board);
                            motor.play(DOUBLE);
                            redraw = true;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            if redraw {
                let mut screen = api;
                view::frame(&mut screen, &shown);
                api.show();
            }
        }
    }

    fn dir_of(s: Swipe) -> crate::game::Dir {
        use crate::game::Dir;
        match s {
            Swipe::Left => Dir::Left,
            Swipe::Right => Dir::Right,
            Swipe::Up => Dir::Up,
            Swipe::Down => Dir::Down,
        }
    }

    /// The screen is off, so only the crown press ends the app: waits for `RESUME`.
    fn pause(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }
}
