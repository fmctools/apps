//! The board on the round screen: a 4 by 4 grid of tiles with the score over it, and the tiles sliding into their
//! new places after a move.
//!
//! A move is drawn in layers and every pixel is written once, so nothing flickers: the cells nothing travels into,
//! then the travelling tiles (both halves of a join travel into the same cell), then the joins popping, then the new
//! tile growing in.

use crate::game::{Board, Moved, value};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, ONE, SIZE, Surface, draw, font};

const GAP: i32 = 7;
/// 305 px across: the four corners sit 17 px inside the round panel, so the board fills it.
const CELL: i32 = 71;
const PITCH: i32 = CELL + GAP;
const HALF: i32 = (4 * PITCH - GAP) / 2;
const LEFT: i32 = C - HALF;
/// The board sits this far under the middle, which keeps the score line clear of the status bar.
const DOWN: i32 = 16;
const TOP: i32 = C - HALF + DOWN;
/// The middle of the board: a touch is read as a direction from here.
const MID_Y: i32 = TOP + HALF;

const SLIDE_MS: u32 = 110;
const POP_MS: u32 = 90;
const BORN_MS: u32 = 90;

const BED: Rgb = Rgb(36, 33, 31);
const EMPTY: Rgb = Rgb(58, 54, 50);
const INK: Rgb = Rgb(250, 248, 245);
const DARK_INK: Rgb = Rgb(62, 54, 47);
const DIM: Rgb = Rgb(150, 144, 138);
const ACCENT: Rgb = Rgb(255, 122, 26);

/// The colour of a tile by its value: warm for the small ones, gold in the middle, cool once they get big.
fn tile(exp: u8) -> Rgb {
    match exp {
        0 => EMPTY,
        1 => Rgb(238, 228, 216),
        2 => Rgb(236, 220, 194),
        3 => Rgb(242, 177, 121),
        4 => Rgb(245, 149, 99),
        5 => Rgb(246, 124, 95),
        6 => Rgb(246, 94, 59),
        7 => Rgb(237, 207, 114),
        8 => Rgb(237, 204, 97),
        9 => Rgb(237, 200, 80),
        10 => Rgb(237, 197, 63),
        11 => Rgb(240, 200, 60),
        _ => Rgb(60, 200, 130),
    }
}

fn ink(exp: u8) -> Rgb {
    if exp >= 7 { INK } else { DARK_INK }
}

fn cell_xy(i: usize) -> (i32, i32) {
    (LEFT + (i % 4) as i32 * PITCH, TOP + (i / 4) as i32 * PITCH)
}

fn cell_c(i: usize) -> (i32, i32) {
    let (x, y) = cell_xy(i);
    (x + CELL / 2, y + CELL / 2)
}

/// A tile travelling this move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub from: usize,
    pub to: usize,
    pub exp: u8,
}

/// What the screen draws. `cells` is always the board the move ends on.
#[derive(Clone, Copy)]
pub struct View {
    pub cells: Board,
    pub score: u32,
    pub best: u32,
    pub runs: [Run; 16],
    pub n: usize,
    pub merged: [u8; 8],
    pub merges: usize,
    /// The slide's progress, `ONE` when arrived.
    pub at: i32,
    pub pop: i32,
    pub born: Option<usize>,
    pub grown: i32,
    pub stuck: bool,
    pub won: bool,
}

impl View {
    /// The board at rest.
    pub fn still(cells: Board, score: u32, best: u32, stuck: bool) -> View {
        View {
            cells,
            score,
            best,
            runs: [Run { from: 0, to: 0, exp: 0 }; 16],
            n: 0,
            merged: [0; 8],
            merges: 0,
            at: ONE,
            pop: ONE,
            born: None,
            grown: ONE,
            stuck,
            won: false,
        }
    }

