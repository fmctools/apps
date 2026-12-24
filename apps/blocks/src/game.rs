//! The block puzzle's rules: an 8×8 board, three pieces at a time, rows and columns clear when full. No device calls
//! here, so host tests cover placement, clears, the refill and the game-over check.

pub const SIDE: usize = 8;
pub const CELLS: usize = SIDE * SIDE;
/// Colours on the board are 1..=8; 0 is empty.
pub const COLOURS: usize = 8;

pub struct Shape {
    /// Bit `y * 4 + x` is a block, in a 4×4 frame.
    pub mask: u16,
    pub w: u8,
    pub h: u8,
}

const fn s(mask: u16, w: u8, h: u8) -> Shape {
    Shape { mask, w, h }
}

pub const SHAPES: [Shape; 31] = [
    s(0b0001, 1, 1),                // dot
    s(0b0011, 2, 1),                // domino across
    s(0b0001_0001, 1, 2),           // domino down
    s(0b0111, 3, 1),                // three across
    s(0b0001_0001_0001, 1, 3),      // three down
    s(0b1111, 4, 1),                // four across
    s(0b0001_0001_0001_0001, 1, 4), // four down
    s(0b0011_0011, 2, 2),           // square
    s(0b0111_0111_0111, 3, 3),      // big square
    s(0b0011_0001, 2, 2),           // corner, all four turns
    s(0b0001_0011, 2, 2),
    s(0b0010_0011, 2, 2),
    s(0b0011_0010, 2, 2),
    s(0b0001_0001_0111, 3, 3), // L, all four turns
    s(0b0100_0100_0111, 3, 3),
    s(0b0111_0100_0100, 3, 3),
    s(0b0111_0001_0001, 3, 3),
    s(0b0111_0100, 3, 2), // J, all four turns
    s(0b0011_0001_0001, 2, 3),
    s(0b0001_0111, 3, 2),
    s(0b0010_0010_0011, 2, 3),
    s(0b0010_0111, 3, 2), // T, all four turns
    s(0b0001_0011_0001, 2, 3),
    s(0b0100_0010, 3, 2),
    s(0b0010_0011_0010, 2, 3),
    s(0b0011_0110, 3, 2), // S and Z, flat and upright
    s(0b0110_0011, 3, 2),
    s(0b0001_0011_0010, 2, 3),
    s(0b0010_0011_0001, 2, 3),
    s(0b0011_0011_0011, 2, 3), // rectangles
    s(0b0111_0111, 3, 2),
];

pub struct Game {
    pub board: [u8; CELLS],
    /// Shape index per tray slot, `None` once placed.
    pub tray: [Option<u8>; 3],
    pub score: u32,
    pub best: u32,
    pub over: bool,
    /// Cells the last [`Game::clear`] emptied, 1 = cleared; the device animates them one by one.
    pub cleared: [u8; CELLS],
    /// Consecutive placements that cleared a line, 0..=10 (x1..x10).
    pub streak: u8,
    /// 0 = a colour per shape, 1..=8 = every piece in that colour.
    pub colour: u8,
    /// Placements without a clear since the last one; the streak survives two of them.
    misses: u8,
    rng: u32,
}

/// Points for placing one piece: 30 for the dot up to 50 for the 3×3 square.
pub fn shape_points(shape: u8) -> u32 {
    let cells = SHAPES[shape as usize].mask.count_ones();
    30 + (cells - 1) * 5 / 2
}

impl Game {
    pub fn new(seed: u32, best: u32) -> Game {
        let mut g = Game {
            board: [0; CELLS],
            tray: [None; 3],
            score: 0,
            best,
            over: false,
            cleared: [0; CELLS],
            streak: 0,
            colour: 0,
            misses: 0,
            rng: seed | 1,
        };
        g.fill_tray();
        g
    }

    /// Replaces the tray's three pieces with new ones.
    pub fn fill_tray(&mut self) {
        for i in 0..3 {
            self.tray[i] = Some(self.next_shape());
        }
    }

    fn next(&mut self) -> u32 {
        self.rng = self.rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.rng >> 8
    }

    fn next_shape(&mut self) -> u8 {
        (self.next() % SHAPES.len() as u32) as u8
    }

