//! Drawing and hit-testing for a 466x466 round screen.
//!
//! The board is 8 squares of 40 px (320 px), centred: its corners sit 226 px from the screen centre, inside the
//! visible disc (radius 233). The brown surround holds the status line (top), the captured pieces (a row at the
//! top and one at the bottom) and a hint.

use crate::glyphs::{self, blit, BIG, MED};
use crate::{rgb, Gfx};
use crate::engine::pos::*;

pub const SQ: i16 = 40;
pub const BX: i16 = 73;
pub const BY: i16 = 73;
pub const SCREEN: i16 = 466;
/// Scratch buffer for one square (40 x 40 pixels). The watch keeps it in a static: the stack is only 8 KiB.
pub const CELL_LEN: usize = (SQ as usize) * (SQ as usize);
pub type Cell = [u16; CELL_LEN];

pub const BLACK_C: u16 = 0x0000;
pub const WHITE_C: u16 = 0xFFFF;
pub const GOLD: u16 = rgb(255, 205, 80);
pub const TAN: u16 = rgb(205, 170, 120);
pub const TABLE: u16 = rgb(86, 54, 30);
const TABLE_DARK: u16 = rgb(52, 31, 16);
const TABLE_EDGE: u16 = rgb(168, 122, 66);
const LIGHT: u16 = rgb(238, 238, 210);
const DARK: u16 = rgb(118, 150, 86);
const LIGHT_LAST: u16 = rgb(246, 246, 130);
const DARK_LAST: u16 = rgb(186, 202, 68);
const SELECTED: u16 = rgb(255, 214, 80);
const CHECKED: u16 = rgb(235, 90, 70);
const DOT_LIGHT: u16 = rgb(168, 176, 132);
const DOT_DARK: u16 = rgb(78, 104, 56);
const BTN: u16 = rgb(52, 56, 66);

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: i16,
    pub y: i16,
    pub w: u16,
    pub h: u16,
}

impl Rect {
    pub const fn new(x: i16, y: i16, w: u16, h: u16) -> Self {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, px: i16, py: i16) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w as i16 && py < self.y + self.h as i16
    }
}

pub fn text_w(s: &str) -> i16 {
    16 * s.len() as i16
}

pub fn centered<G: Gfx>(g: &G, y: i16, s: &str, c: u16) {
    g.text(SCREEN / 2 - text_w(s) / 2, y, s, c);
}

fn isqrt(n: i32) -> i32 {
    let mut r = 0;
    while (r + 1) * (r + 1) <= n {
        r += 1;
    }
    r
}

/// A filled rectangle with rounded corners of radius `r`.
pub fn round_rect<G: Gfx>(g: &G, x: i16, y: i16, w: u16, h: u16, r: i16, c: u16) {
    let r = r.min(w as i16 / 2).min(h as i16 / 2);
    g.rect(x, y + r, w, h - 2 * r as u16, c);
    for i in 0..r {
        let dy = (r - i) as i32;
        let inset = r - isqrt((r as i32 * r as i32 - (dy - 1) * (dy - 1)).max(0)) as i16;
        let (top, bottom) = (y + i, y + h as i16 - 1 - i);
        g.rect(x + inset, top, w - 2 * inset as u16, 1, c);
        g.rect(x + inset, bottom, w - 2 * inset as u16, 1, c);
    }
}

// ---- menu ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAction {
    Easy,
    Medium,
    Hard,
    Continue,
}

const BTN_W: u16 = 264;
const BTN_H: u16 = 56;
const BTN_X: i16 = 101;
pub const MENU: [(MenuAction, i16); 4] = [
    (MenuAction::Easy, 112),
    (MenuAction::Medium, 180),
    (MenuAction::Hard, 248),
    (MenuAction::Continue, 328),
];

fn menu_rect(a: MenuAction, y: i16) -> Rect {
    if a == MenuAction::Continue { Rect::new(BTN_X + 20, y, BTN_W - 40, 48) } else { Rect::new(BTN_X, y, BTN_W, BTN_H) }
}

