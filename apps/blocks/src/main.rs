//! Blocks: an 8×8 block puzzle in the spirit of Block Blast. The start screen has a title with blocks hanging from it,
//! Play, Themes and the best score. Tap a piece in the tray, then tap the board: a ghost of the piece appears centred on
//! the tap (green frame = fits, red = doesn't). Tap another cell to move the ghost, tap the same spot again to place it.
//! The SDK has no touch-move events, so this aim-then-confirm stands in for dragging. A full row or column clears, one
//! block at a time starting from the piece that finished the line. Consecutive clears raise the score multiplier
//! x1..x10, and two quiet placements keep it. Themes: dark, light, pastel; single-colour mode can paint every piece in
//! one colour, fixed or random. The crown steps the selected piece. Best score and the theme live in the storage blob.
#![cfg_attr(
    any(target_os = "none", wp2_sim),
    no_main,
    cfg_attr(target_os = "none", no_std)
)]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{CELLS, COLOURS, Game, SHAPES, SIDE, clear_order};
    use cmf_wp2_app::{Api, BUTTON, CROWN, Event, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BASE: [u16; COLOURS] = [
        0x3D7F, // sky blue
        0x2FE6, // green
        0x8B5D, // violet
        0xE2AD, // amber
        0xFC82, // orange
        0x2EAB, // teal
        0xF81F, // magenta
        0x07FF, // cyan
    ];
    const ACCENT: u16 = 0xFD20;
    const GHOST_OK: u16 = 0x07E0;
    const GHOST_BAD: u16 = 0xF800;

    #[repr(u8)]
    #[derive(Clone, Copy, PartialEq)]
    enum Theme {
        Dark = 0,
        Light = 1,
        Pastel = 2,
    }

    impl Theme {
        const ALL: [Theme; 3] = [Theme::Dark, Theme::Light, Theme::Pastel];
        const NAMES: [&'static str; 3] = ["DARK", "LIGHT", "PASTEL"];

        fn from_u8(v: u8) -> Theme {
            match v {
                1 => Theme::Light,
                2 => Theme::Pastel,
                _ => Theme::Dark,
            }
        }

        fn bg(self) -> u16 {
            match self {
                Theme::Dark => 0x0000,
                Theme::Light => 0xFFFF,
                Theme::Pastel => 0xFFDE,
            }
        }

        fn text(self) -> u16 {
            match self {
                Theme::Dark => 0xFFFF,
                _ => 0x0000,
            }
        }

        fn dim(self) -> u16 {
            match self {
                Theme::Dark => 0x8410,
                Theme::Light => 0x4208,
                Theme::Pastel => 0x5AEB,
            }
        }

        fn grid(self) -> u16 {
            match self {
                Theme::Dark => 0x2124,
                Theme::Light => 0xC618,
                Theme::Pastel => 0xE71C,
            }
        }

        fn panel(self) -> u16 {
            match self {
                Theme::Dark => 0x3186,
                Theme::Light => 0x9CF3,
                Theme::Pastel => 0xEF7D,
            }
        }

        fn piece(self, v: u8) -> u16 {
            let c = BASE[(v as usize - 1).min(COLOURS - 1)];
            if self == Theme::Pastel {
                mix_white(c)
            } else {
                c
            }
        }

        /// Dark outlines on light backgrounds, a darker shade of the block on the dark theme.
        fn edge(self, c: u16) -> u16 {
            if self == Theme::Dark { dim(c) } else { 0x0000 }
        }
    }

    #[derive(Clone, Copy)]
    struct Settings {
        theme: Theme,
        single: bool,
        /// 0 = a random colour each game, 1..=8 = that palette colour.
        colour: u8,
    }

    impl Settings {
        const fn new() -> Settings {
            Settings {
                theme: Theme::Dark,
                single: false,
                colour: 0,
            }
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Screen {
        Menu,
        Themes,
        Game,
    }

    const CELL: i16 = 38;
    const BX: i16 = 81;
    const BY: i16 = 56;
    const TRAY_Y: i16 = 372;
    const SLOT_W: i16 = 76;
    const SLOT_X0: i16 = 119;

    const BTN_W: i16 = 200;
    const BTN_H: i16 = 56;
    const BTN_X: i16 = (466 - BTN_W) / 2;
    const PLAY_Y: i16 = 232;
    const THEMES_Y: i16 = 300;

    const ROW_X: i16 = 83;
    const ROW_W: i16 = 300;
    const ROW_H: i16 = 40;
    const ROW_Y: [i16; 3] = [60, 106, 152];
    const TOGGLE_Y: i16 = 206;

    const SW: i16 = 32;
    const SW_GAP: i16 = 4;
    const SW_X0: i16 = 73;
    const SW_Y: i16 = 266;

    const BACK_X: i16 = 153;
    const BACK_Y: i16 = 366;
    const BACK_W: i16 = 160;
    const BACK_H: i16 = 44;

    static mut GAME: Option<Game> = None;
    static mut STORE: [u8; 16] = [0; 16];

    fn centre(api: &Api, y: i16, s: &str, c: u16) {
        let w = s.chars().count() as i16 * 16;
        api.text((api.width as i16 - w) / 2, y, s, c);
    }

    fn num_str(mut n: u32, buf: &mut [u8; 10]) -> &str {
        let mut d = 0;
        loop {
            buf[d] = b'0' + (n % 10) as u8;
            d += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        buf[..d].reverse();
        core::str::from_utf8(&buf[..d]).unwrap_or("?")
    }

    fn number(api: &Api, y: i16, prefix: &str, n: u32, c: u16) {
        let mut buf = [0u8; 24];
        let mut len = 0;
        for b in prefix.bytes() {
            buf[len] = b;
            len += 1;
        }
        let mut digits = [0u8; 10];
        let mut d = 0;
        let mut v = n;
        loop {
            digits[d] = b'0' + (v % 10) as u8;
            d += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        while d > 0 {
            d -= 1;
            buf[len] = digits[d];
            len += 1;
        }
        centre(api, y, core::str::from_utf8(&buf[..len]).unwrap_or(""), c);
    }

    /// Half brightness, for a block's outline on the dark theme.
    fn dim(c: u16) -> u16 {
        (c >> 1) & 0x7BEF
    }

    /// A quarter step towards white, for a block's top edge.
    fn bright(c: u16) -> u16 {
        let r = (c >> 11) & 0x1F;
        let g = (c >> 5) & 0x3F;
        let b = c & 0x1F;
        ((r + (31 - r) / 3) << 11) | ((g + (63 - g) / 3) << 5) | (b + (31 - b) / 3)
    }

    /// Halfway to white, for the pastel palette.
    fn mix_white(c: u16) -> u16 {
        let r = (c >> 11) & 0x1F;
        let g = (c >> 5) & 0x3F;
        let b = c & 0x1F;
        ((r + (31 - r) / 2) << 11) | ((g + (63 - g) / 2) << 5) | (b + (31 - b) / 2)
    }

    /// A rounded rectangle with a 2 px corner cut, for buttons, rows and the switch track.
    fn panel_rect(api: &Api, x: i16, y: i16, w: i16, h: i16, fill: u16, edge: u16) {
        api.rect(x + 2, y, (w - 4) as u16, h as u16, edge);
        api.rect(x, y + 2, w as u16, (h - 4) as u16, edge);
        api.rect(x + 3, y + 2, (w - 6) as u16, (h - 4) as u16, fill);
        api.rect(x + 2, y + 3, (w - 4) as u16, (h - 6) as u16, fill);
    }

    /// A block with slightly rounded corners, a darker outline and a light top edge.
    fn block(api: &Api, x: i16, y: i16, w: i16, colour: u16, theme: Theme) {
        let edge = theme.edge(colour);
        api.rect(x + 2, y, (w - 4) as u16, w as u16, edge);
        api.rect(x, y + 2, w as u16, (w - 4) as u16, edge);
        api.rect(x + 3, y + 2, (w - 6) as u16, (w - 4) as u16, colour);
        api.rect(x + 2, y + 3, (w - 4) as u16, (w - 6) as u16, colour);
        api.rect(x + 4, y + 3, (w - 8) as u16, 2, bright(colour));
    }

    /// The same look at tray size, where a 2 px radius would eat the block.
    fn mini_block(api: &Api, x: i16, y: i16, w: i16, colour: u16, theme: Theme) {
        let edge = theme.edge(colour);
        api.rect(x + 1, y, (w - 2) as u16, w as u16, edge);
        api.rect(x, y + 1, w as u16, (w - 2) as u16, edge);
        api.rect(x + 2, y + 1, (w - 4) as u16, (w - 2) as u16, colour);
        api.rect(x + 1, y + 2, (w - 2) as u16, (w - 4) as u16, colour);
    }

    fn draw_board(api: &Api, board: &[u8; CELLS], theme: Theme) {
        let end = CELL * SIDE as i16;
        api.rect(
            BX - 4,
            BY - 4,
            (end + 8) as u16,
            (end + 8) as u16,
            theme.bg(),
        );
        for i in 0..SIDE as i16 {
            for j in 0..SIDE as i16 {
                let x = BX + j * CELL;
                let y = BY + i * CELL;
                let v = board[(i * SIDE as i16 + j) as usize];
                if v == 0 {
                    api.rect(
                        x + 1,
                        y + 1,
                        (CELL - 2) as u16,
                        (CELL - 2) as u16,
                        theme.grid(),
                    );
                } else {
                    block(api, x + 1, y + 1, CELL - 2, theme.piece(v), theme);
                }
            }
        }
    }

    fn draw_status(api: &Api, g: &Game, shown: u32, theme: Theme) {
        api.rect(0, 0, api.width, (BY - 4) as u16, theme.bg());
        number(api, 18, "score ", shown, theme.text());
        let mut db = [0u8; 10];
        let best = num_str(g.best.max(shown), &mut db);
        let mut sb = [0u8; 10];
        let streak = if g.streak >= 1 {
            Some(num_str(g.streak as u32, &mut sb))
        } else {
            None
        };
        let mut chars = 5 + best.len() as i16;
        if let Some(s) = streak {
            chars += 2 + s.len() as i16;
        }
        let mut x = (api.width as i16 - chars * 16) / 2;
        api.text(x, 36, "best ", theme.dim());
        x += 5 * 16;
        api.text(x, 36, best, theme.dim());
        x += best.len() as i16 * 16;
        if let Some(s) = streak {
            api.text(x, 36, " x", ACCENT);
            x += 2 * 16;
            api.text(x, 36, s, ACCENT);
        }
    }

    /// Top-left `(column, row)` of the ghost piece, set by the first tap on the board.
    type Ghost = Option<(usize, usize)>;

    fn draw_tray(api: &Api, g: &Game, selected: Option<usize>, theme: Theme) {
        for slot in 0..3 {
            let x = SLOT_X0 + slot as i16 * SLOT_W;
            api.rect(
                x,
                TRAY_Y,
                (SLOT_W - 4) as u16,
                56,
                if Some(slot) == selected {
                    theme.panel()
                } else {
                    theme.bg()
                },
            );
            let Some(p) = g.tray[slot] else { continue };
            let sh = &SHAPES[p as usize];
            let mini = 10i16;
            let w = sh.w as i16 * mini;
            let h = sh.h as i16 * mini;
            let ox = x + (SLOT_W - 4 - w) / 2;
            let oy = TRAY_Y + (56 - h) / 2;
            let colour = theme.piece(g.colour_of(p));
            for dy in 0..sh.h as i16 {
                for dx in 0..sh.w as i16 {
                    if sh.mask & (1 << (dy * 4 + dx)) != 0 {
                        mini_block(api, ox + dx * mini, oy + dy * mini, mini, colour, theme);
                    }
                }
            }
        }
    }

    fn draw_game(
        api: &Api,
        g: &Game,
        selected: Option<usize>,
        ghost: Ghost,
        shown: u32,
        theme: Theme,
    ) {
        api.rect(0, 0, api.width, api.height, theme.bg());
        draw_status(api, g, shown, theme);
        draw_board(api, &g.board, theme);
        if let (Some(slot), Some((gc, gr))) = (selected, ghost) {
            if let Some(p) = g.tray[slot] {
                let sh = &SHAPES[p as usize];
                let ok = g.fits(p, gc, gr);
                let edge = if ok { GHOST_OK } else { GHOST_BAD };
                for dy in 0..sh.h as usize {
                    for dx in 0..sh.w as usize {
                        if sh.mask & (1 << (dy * 4 + dx)) == 0 {
                            continue;
                        }
                        let x = BX + (gc + dx) as i16 * CELL;
                        let y = BY + (gr + dy) as i16 * CELL;
                        // a coloured frame; inside, the piece itself if it fits, else what lies underneath
                        let v = g.board[(gr + dy) * SIDE + gc + dx];
                        let inner = if ok {
                            theme.piece(g.colour_of(p))
                        } else if v == 0 {
                            theme.grid()
                        } else {
                            theme.piece(v)
                        };
                        api.rect(x + 1, y + 1, (CELL - 2) as u16, (CELL - 2) as u16, edge);
                        api.rect(x + 5, y + 5, (CELL - 10) as u16, (CELL - 10) as u16, inner);
                    }
                }
            }
        }
        draw_tray(api, g, selected, theme);
        if g.over {
            api.rect(70, 176, 326, 116, theme.panel());
            centre(api, 190, "GAME OVER", ACCENT);
            number(api, 216, "score ", g.score, theme.text());
            centre(api, 250, "tap to play again", theme.dim());
        }
        api.show();
    }

    /// One block hanging from the bar under the title.
    fn hang(api: &Api, theme: Theme, string_x: i16, left: i16, top: i16, size: i16, colour: u8) {
        api.rect(string_x, 116, 2, (top - 116) as u16, theme.dim());
        block(api, left, top, size, theme.piece(colour), theme);
    }

    fn draw_menu(api: &Api, best: u32, settings: Settings) {
        let t = settings.theme;
        api.rect(0, 0, api.width, api.height, t.bg());
        let x = (api.width as i16 - 6 * 16) / 2;
        api.text(x + 2, 72, "BLOCKS", t.dim());
        api.text(x, 70, "BLOCKS", t.text());
        centre(api, 94, "a tiny puzzle", t.dim());
        api.rect(163, 116, 140, 2, t.dim());
        hang(api, t, 182, 170, 152, 24, 1);
        hang(api, t, 214, 204, 176, 20, 3);
        hang(api, t, 249, 234, 144, 30, 5);
        hang(api, t, 282, 272, 168, 20, 7);
        panel_rect(api, BTN_X, PLAY_Y, BTN_W, BTN_H, ACCENT, t.edge(ACCENT));
        centre(api, PLAY_Y + 20, "PLAY", 0x0000);
        panel_rect(
            api,
            BTN_X,
            THEMES_Y,
            BTN_W,
            BTN_H,
            t.panel(),
            t.edge(t.panel()),
        );
        centre(api, THEMES_Y + 20, "THEMES", t.text());
        number(api, 392, "best ", best, t.dim());
        api.show();
    }

    fn swatch(api: &Api, x: i16, y: i16, colour: u8, theme: Theme, selected: bool) {
        if selected {
            api.rect(x - 3, y - 3, (SW + 6) as u16, (SW + 6) as u16, theme.text());
        }
        block(api, x, y, SW, theme.piece(colour), theme);
    }

    fn draw_themes(api: &Api, settings: Settings) {
        let t = settings.theme;
        api.rect(0, 0, api.width, api.height, t.bg());
        centre(api, 22, "THEMES", t.text());
        for i in 0..3 {
            let y = ROW_Y[i];
            let sel = t == Theme::ALL[i];
            let fill = if sel { t.panel() } else { t.bg() };
            let edge = if sel { t.panel() } else { t.grid() };
            panel_rect(api, ROW_X, y, ROW_W, ROW_H, fill, edge);
            centre(
                api,
                y + 12,
                Theme::NAMES[i],
                if sel { t.text() } else { t.dim() },
            );
        }
        panel_rect(api, ROW_X, TOGGLE_Y, ROW_W, ROW_H, t.bg(), t.grid());
        api.text(ROW_X + 12, TOGGLE_Y + 12, "SINGLE COLOUR", t.text());
        let tx = ROW_X + ROW_W - 60;
        let track = if settings.single { ACCENT } else { t.grid() };
        panel_rect(api, tx, TOGGLE_Y + 10, 48, 20, track, t.edge(track));
        let knob = if settings.single { tx + 30 } else { tx + 2 };
        panel_rect(api, knob, TOGGLE_Y + 12, 16, 16, t.text(), t.text());
        if settings.single {
            for i in 0..8u8 {
                let x = SW_X0 + i as i16 * (SW + SW_GAP);
                swatch(api, x, SW_Y, i + 1, t, settings.colour == i + 1);
            }
            let x = SW_X0 + 8 * (SW + SW_GAP);
            if settings.colour == 0 {
                api.rect(x - 3, SW_Y - 3, (SW + 6) as u16, (SW + 6) as u16, t.text());
            }
            panel_rect(api, x, SW_Y, SW, SW, t.panel(), t.edge(t.panel()));
            api.text(x + 8, SW_Y + 8, "?", t.text());
        }
        panel_rect(
            api,
            BACK_X,
            BACK_Y,
            BACK_W,
            BACK_H,
            t.panel(),
            t.edge(t.panel()),
        );
        centre(api, BACK_Y + 14, "BACK", t.text());
        api.show();
    }

    fn hit(e: &Event, x: i16, y: i16, w: i16, h: i16) -> bool {
        e.x >= x && e.x < x + w && e.y >= y && e.y < y + h
    }

    fn resolve_colour(s: Settings, seed: u32) -> u8 {
        if !s.single {
            0
        } else if s.colour == 0 {
            1 + ((seed >> 8) % COLOURS as u32) as u8
        } else {
            s.colour
        }
    }

    fn save_state(api: &Api, best: u32, s: Settings) {
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
        blob[..2].copy_from_slice(b"B2");
        blob[2..6].copy_from_slice(&best.to_le_bytes());
        blob[6] = s.theme as u8;
        blob[7] = s.single as u8;
        blob[8] = s.colour;
        api.save(&blob[..9]);
    }

    fn load_state(api: &Api) -> (u32, Settings) {
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
        let n = api.load(blob);
        let mut best = 0;
        let mut s = Settings::new();
        if n >= 6 && &blob[..2] == b"B1" {
            best = u32::from_le_bytes([blob[2], blob[3], blob[4], blob[5]]);
        }
        if n >= 9 && &blob[..2] == b"B2" {
            best = u32::from_le_bytes([blob[2], blob[3], blob[4], blob[5]]);
            s.theme = Theme::from_u8(blob[6]);
            s.single = blob[7] != 0;
            s.colour = blob[8].min(COLOURS as u8);
        }
        (best, s)
    }

    /// Blinks the cleared cells out one by one, from the piece that finished the line outwards.
    /// `before` is the board before the piece was placed. Returns false if the user asked to leave.
    fn animate_clear(
        api: &Api,
        g: &Game,
        before: &[u8; CELLS],
        shape: u8,
        c: usize,
        r: usize,
        cleared: &[u8; CELLS],
        theme: Theme,
        colour: u8,
    ) -> bool {
        let mut anim = *before;
        let sh = &SHAPES[shape as usize];
        for dy in 0..sh.h as usize {
            for dx in 0..sh.w as usize {
                if sh.mask & (1 << (dy * 4 + dx)) != 0 {
                    anim[(r + dy) * SIDE + c + dx] = colour;
                }
            }
        }
        let mut order = [0u8; CELLS];
        let n = clear_order(cleared, shape, c, r, &mut order);
        if n == 0 {
            return true;
        }
        // one block per step, the whole line in about a quarter of a second
        let delay = (300 / n as u32).clamp(12, 45);
        draw_tray(api, g, None, theme);
        for &i in &order[..n] {
            anim[i as usize] = 0;
            draw_board(api, &anim, theme);
            api.show();
            if let Some(e) = api.event(delay) {
                if e.kind == BUTTON {
                    return false;
                }
            }
        }
        true
    }

    /// Counts the score up in a few quick steps. Returns false if the user asked to leave.
    fn animate_score(api: &Api, g: &Game, shown: &mut u32, theme: Theme) -> bool {
        let target = g.score;
        if *shown == target {
            return true;
        }
        let from = *shown;
        for i in 1..=4 {
            *shown = from + (target - from) * i / 4;
            draw_status(api, g, *shown, theme);
            api.show();
            if let Some(e) = api.event(18) {
                if e.kind == BUTTON {
                    *shown = target;
                    return false;
                }
            }
        }
        *shown = target;
        true
    }

    fn main(api: &'static Api) -> i32 {
        let (mut best, mut settings) = load_state(api);
        let mut screen = Screen::Menu;
        let mut selected: Option<usize> = None;
        let mut ghost: Ghost = None;
        let mut shown = 0u32; // the score on screen, tweened towards game.score
        let mut buzz_off: Option<u32> = None;
        let mut paused = false;
        draw_menu(api, best, settings);
        loop {
            let now = api.now();
            if let Some(t) = buzz_off {
                if (now.wrapping_sub(t) as i32) >= 0 {
                    api.vibrate(0, 31);
                    buzz_off = None;
                }
            }
            let timeout = if paused {
                u32::MAX
            } else {
                buzz_off.map_or(u32::MAX, |t| (t.wrapping_sub(now) as i32).max(0) as u32)
            };
            let Some(e) = api.event(timeout) else {
                continue;
            };
            match screen {
                Screen::Menu => match e.kind {
                    BUTTON => {
                        api.vibrate(0, 31);
                        return 0;
                    }
                    PAUSE => paused = true,
                    RESUME => {
                        paused = false;
                        draw_menu(api, best, settings);
                    }
                    TOUCH_DOWN if !paused => {
                        if hit(&e, BTN_X, PLAY_Y, BTN_W, BTN_H) {
                            let seed = api.now() | 1;
                            let g = unsafe { &mut *core::ptr::addr_of_mut!(GAME) };
                            let mut game = Game::new(seed, best);
                            game.colour = resolve_colour(settings, seed);
                            *g = Some(game);
                            selected = None;
                            ghost = None;
                            shown = 0;
                            screen = Screen::Game;
                            draw_game(
                                api,
                                g.as_ref().unwrap(),
                                selected,
                                ghost,
                                shown,
                                settings.theme,
                            );
                        } else if hit(&e, BTN_X, THEMES_Y, BTN_W, BTN_H) {
                            screen = Screen::Themes;
                            draw_themes(api, settings);
                        }
                    }
                    _ => {}
                },
                Screen::Themes => match e.kind {
                    BUTTON => {
                        api.vibrate(0, 31);
                        return 0;
                    }
                    PAUSE => paused = true,
                    RESUME => {
                        paused = false;
                        draw_themes(api, settings);
                    }
                    TOUCH_DOWN if !paused => {
                        let mut changed = false;
                        for i in 0..3 {
                            if settings.theme != Theme::ALL[i]
                                && hit(&e, ROW_X, ROW_Y[i], ROW_W, ROW_H)
                            {
                                settings.theme = Theme::ALL[i];
                                changed = true;
                            }
                        }
                        if hit(&e, ROW_X, TOGGLE_Y, ROW_W, ROW_H) {
                            settings.single = !settings.single;
                            changed = true;
                        }
                        if settings.single && e.y >= SW_Y && e.y < SW_Y + SW && e.x >= SW_X0 {
                            let i = (e.x - SW_X0) / (SW + SW_GAP);
                            if i < 9 && (e.x - SW_X0) % (SW + SW_GAP) < SW {
                                let c = if i == 8 { 0 } else { (i + 1) as u8 };
                                if settings.colour != c {
                                    settings.colour = c;
                                    changed = true;
                                }
                            }
                        }
                        if hit(&e, BACK_X, BACK_Y, BACK_W, BACK_H) {
                            screen = Screen::Menu;
                            draw_menu(api, best, settings);
                            continue;
                        }
                        if changed {
                            save_state(api, best, settings);
                            draw_themes(api, settings);
                        }
                    }
                    _ => {}
                },
                Screen::Game => {
                    let g = unsafe { &mut *core::ptr::addr_of_mut!(GAME) };
                    let Some(game) = g.as_mut() else { continue };
                    match e.kind {
                        BUTTON => {
                            api.vibrate(0, 31);
                            return 0;
                        }
                        PAUSE => paused = true,
                        RESUME => {
                            paused = false;
                            draw_game(api, game, selected, ghost, shown, settings.theme);
                        }
                        CROWN if !paused => {
                            if game.over {
                                continue;
                            }
                            ghost = None;
                            let step = if e.delta < 0 { 2 } else { 1 }; // +2 mod 3 steps back
                            let mut at = selected.map_or(0, |s| s + 1) % 3;
                            for _ in 0..3 {
                                if game.tray[at].is_some() {
                                    selected = Some(at);
                                    break;
                                }
                                at = (at + step) % 3;
                            }
                            draw_game(api, game, selected, ghost, shown, settings.theme);
                        }
                        TOUCH_DOWN if !paused => {
                            if game.over {
                                let seed = api.now() | 1;
                                game.restart(seed);
                                game.colour = resolve_colour(settings, seed);
                                selected = None;
                                ghost = None;
                                shown = 0;
                                draw_game(api, game, selected, ghost, shown, settings.theme);
                                continue;
                            }
                            if e.y >= TRAY_Y
                                && e.y < TRAY_Y + 56
                                && e.x >= SLOT_X0
                                && e.x < SLOT_X0 + SLOT_W * 3
                            {
                                let slot = ((e.x - SLOT_X0) / SLOT_W) as usize;
                                if game.tray[slot].is_some() {
                                    selected = if selected == Some(slot) {
                                        None
                                    } else {
                                        Some(slot)
                                    };
                                    ghost = None;
                                    draw_game(api, game, selected, ghost, shown, settings.theme);
                                }
                                continue;
                            }
                            let Some(slot) = selected else { continue };
                            let board_end = CELL * SIDE as i16;
                            if e.y < BY
                                || e.y >= BY + board_end
                                || e.x < BX
                                || e.x >= BX + board_end
                            {
                                continue;
                            }
                            let Some(p) = game.tray[slot] else { continue };
                            let sh = &SHAPES[p as usize];
                            let (w, h, side) = (sh.w as i16, sh.h as i16, SIDE as i16);
                            // the tap lands on the middle of the piece, so the finger doesn't hide it
                            let c = ((e.x - BX) / CELL - (w - 1) / 2).clamp(0, side - w) as usize;
                            let r = ((e.y - BY) / CELL - (h - 1) / 2).clamp(0, side - h) as usize;
                            if ghost != Some((c, r)) {
                                // first tap, or a tap elsewhere: aim the ghost here
                                ghost = Some((c, r));
                                draw_game(api, game, selected, ghost, shown, settings.theme);
                                continue;
                            }
                            // second tap on the same spot: place it (a red ghost just stays)
                            let before = game.board;
                            let colour = game.colour_of(p);
                            let Some(lines) = game.place(slot, c, r) else {
                                continue;
                            };
                            selected = None;
                            ghost = None;
                            if lines > 0 {
                                if api.vibrate(500, 31) == 0 {
                                    buzz_off = Some(api.now().wrapping_add(45));
                                }
                                if !animate_clear(
                                    api,
                                    game,
                                    &before,
                                    p,
                                    c,
                                    r,
                                    &game.cleared,
                                    settings.theme,
                                    colour,
                                ) {
                                    api.vibrate(0, 31);
                                    return 0;
                                }
                            }
                            if game.over {
                                best = game.best;
                                save_state(api, best, settings);
                                shown = game.score;
                            }
                            draw_game(api, game, selected, ghost, shown, settings.theme);
                            if !game.over && !animate_score(api, game, &mut shown, settings.theme) {
                                api.vibrate(0, 31);
                                return 0;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
