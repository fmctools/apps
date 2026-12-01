#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod engine;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::engine::{Search, Tt};
    use crate::game::{BLOB, CONFIGS, Game, LEVELS, Outcome, Settings, Side, THINK_MS};
    use crate::view::{self, MenuHit, ResultHit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::ONE;
    use cmf_wp2_ui::haptic::{DOUBLE, Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The transposition table, 24 KiB: a static, the stack is 8 KiB.
    static mut TT: Tt = Tt::new();

    /// Drop animation frame.
    const FRAME_MS: u32 = 25;
    /// The bot's disc waits over its column this long after yours lands (or after it decided, if that took longer).
    const BOT_DELAY_MS: u32 = 450;
    /// The finished board stays up this long before the results (a tap skips it).
    const SHOW_MS: u32 = 2600;
    /// While the bot thinks, input is looked at this often (BUTTON must end the app within 1000 ms).
    const POLL_MS: u32 = 30;

    const WIN: Pattern = Pattern::new(&[(600, 70), (0, 70), (600, 70), (0, 70), (900, 160), (0, 0)]);
    const LOSS: Pattern = Pattern::new(&[(800, 260), (0, 0)]);

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Menu,
        Play,
        /// The finished board with the winning line.
        Shown,
        Result,
    }

    #[derive(Clone, Copy)]
    struct Drop {
        col: usize,
        row: usize,
        side: Side,
        start: u32,
        ms: u32,
    }

    impl Drop {
        fn new(g: &Game, col: usize, now: u32) -> Drop {
            let row = g.height(col);
            let ms = 140 + (view::cell_y(row) - view::HOVER_Y) as u32 / 2;
            Drop { col, row, side: g.turn, start: now, ms }
        }

        /// The disc's centre: falling with gravity (quadratic ease-in).
        fn y(&self, now: u32) -> i32 {
            let t = now.wrapping_sub(self.start).min(self.ms) as i32;
            let u = t * ONE / self.ms as i32;
            view::HOVER_Y + (view::cell_y(self.row) - view::HOVER_Y) * (u * u / ONE) / ONE
        }
    }

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    fn left(now: u32, at: u32) -> u32 {
        (at.wrapping_sub(now) as i32).max(0) as u32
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

    fn seed(api: &Api) -> u32 {
        let t = api.time().map_or(0, |t| (t.minute as u32 * 60 + t.second as u32) * 1000 + t.millis as u32);
        api.now().wrapping_mul(2_654_435_761) ^ t
    }

    struct Thought {
        col: Option<usize>,
        /// A popup paused the app meanwhile: the screen needs a full repaint.
        repaint: bool,
    }

    /// The bot's move. Runs the search here, in the event loop's thread, and looks at input every `POLL_MS` from
    /// inside it: BUTTON ends the search at once (`col` None: leave), PAUSE blocks until RESUME (the pause does not
    /// count against the budget), taps and the crown are dropped. The search stops on its node budget or the
    /// level's time budget, whichever comes first, and plays the best move of its deepest finished iteration.
    fn think(api: &Api, motor: &mut Motor, g: &Game, level: usize, tt: &mut Tt, rng: &mut u32) -> Thought {
        let start = api.now();
        let mut deadline = start.wrapping_add(THINK_MS[level]);
        let mut polled = start;
        let mut calls = 0u32;
        let (mut quit, mut repaint) = (false, false);
        let choice = {
            let mut search = Search::new(tt, || {
                calls += 1;
                let now = api.now();
                // by time on the watch; every 64th call too, for the simulator, whose clock barely moves meanwhile
                if now.wrapping_sub(polled) >= POLL_MS || calls % 64 == 0 {
                    polled = now;
                    while let Some(e) = api.event(0) {
                        match e.kind {
                            BUTTON => {
                                quit = true;
                                return true;
                            }
                            PAUSE => {
                                motor.off();
                                let t0 = api.now();
                                if !paused(api) {
                                    quit = true;
                                    return true;
                                }
                                deadline = deadline.wrapping_add(api.now().wrapping_sub(t0));
                                repaint = true;
                            }
                            _ => {}
                        }
                    }
                }
                due(api.now(), deadline)
            });
            search.choose(&g.pos(), CONFIGS[level], rng)
        };
        Thought { col: if quit { None } else { Some(choice.col as usize) }, repaint }
    }

    fn save(api: &Api, st: &Settings, saved: &mut Settings) {
        if st != saved {
            api.save(&st.encode());
            *saved = *st;
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut screen = api;
        let mut motor = Motor::new(api); // dropped on return: the motor goes off
        let mut blob = [0u8; BLOB + 8];
        let n = api.load(&mut blob);
        let fresh = Settings { level: 1, ..Settings::default() };
        let mut st = if n > 0 { Settings::decode(&blob[..n as usize]).unwrap_or(fresh) } else { fresh };
        let mut saved = st;
        // SAFETY: the only reference to TT; the app is one thread
        let tt = unsafe { &mut *core::ptr::addr_of_mut!(TT) };
        let mut rng = seed(api);

        let mut mode = Mode::Menu;
        let mut g = Game::new(st.bot_first);
        let mut cursor = 3usize;
        let mut drop: Option<Drop> = None;
        // the bot's column and when its disc starts to fall
        let mut bot: Option<(usize, u32)> = None;
        let mut shown_until = 0u32;
        let mut repaint = true;

        loop {
            motor.update();
            if repaint {
                repaint = false;
                match mode {
                    Mode::Menu => view::menu(&mut screen, &st),
                    Mode::Play | Mode::Shown => {
                        view::game(&mut screen, &g, &st, Some(cursor));
                        if let Some((col, _)) = bot {
                            view::hover(&mut screen, Some((col, Side::Bot)));
                        }
                    }
                    Mode::Result => view::result(&mut screen, &g, &st),
                }
                api.show();
            }
            let now = api.now();

            if let Some(d) = drop {
                if due(now, d.start.wrapping_add(d.ms)) {
                    // landed
                    drop = None;
                    let prev = g.last;
                    g.drop(d.col);
                    view::falling(&mut screen, &g, d.col, None);
                    if let Some((c, r)) = prev.filter(|&(c, _)| c as usize != d.col) {
                        view::redraw_cell(&mut screen, &g, c as usize, r as usize);
                    }
                    let (text, c) = view::status_text(&g);
                    view::status(&mut screen, text, c);
                    if let Some(outcome) = g.outcome {
                        view::board(&mut screen, &g); // the winning line lit, the rest dimmed
                        motor.play(match outcome {
                            Outcome::Won => WIN,
                            Outcome::Lost => LOSS,
                            Outcome::Draw => DOUBLE,
                        });
                        st.count(outcome);
                        save(api, &st, &mut saved); // now: the app can be ended without notice
                        mode = Mode::Shown;
                        shown_until = now.wrapping_add(SHOW_MS);
                    } else {
                        motor.play(TICK);
                        if g.turn == Side::You {
                            view::hover(&mut screen, Some((cursor, Side::You)));
                        }
                    }
                    api.show();
                } else {
                    view::falling(&mut screen, &g, d.col, Some((d.y(now), d.side)));
                    api.show();
                }
            }

            if mode == Mode::Play && drop.is_none() && bot.is_none() && !g.over() && g.turn == Side::Bot {
                let t = think(api, &mut motor, &g, st.level(), tt, &mut rng);
                let Some(col) = t.col else {
                    save(api, &st, &mut saved);
                    return 0;
                };
                let now = api.now();
                // after your disc lands, give the bot a moment to "look" before it drops
                let at = if g.stones() == 0 { now.wrapping_add(BOT_DELAY_MS / 2) } else { now.wrapping_add(BOT_DELAY_MS) };
                bot = Some((col, at));
                if t.repaint {
                    repaint = true;
                } else {
                    view::hover(&mut screen, Some((col, Side::Bot)));
                    api.show();
                }
                continue;
            }

            let now = api.now();
            if let Some((col, at)) = bot
                && drop.is_none()
                && due(now, at)
            {
                bot = None;
                drop = Some(Drop::new(&g, col, now));
                continue;
            }
            if mode == Mode::Shown && due(now, shown_until) {
                mode = Mode::Result;
                repaint = true;
                continue;
            }

            let mut wait = u32::MAX;
            if drop.is_some() {
                wait = FRAME_MS;
            }
            if let Some((_, at)) = bot {
                wait = wait.min(left(now, at));
            }
            if mode == Mode::Shown {
                wait = wait.min(left(now, shown_until));
            }
            let wait = motor.wait().map_or(wait, |m| m.min(wait));
            let Some(e) = api.event(wait) else { continue };
            match e.kind {
                BUTTON => {
                    save(api, &st, &mut saved);
                    return 0;
                }
                PAUSE => {
                    motor.off();
                    let t0 = api.now();
                    if !paused(api) {
                        save(api, &st, &mut saved);
                        return 0;
                    }
                    // timers resume where they stopped
                    let dt = api.now().wrapping_sub(t0);
                    if let Some(d) = drop.as_mut() {
                        d.start = d.start.wrapping_add(dt);
                    }
                    if let Some((_, at)) = bot.as_mut() {
                        *at = at.wrapping_add(dt);
                    }
                    shown_until = shown_until.wrapping_add(dt);
                    repaint = true;
                }
                TOUCH_DOWN => {
                    let (x, y) = (e.x as i32, e.y as i32);
                    match mode {
                        Mode::Menu => match view::menu_hit(x, y) {
                            Some(MenuHit::Level) => {
                                st.level = (st.level + 1) % LEVELS as u8;
                                view::menu_row(&mut screen, &st, MenuHit::Level);
                                view::menu_tally(&mut screen, &st);
                                motor.play(TICK);
                                api.show();
                            }
                            Some(MenuHit::First) => {
                                st.bot_first = !st.bot_first;
                                view::menu_row(&mut screen, &st, MenuHit::First);
                                motor.play(TICK);
                                api.show();
                            }
                            Some(MenuHit::Play) => {
                                save(api, &st, &mut saved);
                                motor.play(TICK);
                                g = Game::new(st.bot_first);
                                tt.clear();
                                cursor = 3;
                                mode = Mode::Play;
                                repaint = true;
                            }
                            None => {}
                        },
                        Mode::Play => {
                            if g.turn == Side::You && drop.is_none() && !g.over() {
                                let col = view::column_at(x, y).unwrap_or(cursor);
                                if g.can_drop(col) {
                                    cursor = col;
                                    view::hover(&mut screen, None);
                                    drop = Some(Drop::new(&g, col, api.now()));
                                }
                            }
                        }
                        Mode::Shown => {
                            mode = Mode::Result;
                            repaint = true;
                        }
                        Mode::Result => match view::result_hit(x, y) {
                            Some(ResultHit::Again) => {
                                motor.play(TICK);
                                g = Game::new(st.bot_first);
                                tt.clear();
                                cursor = 3;
                                mode = Mode::Play;
                                repaint = true;
                            }
                            Some(ResultHit::Menu) => {
                                mode = Mode::Menu;
                                repaint = true;
                            }
                            None => {}
                        },
                    }
                }
                CROWN => match mode {
                    Mode::Menu => {
                        st.level = (st.level as i16 + e.delta).clamp(0, LEVELS as i16 - 1) as u8;
                        view::menu_row(&mut screen, &st, MenuHit::Level);
                        view::menu_tally(&mut screen, &st);
                        api.show();
                    }
                    Mode::Play if g.turn == Side::You && drop.is_none() && !g.over() => {
                        let c = (cursor as i16 + e.delta).clamp(0, 6) as usize;
                        if c != cursor {
                            cursor = c;
                            view::hover(&mut screen, Some((cursor, Side::You)));
                            api.show();
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}