    /// Colour of the block a shape would write at `(c, r)` top-left, or 0 if it doesn't fit.
    pub fn fits(&self, shape: u8, c: usize, r: usize) -> bool {
        let sh = &SHAPES[shape as usize];
        if c + sh.w as usize > SIDE || r + sh.h as usize > SIDE {
            return false;
        }
        for dy in 0..sh.h as usize {
            for dx in 0..sh.w as usize {
                if sh.mask & (1 << (dy * 4 + dx)) != 0 && self.board[(r + dy) * SIDE + c + dx] != 0
                {
                    return false;
                }
            }
        }
        true
    }

    /// Is there any free spot for any piece still in the tray?
    pub fn any_fit(&self) -> bool {
        self.tray
            .iter()
            .flatten()
            .any(|&p| (0..SIDE).any(|r| (0..SIDE).any(|c| self.fits(p, c, r))))
    }

    /// Colour of the block a shape writes: the single-colour override, else one colour per shape.
    pub fn colour_of(&self, shape: u8) -> u8 {
        if self.colour != 0 {
            self.colour
        } else {
            1 + shape % COLOURS as u8
        }
    }

    /// Places tray `slot` with its top-left at `(c, r)`. Returns how many lines cleared, or `None` if it doesn't fit.
    /// Fills the tray and checks for the end of the game here, so the caller only redraws.
    pub fn place(&mut self, slot: usize, c: usize, r: usize) -> Option<usize> {
        let shape = self.tray.get(slot).copied().flatten()?;
        if !self.fits(shape, c, r) {
            return None;
        }
        let sh = &SHAPES[shape as usize];
        let colour = self.colour_of(shape);
        for dy in 0..sh.h as usize {
            for dx in 0..sh.w as usize {
                if sh.mask & (1 << (dy * 4 + dx)) != 0 {
                    self.board[(r + dy) * SIDE + c + dx] = colour;
                }
            }
        }
        self.tray[slot] = None;
        let lines = self.clear();
        let points = shape_points(shape);
        if lines > 0 {
            // every line cleared in a row raises the multiplier, x1 up to x10
            self.streak = (self.streak + 1).min(10);
            self.misses = 0;
            self.score += (points + lines as u32 * 20) * self.streak as u32;
        } else {
            // two quiet placements keep the streak; the third one in a row drops it
            self.misses += 1;
            if self.misses >= 3 {
                self.streak = 0;
                self.misses = 0;
            }
            self.score += points;
        }
        if self.tray.iter().all(|p| p.is_none()) {
            self.fill_tray();
        }
        if !self.any_fit() {
            self.over = true;
            if self.score > self.best {
                self.best = self.score;
            }
        }
        Some(lines)
    }

    /// Empties every full row and column at once; returns how many lines went. Marks the cells in `cleared`.
    pub fn clear(&mut self) -> usize {
        let mut rows = 0u8;
        let mut cols = 0u8;
        for i in 0..SIDE {
            let full_row = (0..SIDE).all(|c| self.board[i * SIDE + c] != 0);
            let full_col = (0..SIDE).all(|r| self.board[r * SIDE + i] != 0);
            if full_row {
                rows |= 1 << i;
            }
            if full_col {
                cols |= 1 << i;
            }
        }
        self.cleared = [0; CELLS];
        for i in 0..SIDE {
            for j in 0..SIDE {
                if rows & (1 << i) != 0 || cols & (1 << j) != 0 {
                    self.board[i * SIDE + j] = 0;
                    self.cleared[i * SIDE + j] = 1;
                }
            }
        }
        rows.count_ones() as usize + cols.count_ones() as usize
    }

    pub fn restart(&mut self, seed: u32) {
        self.board = [0; CELLS];
        self.tray = [None; 3];
        self.score = 0;
        self.over = false;
        self.cleared = [0; CELLS];
        self.streak = 0;
        self.misses = 0;
        self.rng = seed | 1;
        self.fill_tray();
    }
}

