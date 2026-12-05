//! Word Guess: find the hidden five-letter word in six tries. Each guess marks its letters: right place, in the word
//! elsewhere, or not in the word.
//!
//! - Daily: one word per local date, the same for everyone (`words::daily`); one game a day, resumed if you leave.
//! - Practice: as many random words as you like, counted apart from the daily streak.
//! - Statistics, How to play (with the key tick setting).
//!
//! Canvas drawing (`view.rs`), rules and storage in `game.rs`, the word lists in `words.rs`. Taps act on the finger's
//! lift at the place it went down (TOUCH_UP's x/y are unreliable on the watch); BUTTON saves and exits.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod words;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{self, BLOB, Game, NO_DAY, Save, State, Submit};
    use crate::view::{self, Buf, EndHit, Key, MenuHit};
    use crate::words::{self, LEN};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Longest press that still counts as a tap.
    const TAP_MS: u32 = 600;
    /// A guessed row turns over one tile at a time.
    const REVEAL_MS: u32 = 110;
    /// The refused row shakes: one offset per frame.
    const SHAKE: [i32; 8] = [-8, 8, -6, 6, -4, 4, -2, 0];
    const SHAKE_MS: u32 = 35;
    const TOAST_MS: u32 = 1300;
    /// The finished board stays up this long before the results (a tap skips it).
    const SHOWN_MS: u32 = 2400;
    /// The countdown and the date are looked at this often on the screens that show them.
    const CLOCK_MS: u32 = 20_000;

    const WIN: Pattern = Pattern::new(&[(600, 60), (0, 70), (600, 60), (0, 70), (900, 150), (0, 0)]);
    const LOSS: Pattern = Pattern::new(&[(800, 240), (0, 0)]);
    const NOPE: Pattern = Pattern::new(&[(550, 35), (0, 0)]);

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Menu,
        Play,
        /// The finished board, before the results.
        Shown,
        End,
        Stats,
        Help,
    }

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    fn left(now: u32, at: u32) -> u32 {
        (at.wrapping_sub(now) as i32).max(0) as u32
    }

    struct App {
        api: &'static Api,
        motor: Motor,
        sv: Save,
        saved: Save,
        g: Game,
        /// `g` is today's game (else a practice one).
        daily: bool,
        mode: Mode,
        /// The row being revealed and when it started.
        reveal: Option<(usize, u32)>,
        shown_tiles: usize,
        shake: Option<u32>,
        /// A message over the board and when it goes.
        toast: Option<(&'static str, u32)>,
        shown_until: u32,
        /// What the clock-dependent screen showed: (day, minute of the day).
        clock: (i32, u32),
    }

    impl App {
        /// Today's day number (days since 2026-12-01), from the watch's local date.
        fn today(&self) -> Option<i32> {
            self.api.time().map(|t| game::day_number(t.year as i32, t.month as u32, t.day as u32))
        }

        fn clock_key(&self) -> (i32, u32) {
            self.api.time().map_or((0, 0), |t| (self.today().unwrap_or(0), t.hour as u32 * 60 + t.minute as u32))
        }

        /// Writes the blob when it changed: called at every point the app could be ended after.
        fn save(&mut self) {
            if self.sv != self.saved {
                self.api.save(&self.sv.encode());
                self.saved = self.sv;
            }
        }

        /// Puts the game back where it is kept.
        fn keep(&mut self) {
            if self.daily {
                self.sv.today = Some(self.g);
            } else if !self.g.over() {
                self.sv.open = Some(self.g);
            }
        }

        fn draw(&mut self) {
            let mut s = self.api;
            match self.mode {
                Mode::Menu => {
                    let today = self.today();
                    let mut d = Buf::new();
                    match self.sv.today.filter(|_| Some(self.sv.day) == today) {
                        None => d.s("Play"),
                        Some(g) => match g.state() {
                            State::Won => d.s("Solved ").n(g.n as u32).s("/6"),
                            State::Lost => d.s("Missed"),
                            State::Playing if g.n == 0 && g.len == 0 => d.s("Play"),
                            State::Playing => d.n(g.n as u32).s(" of 6"),
                        },
                    };
                    let p = if self.sv.open.is_some_and(|g| g.n > 0 || g.len > 0) { "Resume" } else { "" };
                    view::menu(&mut s, d.str(), p, self.sv.daily.current(today), self.sv.daily.best);
                    self.clock = self.clock_key();
                }
                Mode::Play | Mode::Shown => {
                    let reveal = self.reveal.map(|(r, _)| (r, self.shown_tiles));
                    view::game(&mut s, &self.g, reveal);
                    if self.mode == Mode::Shown {
                        self.end_toast();
                    }
                }
                Mode::End => {
                    let today = self.today();
                    let mut b = Buf::new();
                    let st = if self.daily {
                        view::countdown(&mut b, self.api.time().map(|t| game::until_midnight(t.hour as u32, t.minute as u32)));
                        self.sv.daily
                    } else {
                        let p = self.sv.practice;
                        b.s("Practice ").n(p.wins as u32).s(" of ").n(p.played as u32);
                        p
                    };
                    let today = if self.daily { today } else { None };
                    view::end(&mut s, &self.g, &st, today, b.str(), self.daily);
                    self.clock = self.clock_key();
                }
                Mode::Stats => view::stats(&mut s, &self.sv.daily, &self.sv.practice, self.today()),
                Mode::Help => view::help(&mut s, self.sv.ticks),
            }
            self.api.show();
        }

        fn end_toast(&mut self) {
            let mut s = self.api;
            if self.g.state() == State::Won {
                view::end_toast(&mut s, if self.g.n == 1 { "First try!" } else { "Got it!" });
            } else {
                let w = self.g.word();
                let mut t = [0u8; LEN];
                for (i, &l) in w.iter().enumerate() {
                    t[i] = words::capital(l) as u8;
                }
                view::end_toast(&mut s, core::str::from_utf8(&t).unwrap_or("?"));
            }
        }

        fn tick(&mut self) {
            if self.sv.ticks {
                self.motor.play(TICK);
            }
        }

        fn start_daily(&mut self) {
            let today = self.today().unwrap_or(if self.sv.day == NO_DAY { 0 } else { self.sv.day });
            let g = match self.sv.today {
                Some(g) if self.sv.day == today => g,
                _ => Game::new(words::daily(today) as u16),
            };
            self.sv.day = today;
            self.sv.today = Some(g);
            self.g = g;
            self.daily = true;
            self.save();
            self.mode = if g.over() { Mode::End } else { Mode::Play };
        }

        fn start_practice(&mut self) {
            let g = match self.sv.open {
                Some(g) if !g.over() => g,
                _ => {
                    let t = self.api.time().map_or(0, |t| (t.minute as u32 * 60 + t.second as u32) * 1000 + t.millis as u32);
                    let seed = self.api.now().wrapping_mul(2_654_435_761) ^ t;
                    let today = words::daily(self.today().unwrap_or(0));
                    let last = if self.daily { today } else { self.g.answer as usize };
                    Game::new(game::practice_word(seed, &[today, last]))
                }
            };
            self.sv.open = Some(g);
            self.g = g;
            self.daily = false;
            self.save();
            self.mode = Mode::Play;
        }

        /// Ends the animations at once (a pause, or before the screen is left).
        fn settle(&mut self) {
            if self.reveal.is_some() {
                self.reveal = None;
                self.revealed();
            }
            self.shake = None;
            self.toast = None;
        }

        /// A guessed row is fully turned over: the keyboard learns from it; the game may be over.
        fn revealed(&mut self) {
            if self.g.over() {
                let won = self.g.state() == State::Won;
                if self.daily {
                    self.sv.daily.record(&self.g, Some(self.sv.day));
                } else {
                    self.sv.practice.record(&self.g, None);
                    self.sv.open = None;
                }
                self.motor.play(if won { WIN } else { LOSS });
                self.mode = Mode::Shown;
                self.shown_until = self.api.now().wrapping_add(SHOWN_MS);
            }
            self.keep();
            self.save();
        }

        fn key(&mut self, k: Key) {
            let mut s = self.api;
            let hints = self.g.hints();
            match k {
                Key::Letter(l) => {
                    let col = self.g.len as usize;
                    if self.g.letter(l) {
                        self.tick();
                        view::tile(&mut s, self.g.n as usize, col, l, game::Mark::Unknown, 0);
                        if self.g.len as usize == LEN {
                            view::key(&mut s, Key::Enter, &hints, true);
                        }
                        self.keep();
                    }
                }
                Key::Del => {
                    let was = self.g.len as usize;
                    if self.g.back() {
                        self.tick();
                        view::tile(&mut s, self.g.n as usize, was - 1, 0, game::Mark::Unknown, 0);
                        if was == LEN {
                            view::key(&mut s, Key::Enter, &hints, false);
                        }
                        self.keep();
                    }
                }
                Key::Enter => match self.g.submit() {
                    Submit::Done => {
                        self.tick();
                        let row = self.g.n as usize - 1;
                        self.reveal = Some((row, self.api.now()));
                        self.shown_tiles = 0;
                        view::key(&mut s, Key::Enter, &hints, false);
                        self.keep();
                        self.save(); // a guess counts: keep it even if the app is ended now
                    }
                    r => {
                        self.motor.play(NOPE);
                        let now = self.api.now();
                        let text = if r == Submit::Unknown { "Not in word list" } else { "Five letters, please" };
                        self.shake = Some(now);
                        self.toast = Some((text, now.wrapping_add(TOAST_MS)));
                        view::toast(&mut s, text, view::toast_y(self.g.n as usize));
                    }
                },
            }
            self.api.show();
        }

        /// Animations; returns how long until the next frame is due.
        fn animate(&mut self) -> u32 {
            let now = self.api.now();
            let mut s = self.api;
            let mut wait = u32::MAX;
            if let Some((row, t0)) = self.reveal {
                let k = (now.wrapping_sub(t0) / REVEAL_MS + 1) as usize;
                if k > LEN {
                    self.reveal = None;
                    self.shown_tiles = LEN;
                    view::keyboard(&mut s, &self.g.hints(), false);
                    self.revealed();
                    if self.mode == Mode::Shown {
                        self.end_toast();
                    }
                    self.api.show();
                } else {
                    if k != self.shown_tiles {
                        self.shown_tiles = k;
                        view::board_row(&mut s, &self.g, row, k, 0);
                        self.api.show();
                    }
                    wait = wait.min(left(now, t0.wrapping_add(k as u32 * REVEAL_MS)));
                }
            }
            if let Some(t0) = self.shake {
                let f = (now.wrapping_sub(t0) / SHAKE_MS) as usize;
                let row = self.g.n as usize;
                if f >= SHAKE.len() {
                    self.shake = None;
                    view::board_row(&mut s, &self.g, row, 0, 0);
                } else {
                    view::board_row(&mut s, &self.g, row, 0, SHAKE[f]);
                    wait = wait.min(left(now, t0.wrapping_add((f as u32 + 1) * SHAKE_MS)));
                }
                self.api.show();
            }
            if let Some((_, until)) = self.toast {
                if due(now, until) {
                    self.toast = None;
                    view::board(&mut s, &self.g, None);
                    self.api.show();
                } else {
                    wait = wait.min(left(now, until));
                }
            }
            if self.mode == Mode::Shown {
                if due(now, self.shown_until) {
                    self.mode = Mode::End;
                    self.draw();
                } else {
                    wait = wait.min(left(now, self.shown_until));
                }
            }
            if matches!(self.mode, Mode::Menu | Mode::End) {
                wait = wait.min(CLOCK_MS);
            }
            wait
        }

        fn tap(&mut self, x: i32, y: i32) {
            match self.mode {
                Mode::Menu => {
                    let Some(hit) = view::menu_hit(x, y) else { return };
                    self.tick();
                    match hit {
                        MenuHit::Daily => self.start_daily(),
                        MenuHit::Practice => self.start_practice(),
                        MenuHit::Stats => self.mode = Mode::Stats,
                        MenuHit::Help => self.mode = Mode::Help,
                    }
                    self.draw();
                }
                Mode::Play => {
                    if self.reveal.is_none() {
                        if let Some(k) = view::key_at(x, y) {
                            if self.toast.is_some() && self.shake.is_none() {
                                // typing takes the message off
                                self.toast = None;
                                let mut s = self.api;
                                view::board(&mut s, &self.g, None);
                            }
                            self.key(k);
                        }
                    }
                }
                Mode::Shown => {
                    self.mode = Mode::End;
                    self.draw();
                }
                Mode::End => match view::end_hit(x, y) {
                    Some(EndHit::Practice) => {
                        self.tick();
                        self.sv.open = None; // a new word, also after a practice game
                        self.start_practice();
                        self.draw();
                    }
                    Some(EndHit::Menu) => {
                        self.mode = Mode::Menu;
                        self.draw();
                    }
                    None => {}
                },
                Mode::Stats => {
                    self.mode = Mode::Menu;
                    self.draw();
                }
                Mode::Help => {
                    if view::help_hit_ticks(x, y) {
                        self.sv.ticks = !self.sv.ticks;
                        self.tick();
                        self.save();
                    } else {
                        self.mode = Mode::Menu;
                    }
                    self.draw();
                }
            }
        }
    }

    // true on RESUME, false on BUTTON
    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; BLOB + 8];
        let n = api.load(&mut blob);
        let sv = if n > 0 { Save::decode(&blob[..n as usize]).unwrap_or(Save::new()) } else { Save::new() };
        let mut app = App {
            api,
            motor: Motor::new(api), // dropped on return: the motor goes off
            sv,
            saved: sv,
            g: Game::new(0),
            daily: true,
            mode: Mode::Menu,
            reveal: None,
            shown_tiles: LEN,
            shake: None,
            toast: None,
            shown_until: 0,
            clock: (0, 0),
        };
        app.draw();
        let mut touch: Option<(i32, i32, u32)> = None;
        loop {
            app.motor.update();
            let wait = app.animate();
            let wait = app.motor.wait().map_or(wait, |m| m.min(wait));
            let Some(e) = api.event(wait) else {
                // the clock moved: the countdown, or a new day on the start screen
                if matches!(app.mode, Mode::Menu | Mode::End) && app.clock_key() != app.clock {
                    app.draw();
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    app.settle();
                    app.motor.off();
                    app.keep();
                    app.save();
                    return 0;
                }
                PAUSE => {
                    touch = None;
                    app.settle();
                    app.motor.off();
                    app.keep();
                    app.save(); // swiped away or a popup: the app may not come back
                    if !paused(api) {
                        return 0;
                    }
                    app.draw(); // the loader repainted the old frame
                }
                TOUCH_DOWN => touch = Some((e.x as i32, e.y as i32, api.now())),
                TOUCH_UP => {
                    let Some((x, y, at)) = touch.take() else { continue };
                    if api.now().wrapping_sub(at) <= TAP_MS {
                        app.tap(x, y);
                    }
                }
                CROWN if app.mode == Mode::Play && app.reveal.is_none() && e.delta < 0 => app.key(Key::Del),
                _ => {}
            }
        }
    }
}
