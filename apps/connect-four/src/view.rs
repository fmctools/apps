// Drawing and hit testing, through cmf-wp2-ui's Surface: the watch draws with `&Api`, the tests with `Fb`. The board
// is 7 × 44 px wide and sits low in the circle; above it a row for the disc you are about to drop, above that one
// status line. Everything stays inside the round panel (tested below).

use crate::engine::{H, W, bit};
use crate::game::{Game, LEVEL_NAMES, Outcome, Settings, Side};
use cmf_wp2_ui::draw::{disc, rrect};
use cmf_wp2_ui::text::{big, big_width, centre, int};
use cmf_wp2_ui::{Rgb, Surface};

pub const BLACK: Rgb = Rgb(0, 0, 0);
pub const WHITE: u16 = 0xFFFF;
/// Secondary text.
pub const GREY: u16 = 0x8C71;
/// The board and the menu's rows: the stock selected-row grey.
pub const PANEL: Rgb = Rgb::from565(0x2124);
/// The stock orange accent: the main button.
pub const ACCENT: Rgb = Rgb::from565(0xFD20);
pub const RED: Rgb = Rgb(240, 56, 48);
pub const YELLOW: Rgb = Rgb(255, 204, 0);
pub const GREEN: u16 = cmf_wp2_ui::color::rgb565(60, 220, 110);

pub fn colour(side: Side) -> Rgb {
    match side {
        Side::You => RED,
        Side::Bot => YELLOW,
    }
}

// Board geometry.
pub const CELL: i32 = 44;
pub const DISC_R: i32 = 18;
pub const GRID_X: i32 = 233 - CELL * W as i32 / 2;
/// Bottom edge of the bottom row.
pub const GRID_BOTTOM: i32 = 386;
pub const GRID_TOP: i32 = GRID_BOTTOM - CELL * H as i32;
const PAD: i32 = 8;
pub const FRAME_TOP: i32 = GRID_TOP - PAD;
pub const FRAME_BOTTOM: i32 = GRID_BOTTOM + PAD;
/// Corner radius: small enough that the corners stay outside the column strips the drop animation repaints.
const FRAME_R: i32 = PAD;
/// The row the next disc waits in.
pub const HOVER_Y: i32 = FRAME_TOP - 6 - DISC_R;
const HOVER_TOP: i32 = HOVER_Y - DISC_R - 4;
pub const STATUS_Y: i32 = 38;
pub const FOOTER_Y: i32 = FRAME_BOTTOM + 10;

pub fn cell_x(col: usize) -> i32 {
    GRID_X + col as i32 * CELL + CELL / 2
}

pub fn cell_y(row: usize) -> i32 {
    GRID_BOTTOM - row as i32 * CELL - CELL / 2
}

/// The column under a tap anywhere from the hover row down to the board's bottom edge.
pub fn column_at(x: i32, y: i32) -> Option<usize> {
    if !(HOVER_TOP..FRAME_BOTTOM).contains(&y) || x < GRID_X || x >= GRID_X + CELL * W as i32 {
        return None;
    }
    Some(((x - GRID_X) / CELL) as usize)
}

/// A small text buffer: no heap, no `core::fmt`.
pub struct Buf {
    b: [u8; 32],
    n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 32], n: 0 }
    }

    pub fn s(&mut self, s: &str) -> &mut Buf {
        let k = s.len().min(self.b.len() - self.n);
        self.b[self.n..self.n + k].copy_from_slice(&s.as_bytes()[..k]);
        self.n += k;
        self
    }

    pub fn n(&mut self, v: u32) -> &mut Buf {
        let mut t = [0u8; 11];
        let s = int(v.min(i32::MAX as u32) as i32, &mut t);
        self.s(s)
    }

    pub fn str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("?")
    }
}

impl Default for Buf {
    fn default() -> Self {
        Buf::new()
    }
}

fn clear(s: &mut impl Surface) {
    s.rect(0, 0, 466, 466, 0);
}

