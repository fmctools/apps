// Snake on the whole round face: a 17x17 grid of dots, the cells inside the circle are playable. Tap the left half to
// turn left, the right half to turn right (or turn the crown). Leaving the circle wraps to the opposite side of the same row or column; only biting yourself ends the run.

use crate::gfx::*;
use cmf_wp2_ui::draw::disc;
use cmf_wp2_ui::text::int;
use cmf_wp2_ui::Surface;

const N: i32 = 17;
const CELL: i32 = 28;
const ORG: i32 = C - N * CELL / 2; // negative: the grid is a little wider than the screen
const DX: [i32; 4] = [1, 0, -1, 0];
const DY: [i32; 4] = [0, 1, 0, -1];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum St {
    Ready,
    Playing,
    Over,
}

pub struct Snake {
    pub st: St,
    rng: Rng,
    best: u32,
    body: [u16; 256], // ring buffer of cell indices, tail at `tail`
    tail: usize,
    len: usize,
    dir: usize,
    turn: i8,
    grid: [u8; (N * N) as usize], // 0 empty, 1 body, 2 food, 3 head
    food: u16,
    dirty: [u16; 4],
    nd: usize,
    lock: u8,
    redraw: bool,
    shown: u32,
}

pub fn valid(x: i32, y: i32) -> bool {
    if x < 0 || y < 0 || x >= N || y >= N {
        return false;
    }
    // the whole round face: every cell whose centre is inside the circle, so edge cells are partly clipped
    let (dx, dy) = (2 * x + 1 - N, 2 * y + 1 - N);
    dx * dx + dy * dy <= N * N
}

fn cell(x: i32, y: i32) -> u16 {
    (y * N + x) as u16
}

impl Snake {
    fn reset(&mut self) {
        self.grid = [0; (N * N) as usize];
        self.len = 3;
        self.tail = 0;
        self.dir = 0;
        self.turn = 0;
        for i in 0..3 {
            let c = cell(6 + i, 8);
            self.body[i as usize] = c;
            self.grid[c as usize] = 1;
        }
        self.grid[cell(8, 8) as usize] = 3;
        self.place_food();
        self.redraw = true;
        self.shown = u32::MAX;
    }

    fn head(&self) -> u16 {
        self.body[(self.tail + self.len - 1) & 255]
    }

    fn place_food(&mut self) {
        for _ in 0..400 {
            let (x, y) = (self.rng.below(N as u32) as i32, self.rng.below(N as u32) as i32);
            if valid(x, y) && self.grid[cell(x, y) as usize] == 0 {
                self.food = cell(x, y);
                self.grid[self.food as usize] = 2;
                self.mark(self.food);
                return;
            }
        }
        // crowded board: first free cell
        for y in 0..N {
            for x in 0..N {
                if valid(x, y) && self.grid[cell(x, y) as usize] == 0 {
                    self.food = cell(x, y);
                    self.grid[self.food as usize] = 2;
                    self.mark(self.food);
                    return;
                }
            }
        }
    }

    fn mark(&mut self, c: u16) {
        if self.nd < 4 {
            self.dirty[self.nd] = c;
            self.nd += 1;
        }
    }

    fn die(&mut self) -> u8 {
        self.st = St::Over;
        self.lock = 20;
        self.redraw = true;
        EV_DONE | EV_DIRTY
    }

    fn turn_by(&mut self, t: i8) {
        self.turn = t;
    }
}

/// Wrap-around on the round board: when the next cell is outside the circle, re-enter at the far end of the same
/// row or column (walk back against the heading from the head while still inside).
fn wrap(hx: i32, hy: i32, dir: usize) -> (i32, i32) {
    let (mut x, mut y) = (hx, hy);
    while valid(x - DX[dir], y - DY[dir]) {
        x -= DX[dir];
        y -= DY[dir];
    }
    (x, y)
}