pub fn menu_hit(x: i16, y: i16, has_save: bool) -> Option<MenuAction> {
    for (a, ry) in MENU {
        if a == MenuAction::Continue && !has_save {
            continue;
        }
        if menu_rect(a, ry).contains(x, y) {
            return Some(a);
        }
    }
    None
}

/// A 36x36 piece on a flat background colour, drawn with one `pixels` call.
fn sprite<G: Gfx>(g: &G, cell: &mut Cell, x: i16, y: i16, kind: i8, white: bool, bg: u16) {
    let n = BIG + 4;
    cell[..n * n].fill(bg);
    blit(cell, n, glyphs::big(kind), BIG, 2, 2, glyphs::palette(white));
    g.pixels(&cell[..n * n], x, y, n as u16, n as u16);
}

/// A colour a quarter of the way towards white.
fn lighten(c: u16) -> u16 {
    let (r, g, b) = ((c >> 11) & 31, (c >> 5) & 63, c & 31);
    ((r + (31 - r) / 4) << 11) | ((g + (63 - g) / 4) << 5) | (b + (31 - b) / 4)
}

fn menu_button<G: Gfx>(g: &G, cell: &mut Cell, r: Rect, fill: u16, shadow: u16, label: &str, icon: Option<i8>) {
    round_rect(g, r.x, r.y + 4, r.w, r.h, 14, shadow);
    round_rect(g, r.x, r.y, r.w, r.h, 14, fill);
    // light edge along the top for a little depth
    g.rect(r.x + 14, r.y + 2, r.w - 28, 2, lighten(fill));
    if let Some(k) = icon {
        sprite(g, cell, r.x + 12, r.y + (r.h as i16 - 40) / 2, k, true, fill);
    }
    g.text(r.x + r.w as i16 / 2 - text_w(label) / 2, r.y + r.h as i16 / 2 - 8, label, WHITE_C);
}

pub fn draw_menu<G: Gfx>(g: &G, cell: &mut Cell, has_save: bool) {
    g.rect(0, 0, SCREEN as u16, SCREEN as u16, BLACK_C);
    // title with a king and a knight either side
    sprite(g, cell, 136, 34, 6, true, BLACK_C);
    sprite(g, cell, 290, 34, 2, true, BLACK_C);
    centered(g, 46, "CHESS", GOLD);
    g.rect(163, 84, 140, 2, TABLE_EDGE);
    g.rect(213, 82, 40, 6, TABLE_EDGE);
    for (a, y) in MENU {
        let r = menu_rect(a, y);
        match a {
            MenuAction::Easy => menu_button(g, cell, r, rgb(46, 138, 78), rgb(24, 80, 44), "Easy", Some(1)),
            MenuAction::Medium => menu_button(g, cell, r, rgb(206, 138, 28), rgb(120, 76, 10), "Medium", Some(2)),
            MenuAction::Hard => menu_button(g, cell, r, rgb(190, 58, 52), rgb(110, 30, 28), "Hard", Some(6)),
            MenuAction::Continue => {
                if has_save {
                    menu_button(g, cell, r, rgb(48, 98, 168), rgb(26, 56, 102), "Continue", None);
                }
            }
        }
    }
}

// ---- game screen ----

/// The brown table, and the frame round the board. The frame is gold while the watch is thinking.
pub fn draw_game_frame<G: Gfx>(g: &G) {
    g.rect(0, 0, SCREEN as u16, SCREEN as u16, TABLE);
    draw_frame(g, false);
}

pub fn draw_frame<G: Gfx>(g: &G, thinking: bool) {
    // only the 7 px ring round the board: the board itself must not be touched
    let edge = if thinking { GOLD } else { TABLE_EDGE };
    for (inset, w, c) in [(0i16, 2i16, TABLE_DARK), (2, 2, edge), (4, 3, TABLE_DARK)] {
        let (x, y, s) = (BX - 7 + inset, BY - 7 + inset, 8 * SQ + 14 - 2 * inset);
        g.rect(x, y, s as u16, w as u16, c);
        g.rect(x, y + s - w, s as u16, w as u16, c);
        g.rect(x, y + w, w as u16, (s - 2 * w) as u16, c);
        g.rect(x + s - w, y + w, w as u16, (s - 2 * w) as u16, c);
    }
}