/// One board cell: the hole or its disc. `line`: the winning stones once the game is over (the others are dimmed).
fn cell(s: &mut impl Surface, g: &Game, col: usize, row: usize) {
    let (x, y) = (cell_x(col), cell_y(row));
    let Some(side) = g.at(col, row) else {
        disc(s, x, y, DISC_R, BLACK, PANEL);
        return;
    };
    let c = colour(side);
    if g.line != 0 {
        if g.line & bit(col, row) != 0 {
            disc(s, x, y, DISC_R + 3, Rgb(255, 255, 255), PANEL);
            disc(s, x, y, DISC_R - 2, c, Rgb(255, 255, 255));
        } else {
            disc(s, x, y, DISC_R, c.scale(420), PANEL);
        }
        return;
    }
    disc(s, x, y, DISC_R, c, PANEL);
    if g.last == Some((col as u8, row as u8)) {
        disc(s, x, y, 5, c.scale(640), c); // where the last stone went
    }
}

/// Repaints one cell (after a drop, or to take the last-stone mark off).
pub fn redraw_cell(s: &mut impl Surface, g: &Game, col: usize, row: usize) {
    s.rect(GRID_X + col as i32 * CELL, cell_y(row) - CELL / 2, CELL, CELL, PANEL.rgb565());
    cell(s, g, col, row);
}

pub fn board(s: &mut impl Surface, g: &Game) {
    let w = CELL * W as i32 + 2 * PAD;
    rrect(s, GRID_X - PAD, FRAME_TOP, w, FRAME_BOTTOM - FRAME_TOP, FRAME_R, PANEL, BLACK);
    for col in 0..W {
        for row in 0..H {
            cell(s, g, col, row);
        }
    }
}

/// The hover row: the disc about to drop over `col`, or nothing.
pub fn hover(s: &mut impl Surface, at: Option<(usize, Side)>) {
    s.rect(GRID_X - PAD, HOVER_TOP, CELL * W as i32 + 2 * PAD, FRAME_TOP - HOVER_TOP, 0);
    if let Some((col, side)) = at {
        disc(s, cell_x(col), HOVER_Y, DISC_R, colour(side), BLACK);
    }
}

/// One column, from the hover row to the bottom of the board, with a disc falling at height `y` (its centre), or
/// none once it landed.
pub fn falling(s: &mut impl Surface, g: &Game, col: usize, disc_at: Option<(i32, Side)>) {
    let x0 = GRID_X + col as i32 * CELL;
    s.rect(x0, HOVER_TOP, CELL, FRAME_TOP - HOVER_TOP, 0);
    s.rect(x0, FRAME_TOP, CELL, FRAME_BOTTOM - FRAME_TOP, PANEL.rgb565());
    for row in 0..H {
        cell(s, g, col, row);
    }
    if let Some((y, side)) = disc_at {
        let under = if y - DISC_R >= FRAME_TOP { PANEL } else { BLACK };
        disc(s, cell_x(col), y, DISC_R, colour(side), under);
    }
}

/// The status line on top.
pub fn status(s: &mut impl Surface, text: &str, c: u16) {
    s.rect(120, STATUS_Y - 4, 226, 24, 0);
    centre(s, 233, STATUS_Y, text, c);
}

/// What the status line says in a game.
pub fn status_text(g: &Game) -> (&'static str, u16) {
    match g.outcome {
        Some(Outcome::Won) => ("You win!", GREEN),
        Some(Outcome::Lost) => ("Bot wins", YELLOW.rgb565()),
        Some(Outcome::Draw) => ("Draw", WHITE),
        None if g.turn == Side::You => ("Your move", WHITE),
        None => ("Thinking", GREY),
    }
}

/// The level under the board (the tallies are on the start and results screens: the bottom line is too short).
pub fn footer(s: &mut impl Surface, st: &Settings) {
    s.rect(130, FOOTER_Y - 2, 206, 20, 0);
    centre(s, 233, FOOTER_Y, LEVEL_NAMES[st.level()], GREY);
}