/// Round white dots for the snake, a round red dot for the food, like the widget. Empty cells are blank: there is
/// no wall.
fn draw_cell<S: Surface>(s: &mut S, c: u16, kind: u8) {
    let (x, y) = ((c as i32 % N), (c as i32 / N));
    let (cx, cy) = (ORG + x * CELL + CELL / 2, ORG + y * CELL + CELL / 2);
    s.rect(cx - CELL / 2, cy - CELL / 2, CELL, CELL, BG);
    match kind {
        0 => {}
        1 | 3 => disc(s, cx, cy, 12, WHITEC, BGC),
        _ => disc(s, cx, cy, 12, REDC, BGC),
    }
}

impl Game for Snake {
    fn new(seed: u32, best: u32) -> Self {
        let mut g = Snake {
            st: St::Ready,
            rng: Rng::new(seed),
            best,
            body: [0; 256],
            tail: 0,
            len: 3,
            dir: 0,
            turn: 0,
            grid: [0; (N * N) as usize],
            food: 0,
            dirty: [0; 4],
            nd: 0,
            lock: 0,
            redraw: true,
            shown: u32::MAX,
        };
        g.reset();
        g
    }

    fn period(&self) -> u32 {
        let sc = self.score() as i32;
        (170 - sc * 4).max(80) as u32
    }

    fn running(&self) -> bool {
        self.st == St::Playing || self.lock > 0
    }

    fn tick(&mut self) -> u8 {
        if self.st != St::Playing {
            self.lock = self.lock.saturating_sub(1);
            return 0;
        }
        if self.turn != 0 {
            self.dir = ((self.dir as i32 + self.turn as i32 + 4) % 4) as usize;
            self.turn = 0;
        }
        let h = self.head() as i32;
        let (mut nx, mut ny) = (h % N + DX[self.dir], h / N + DY[self.dir]);
        if !valid(nx, ny) {
            (nx, ny) = wrap(h % N, h / N, self.dir);
        }
        let nc = cell(nx, ny);
        let eat = self.grid[nc as usize] == 2;
        let tail_c = self.body[self.tail & 255];
        if self.grid[nc as usize] == 1 && !(nc == tail_c && !eat) {
            return self.die();
        }
        let old_head = self.head();
        self.nd = 0;
        if !eat {
            self.grid[tail_c as usize] = 0;
            self.mark(tail_c);
            self.tail = (self.tail + 1) & 255;
            self.len -= 1;
        }
        self.grid[old_head as usize] = 1;
        self.mark(old_head);
        self.body[(self.tail + self.len) & 255] = nc;
        self.len += 1;
        self.grid[nc as usize] = 3;
        self.mark(nc);
        let mut ev = EV_DIRTY;
        if eat {
            ev |= EV_TICK;
            self.place_food();
            self.redraw = true; // the score changed: redraw whole field so the score text sits on top cleanly
        }
        ev
    }

    fn touch(&mut self, x: i32, _y: i32, down: bool) -> u8 {
        if !down {
            return 0;
        }
        match self.st {
            St::Ready => {
                self.st = St::Playing;
                self.redraw = true;
                EV_DIRTY
            }
            St::Over => {
                if self.lock > 0 {
                    return 0;
                }
                self.reset();
                self.st = St::Ready;
                EV_DIRTY
            }
            St::Playing => {
                self.turn_by(if x < C { -1 } else { 1 });
                0
            }
        }
    }

    fn crown(&mut self, d: i32) -> u8 {
        if self.st == St::Playing {
            self.turn_by(if d < 0 { -1 } else { 1 });
        }
        0
    }

    fn score(&self) -> u32 {
        self.len as u32 - 3
    }