/// Result banner over the middle of the board ("You win!", "Draw"...).
pub fn draw_banner<G: Gfx>(g: &G, text: &str, c: u16) {
    let w = text_w(text) as u16 + 48;
    let x = SCREEN / 2 - w as i16 / 2;
    round_rect(g, x - 3, 204, w + 6, 58, 16, TABLE_EDGE);
    round_rect(g, x, 207, w, 52, 14, rgb(24, 22, 26));
    g.text(SCREEN / 2 - text_w(text) / 2, 225, text, c);
}

// ---- promotion popup ----

const PANEL: Rect = Rect::new(121, 201, 224, 64);

/// Promotion choices: queen, rook, bishop, knight.
pub const PROMO: [(u8, Rect); 4] = [
    (Q as u8, Rect::new(133, 213, 40, 40)),
    (R as u8, Rect::new(187, 213, 40, 40)),
    (B as u8, Rect::new(241, 213, 40, 40)),
    (N as u8, Rect::new(295, 213, 40, 40)),
];

pub fn promo_hit(x: i16, y: i16) -> Option<u8> {
    for (p, r) in PROMO {
        if r.contains(x, y) {
            return Some(p);
        }
    }
    None
}

/// A panel over the middle of the board with the four pieces a pawn can become.
pub fn draw_promo_picker<G: Gfx>(g: &G, cell: &mut Cell, white: bool) {
    round_rect(g, PANEL.x - 3, PANEL.y - 3, PANEL.w + 6, PANEL.h + 6, 16, GOLD);
    round_rect(g, PANEL.x, PANEL.y, PANEL.w, PANEL.h, 14, rgb(24, 22, 26));
    for (p, r) in PROMO {
        round_rect(g, r.x - 1, r.y - 1, 42, 42, 8, BTN);
        sprite(g, cell, r.x, r.y, p as i8, white, BTN);
    }
}

// ---- captured pieces ----

/// How many of each piece type (index 1..=5, pawns to queens) of colour `side` are missing from the board.
pub fn missing(pos: &Position, side: i8) -> [u8; 6] {
    const START: [u8; 6] = [0, 8, 2, 2, 2, 1];
    let mut have = [0u8; 6];
    for sq in 0..128usize {
        if sq & 0x88 == 0 {
            let p = pos.b[sq];
            if p != 0 && (p > 0) == (side > 0) && p.abs() < 6 {
                have[p.abs() as usize] += 1;
            }
        }
    }
    let mut out = [0u8; 6];
    for k in 1..6 {
        out[k] = START[k].saturating_sub(have[k]);
    }
    out
}

const ICON: i16 = MED as i16;
const ICON_STEP: i16 = 22;
/// Rows of captured pieces, nearest the board first: (top y). Two above the board, two below.
const ROWS_TOP: [i16; 2] = [38, 12];
const ROWS_BOTTOM: [i16; 2] = [402, 428];

/// Half the width of the visible disc at the row (the narrower of its top and bottom edges).
fn half_chord(y: i16) -> i16 {
    let d = (y - SCREEN / 2).abs().max((y + ICON - SCREEN / 2).abs()) as i32;
    isqrt(233 * 233 - d * d) as i16
}

fn row_capacity(y: i16) -> i16 {
    ((2 * half_chord(y) - 10 - ICON) / ICON_STEP + 1).max(0)
}