/// The whole game screen.
pub fn game(s: &mut impl Surface, g: &Game, st: &Settings, cursor: Option<usize>) {
    clear(s);
    let (text, c) = status_text(g);
    status(s, text, c);
    hover(s, cursor.filter(|_| !g.over() && g.turn == Side::You).map(|c| (c, Side::You)));
    board(s, g);
    footer(s, st);
}

// The start screen: title, two setting rows, Play, the level's tally.

pub const ROW_X: i32 = 63;
pub const ROW_W: i32 = 340;
pub const ROW_H: i32 = 56;
pub const LEVEL_Y: i32 = 160;
pub const FIRST_Y: i32 = 226;
pub const PLAY_Y: i32 = 300;
pub const PLAY_W: i32 = 200;
const TITLE_Y: i32 = 62;
const MENU_TALLY_Y: i32 = 382;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuHit {
    Level,
    First,
    Play,
}

pub fn menu_hit(x: i32, y: i32) -> Option<MenuHit> {
    let inside = |top: i32| (top..top + ROW_H).contains(&y) && (ROW_X - 20..ROW_X + ROW_W + 20).contains(&x);
    if inside(LEVEL_Y) {
        Some(MenuHit::Level)
    } else if inside(FIRST_Y) {
        Some(MenuHit::First)
    } else if (PLAY_Y - 6..PLAY_Y + ROW_H + 10).contains(&y) && (233 - PLAY_W / 2 - 30..233 + PLAY_W / 2 + 30).contains(&x) {
        Some(MenuHit::Play)
    } else {
        None
    }
}

fn setting(s: &mut impl Surface, y: i32, label: &str, value: &str) {
    rrect(s, ROW_X, y, ROW_W, ROW_H, ROW_H / 2, PANEL, BLACK);
    s.text(ROW_X + 28, y + 20, label, GREY);
    let w = cmf_wp2_ui::text::width(value);
    s.text(ROW_X + ROW_W - 28 - w, y + 20, value, WHITE);
}

pub fn menu_row(s: &mut impl Surface, st: &Settings, which: MenuHit) {
    match which {
        MenuHit::Level => setting(s, LEVEL_Y, "Level", LEVEL_NAMES[st.level()]),
        MenuHit::First => setting(s, FIRST_Y, "First", if st.bot_first { "Bot" } else { "You" }),
        MenuHit::Play => {}
    }
}

pub fn menu_tally(s: &mut impl Surface, st: &Settings) {
    s.rect(100, MENU_TALLY_Y - 2, 266, 20, 0);
    let t = st.tally[st.level()];
    let mut b = Buf::new();
    b.s("W ").n(t[0] as u32).s("  L ").n(t[1] as u32).s("  D ").n(t[2] as u32);
    centre(s, 233, MENU_TALLY_Y, b.str(), GREY);
}

pub fn menu(s: &mut impl Surface, st: &Settings) {
    clear(s);
    let title = "Connect Four";
    big(s, 233 - big_width(title, 3) / 2, TITLE_Y, title, 3, WHITE);
    for (i, side) in [Side::You, Side::Bot, Side::You, Side::Bot].into_iter().enumerate() {
        disc(s, 233 - 66 + 44 * i as i32, 118, 15, colour(side), BLACK);
    }
    menu_row(s, st, MenuHit::Level);
    menu_row(s, st, MenuHit::First);
    rrect(s, 233 - PLAY_W / 2, PLAY_Y, PLAY_W, ROW_H, ROW_H / 2, ACCENT, BLACK);
    centre(s, 233, PLAY_Y + 20, "Play", 0);
    menu_tally(s, st);
}

// The results screen.

pub const AGAIN_Y: i32 = 262;
pub const AGAIN_W: i32 = 240;
pub const MENU_Y: i32 = 330;
pub const MENU_W: i32 = 160;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResultHit {
    Again,
    Menu,
}