    /// The move `m` landing.
    pub fn moving(score: u32, best: u32, m: &Moved) -> View {
        let mut runs = [Run { from: 0, to: 0, exp: 0 }; 16];
        for (k, s) in m.slides[..m.n].iter().enumerate().take(16) {
            runs[k] = Run { from: s.from as usize, to: s.to as usize, exp: s.exp };
        }
        View {
            cells: m.board,
            score,
            best,
            runs,
            n: m.n,
            merged: m.merged,
            merges: m.merges,
            at: 0,
            pop: 0,
            born: m.born.map(usize::from),
            grown: if m.born.is_some() { 0 } else { ONE },
            stuck: m.stuck,
            won: m.won,
        }
    }

    pub fn travelling(&self) -> bool {
        // only a tile that changes cell needs time; one already in place is just drawn
        self.runs[..self.n].iter().any(|r| r.from != r.to) && self.at < ONE
    }

    pub fn growing(&self) -> bool {
        self.born.is_some() && self.grown < ONE
    }

    pub fn popping(&self) -> bool {
        self.merges > 0 && self.pop < ONE
    }

    pub fn settling(&self) -> bool {
        self.travelling() || self.popping() || self.growing()
    }

    /// Moves the animation on by `ms`; answers whether anything is still moving.
    pub fn advance(&mut self, ms: u32) -> bool {
        if self.travelling() {
            self.at = (self.at + step(ms, SLIDE_MS)).min(ONE);
            if self.at >= ONE && self.popping() {
                self.pop = 0;
            }
        } else if self.popping() {
            self.pop = (self.pop + step(ms, POP_MS)).min(ONE);
        } else if self.growing() {
            self.grown = (self.grown + step(ms, BORN_MS)).min(ONE);
        }
        self.settling()
    }

    /// Everything has arrived at once: the move's board as it is.
    pub fn settle(&mut self) {
        self.at = ONE;
        self.pop = ONE;
        self.grown = ONE;
    }

    /// The cell `i` is drawn by a travelling tile or a pop, so its settled tile is skipped.
    fn claimed(&self, i: usize) -> bool {
        self.runs[..self.n].iter().any(|r| r.to == i) || self.merged[..self.merges].contains(&(i as u8))
    }
}

fn step(ms: u32, of: u32) -> i32 {
    (ms as i32).saturating_mul(ONE) / of.max(1) as i32
}

fn ease(t: i32) -> i32 {
    let t = t.clamp(0, ONE);
    ONE - (ONE - t) * (ONE - t) / ONE
}