/// Fills `out` with the indices of the cleared cells, nearest to the placed piece first; returns how many.
pub fn clear_order(
    cleared: &[u8; CELLS],
    shape: u8,
    c: usize,
    r: usize,
    out: &mut [u8; CELLS],
) -> usize {
    let sh = &SHAPES[shape as usize];
    // twice the cell coordinates, so the piece's centre stays whole
    let ax = c as i32 * 2 + sh.w as i32 - 1;
    let ay = r as i32 * 2 + sh.h as i32 - 1;
    let d2 = |i: u8| {
        let x = (i as i32 % SIDE as i32) * 2 - ax;
        let y = (i as i32 / SIDE as i32) * 2 - ay;
        x * x + y * y
    };
    let mut n = 0;
    for (i, &v) in cleared.iter().enumerate() {
        if v != 0 {
            out[n] = i as u8;
            n += 1;
        }
    }
    for a in 1..n {
        let v = out[a];
        let mut b = a;
        while b > 0 && d2(out[b - 1]) > d2(v) {
            out[b] = out[b - 1];
            b -= 1;
        }
        out[b] = v;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_fit_their_frame() {
        for (i, sh) in SHAPES.iter().enumerate() {
            assert!(
                (1..=4).contains(&sh.w) && (1..=4).contains(&sh.h),
                "shape {i} frame"
            );
            let mut bits = 0;
            for y in 0..sh.h {
                for x in 0..sh.w {
                    if sh.mask & (1 << (y * 4 + x)) != 0 {
                        bits += 1;
                    }
                }
            }
            assert!(bits > 0, "shape {i} has no blocks");
            // nothing outside the frame, or `fits` and `place` would disagree
            let mut frame = 0u16;
            for y in 0..sh.h {
                for x in 0..sh.w {
                    frame |= 1 << (y * 4 + x);
                }
            }
            assert_eq!(
                sh.mask & !frame,
                0,
                "shape {i} spills past {}x{}",
                sh.w,
                sh.h
            );
        }
    }

    #[test]
    fn places_and_refuses_overlap_and_edges() {
        let mut g = Game::new(7, 0);
        g.tray = [Some(0), Some(0), Some(0)]; // a dot
        assert!(g.place(0, 0, 0).is_some());
        assert!(g.place(0, 0, 0).is_none(), "occupied");
        g.tray = [Some(5), Some(5), Some(5)]; // four across
        assert!(g.fits(5, 4, 0));
        assert!(!g.fits(5, 5, 0));
        assert!(!g.fits(5, 0, 8));
        assert_eq!(g.board[0], 1);
    }

    #[test]
    fn clears_row_and_column_together() {
        let mut g = Game::new(1, 0);
        for i in 0..SIDE {
            g.board[i] = 3;
            g.board[i * SIDE] = 3;
        }
        g.board[0] = 3;
        assert_eq!(g.clear(), 2);
        assert!(g.board.iter().all(|&b| b == 0));
        assert_eq!(g.cleared.iter().filter(|&&c| c != 0).count(), 15);
    }

    #[test]
    fn full_board_ends_the_game() {
        let mut g = Game::new(1, 0);
        g.board = [3; CELLS];
        assert!(!g.any_fit());
        g.board = [0; CELLS];
        g.board[0] = 3;
        g.tray = [Some(0), Some(0), Some(0)]; // a dot still fits in a free cell
        assert!(g.any_fit());
    }

    #[test]
    fn score_goes_up_with_lines_and_best_stays() {
        let mut g = Game::new(3, 5);
        for c in 1..SIDE {
            g.board[c] = 2;
        }
        g.tray = [Some(0), Some(1), Some(1)]; // a dot on the hole, others stay
        assert_eq!(g.place(0, 0, 0), Some(1));
        assert_eq!(g.score, 50, "30 for the dot plus 20 for the line");
        assert_eq!(g.best, 5, "a new game keeps the stored best");
        // a 2×2 hole plus single holes on the diagonal: no full line, and after a dot only an L of 3 free cells
        g.board = [4; CELLS];
        for (r, c) in [
            (2, 2),
            (2, 3),
            (3, 2),
            (3, 3),
            (0, 0),
            (1, 1),
            (4, 4),
            (5, 5),
            (6, 6),
            (7, 7),
        ] {
            g.board[r * SIDE + c] = 0;
        }
        g.tray = [Some(0), Some(5), Some(5)];
        g.score = 70;
        assert_eq!(g.place(0, 2, 2), Some(0));
        assert!(g.over);
        assert_eq!(
            g.best, 100,
            "30 for the last dot, the record is updated at the end"
        );
    }

    #[test]
    fn streak_survives_two_misses_then_resets() {
        let mut g = Game::new(1, 0);
        g.tray = [Some(0), Some(0), Some(0)]; // dots
        for c in 1..SIDE {
            g.board[7 * SIDE + c] = 2;
        }
        assert_eq!(g.place(0, 0, 7), Some(1));
        assert_eq!((g.streak, g.score), (1, 50));
        for c in 1..SIDE {
            g.board[6 * SIDE + c] = 2;
        }
        assert_eq!(g.place(1, 0, 6), Some(1));
        assert_eq!((g.streak, g.score), (2, 150), "the second clear is x2");
        // two placements without a clear keep the streak
        assert_eq!(g.place(2, 4, 4), Some(0));
        assert_eq!((g.streak, g.score), (2, 180), "one miss is still x2");
        g.tray = [Some(0), Some(0), Some(0)];
        assert_eq!(g.place(0, 5, 5), Some(0));
        assert_eq!((g.streak, g.score), (2, 210), "two misses still x2");
        // the third miss in a row drops it
        assert_eq!(g.place(1, 6, 6), Some(0));
        assert_eq!(
            (g.streak, g.score),
            (0, 240),
            "the third miss drops the streak"
        );
        // and a clear after the grace started it again at x1
        g.tray = [Some(0), Some(0), Some(0)];
        for c in 0..SIDE - 1 {
            g.board[7 * SIDE + c] = 2;
        }
        assert_eq!(g.place(2, 7, 7), Some(1));
        assert_eq!((g.streak, g.score), (1, 240 + 50));
    }

    #[test]
    fn random_play_never_leaves_the_board() {
        for seed in 1..40u32 {
            let mut g = Game::new(seed, 0);
            for _ in 0..500 {
                if g.over {
                    break;
                }
                let mut placed = false;
                'slots: for slot in 0..3 {
                    let Some(p) = g.tray[slot] else { continue };
                    for r in 0..SIDE {
                        for c in 0..SIDE {
                            if g.fits(p, c, r) {
                                assert!(g.place(slot, c, r).is_some());
                                placed = true;
                                break 'slots;
                            }
                        }
                    }
                }
                if !placed {
                    // a piece is still in the tray and none fits: the game must say so
                    assert!(g.over);
                    break;
                }
            }
            assert!(g.board.iter().all(|&v| v <= COLOURS as u8));
            assert!(g.streak <= 10);
        }
    }

    #[test]
    fn single_colour_overrides_every_piece() {
        let mut g = Game::new(1, 0);
        g.tray = [Some(0), Some(0), Some(0)];
        g.colour = 6;
        assert_eq!(g.colour_of(0), 6);
        assert_eq!(g.colour_of(30), 6);
        assert_eq!(g.place(0, 0, 0), Some(0));
        assert_eq!(g.board[0], 6);
    }

    #[test]
    fn clear_order_starts_at_the_piece() {
        let mut cleared = [0u8; CELLS];
        for c in 0..SIDE {
            cleared[7 * SIDE + c] = 1;
        }
        let mut out = [0u8; CELLS];
        let n = clear_order(&cleared, 0, 0, 7, &mut out); // a dot in the left end of the bottom row
        assert_eq!(n, SIDE);
        assert_eq!(
            usize::from(out[0]),
            7 * SIDE,
            "the block under the piece goes first"
        );
        assert_eq!(
            usize::from(out[n - 1]),
            7 * SIDE + SIDE - 1,
            "the far end last"
        );
    }

    #[test]
    fn restart_clears_everything() {
        let mut g = Game::new(9, 0);
        g.board = [2; CELLS];
        g.score = 40;
        g.over = true;
        g.streak = 4;
        g.restart(11);
        assert!(g.board.iter().all(|&b| b == 0));
        assert_eq!(g.score, 0);
        assert!(!g.over);
        assert_eq!(g.streak, 0);
        assert!(g.tray.iter().all(|p| p.is_some()));
    }
}