pub fn result_hit(x: i32, y: i32) -> Option<ResultHit> {
    let near = |cx_w: i32| (233 - cx_w / 2 - 30..233 + cx_w / 2 + 30).contains(&x);
    if (AGAIN_Y - 6..AGAIN_Y + ROW_H + 6).contains(&y) && near(AGAIN_W) {
        Some(ResultHit::Again)
    } else if (MENU_Y - 6..MENU_Y + ROW_H + 14).contains(&y) && near(MENU_W) {
        Some(ResultHit::Menu)
    } else {
        None
    }
}

pub fn result(s: &mut impl Surface, g: &Game, st: &Settings) {
    clear(s);
    let (text, c) = match g.outcome {
        Some(Outcome::Won) => ("You win", GREEN),
        Some(Outcome::Lost) => ("Bot wins", YELLOW.rgb565()),
        _ => ("Draw", WHITE),
    };
    big(s, 233 - big_width(text, 3) / 2, 76, text, 3, c);
    let mut b = Buf::new();
    b.s(LEVEL_NAMES[st.level()]).s(", ").n(g.your_moves() as u32).s(if g.your_moves() == 1 { " move" } else { " moves" });
    centre(s, 233, 116, b.str(), GREY);
    let t = st.tally[st.level()];
    for (i, (n, label)) in [(t[0], "Wins"), (t[1], "Losses"), (t[2], "Draws")].into_iter().enumerate() {
        let cx = 233 + (i as i32 - 1) * 112;
        let mut d = [0u8; 11];
        let num = int(n as i32, &mut d);
        big(s, cx - big_width(num, 3) / 2, 162, num, 3, WHITE);
        centre(s, cx, 196, label, GREY);
    }
    rrect(s, 233 - AGAIN_W / 2, AGAIN_Y, AGAIN_W, ROW_H, ROW_H / 2, ACCENT, BLACK);
    centre(s, 233, AGAIN_Y + 20, "Play again", 0);
    rrect(s, 233 - MENU_W / 2, MENU_Y, MENU_W, ROW_H, ROW_H / 2, PANEL, BLACK);
    centre(s, 233, MENU_Y + 20, "Menu", WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, SIZE};

    fn screen() -> Vec<u16> {
        vec![0u16; (SIZE * SIZE) as usize]
    }

    /// Nothing lit within `margin` px of the round edge or outside it.
    fn inside_circle(px: &[u16], margin: i32) -> Result<(), (i32, i32)> {
        let r = 233 - margin;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (dx, dy) = (2 * x + 1 - SIZE, 2 * y + 1 - SIZE);
                if dx * dx + dy * dy > 4 * r * r && px[(y * SIZE + x) as usize] != 0 {
                    return Err((x, y));
                }
            }
        }
        Ok(())
    }

    fn sample_game() -> Game {
        let mut g = Game::new(false);
        for c in [3, 3, 2, 4, 1, 0, 6, 6, 5, 5, 6, 0, 0, 6] {
            g.drop(c);
        }
        g
    }

    fn tallies() -> Settings {
        Settings { level: 1, bot_first: true, tally: [[0; 3], [999, 999, 999], [0; 3]] }
    }

    #[test]
    fn every_screen_fits_the_circle() {
        let st = tallies();
        let mut won = Game::new(false);
        for c in [0, 0, 1, 1, 2, 2, 3] {
            won.drop(c);
        }
        let mut full = Game::new(false);
        // fill every column so discs sit in all corners
        for _ in 0..H {
            for c in [0, 6, 1, 5, 2, 4, 3] {
                full.drop(c);
            }
        }
        for (name, draw) in [
            ("menu", &(|s: &mut Fb| menu(s, &st)) as &dyn Fn(&mut Fb)),
            ("game", &|s: &mut Fb| game(s, &sample_game(), &st, Some(0))),
            ("game right", &|s: &mut Fb| game(s, &sample_game(), &st, Some(6))),
            ("won", &|s: &mut Fb| game(s, &won, &st, None)),
            ("full", &|s: &mut Fb| game(s, &full, &st, None)),
            ("result", &|s: &mut Fb| result(s, &won, &st)),
            ("falling", &|s: &mut Fb| falling(s, &sample_game(), 0, Some((HOVER_Y, Side::You)))),
        ] {
            let mut px = screen();
            draw(&mut Fb::new(&mut px));
            assert_eq!(inside_circle(&px, 4), Ok(()), "{name}");
        }
    }

    #[test]
    fn taps_find_their_column() {
        for col in 0..W {
            assert_eq!(column_at(cell_x(col), cell_y(0)), Some(col));
            assert_eq!(column_at(cell_x(col), cell_y(H - 1)), Some(col));
            assert_eq!(column_at(cell_x(col), HOVER_Y), Some(col));
            assert_eq!(column_at(GRID_X + col as i32 * CELL, cell_y(2)), Some(col));
            assert_eq!(column_at(GRID_X + col as i32 * CELL + CELL - 1, cell_y(2)), Some(col));
        }
        assert_eq!(column_at(GRID_X - 1, cell_y(2)), None);
        assert_eq!(column_at(GRID_X + 7 * CELL, cell_y(2)), None);
        assert_eq!(column_at(233, STATUS_Y), None);
        assert_eq!(column_at(233, FOOTER_Y + 4), None);
    }

    #[test]
    fn discs_land_where_the_game_says() {
        let g = sample_game();
        let mut px = screen();
        let mut fb = Fb::new(&mut px);
        game(&mut fb, &g, &tallies(), None);
        for col in 0..W {
            for row in 0..H {
                let want = match g.at(col, row) {
                    Some(side) => colour(side).rgb565(),
                    None => 0,
                };
                // a little off centre: the centre of the last stone carries its mark
                assert_eq!(fb.at(cell_x(col) + 9, cell_y(row)), want, "{col},{row}");
            }
        }
        // between holes: the board
        assert_eq!(fb.at(GRID_X + CELL, cell_y(0) - CELL / 2), PANEL.rgb565());
    }

    #[test]
    fn a_falling_disc_repaint_matches_the_board_once_it_lands() {
        let mut g = sample_game();
        let st = tallies();
        let row = g.height(1);
        let side = g.turn;
        let mut px = screen();
        let mut fb = Fb::new(&mut px);
        game(&mut fb, &g, &st, None);
        for y in (HOVER_Y..cell_y(row)).step_by(17) {
            falling(&mut fb, &g, 1, Some((y, side)));
        }
        let prev = g.last;
        g.drop(1);
        falling(&mut fb, &g, 1, None);
        hover(&mut fb, None);
        if let Some((c, r)) = prev {
            redraw_cell(&mut fb, &g, c as usize, r as usize);
        }
        let mut want = screen();
        game(&mut Fb::new(&mut want), &g, &st, None);
        // the status line differs (the caller repaints it); compare the board and hover rows
        for y in HOVER_TOP..FRAME_BOTTOM {
            for x in 0..SIZE {
                assert_eq!(px[(y * SIZE + x) as usize], want[(y * SIZE + x) as usize], "{x},{y}");
            }
        }
    }

    #[test]
    fn menu_and_result_taps() {
        assert_eq!(menu_hit(233, LEVEL_Y + 20), Some(MenuHit::Level));
        assert_eq!(menu_hit(233, FIRST_Y + 20), Some(MenuHit::First));
        assert_eq!(menu_hit(233, PLAY_Y + 20), Some(MenuHit::Play));
        assert_eq!(menu_hit(233, 60), None);
        assert_eq!(result_hit(233, AGAIN_Y + 20), Some(ResultHit::Again));
        assert_eq!(result_hit(233, MENU_Y + 20), Some(ResultHit::Menu));
        assert_eq!(result_hit(233, 100), None);
    }

    #[test]
    fn text_buffer() {
        let mut b = Buf::new();
        b.s("W ").n(0).s(" L ").n(65535);
        assert_eq!(b.str(), "W 0 L 65535");
        let mut b = Buf::new();
        for _ in 0..10 {
            b.s("abcd");
        }
        assert_eq!(b.str().len(), 32);
    }
}