fn number(mut n: u32, out: &mut [u8; 11]) -> &str {
    if n == 0 {
        return "0";
    }
    let mut i = out.len();
    while n > 0 && i > 0 {
        i -= 1;
        out[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    core::str::from_utf8(&out[i..]).unwrap_or("?")
}

/// A tile with its side `side`, its number shrunk to fit.
fn tile_at(s: &mut impl Surface, cx: i32, cy: i32, side: i32, exp: u8) {
    if side < 10 || exp == 0 {
        return;
    }
    draw::rrect(s, cx - side / 2, cy - side / 2, side, side, (side / 5).min(16), tile(exp), EMPTY);
    let mut buf = [0u8; 11];
    let text = number(value(exp), &mut buf);
    if text.len() >= 4 {
        // a 2048 and up: two px per font pixel, under half the cell's text
        cmf_wp2_ui::text::dots_centre(s, cx, cy - 8, text, 2, 2, ink(exp).rgb565());
    } else {
        font::centre(s, cx, cy - font::HEIGHT / 2, text, ink(exp).rgb565());
    }
}

pub fn frame(s: &mut impl Surface, v: &View) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let side = 4 * PITCH - GAP + 2 * GAP;
    draw::rrect(s, LEFT - GAP, TOP - GAP, side, side, 16, BED, BLACK);
    for i in 0..16 {
        let (x, y) = cell_xy(i);
        draw::rrect(s, x, y, CELL, CELL, 10, EMPTY, BED);
    }
    for i in 0..16 {
        let exp = v.cells[i];
        if exp != 0 && !v.claimed(i) {
            let (cx, cy) = cell_c(i);
            tile_at(s, cx, cy, CELL, exp);
        }
    }
    let at = ease(v.at);
    for r in &v.runs[..v.n] {
        let (fx, fy) = cell_c(r.from);
        let (tx, ty) = cell_c(r.to);
        if r.from == r.to {
            // already where it ends: drawn as part of the settled board unless a join takes it over
            if v.merges > 0 && v.merged[..v.merges].contains(&(r.to as u8)) {
                continue;
            }
            tile_at(s, tx, ty, CELL, r.exp);
            continue;
        }
        tile_at(s, fx + (tx - fx) * at / ONE, fy + (ty - fy) * at / ONE, CELL, r.exp);
    }
    // the joined tile appears once its halves have arrived, swelling a little past the cell then settling into it
    if v.merges > 0 && v.pop > 0 && v.at >= ONE {
        // pop runs 0 (just arrived) .. ONE (settled): start a fifth over the cell, come back to it
        let swell = ONE - ease(v.pop);
        let grow = CELL + (CELL / 6) * swell / ONE;
        for &i in &v.merged[..v.merges] {
            let exp = v.cells[i as usize];
            if exp == 0 {
                continue;
            }
            let (cx, cy) = cell_c(i as usize);
            tile_at(s, cx, cy, grow, exp);
        }
    }
    if let Some(i) = v.born {
        let exp = v.cells[i];
        if exp != 0 && v.grown > 0 {
            // the new tile grows into its cell from just over half, so its number stays readable throughout
            let (cx, cy) = cell_c(i);
            let side = CELL / 2 + CELL / 2 * ease(v.grown) / ONE;
            tile_at(s, cx, cy, side, exp);
        }
    }
    score_line(s, v);
    if v.won {
        banner(s, "2048!");
    } else if v.stuck {
        banner(s, "No moves");
    }
}

fn score_line(s: &mut impl Surface, v: &View) {
    let mut a = [0u8; 11];
    let mut b = [0u8; 11];
    let (left_cx, right_cx) = (LEFT + 58, LEFT + 4 * PITCH - 58);
    // the labels above their numbers, the pair just over the board with a gap
    let top = TOP - 56;
    font::centre(s, left_cx, top, "SCORE", DIM.rgb565());
    font::centre(s, right_cx, top, "BEST", DIM.rgb565());
    font::centre(s, left_cx, top + 20, number(v.score, &mut a), WHITE.rgb565());
    font::centre(s, right_cx, top + 20, number(v.best, &mut b), ACCENT.rgb565());
}

/// A line across the board, on a dark band so it reads over the tiles.
fn banner(s: &mut impl Surface, text: &str) {
    let y = MID_Y - 10;
    s.rect(0, y - 8, SIZE, 40, BLACK.rgb565());
    font::centre(s, C, y, text, ACCENT.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Dir, slide};
    use cmf_wp2_ui::geom;

    fn px(v: &View) -> Vec<u16> {
        let mut buf = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = cmf_wp2_ui::Fb::new(&mut buf);
        frame(&mut fb, v);
        buf
    }

    #[test]
    fn every_screen_stays_on_the_round_panel_and_under_the_status_bar() {
        let full = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        for (cells, score, best) in [
            ([0u8; 16], 0u32, 0u32),
            (full, 999_999, 999_999),
            ([1, 2, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 12, 34),
        ] {
            let mut v = View::still(cells, score, best, false);
            let buf = px(&v);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if buf[(y * SIZE + x) as usize] == 0 {
                        continue;
                    }
                    assert!(geom::inside(x, y), "outside the circle at {x},{y}");
                    assert!(y > 30, "under the status bar at {x},{y}");
                }
            }
            v.stuck = true;
            let _ = px(&v);
            v.stuck = false;
            v.won = true;
            let _ = px(&v);
        }
    }

    /// The value drawn closest to the cell's centre: what the player reads there.
    fn value_at(v: &View, i: usize) -> u32 {
        let mut buf = vec![0u16; (SIZE * SIZE) as usize];
        {
            let mut fb = cmf_wp2_ui::Fb::new(&mut buf);
            frame(&mut fb, v);
        }
        let (cx, cy) = cell_c(i);
        let _ = (cx, cy);
        // the tile's fill at the centre tells which value it is
        let px = buf[(cy * SIZE + cx) as usize];
        for exp in 0..=MAX_EXP_FOR_TEST {
            if exp != 0 && tile(exp).rgb565() == px {
                return value(exp);
            }
        }
        0
    }
    const MAX_EXP_FOR_TEST: u8 = 13;

    #[test]
    fn no_frame_shows_a_wrong_number() {
        // a vertical join of two 4s: every frame must show a 4 or a 4 sliding, never a stray 8 in the wrong cell
        let before: Board = [2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let m = slide(&before, Dir::Down);
        let mut v = View::moving(8, 8, &m);
        loop {
            // the two halves are 4s and the join is an 8 in the bottom cell, nothing else
            for i in 0..16 {
                let seen = value_at(&v, i);
                let allowed = if i == 12 { &[0, 2, 4, 8][..] } else { &[0, 4][..] };
                assert!(allowed.contains(&seen), "frame at at={} pop={} cell {i} shows {seen}", v.at, v.pop);
            }
            if !v.advance(10) {
                break;
            }
        }
        v.settle();
        assert_eq!(value_at(&v, 12), 8, "the join settles as an 8");
    }

    #[test]
    fn a_vertical_move_never_moves_a_tile_sideways() {
        let before: Board = [1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0];
        let m = slide(&before, Dir::Up);
        for s in &m.slides[..m.n] {
            assert_eq!(s.from % 4, s.to % 4, "column {sn} kept", sn = "");
        }
        assert_eq!(m.n, 3, "all three tiles are recorded");
    }

    #[test]
    fn a_won_or_locked_board_says_so_in_the_middle() {
        let board: Board = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let plain = px(&View::still(board, 0, 0, false));
        for banner in ["won", "stuck"] {
            let mut v = View::still(board, 0, 0, false);
            if banner == "won" {
                v.won = true;
            } else {
                v.stuck = true;
            }
            let with = px(&v);
            // the band runs across the board through the middle: it must differ from the plain board there
            let row = MID_Y;
            let changed = (40..SIZE - 40).filter(|&x| with[(row * SIZE + x) as usize] != plain[(row * SIZE + x) as usize]).count();
            assert!(changed > 20, "{banner}: the banner did not draw ({changed} px)");
        }
    }

    #[test]
    fn the_animation_ends_on_the_board_the_move_makes() {
        let before: Board = [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let m = slide(&before, Dir::Left);
        let mut v = View::moving(4, 4, &m);
        assert_eq!(v.cells, m.board);
        assert!(v.settling(), "a join and a travel to play");
        let mut guard = 0;
        while v.advance(16) {
            guard += 1;
            assert!(guard < 100, "the animation never settled");
        }
        v.settle();
        assert_eq!(v.cells, m.board);
        assert!(!v.settling());
    }

    #[test]
    fn a_move_with_nothing_to_animate_settles_at_once() {
        let board: Board = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let m = slide(&board, Dir::Left);
        assert!(m.idle());
        let v = View::moving(0, 0, &m);
        assert!(!v.settling());
    }

    #[test]
    fn a_long_number_is_drawn_whole() {
        let mut buf = [0u8; 11];
        assert_eq!(number(0, &mut buf), "0");
        assert_eq!(number(2048, &mut buf), "2048");
        assert_eq!(number(131_072, &mut buf), "131072");
    }
}
