//! The screens, drawn through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Black background, all text
//! in the system font's family (`cmf_wp2_ui::font`, Inter 20 px), the stock colours (`cmf_wp2_app::stock`).
//!
//! What a guess tells is shown by shape as well as colour, so it reads without telling colours apart:
//!
//! - right letter, right place: a solid accent square;
//! - in the word, elsewhere: an accent ring;
//! - not in the word: no tile at all, the letter dimmed.
//!
//! The keyboard keys wear the same marks. Game screen on the round 466×466 panel (`y` of text is the top of its
//! cell: caps start 2 px lower and are 14 px tall; the loader's status bar keeps the top 30 px):
//!
//! ```text
//!  y  36..224  board: 6 rows × 5 tiles of 28 px, 32 px pitch
//!  y 232..274  Q W E R T Y U I O P   keys 40 × 42 on a 44 × 48 grid
//!  y 280..322   A S D F G H J K L
//!  y 328..370     Z X C V B N M
//!  y 376..418     [ Del ] [ Enter ]
//! ```
//!
//! A tap anywhere from y 229 down picks the nearest key of its row, so the keys' hit areas meet without gaps.

use crate::game::{Game, Mark, ROWS, Stats, State};
use crate::words::{LEN, capital};
use cmf_wp2_ui::draw::{ring, rrect};
use cmf_wp2_ui::font;
use cmf_wp2_ui::text::int;
use cmf_wp2_ui::{Rgb, Surface};