fn captured_rows<G: Gfx>(g: &G, pos: &Position, rows: [i16; 2], lost_side: i8) {
    let miss = missing(pos, lost_side);
    // icons in value order, queen first
    let mut list = [0i8; 16];
    let mut n = 0;
    for kind in [5i8, 4, 3, 2, 1] {
        for _ in 0..miss[kind as usize] {
            list[n] = kind;
            n += 1;
        }
    }
    let mut at = 0;
    let mut buf = [0u16; MED * MED];
    for y in rows {
        let hc = half_chord(y);
        g.rect(SCREEN / 2 - hc + 4, y, (2 * hc - 8) as u16, ICON as u16, TABLE);
        let k = (n - at).min(row_capacity(y) as usize);
        let mut x = SCREEN / 2 - (k as i16 * ICON_STEP + (ICON - ICON_STEP)) / 2;
        for &kind in &list[at..at + k] {
            buf.fill(TABLE);
            blit(&mut buf, MED, glyphs::med(kind), MED, 0, 0, glyphs::palette(lost_side == WHITE));
            g.pixels(&buf, x, y, MED as u16, MED as u16);
            x += ICON_STEP;
        }
        at += k;
    }
}

/// The captured pieces. Above the board: the person's lost pieces (taken by the watch); below: the watch's lost pieces.
pub fn draw_captured<G: Gfx>(g: &G, pos: &Position, human: i8) {
    captured_rows(g, pos, ROWS_TOP, human);
    captured_rows(g, pos, ROWS_BOTTOM, -human);
}

// ---- board ----

/// What to mark on the squares.
#[derive(Clone, Copy)]
pub struct Marks {
    /// Last move (0x88 squares) or 0xFF.
    pub last_from: u8,
    pub last_to: u8,
    pub selected: u8,
    /// Bit i set = 0x88 square i is a legal target of the selected piece.
    pub targets: u128,
    /// Square of a king in check, or 0xFF.
    pub check: u8,
}

impl Marks {
    pub const NONE: Marks = Marks { last_from: 0xFF, last_to: 0xFF, selected: 0xFF, targets: 0, check: 0xFF };

    fn flags(&self, sq: u8) -> u16 {
        let mut f = 0;
        if sq == self.last_from || sq == self.last_to {
            f |= 1;
        }
        if sq == self.selected {
            f |= 2;
        }
        if self.targets >> sq & 1 == 1 {
            f |= 4;
        }
        if sq == self.check {
            f |= 8;
        }
        f
    }
}

/// What each square currently shows on the screen, so only squares that changed are redrawn.
pub struct Shown(pub [u16; 64]);

impl Shown {
    pub const fn new() -> Self {
        Shown([0xFFFF; 64])
    }
}

/// 0x88 square -> (column, row) on screen, row 0 on top.
pub fn to_screen(sq: u8, flipped: bool) -> (i16, i16) {
    let (f, r) = ((sq & 7) as i16, (sq >> 4) as i16);
    if flipped { (7 - f, r) } else { (f, 7 - r) }
}

/// Screen position -> 0x88 square.
pub fn square_at(x: i16, y: i16, flipped: bool) -> Option<u8> {
    if x < BX || y < BY || x >= BX + 8 * SQ || y >= BY + 8 * SQ {
        return None;
    }
    let (col, row) = ((x - BX) / SQ, (y - BY) / SQ);
    let (f, r) = if flipped { (7 - col, row) } else { (col, 7 - row) };
    Some((r * 16 + f) as u8)
}

pub fn draw_square<G: Gfx>(g: &G, cell: &mut Cell, pos: &Position, sq: u8, flipped: bool, m: &Marks) {
    let (col, row) = to_screen(sq, flipped);
    let light = (sq & 7) + (sq >> 4) & 1 == 1;
    let f = m.flags(sq);
    let mut bg = if light { LIGHT } else { DARK };
    if f & 1 != 0 {
        bg = if light { LIGHT_LAST } else { DARK_LAST };
    }
    if f & 8 != 0 {
        bg = CHECKED;
    }
    if f & 2 != 0 {
        bg = SELECTED;
    }
    let n = SQ as usize;
    cell.fill(bg);
    let p = pos.b[sq as usize];
    if p != 0 {
        blit(cell, n, glyphs::big(p.abs()), BIG, 2, 2, glyphs::palette(p > 0));
    }
    if f & 4 != 0 {
        if p == 0 {
            // a round dot
            let c = if light { DOT_LIGHT } else { DOT_DARK };
            for y in 0..n {
                for x in 0..n {
                    let (dx, dy) = (x as i32 - 19, y as i32 - 19);
                    if dx * dx + dy * dy <= 30 {
                        cell[y * n + x] = c;
                    }
                }
            }
        } else {
            // capture: red corner marks
            for y in 0..n {
                for x in 0..n {
                    let (ex, ey) = (x.min(n - 1 - x), y.min(n - 1 - y));
                    if (ex < 3 && ey < 10) || (ey < 3 && ex < 10) {
                        cell[y * n + x] = CHECKED;
                    }
                }
            }
        }
    }
    g.pixels(cell, BX + col * SQ, BY + row * SQ, SQ as u16, SQ as u16);
}

