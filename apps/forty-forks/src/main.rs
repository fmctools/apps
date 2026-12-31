#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod clock;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod line;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod script;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod story;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::clock;
    use crate::game::{BLOB, BUZZ, CARD, Game, Phase, REDRAW, SAVE, TICK};
    use crate::line::Line;
    use crate::press::Press;
    use crate::script::SCRIPT;
    use crate::view::View;
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{self, Motor, Pattern};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET);

    /// She is back: two short knocks and a long one. It starts after a pause: right after the app opens the first
    /// knocks did not all come through.
    const RETURN: Pattern = Pattern::new(&[(0, 400), (700, 60), (0, 90), (700, 60), (0, 170), (1000, 190), (0, 0)]);
    /// The screen is held this long after a tap or a new line of hers, never while she is away.
    const AWAKE_MS: u32 = 20_000;

    static mut GAME: Game = Game::new(SCRIPT);
    static mut VIEW: View = View::new();

    struct App {
        api: &'static Api,
        game: &'static mut Game,
        view: &'static mut View,
        motor: Motor,
        awake: Option<u32>,
        /// She came back under a stock popup: the buzz waits until the app is seen again.
        owed: bool,
        /// What the last card write answered, shown only by the emulator build.
        card_rc: i32,
    }

    fn wall(api: &Api) -> Option<u32> {
        let t = api.time()?;
        clock::tick_of(t.year.into(), t.month.into(), t.day.into(), t.hour.into(), t.minute.into(), t.second.into())
    }

    impl App {
        fn draw(&mut self) {
            let mut screen = self.api;
            self.view.sync(self.game);
            self.view.frame(&mut screen, self.game, wall(self.api));
            #[cfg(feature = "fast")]
            if self.game.phase == Phase::Away {
                let mut l = Line::<24>::new();
                l.push("card ");
                if self.card_rc < 0 {
                    l.push("-");
                }
                l.num(self.card_rc.unsigned_abs());
                cmf_wp2_ui::font::centre(&mut screen, cmf_wp2_ui::C, 420, l.as_str(), 0x8410);
            }
            self.api.show();
        }

        fn hold(&mut self) {
            if self.game.phase == Phase::Away {
                self.rest();
            } else {
                self.awake = Some(self.api.now().wrapping_add(AWAKE_MS));
                self.api.keep_screen_on(true);
            }
        }

        fn rest(&mut self) {
            self.awake = None;
            self.api.keep_screen_on(false);
        }

        fn rests_in(&self) -> Option<u32> {
            self.awake.map(|until| (until.wrapping_sub(self.api.now()) as i32).max(0) as u32)
        }

        /// Does what the game asked for. `quiet`: under a stock popup, where nothing is drawn or buzzed.
        fn act(&mut self, out: u8, quiet: bool) {
            if out & SAVE != 0 {
                let mut blob = [0u8; BLOB];
                let n = self.game.save(&mut blob);
                self.api.save(&blob[..n]);
            }
            if out & CARD != 0 {
                let mut text = Line::<40>::new();
                self.game.card_text(&mut text);
                self.card_rc = self.api.widget("Forty Forks", text.as_str());
            }
            if quiet {
                self.owed |= out & BUZZ != 0;
                return;
            }
            if out & REDRAW != 0 {
                self.view.follow();
                self.hold();
                self.draw();
            }
            // after the frame: drawing one takes long enough to swallow a knock of the pattern
            if out & BUZZ != 0 || self.owed {
                self.owed = false;
                self.motor.play(RETURN);
            } else if out & TICK != 0 {
                self.motor.play(haptic::TICK);
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let (game, view) = unsafe { (&mut *addr_of_mut!(GAME), &mut *addr_of_mut!(VIEW)) };
        let mut blob = [0u8; BLOB];
        if let Some(saved) = usize::try_from(api.load(&mut blob)).ok().and_then(|n| blob.get(..n)) {
            game.load(saved);
        }
        let mut app = App { api, game, view, motor: Motor::new(api), awake: None, owed: false, card_rc: 0 };
        // a tap is a finger that lifts where it went down, so the first touch of the back swipe takes no choice
        api.touch_moves(true);
        let mut press = Press::default();
        let mut paused = false;
        let out = app.game.open(api.now(), wall(api));
        app.act(out, false);
        loop {
            app.motor.update();
            if app.rests_in() == Some(0) {
                app.rest();
            }
            let now = api.now();
            let wait = [app.game.wake_in(now), app.motor.wait(), app.rests_in()].into_iter().flatten().min().unwrap_or(u32::MAX);
            let Some(e) = api.event(wait) else {
                let out = app.game.tick(api.now(), wall(api));
                app.act(out, paused);
                continue;
            };
            match e.kind {
                BUTTON => {
                    app.motor.off();
                    app.rest();
                    let out = app.game.leave(api.now(), wall(api));
                    app.act(out & (SAVE | CARD), true);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    app.motor.off();
                    app.rest();
                    paused = true;
                    let out = app.game.leave(api.now(), wall(api));
                    app.act(out & (SAVE | CARD), true);
                }
                RESUME => {
                    paused = false;
                    let out = app.game.tick(api.now(), wall(api));
                    app.act(out | REDRAW, false);
                }
                CROWN if !paused => {
                    if app.view.crown(i32::from(e.delta), app.game, wall(api)) {
                        app.hold();
                        app.draw();
                    }
                }
                TOUCH_DOWN if !paused => press.down(e.x.into(), e.y.into()),
                TOUCH_MOVE => press.moved(e.x.into(), e.y.into()),
                TOUCH_UP if !paused => {
                    let Some((x, y)) = press.up() else { continue };
                    let hit = app.view.hit(app.game, wall(api), x, y);
                    let out = app.game.tap(hit, api.now(), wall(api));
                    app.hold();
                    app.act(out, false);
                }
                _ => {}
            }
        }
    }
}
