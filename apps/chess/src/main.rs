//! Chess for the CMF Watch Pro 2. The engine, game rules and screens are plain Rust and run in host tests;
//! the `device` module at the bottom connects them to the watch's `Api`.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]

mod engine;
mod game;
mod gfx;
mod glyph_data;
mod glyphs;
mod ui;

pub(crate) use gfx::{Gfx, rgb};

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::engine::pos::{EP, P, WHITE};
    use crate::engine::{Control, Engine, Level, Move};
    use crate::game::{Game, Tap, SAVE_MAX};
    use crate::ui::*;
    use crate::Gfx;
    use cmf_wp2_app::{Api, BUTTON, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    // Big buffers live in statics: the app's stack is only 8 KiB. (They are zero-filled at every launch.)
    static mut ENGINE: Engine = Engine::new();
    static mut SAVE_BUF: [u8; SAVE_MAX] = [0; SAVE_MAX];
    static mut CELL: Cell = [0; CELL_LEN];

    /// How long the short buzz lasts.
    const TICK_MS: u32 = 25;
    const HZ: u16 = 31;
    /// A finger held this long anywhere on the screen opens the menu.
    const HOLD_MS: u32 = 700;
    /// The person always plays White.
    const HUMAN: i8 = WHITE;

    struct Screen<'a>(&'a Api);

    impl Gfx for Screen<'_> {
        fn rect(&self, x: i16, y: i16, w: u16, h: u16, c: u16) {
            self.0.rect(x, y, w, h, c)
        }
        fn text(&self, x: i16, y: i16, t: &str, c: u16) {
            self.0.text(x, y, t, c)
        }
        fn pixels(&self, px: &[u16], x: i16, y: i16, w: u16, h: u16) {
            self.0.pixels(px, x, y, w, h);
        }
    }

    /// Clock and "stop now" for the search. Polling the event queue also keeps the loader's watchdog happy
    /// and lets the crown press end a long think.
    struct Ctl<'a> {
        api: &'a Api,
        quit: bool,
    }

    impl Control for Ctl<'_> {
        fn now_ms(&mut self) -> u32 {
            self.api.now()
        }
        fn should_abort(&mut self) -> bool {
            while let Some(e) = self.api.event(0) {
                match e.kind {
                    BUTTON => self.quit = true,
                    PAUSE => {
                        // a stock popup covers us: wait until it is gone
                        if wait_resume(self.api) {
                            self.quit = true;
                        }
                    }
                    _ => {}
                }
            }
            self.quit
        }
    }

    fn engine() -> &'static mut Engine {
        // One thread, one engine: nothing else touches it.
        unsafe { &mut *core::ptr::addr_of_mut!(ENGINE) }
    }

    fn cell() -> &'static mut Cell {
        unsafe { &mut *core::ptr::addr_of_mut!(CELL) }
    }

    fn save_game(api: &Api, game: &Game, e: &Engine) {
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(SAVE_BUF) };
        let n = game.encode(e, buf);
        if n > 0 {
            api.save(&buf[..n]);
        }
    }

    /// A game is worth offering under "Continue" while it is on; a fresh one never (nothing was played).
    fn resumable(game: &Game, e: &Engine) -> bool {
        !game.over && e.pos.ply > 0
    }

    fn load_game(api: &Api, game: &mut Game, e: &mut Engine) -> bool {
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(SAVE_BUF) };
        let n = api.load(&mut buf[..]);
        if n <= 0 || !game.decode(e, &buf[..n as usize]) {
            return false;
        }
        game.status(e);
        resumable(game, e)
    }

    /// Blocks until a popup is gone. True if the crown was pressed meanwhile.
    fn wait_resume(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return false,
                Some(BUTTON) => return true,
                _ => {}
            }
        }
    }

    fn marks_changed(game: &Game, e: &Engine, shown: &mut Shown, g: &Screen, force: bool) {
        sync_board(g, cell(), &e.pos, game.flipped(), &game.marks(e), shown, force);
    }

    /// Frames in a sliding move, and the pause between them.
    const FRAMES: i32 = 9;
    const FRAME_MS: u32 = 16;

    /// Slides the piece that just moved (`m` is already on the board) from its square to its new one.
    /// `clear`: redraw the whole board first (something was laid over it). Returns (crown pressed, popup came and went).
    fn slide(api: &Api, g: &Screen, e: &mut Engine, m: Move, flipped: bool, shown: &mut Shown, clear: bool) -> (bool, bool) {
        let ply = e.pos.ply;
        if ply == 0 {
            return (false, false);
        }
        let (from, to) = (m.from as usize, m.to as usize);
        let landed = e.pos.b[to];
        let kind = if m.promo != 0 { P } else { landed.abs() };
        let back = if m.flags & EP != 0 { 0 } else { e.pos.hist[ply - 1].cap };
        // the board as it was while the piece was still travelling
        e.pos.b[from] = 0;
        e.pos.b[to] = back;
        if clear {
            sync_board(g, cell(), &e.pos, flipped, &Marks::NONE, shown, true);
        }
        let (x0, y0) = square_offset(m.from, flipped);
        let (x1, y1) = square_offset(m.to, flipped);
        let (mut qx, mut qy) = (x0, y0);
        let (mut touched, mut quit, mut redraw) = (0u128, false, false);
        for i in 1..=FRAMES {
            let k = i * (2 * FRAMES - i); // ease out
            let den = FRAMES * FRAMES;
            let px = x0 + ((x1 - x0) as i32 * k / den) as i16;
            let py = y0 + ((y1 - y0) as i32 * k / den) as i16;
            touched |= draw_sliding(g, cell(), &e.pos, flipped, kind, landed > 0, px, py, qx, qy);
            api.show();
            (qx, qy) = (px, py);
            let end = api.now().wrapping_add(FRAME_MS);
            loop {
                let left = end.wrapping_sub(api.now()) as i32;
                if left <= 0 {
                    break;
                }
                match api.event(left as u32).map(|ev| ev.kind) {
                    Some(BUTTON) => quit = true,
                    Some(PAUSE) => {
                        if wait_resume(api) {
                            quit = true;
                        } else {
                            redraw = true;
                        }
                    }
                    _ => {}
                }
            }
            if quit || redraw {
                break;
            }
        }
        e.pos.b[to] = landed;
        // everything the sprite touched, and both ends, must be drawn again from the real position
        touched |= 1u128 << from | 1u128 << to;
        for sq in 0..128usize {
            if sq & 0x88 == 0 && touched >> sq & 1 == 1 {
                shown.0[(sq >> 4) * 8 + (sq & 7)] = 0xFFFF;
            }
        }
        (quit, redraw)
    }

    fn play(api: &Api, game: &mut Game, e: &mut Engine) {
        let g = Screen(api);
        api.keep_screen_on(true);
        let mut shown = Shown::new();
        let mut tick_off: Option<u32> = None;
        let mut full = true; // everything must be drawn from scratch
        let mut footer = true;
        // a move that was just made, to slide into place
        let mut anim: Option<(Move, bool)> = None;

        draw_game_frame(&g);

        'outer: loop {
            let st = game.status(e);
            if let Some((m, clear)) = anim.take() {
                if !full {
                    let (quit, redraw) = slide(api, &g, e, m, game.flipped(), &mut shown, clear);
                    if quit {
                        break 'outer;
                    }
                    if redraw {
                        draw_game_frame(&g);
                        full = true;
                    }
                }
            }
            marks_changed(game, e, &mut shown, &g, full);
            if full || footer {
                draw_captured(&g, &e.pos, game.human);
            }
            full = false;
            footer = false;
            if game.over {
                draw_banner(&g, game.status_text(st, e), GOLD);
            }
            api.show();
            if game.over {
                api.save(&[]); // a finished game is not worth resuming
            }

            // the watch's turn: the frame turns gold while it thinks
            if !game.over && e.pos.side != game.human {
                draw_frame(&g, true);
                api.show();
                let mut ctl = Ctl { api, quit: false };
                let level: Level = game.level;
                let mv = e.think(&mut ctl, level);
                if ctl.quit {
                    break 'outer; // saved after the last move; the watch moves when the game is continued
                }
                draw_frame(&g, false);
                if let Some(m) = mv {
                    game.apply_engine(e, m);
                    save_game(api, game, e);
                    buzz(api, &mut tick_off);
                    anim = Some((m, false));
                }
                footer = true;
                continue;
            }

            // the person's turn: wait for a tap (acted on when the finger lifts) or a hold
            let mut down: Option<(i16, i16, u32)> = None;
            loop {
                let mut wait = tick_off.map_or(u32::MAX, |t| (t.wrapping_sub(api.now()) as i32).max(0) as u32);
                if let Some((_, _, t0)) = down {
                    let left = (t0.wrapping_add(HOLD_MS).wrapping_sub(api.now()) as i32).max(0) as u32;
                    wait = wait.min(left);
                }
                let Some(ev) = api.event(wait) else {
                    if tick_off.is_some_and(|t| (api.now().wrapping_sub(t) as i32) >= 0) {
                        api.vibrate(0, HZ);
                        tick_off = None;
                    }
                    if let Some((_, _, t0)) = down {
                        if (api.now().wrapping_sub(t0) as i32) >= HOLD_MS as i32 {
                            buzz(api, &mut tick_off);
                            break 'outer; // held: back to the menu
                        }
                    }
                    continue;
                };
                match ev.kind {
                    BUTTON => break 'outer,
                    PAUSE => {
                        api.vibrate(0, HZ);
                        tick_off = None;
                        if wait_resume(api) {
                            break 'outer;
                        }
                        draw_game_frame(&g);
                        full = true;
                        break;
                    }
                    TOUCH_DOWN => down = Some((ev.x, ev.y, api.now())),
                    TOUCH_UP => {
                        let Some((x, y, _)) = down.take() else { continue };
                        if game.pending.is_some() {
                            // the promotion popup is up: a piece picks it, any other tap cancels
                            let mut moved = None;
                            if let Some(p) = promo_hit(x, y) {
                                if let Tap::Moved(m) = game.choose_promotion(e, p) {
                                    save_game(api, game, e);
                                    moved = Some(m);
                                }
                            } else {
                                game.cancel_promotion();
                            }
                            // the popup covered part of the board; the next pass puts the board back
                            match moved {
                                Some(m) => anim = Some((m, true)),
                                None => shown = Shown::new(),
                            }
                            footer = true;
                            break;
                        }
                        let Some(sq) = square_at(x, y, game.flipped()) else { continue };
                        match game.tap(e, sq) {
                            Tap::Nothing => continue,
                            Tap::Changed => {
                                marks_changed(game, e, &mut shown, &g, false);
                                api.show();
                            }
                            Tap::NeedPromotion => {
                                marks_changed(game, e, &mut shown, &g, false);
                                draw_promo_picker(&g, cell(), game.human == WHITE);
                                api.show();
                            }
                            Tap::Moved(m) => {
                                save_game(api, game, e);
                                anim = Some((m, false));
                                footer = true;
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        api.vibrate(0, HZ);
        api.keep_screen_on(false);
    }

    fn buzz(api: &Api, tick_off: &mut Option<u32>) {
        if api.vibrate(350, HZ) == 0 {
            *tick_off = Some(api.now().wrapping_add(TICK_MS));
        } else {
            api.vibrate(0, HZ);
        }
    }

    fn main(api: &'static Api) -> i32 {
        api.own_back(true); // BUTTON arrives as an event: back to the menu in a game, exit from the menu
        let g = Screen(api);
        let e = engine();
        let mut game = Game::new();
        let mut has_save = load_game(api, &mut game, e);
        'menu: loop {
            draw_menu(&g, cell(), has_save);
            api.show();
            loop {
                let Some(ev) = api.event(u32::MAX) else { continue };
                match ev.kind {
                    BUTTON => return 0,
                    PAUSE => {
                        if wait_resume(api) {
                            return 0;
                        }
                        continue 'menu;
                    }
                    TOUCH_DOWN => match menu_hit(ev.x, ev.y, has_save) {
                        Some(MenuAction::Continue) => {
                            // the saved game is already loaded in the engine
                        }
                        Some(a) => {
                            let level = match a {
                                MenuAction::Easy => Level::Easy,
                                MenuAction::Medium => Level::Medium,
                                _ => Level::Hard,
                            };
                            game.start(e, level, HUMAN);
                        }
                        None => continue,
                    },
                    _ => continue,
                }
                play(api, &mut game, e);
                has_save = resumable(&game, e);
                continue 'menu;
            }
        }
    }
}