/// Redraws the squares whose picture changed since the last call (all of them when `force`).
pub fn sync_board<G: Gfx>(g: &G, cell: &mut Cell, pos: &Position, flipped: bool, m: &Marks, shown: &mut Shown, force: bool) {
    for r in 0..8u8 {
        for f in 0..8u8 {
            let sq = r * 16 + f;
            let code = (pos.b[sq as usize] as u8 as u16) | m.flags(sq) << 8;
            let i = to64(sq);
            if force || shown.0[i] != code {
                shown.0[i] = code;
                draw_square(g, cell, pos, sq, flipped, m);
            }
        }
    }
}

/// Draws the squares a piece sliding across the board covers: the board as it is (`pos` with the moving piece
/// taken off), with `kind`/`white` drawn at pixel offset (px, py) from the board's top-left corner; (qx, qy) is
/// where it was drawn last frame.
/// Returns the 0x88-square mask of everything touched, so the caller can mark those squares as redrawn.
pub fn draw_sliding<G: Gfx>(g: &G, cell: &mut Cell, pos: &Position, flipped: bool, kind: i8, white: bool, px: i16, py: i16, qx: i16, qy: i16) -> u128 {
    let mut touched = 0u128;
    let n = SQ as usize;
    // every square the sprite covers now, or covered a moment ago (to wipe its trail)
    let (c0, c1) = (px.min(qx).div_euclid(SQ), (px.max(qx) + SQ - 1).div_euclid(SQ));
    let (r0, r1) = (py.min(qy).div_euclid(SQ), (py.max(qy) + SQ - 1).div_euclid(SQ));
    for row in r0..=r1 {
        for col in c0..=c1 {
            if !(0..8).contains(&col) || !(0..8).contains(&row) {
                continue;
            }
            let (f, r) = if flipped { (7 - col, row) } else { (col, 7 - row) };
            let sq = (r * 16 + f) as u8;
            let light = (sq & 7) + (sq >> 4) & 1 == 1;
            cell.fill(if light { LIGHT } else { DARK });
            let p = pos.b[sq as usize];
            if p != 0 {
                blit(cell, n, glyphs::big(p.abs()), BIG, 2, 2, glyphs::palette(p > 0));
            }
            blit_at(cell, n, glyphs::big(kind), BIG, (px - col * SQ + 2) as i32, (py - row * SQ + 2) as i32, glyphs::palette(white));
            g.pixels(cell, BX + col * SQ, BY + row * SQ, SQ as u16, SQ as u16);
            touched |= 1u128 << sq;
        }
    }
    touched
}

/// Like `blit` but at a signed offset, clipping to the cell.
fn blit_at(cell: &mut [u16], stride: usize, data: &[u8], n: usize, ox: i32, oy: i32, pal: &glyphs::Palette) {
    for r in 0..n as i32 {
        for c in 0..n as i32 {
            let (x, y) = (ox + c, oy + r);
            if x < 0 || y < 0 || x >= stride as i32 || y >= stride as i32 {
                continue;
            }
            let v = data[(r * n as i32 + c) as usize].wrapping_sub(b'0') as usize;
            if v != 0 && v < 6 {
                cell[y as usize * stride + x as usize] = pal[v];
            }
        }
    }
}

/// Top-left pixel of a square, from the board's corner.
pub fn square_offset(sq: u8, flipped: bool) -> (i16, i16) {
    let (col, row) = to_screen(sq, flipped);
    (col * SQ, row * SQ)
}