    fn draw<S: Surface>(&mut self, s: &mut S, full: bool) {
        if full || self.redraw {
            clear(s);
            self.redraw = false;
            self.shown = u32::MAX;
            self.nd = 0;
            for y in 0..N {
                for x in 0..N {
                    if valid(x, y) {
                        let c = cell(x, y);
                        draw_cell(s, c, self.grid[c as usize]);
                    }
                }
            }
            match self.st {
                St::Ready => {
                    txt(s, C, C + 60, "TAP TO START", 2, 2, GREY);
                    txt(s, C, C + 84, "TAP SIDES TO TURN", 2, 1, MID);
                }
                St::Over => {
                    s.rect(C - 150, C - 44, 300, 92, BG);
                    txt(s, C, C - 28, "GAME OVER", 3, 2, RED);
                    txt(s, C, C + 10, "TAP TO RETRY", 2, 2, GREY);
                }
                St::Playing => {}
            }
        } else {
            for i in 0..self.nd {
                let c = self.dirty[i];
                draw_cell(s, c, self.grid[c as usize]);
            }
            self.nd = 0;
        }
        let sc = self.score();
        if sc != self.shown {
            self.shown = sc;
            let mut buf = [0u8; 11];
            s.rect(C - 70, 34, 140, 16, BG);
            s.text(C - 56, 34, "Score:", WHITE);
            s.text(C + 48, 34, int(sc as i32, &mut buf), WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_is_round() {
        let n = (0..N).flat_map(|y| (0..N).map(move |x| (x, y))).filter(|&(x, y)| valid(x, y)).count();
        assert!((200..=250).contains(&n), "{n}");
        assert!(!valid(0, 0) && valid(8, 8) && valid(8, 0) && !valid(-1, 5));
    }

    #[test]
    fn eats_then_wraps_instead_of_dying() {
        let mut g = Snake::new(5, 0);
        g.st = St::Playing;
        // put food right ahead of the head
        g.grid[g.food as usize] = 0;
        g.food = cell(9, 8);
        g.grid[g.food as usize] = 2;
        assert_eq!(g.tick() & EV_TICK, EV_TICK);
        assert_eq!(g.score(), 1);
        let mut n = 0;
        while g.st == St::Playing && n < 100 {
            g.tick();
            n += 1;
        }
        assert_eq!(g.st, St::Playing, "must not die at the edge");
        assert!(n >= 100 || g.score() >= 1);
    }

    #[test]
    fn wrap_maps_to_opposite_side_same_line() {
        for y in 0..N {
            for x in 0..N {
                if !valid(x, y) {
                    continue;
                }
                for d in 0..4 {
                    if valid(x + DX[d], y + DY[d]) {
                        continue;
                    }
                    let (wx, wy) = wrap(x, y, d);
                    assert!(valid(wx, wy));
                    // same row (horizontal) or column (vertical)
                    if d % 2 == 0 { assert_eq!(wy, y) } else { assert_eq!(wx, x) }
                    // the far end: one more step backwards leaves the circle
                    assert!(!valid(wx - DX[d], wy - DY[d]));
                }
            }
        }
    }

    fn straight(g: &mut Snake, x: i32, y: i32, dir: usize) {
        g.st = St::Playing;
        g.grid = [0; (N * N) as usize];
        g.tail = 0;
        g.dir = dir;
        for i in 0..3 {
            let (px, py) = (x - DX[dir] * (2 - i), y - DY[dir] * (2 - i));
            g.body[i as usize] = cell(px, py);
            g.grid[cell(px, py) as usize] = if i == 2 { 3 } else { 1 };
        }
        g.food = cell(5, 5);
        g.grid[g.food as usize] = 2;
    }

    #[test]
    fn wraps_all_four_directions() {
        // right edge -> left
        let mut g = Snake::new(1, 0);
        let (ex, _) = wrap(8, 8, 0); // leftmost of row 7
        let rx = 16 - ex; // rightmost of row 7 (symmetric)
        straight(&mut g, rx, 8, 0);
        g.tick();
        assert_eq!(g.st, St::Playing);
        assert_eq!(g.head() as i32, cell(ex, 8) as i32);
        // left -> right
        let mut g = Snake::new(1, 0);
        straight(&mut g, ex, 8, 2);
        g.tick();
        assert_eq!(g.st, St::Playing);
        assert_eq!(g.head() as i32, cell(rx, 8) as i32);
        // bottom -> top, top -> bottom (column 7)
        let mut g = Snake::new(1, 0);
        straight(&mut g, 8, 16, 1);
        g.tick();
        assert_eq!(g.st, St::Playing);
        assert_eq!(g.head() as i32, cell(8, 0) as i32);
        let mut g = Snake::new(1, 0);
        straight(&mut g, 8, 0, 3);
        g.tick();
        assert_eq!(g.st, St::Playing);
        assert_eq!(g.head() as i32, cell(8, 16) as i32);
    }

    #[test]
    fn wrap_into_own_body_still_kills() {
        let mut g = Snake::new(1, 0);
        straight(&mut g, 16 - wrap(8, 8, 0).0, 8, 0);
        let c = cell(wrap(8, 8, 0).0, 8);
        g.grid[c as usize] = 1; // body segment at the entry cell
        g.tick();
        assert_eq!(g.st, St::Over);
    }

    #[test]
    fn turns_and_self_bite() {
        let mut g = Snake::new(5, 0);
        g.st = St::Playing;
        g.turn_by(1);
        g.tick();
        assert_eq!(g.dir, 1);
        // grow long then curl into itself
        let mut g = Snake::new(9, 0);
        g.st = St::Playing;
        // fabricate a 6-long snake curling
        g.grid = [0; (N * N) as usize];
        let path = [(4, 7), (5, 7), (6, 7), (7, 7), (7, 8), (6, 8)];
        g.tail = 0;
        g.len = 6;
        for (i, &(x, y)) in path.iter().enumerate() {
            g.body[i] = cell(x, y);
            g.grid[cell(x, y) as usize] = 1;
        }
        g.dir = 2; // heading left from (7,9) -> (6,9)
        g.turn_by(1); // turn to up: (7,8) is body
        let ev = g.tick();
        assert_eq!(g.st, St::Over);
        assert!(ev & EV_DONE != 0);
    }

    #[test]
    fn each_food_adds_exactly_one_segment_also_after_wrap() {
        let mut g = Snake::new(2, 0);
        let ex = wrap(8, 8, 0).0;
        straight(&mut g, 16 - ex, 8, 0);
        // food on the wrap-around entry cell
        g.grid[g.food as usize] = 0;
        g.food = cell(ex, 8);
        g.grid[g.food as usize] = 2;
        let (l0, s0) = (g.len, g.score());
        g.tick();
        assert_eq!(g.st, St::Playing);
        assert_eq!((g.len, g.score()), (l0 + 1, s0 + 1));
        let n = g.grid.iter().filter(|v| **v == 1 || **v == 3).count();
        assert_eq!(n, g.len, "grid and length agree");
        // plain move without food keeps the length
        g.tick();
        assert_eq!(g.len, l0 + 1);
        // eat again mid-board: +1 again
        let h = g.head() as i32;
        let next = cell(h % N + 1, h / N);
        g.grid[g.food as usize] = 0;
        g.food = next;
        g.grid[next as usize] = 2;
        g.tick();
        assert_eq!(g.len, l0 + 2);
    }
}

#[cfg(test)]
impl Snake {
    /// Test hook: a given body (tail first) and food, as in the reference screenshot.
    pub fn set_ref(&mut self, path: &[(i32, i32)], food: (i32, i32)) {
        self.grid = [0; (N * N) as usize];
        self.tail = 0;
        self.len = path.len();
        for (i, &(x, y)) in path.iter().enumerate() {
            self.body[i] = cell(x, y);
            self.grid[cell(x, y) as usize] = if i + 1 == path.len() { 3 } else { 1 };
        }
        self.food = cell(food.0, food.1);
        self.grid[self.food as usize] = 2;
        self.st = St::Playing;
        self.redraw = true;
        self.shown = u32::MAX;
    }
}