pub const BG: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`, `stock::ROW_PRESSED`, `stock::LETTER_BG`.
pub const GREY: u16 = 0x8C92;
pub const ACCENT: u16 = 0xFA23;
pub const ROW_BG: u16 = 0x2966;
pub const PRESSED: u16 = 0x4229;
/// A letter known not to be in the word.
pub const DIM: u16 = 0x52AB;

const fn rgb(c: u16) -> Rgb {
    Rgb::from565(c)
}

/// Caps of [`font`] text start this far below its `y` and are [`CAP`] tall.
const CAP_TOP: i32 = 2;
const CAP: i32 = 14;

/// `y` for text whose caps are centred on `cy`.
const fn text_y(cy: i32) -> i32 {
    cy - CAP / 2 - CAP_TOP
}

// The board.
pub const TILE: i32 = 28;
const TILE_PITCH: i32 = 32;
pub const BOARD_X: i32 = 233 - (TILE_PITCH * (LEN as i32 - 1) + TILE) / 2;
pub const BOARD_Y: i32 = 36;
/// Corner radius of a square tile or key.
const TILE_R: i32 = 6;

pub fn tile_x(col: usize) -> i32 {
    BOARD_X + col as i32 * TILE_PITCH
}

pub fn tile_y(row: usize) -> i32 {
    BOARD_Y + row as i32 * TILE_PITCH
}

// The keyboard.
const KEY_PITCH: i32 = 44;
const KEY_W: i32 = 40;
const KEY_H: i32 = 42;
pub const KB_TOP: i32 = 232;
const KB_PITCH: i32 = 48;
/// Taps from here down go to the keyboard.
pub const KB_HIT_TOP: i32 = KB_TOP - (KB_PITCH - KEY_H) / 2;
const KB_ROWS: [&[u8]; 3] = [b"qwertyuiop", b"asdfghjkl", b"zxcvbnm"];
const WIDE_W: i32 = 128;
const WIDE_GAP: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// A letter `1..=26`.
    Letter(u8),
    Enter,
    Del,
}

fn row_x(row: usize) -> i32 {
    233 - KB_ROWS[row].len() as i32 * KEY_PITCH / 2
}

/// Where a key is drawn: `(x, y, w, h)`.
pub fn key_box(k: Key) -> (i32, i32, i32, i32) {
    let wide_y = KB_TOP + 3 * KB_PITCH;
    match k {
        Key::Letter(l) => {
            for (r, keys) in KB_ROWS.iter().enumerate() {
                if let Some(i) = keys.iter().position(|&c| c - b'a' + 1 == l) {
                    let x = row_x(r) + i as i32 * KEY_PITCH + (KEY_PITCH - KEY_W) / 2;
                    return (x, KB_TOP + r as i32 * KB_PITCH, KEY_W, KEY_H);
                }
            }
            (0, 0, 0, 0)
        }
        Key::Del => (233 - WIDE_GAP / 2 - WIDE_W, wide_y, WIDE_W, KEY_H),
        Key::Enter => (233 + WIDE_GAP / 2, wide_y, WIDE_W, KEY_H),
    }
}

#[cfg(test)]
pub fn key_centre(k: Key) -> (i32, i32) {
    let (x, y, w, h) = key_box(k);
    (x + w / 2, y + h / 2)
}

/// The key a tap at (x, y) means: the nearest one in the row band it falls in.
pub fn key_at(x: i32, y: i32) -> Option<Key> {
    if y < KB_HIT_TOP {
        return None;
    }
    let row = ((y - KB_HIT_TOP) / KB_PITCH) as usize;
    if row >= 3 {
        return Some(if x < 233 { Key::Del } else { Key::Enter });
    }
    let keys = KB_ROWS[row];
    let i = ((x - row_x(row)).div_euclid(KEY_PITCH)).clamp(0, keys.len() as i32 - 1) as usize;
    Some(Key::Letter(keys[i] - b'a' + 1))
}

/// Every key, in drawing order.
fn all_keys() -> impl Iterator<Item = Key> {
    KB_ROWS.iter().flat_map(|r| r.iter().map(|&c| Key::Letter(c - b'a' + 1))).chain([Key::Del, Key::Enter])
}

fn clear(s: &mut impl Surface) {
    s.rect(0, 0, 466, 466, BG);
}

fn letter(s: &mut impl Surface, cx: i32, cy: i32, l: u8, c: u16) {
    let mut b = [0u8; 4];
    let t = capital(l).encode_utf8(&mut b);
    font::draw(s, cx - font::width(t) / 2, text_y(cy), t, c);
}

/// A rounded box outline `t` px wide (inside is painted black).
fn outline(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, r: i32, t: i32, c: u16) {
    rrect(s, x, y, w, h, r, rgb(c), rgb(BG));
    rrect(s, x + t, y + t, w - 2 * t, h - 2 * t, r - t, rgb(BG), rgb(c));
}

/// One mark in a `w × h` box: the shared look of tiles and keys. `typed`: a letter of the row being typed.
fn marked(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, l: u8, m: Mark, idle: u16) {
    let (cx, cy) = (x + w / 2, y + h / 2);
    s.rect(x, y, w, h, BG);
    match m {
        Mark::Correct => {
            rrect(s, x, y, w, h, TILE_R, rgb(ACCENT), rgb(BG));
            letter(s, cx, cy, l, WHITE);
        }
        Mark::Present => {
            let r = w.min(h) / 2;
            ring(s, cx, cy, r - 3, r, rgb(ACCENT), rgb(BG));
            letter(s, cx, cy, l, WHITE);
        }
        Mark::Absent => letter(s, cx, cy, l, DIM),
        Mark::Unknown if l == 0 => outline(s, x, y, w, h, TILE_R, 2, ROW_BG),
        Mark::Unknown => {
            rrect(s, x, y, w, h, TILE_R, rgb(idle), rgb(BG));
            letter(s, cx, cy, l, WHITE);
        }
    }
}

/// A board tile: letter `l` (0 = empty) with mark `m`.
pub fn tile(s: &mut impl Surface, row: usize, col: usize, l: u8, m: Mark, dx: i32) {
    marked(s, tile_x(col) + dx, tile_y(row), TILE, TILE, l, m, PRESSED);
}

/// The letters and marks of board row `row`: guessed rows show `revealed` of their marks (the rest as typed), the
/// row being typed its letters, later rows nothing.
pub fn row_tiles(g: &Game, row: usize, revealed: usize) -> [(u8, Mark); LEN] {
    let mut out = [(0, Mark::Unknown); LEN];
    if row < g.n as usize {
        let m = g.marks(row);
        for i in 0..LEN {
            out[i] = (g.rows[row][i], if i < revealed { m[i] } else { Mark::Unknown });
        }
    } else if row == g.n as usize && !g.over() {
        for (i, o) in out.iter_mut().enumerate() {
            o.0 = g.cur[i];
        }
    }
    out
}

/// Repaints board row `row` shifted `dx` px (the shake of a refused guess).
pub fn board_row(s: &mut impl Surface, g: &Game, row: usize, revealed: usize, dx: i32) {
    s.rect(BOARD_X - 16, tile_y(row), TILE_PITCH * LEN as i32 + 32, TILE, BG);
    for (i, (l, m)) in row_tiles(g, row, revealed).into_iter().enumerate() {
        tile(s, row, i, l, m, dx);
    }
}

/// The board, with row `reveal.0` showing only `reveal.1` of its marks.
pub fn board(s: &mut impl Surface, g: &Game, reveal: Option<(usize, usize)>) {
    // wide enough for a toast's pill too
    s.rect(233 - 140, BOARD_Y - 4, 280, TILE_PITCH * ROWS as i32 + 4, BG);
    for row in 0..ROWS {
        let k = match reveal {
            Some((r, k)) if r == row => k,
            _ => LEN,
        };
        board_row(s, g, row, k, 0);
    }
}

pub fn key(s: &mut impl Surface, k: Key, hints: &[Mark; 27], ready: bool) {
    let (x, y, w, h) = key_box(k);
    match k {
        Key::Letter(l) => marked(s, x, y, w, h, l, hints[l as usize], ROW_BG),
        Key::Del | Key::Enter => {
            let (label, bg) = if k == Key::Del { ("Del", ROW_BG) } else { ("Enter", if ready { ACCENT } else { ROW_BG }) };
            rrect(s, x, y, w, h, h / 2, rgb(bg), rgb(BG));
            font::centre(s, x + w / 2, text_y(y + h / 2), label, WHITE);
        }
    }
}

/// The whole keyboard. `ready`: five letters typed, Enter lights up.
pub fn keyboard(s: &mut impl Surface, hints: &[Mark; 27], ready: bool) {
    for k in all_keys() {
        key(s, k, hints, ready);
    }
}

/// A message centred on `cy`: [`toast_y`] for one about a row, [`END_TOAST_Y`] at the end of a game.
pub fn toast(s: &mut impl Surface, text: &str, cy: i32) {
    let w = font::width(text) + 40;
    rrect(s, 233 - w / 2, cy - TOAST_H / 2, w, TOAST_H, TOAST_H / 2, rgb(WHITE), rgb(BG));
    font::centre(s, 233, text_y(cy), text, BG);
}

/// Tall enough for a line, short enough to sit on the row below another without touching it.
const TOAST_H: i32 = 34;

/// Where a message about board row `row` goes: over the next row, so the row itself stays in sight.
pub fn toast_y(row: usize) -> i32 {
    let r = if row + 1 < ROWS { row + 1 } else { row.saturating_sub(1) };
    tile_y(r) + TILE / 2
}

/// The end of a game: over the keyboard's top row, the board stays in sight.
pub const END_TOAST_Y: i32 = KB_TOP + KEY_H / 2;

/// The message at the end of a game, on a cleared band over the keyboard's top row (no longer needed).
pub fn end_toast(s: &mut impl Surface, text: &str) {
    s.rect(0, KB_TOP - 2, 466, KEY_H + 4, BG);
    toast(s, text, END_TOAST_Y);
}

/// The game screen.
pub fn game(s: &mut impl Surface, g: &Game, reveal: Option<(usize, usize)>) {
    clear(s);
    board(s, g, reveal);
    let hints = g.hints_rows(reveal.map_or(g.n as usize, |(r, _)| r));
    keyboard(s, &hints, g.len as usize == LEN);
}

/// A small text buffer: no heap, no `core::fmt`.
pub struct Buf {
    b: [u8; 40],
    n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 40], n: 0 }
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

    /// Two digits, zero-padded.
    pub fn n2(&mut self, v: u32) -> &mut Buf {
        if v < 10 {
            self.s("0");
        }
        self.n(v)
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

fn pill(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, label: &str, bg: u16) {
    rrect(s, x, y, w, h, h / 2, rgb(bg), rgb(BG));
    font::centre(s, x + w / 2, text_y(y + h / 2), label, WHITE);
}

// The start screen: title, four rows, the streak.

pub const ROW_X: i32 = 63;
pub const ROW_W: i32 = 340;
pub const ROW_H: i32 = 56;
const MENU_TITLE_Y: i32 = 56;
pub const MENU_Y: [i32; 4] = [108, 172, 236, 300];
const MENU_FOOT_Y: i32 = 378;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuHit {
    Daily,
    Practice,
    Stats,
    Help,
}

const MENU: [(MenuHit, &str); 4] =
    [(MenuHit::Daily, "Daily"), (MenuHit::Practice, "Practice"), (MenuHit::Stats, "Statistics"), (MenuHit::Help, "How to play")];

pub fn menu_hit(x: i32, y: i32) -> Option<MenuHit> {
    if !(ROW_X - 30..ROW_X + ROW_W + 30).contains(&x) {
        return None;
    }
    // each row's band reaches half the gap to the next
    let gap = MENU_Y[1] - MENU_Y[0] - ROW_H;
    MENU.iter().zip(MENU_Y).find(|&(_, top)| (top - gap / 2..top + ROW_H + gap / 2 + 1).contains(&y)).map(|(m, _)| m.0)
}

/// The start screen. `daily`: what today's game is at ("Play", "2 of 6", "Solved 3/6", "Missed"); `practice`:
/// "Resume" for an unfinished one, else "".
pub fn menu(s: &mut impl Surface, daily: &str, practice: &str, streak: u16, best: u16) {
    clear(s);
    font::centre(s, 233, MENU_TITLE_Y, "Word Guess", WHITE);
    for ((hit, label), y) in MENU.iter().zip(MENU_Y) {
        rrect(s, ROW_X, y, ROW_W, ROW_H, ROW_H / 2, rgb(ROW_BG), rgb(BG));
        font::draw(s, ROW_X + 28, text_y(y + ROW_H / 2), label, WHITE);
        let (value, c) = match hit {
            MenuHit::Daily => (daily, if daily == "Play" { ACCENT } else { GREY }),
            MenuHit::Practice => (practice, GREY),
            _ => ("", GREY),
        };
        font::draw(s, ROW_X + ROW_W - 28 - font::width(value), text_y(y + ROW_H / 2), value, c);
    }
    let mut b = Buf::new();
    b.s("Streak ").n(streak as u32).s("   Best ").n(best as u32);
    font::centre(s, 233, MENU_FOOT_Y, b.str(), GREY);
}

// Statistics: four numbers, then the guess distribution.

const COL_PITCH: i32 = 92;
const BAR_MAX: i32 = 190;
/// Labels 26 px left of the bars; the whole block centred.
const BAR_X: i32 = 233 - (26 + BAR_MAX) / 2 + 26;
const BAR_H: i32 = 18;

fn numbers(s: &mut impl Surface, y: i32, st: &Stats, today: Option<i32>) {
    let vals = [st.played as u32, st.win_pct(), st.current(today) as u32, st.best as u32];
    for (i, (v, label)) in vals.into_iter().zip(["Played", "Win %", "Streak", "Best"]).enumerate() {
        let cx = 233 + (2 * i as i32 - 3) * COL_PITCH / 2;
        let mut b = Buf::new();
        b.n(v);
        font::centre(s, cx, y, b.str(), WHITE);
        font::centre(s, cx, y + 22, label, GREY);
    }
}

/// Wins by guesses: one bar per row count, `mark` (1-based) in the accent.
fn bars(s: &mut impl Surface, y: i32, pitch: i32, st: &Stats, mark: Option<usize>) {
    let most = st.dist.iter().copied().max().unwrap_or(0).max(1) as i32;
    for i in 0..ROWS {
        let top = y + i as i32 * pitch;
        let mut d = [0u8; 11];
        font::centre(s, BAR_X - 18, text_y(top + BAR_H / 2), int(i as i32 + 1, &mut d), GREY);
        let n = st.dist[i];
        let mut b = [0u8; 11];
        let num = int(n as i32, &mut b);
        let w = (n as i32 * BAR_MAX / most).max(font::width(num) + 14);
        let c = if mark == Some(i + 1) { ACCENT } else { ROW_BG };
        rrect(s, BAR_X, top, w, BAR_H, 4, rgb(c), rgb(BG));
        font::draw(s, BAR_X + w - 7 - font::width(num), text_y(top + BAR_H / 2), num, WHITE);
    }
}

pub const BACK_Y: i32 = 336;
pub const BACK_W: i32 = 160;

pub fn stats(s: &mut impl Surface, daily: &Stats, practice: &Stats, today: Option<i32>) {
    clear(s);
    font::centre(s, 233, 52, "Statistics", WHITE);
    numbers(s, 88, daily, today);
    bars(s, 144, 22, daily, None);
    let mut b = Buf::new();
    b.s("Practice ").n(practice.played as u32).s(" played, ").n(practice.win_pct()).s("% won");
    font::centre(s, 233, 286, b.str(), GREY);
    pill(s, 233 - BACK_W / 2, BACK_Y, BACK_W, 52, "Back", ROW_BG);
}

// The end of a game.

pub const END_BTN_Y: i32 = 340;
pub const END_BTN_H: i32 = 52;
const END_BTN_W: i32 = 146;
const END_BTN_GAP: i32 = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EndHit {
    /// Practice after the daily game, another practice word after a practice one.
    Practice,
    Menu,
}

pub fn end_hit(x: i32, y: i32) -> Option<EndHit> {
    if !(END_BTN_Y - 14..END_BTN_Y + END_BTN_H + 30).contains(&y) || !(40..426).contains(&x) {
        return None;
    }
    Some(if x < 233 { EndHit::Practice } else { EndHit::Menu })
}

/// After a game: how it went, the word, a line (`Next word in 05:12`, or the practice tally), the statistics of
/// its kind and the buttons.
pub fn end(s: &mut impl Surface, g: &Game, st: &Stats, today: Option<i32>, line: &str, daily: bool) {
    clear(s);
    let won = g.state() == State::Won;
    let mut b = Buf::new();
    if won {
        b.s("Solved in ").n(g.n as u32);
    } else {
        b.s("The word was");
    }
    font::centre(s, 233, 46, b.str(), if won { WHITE } else { GREY });
    let w = g.word();
    for (i, &l) in w.iter().enumerate() {
        marked(s, 233 - 102 + i as i32 * 42, 72, 36, 36, l, Mark::Correct, ROW_BG);
    }
    font::centre(s, 233, 118, line, GREY);
    numbers(s, 148, st, today);
    bars(s, 200, 21, st, if won { Some(g.n as usize) } else { None });
    let x0 = 233 - END_BTN_GAP / 2 - END_BTN_W;
    pill(s, x0, END_BTN_Y, END_BTN_W, END_BTN_H, if daily { "Practice" } else { "Again" }, ACCENT);
    pill(s, 233 + END_BTN_GAP / 2, END_BTN_Y, END_BTN_W, END_BTN_H, "Menu", ROW_BG);
}

/// The text line of [`end`] for a daily game: the time to the next word.
pub fn countdown(b: &mut Buf, until: Option<(u32, u32)>) {
    match until {
        Some((h, m)) => {
            b.s("Next word in ").n2(h).s(":").n2(m);
        }
        None => {
            b.s("Next word at midnight");
        }
    }
}

// How to play.

pub const TICKS_Y: i32 = 318;
const TICKS_W: i32 = 300;

pub fn help_hit_ticks(x: i32, y: i32) -> bool {
    (TICKS_Y - 6..TICKS_Y + ROW_H + 6).contains(&y) && (233 - TICKS_W / 2 - 20..233 + TICKS_W / 2 + 20).contains(&x)
}

pub fn help(s: &mut impl Surface, ticks: bool) {
    clear(s);
    font::centre(s, 233, 44, "How to play", WHITE);
    font::centre(s, 233, 76, "Find the word in six tries.", GREY);
    font::centre(s, 233, 100, "Each guess marks its letters:", GREY);
    let legend = [(23u8, Mark::Correct, "Right place"), (15, Mark::Present, "In the word, elsewhere"), (18, Mark::Absent, "Not in the word")];
    for (i, (l, m, text)) in legend.into_iter().enumerate() {
        let y = 136 + i as i32 * 42;
        marked(s, 76, y, 32, 32, l, m, ROW_BG);
        font::draw(s, 124, text_y(y + 16), text, WHITE);
    }
    font::centre(s, 233, 270, "A new daily word at midnight", GREY);
    rrect(s, 233 - TICKS_W / 2, TICKS_Y, TICKS_W, ROW_H, ROW_H / 2, rgb(ROW_BG), rgb(BG));
    font::draw(s, 233 - TICKS_W / 2 + 28, text_y(TICKS_Y + ROW_H / 2), "Key ticks", WHITE);
    let v = if ticks { "On" } else { "Off" };
    font::draw(s, 233 + TICKS_W / 2 - 28 - font::width(v), text_y(TICKS_Y + ROW_H / 2), v, if ticks { ACCENT } else { GREY });
    font::centre(s, 233, 392, "Tap to go back", GREY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Save, Submit};
    use crate::words::{self, word};
    use cmf_wp2_ui::{Fb, SIZE};

    fn screen() -> Vec<u16> {
        vec![0u16; (SIZE * SIZE) as usize]
    }

    /// Nothing lit within `margin` px of the round edge or outside it, nor in the status bar's band.
    fn fits(px: &[u16], margin: i32) -> Result<(), (i32, i32)> {
        let r = 233 - margin;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (dx, dy) = (2 * x + 1 - SIZE, 2 * y + 1 - SIZE);
                let lit = px[(y * SIZE + x) as usize] != 0;
                if lit && (dx * dx + dy * dy > 4 * r * r || y < 30) {
                    return Err((x, y));
                }
            }
        }
        Ok(())
    }

    fn game_for(answer: &str) -> Game {
        let w = word(answer);
        let i = (0..words::ANSWER_COUNT).find(|&i| words::answer(i) == w).unwrap();
        Game::new(i as u16)
    }

    fn play(g: &mut Game, s: &str) -> Submit {
        for c in s.bytes() {
            g.letter(c - b'a' + 1);
        }
        g.submit()
    }

    fn big_stats() -> Stats {
        Stats { played: 9999, wins: 9998, streak: 999, best: 9999, last_win: 0, dist: [9999, 5000, 1, 0, 70, 9999] }
    }

    #[test]
    fn every_screen_fits_the_circle() {
        let mut mid = game_for("crane");
        play(&mut mid, "trace");
        play(&mut mid, "nacre");
        play(&mut mid, "cr");
        let mut full = game_for("crane");
        for w in ["ghost", "plumb", "dizzy", "fjord", "whisk", "vouch"] {
            play(&mut full, w);
        }
        let st = big_stats();
        let mut b = Buf::new();
        countdown(&mut b, Some((23, 59)));
        let line = b.str().to_string();
        let cases: Vec<(&str, Box<dyn Fn(&mut Fb)>)> = vec![
            ("menu", Box::new(|s| menu(s, "Solved 6/6", "Resume", 9999, 9999))),
            ("game", Box::new(|s| game(s, &mid, None))),
            ("game revealing", Box::new(|s| game(s, &mid, Some((1, 2))))),
            ("game lost", Box::new(|s| game(s, &full, None))),
            ("shake", Box::new(|s| {
                game(s, &mid, None);
                board_row(s, &mid, 2, 0, -8);
                board_row(s, &mid, 2, 0, 8);
            })),
            ("toast", Box::new(|s| {
                game(s, &mid, None);
                toast(s, "Not in word list", toast_y(2));
                toast(s, "Five letters, please", toast_y(5));
                end_toast(s, "First try!");
            })),
            ("end won", Box::new(|s| end(s, &mid, &st, Some(1), &line, true))),
            ("end lost", Box::new(|s| end(s, &full, &st, Some(1), "Practice 9999 of 9999", false))),
            ("stats", Box::new(|s| stats(s, &st, &st, Some(0)))),
            ("help on", Box::new(|s| help(s, true))),
            ("help off", Box::new(|s| help(s, false))),
        ];
        for (name, draw) in cases {
            let mut px = screen();
            draw(&mut Fb::new(&mut px));
            assert_eq!(fits(&px, 6), Ok(()), "{name}");
        }
    }

    #[test]
    fn every_key_centre_hits_its_key() {
        for k in all_keys() {
            let (x, y) = key_centre(k);
            assert_eq!(key_at(x, y), Some(k), "{k:?}");
            let (bx, by, w, h) = key_box(k);
            // the drawn box's corners too
            for (px, py) in [(bx, by), (bx + w - 1, by), (bx, by + h - 1), (bx + w - 1, by + h - 1)] {
                assert_eq!(key_at(px, py), Some(k), "{k:?} at {px},{py}");
            }
        }
        assert_eq!(all_keys().count(), 28);
        for l in 1..=26u8 {
            assert_ne!(key_box(Key::Letter(l)).2, 0, "letter {l} has a key");
        }
    }

    #[test]
    fn hit_areas_are_generous_and_stop_at_the_board() {
        // between keys and past the row ends: still the nearest key
        let (qx, qy) = key_centre(Key::Letter(17)); // q
        assert_eq!(key_at(qx - 30, qy), Some(Key::Letter(17)));
        let (px, py) = key_centre(Key::Letter(16)); // p
        assert_eq!(key_at(px + 30, py), Some(Key::Letter(16)));
        let (_, ay) = key_centre(Key::Letter(1));
        assert_eq!(key_at(5, ay), Some(Key::Letter(1)));
        assert_eq!(key_at(233, 460), Some(Key::Enter));
        assert_eq!(key_at(10, 440), Some(Key::Del));
        // the rows' bands meet: every y from the top of the keyboard down lands on some key
        for y in KB_HIT_TOP..466 {
            assert!(key_at(233, y).is_some(), "{y}");
        }
        assert_eq!(key_at(233, KB_HIT_TOP - 1), None);
        assert_eq!(key_at(233, tile_y(5) + TILE / 2), None);
        // keys are big enough to hit
        let (_, _, w, h) = key_box(Key::Letter(1));
        assert!(w >= 40 && h >= 42);
        assert!(KB_HIT_TOP > tile_y(ROWS - 1) + TILE);
    }

    #[test]
    fn tiles_show_their_marks_by_shape() {
        let mut g = game_for("crane");
        play(&mut g, "nacre"); // P P P P C
        play(&mut g, "ghost"); // all absent
        play(&mut g, "cr");
        let mut px = screen();
        let mut fb = Fb::new(&mut px);
        game(&mut fb, &g, None);
        let corner = |fb: &Fb, r: usize, c: usize| fb.at(tile_x(c) + 2, tile_y(r) + 2);
        // correct: a filled square, so its corner is lit
        assert_eq!(corner(&fb, 0, 4), ACCENT);
        // present: a ring, the corner stays dark and the ring's top is lit
        assert_eq!(corner(&fb, 0, 0), BG);
        assert_eq!(fb.at(tile_x(0) + TILE / 2, tile_y(0) + 2), ACCENT);
        // absent: no tile
        assert_eq!(corner(&fb, 1, 0), BG);
        assert_eq!(fb.at(tile_x(0) + TILE / 2, tile_y(1) + 1), BG);
        // typed: a filled grey tile; empty: an outline
        assert_eq!(corner(&fb, 2, 0), PRESSED);
        assert_eq!(fb.at(tile_x(3) + TILE / 2, tile_y(2) + TILE / 2), BG);
        assert_eq!(fb.at(tile_x(3), tile_y(2) + TILE / 2), ROW_BG);
        // keys follow the hints
        let at = |fb: &Fb, l: u8| {
            let (x, y, _, _) = key_box(Key::Letter(l));
            fb.at(x + 4, y + 4)
        };
        assert_eq!(at(&fb, 5), ACCENT); // e: right place
        assert_eq!(at(&fb, 14), BG); // n: ring
        assert_eq!(at(&fb, 7), BG); // g: absent
        assert_eq!(at(&fb, 26), ROW_BG); // z: unknown
    }

    #[test]
    fn row_repaints_match_a_full_repaint() {
        let mut g = game_for("crane");
        play(&mut g, "trace");
        let mut px = screen();
        let mut fb = Fb::new(&mut px);
        game(&mut fb, &g, Some((0, 0)));
        for k in 1..=LEN {
            board_row(&mut fb, &g, 0, k, 0);
        }
        keyboard(&mut fb, &g.hints(), false);
        g.letter(3);
        tile(&mut fb, 1, 0, 3, Mark::Unknown, 0);
        let mut want = screen();
        game(&mut Fb::new(&mut want), &g, None);
        assert!(px == want, "partial repaints left something behind");
    }

    #[test]
    fn a_toast_goes_without_a_trace_and_spares_its_row() {
        let mut g = game_for("crane");
        play(&mut g, "trace");
        play(&mut g, "nacre");
        let mut want = screen();
        game(&mut Fb::new(&mut want), &g, None);
        for row in 0..ROWS {
            let mut px = screen();
            let mut fb = Fb::new(&mut px);
            game(&mut fb, &g, None);
            toast(&mut fb, "Five letters, please", toast_y(row));
            // the row it is about is untouched
            for y in tile_y(row)..tile_y(row) + TILE {
                for x in 0..SIZE {
                    assert_eq!(px[(y * SIZE + x) as usize], want[(y * SIZE + x) as usize], "row {row} at {x},{y}");
                }
            }
            let mut fb = Fb::new(&mut px);
            board(&mut fb, &g, None);
            assert!(px == want, "row {row}: the toast left something behind");
        }
    }

    #[test]
    fn menu_end_and_help_taps() {
        for (i, m) in [MenuHit::Daily, MenuHit::Practice, MenuHit::Stats, MenuHit::Help].into_iter().enumerate() {
            assert_eq!(menu_hit(233, MENU_Y[i] + ROW_H / 2), Some(m));
            assert_eq!(menu_hit(ROW_X + 4, MENU_Y[i] + 2), Some(m));
        }
        assert_eq!(menu_hit(233, MENU_TITLE_Y), None);
        assert_eq!(end_hit(150, END_BTN_Y + 20), Some(EndHit::Practice));
        assert_eq!(end_hit(320, END_BTN_Y + 20), Some(EndHit::Menu));
        assert_eq!(end_hit(233, 200), None);
        assert!(help_hit_ticks(233, TICKS_Y + 20));
        assert!(!help_hit_ticks(233, 150));
    }

    #[test]
    fn countdown_and_buffer() {
        let mut b = Buf::new();
        countdown(&mut b, Some((5, 7)));
        assert_eq!(b.str(), "Next word in 05:07");
        let mut b = Buf::new();
        countdown(&mut b, None);
        assert_eq!(b.str(), "Next word at midnight");
        let mut b = Buf::new();
        for _ in 0..20 {
            b.s("abc");
        }
        assert_eq!(b.str().len(), 40);
        let _ = Save::new();
    }
}
