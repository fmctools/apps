// Sudoku, 6x6 (boxes are 3 wide, 2 tall). A 9x9 board is too small to tap on a round 466 px screen, so this one has
// 50 px cells. Tap a cell to step its digit 1..6, then blank; turn the crown to step the last-touched cell the other
// way. Givens are grey, your digits white, clashes red. Solve it and tap for a new puzzle.

use crate::gfx::*;
use cmf_wp2_ui::Surface;

const CS: i32 = 50;
const X0: i32 = C - CS * 3;
const Y0: i32 = C - CS * 3 - 4;
const TILE: u16 = cmf_wp2_ui::color::rgb565(58, 60, 72);
const TILE_G: u16 = cmf_wp2_ui::color::rgb565(40, 42, 50);
const TILE_P: u16 = cmf_wp2_ui::color::rgb565(72, 76, 94);
const TILE_S: u16 = cmf_wp2_ui::color::rgb565(104, 50, 58);
const TILE_SEL: u16 = cmf_wp2_ui::color::rgb565(104, 112, 150);
const TILE_BAD: u16 = cmf_wp2_ui::color::rgb565(170, 30, 38);

pub struct Sudoku {
    pub cells: [u8; 36],
    pub given: [bool; 36],
    pub sol: [u8; 36],
    rng: Rng,
    pub sel: i32,
    pub solved: bool,
    wins: u32,
    best: u32,
}

fn ok_place(g: &[u8; 36], i: usize, v: u8) -> bool {
    let (r, c) = (i / 6, i % 6);
    for k in 0..6 {
        if g[r * 6 + k] == v || g[k * 6 + c] == v {
            return false;
        }
    }
    let (br, bc) = (r / 2 * 2, c / 3 * 3);
    for dr in 0..2 {
        for dc in 0..3 {
            if g[(br + dr) * 6 + bc + dc] == v {
                return false;
            }
        }
    }
    true
}

/// Counts solutions of `g`, stopping at `limit`; fills `first` with the first one found.
fn solve(g: &mut [u8; 36], limit: u32, count: &mut u32, first: &mut Option<[u8; 36]>) {
    if *count >= limit {
        return;
    }
    let Some(i) = g.iter().position(|v| *v == 0) else {
        *count += 1;
        if first.is_none() {
            *first = Some(*g);
        }
        return;
    };
    for v in 1..=6u8 {
        if ok_place(g, i, v) {
            g[i] = v;
            solve(g, limit, count, first);
            g[i] = 0;
            if *count >= limit {
                return;
            }
        }
    }
}

fn random_solution(rng: &mut Rng) -> [u8; 36] {
    let mut g = [0u8; 36];
    fn fill(g: &mut [u8; 36], i: usize, rng: &mut Rng) -> bool {
        if i == 36 {
            return true;
        }
        let mut order = [1u8, 2, 3, 4, 5, 6];
        for k in (1..6).rev() {
            let j = rng.below(k as u32 + 1) as usize;
            order.swap(k, j);
        }
        for v in order {
            if ok_place(g, i, v) {
                g[i] = v;
                if fill(g, i + 1, rng) {
                    return true;
                }
                g[i] = 0;
            }
        }
        false
    }
    fill(&mut g, 0, rng);
    g
}

impl Sudoku {
    fn generate(&mut self) {
        let sol = random_solution(&mut self.rng);
        let mut p = sol;
        let mut order: [usize; 36] = core::array::from_fn(|i| i);
        for k in (1..36).rev() {
            let j = self.rng.below(k as u32 + 1) as usize;
            order.swap(k, j);
        }
        let mut removed = 0;
        for &i in order.iter() {
            if removed >= 22 {
                break;
            }
            let keep = p[i];
            p[i] = 0;
            let (mut n, mut f) = (0, None);
            let mut t = p;
            solve(&mut t, 2, &mut n, &mut f);
            if n == 1 {
                removed += 1;
            } else {
                p[i] = keep;
            }
        }
        self.sol = sol;
        self.cells = p;
        for i in 0..36 {
            self.given[i] = p[i] != 0;
        }
        self.sel = -1;
        self.solved = false;
    }

    pub fn clash(&self, i: usize) -> bool {
        let v = self.cells[i];
        if v == 0 {
            return false;
        }
        let mut t = self.cells;
        t[i] = 0;
        !ok_place(&t, i, v)
    }

    fn check(&mut self) -> u8 {
        if self.cells.iter().all(|v| *v != 0) && (0..36).all(|i| !self.clash(i)) {
            self.solved = true;
            self.wins += 1;
            return EV_DOUBLE | EV_DONE;
        }
        0
    }

    fn step(&mut self, i: usize, d: i32) -> u8 {
        if self.given[i] || self.solved {
            return 0;
        }
        self.sel = i as i32;
        self.cells[i] = ((self.cells[i] as i32 + d).rem_euclid(7)) as u8;
        self.check() | EV_DIRTY | EV_TICK
    }
}

impl Game for Sudoku {
    fn new(seed: u32, best: u32) -> Self {
        let mut g = Sudoku { cells: [0; 36], given: [false; 36], sol: [0; 36], rng: Rng::new(seed), sel: -1, solved: false, wins: 0, best };
        g.generate();
        g
    }

    fn period(&self) -> u32 {
        100
    }

    fn running(&self) -> bool {
        false
    }

    fn tick(&mut self) -> u8 {
        0
    }

    fn touch(&mut self, x: i32, y: i32, down: bool) -> u8 {
        if !down {
            return 0;
        }
        if self.solved {
            self.generate();
            return EV_DIRTY;
        }
        let (cx, cy) = (x - X0, y - Y0);
        if cx < 0 || cy < 0 || cx >= CS * 6 || cy >= CS * 6 {
            return 0;
        }
        self.step((cy / CS * 6 + cx / CS) as usize, 1)
    }

    fn crown(&mut self, d: i32) -> u8 {
        if self.sel >= 0 {
            return self.step(self.sel as usize, -d.signum());
        }
        0
    }

    fn score(&self) -> u32 {
        self.wins
    }

    fn draw<S: Surface>(&mut self, s: &mut S, full: bool) {
        let _ = self.best;
        if full {
            clear(s);
        }
        let sel = self.sel;
        let sv = if sel >= 0 { self.cells[sel as usize] } else { 0 };
        let mut left = 0;
        for i in 0..36usize {
            let v = self.cells[i];
            if v == 0 {
                left += 1;
            }
            let (r, c) = ((i / 6) as i32, (i % 6) as i32);
            let (x, y) = (X0 + c * CS + 2, Y0 + r * CS + 2);
            let t = CS - 4;
            let peer = sel >= 0 && {
                let (sr, sc) = (sel / 6, sel % 6);
                sr == r || sc == c || (sr / 2 == r / 2 && sc / 3 == c / 3)
            };
            let mut tile = if self.given[i] { TILE_G } else { TILE };
            if peer {
                tile = TILE_P;
            }
            if sv != 0 && v == sv {
                tile = TILE_S;
            }
            if i as i32 == sel {
                tile = TILE_SEL;
            }
            let bad = self.clash(i);
            if bad {
                tile = TILE_BAD;
            }
            // nick-cornered tile
            s.rect(x + 3, y, t - 6, t, tile);
            s.rect(x, y + 3, t, t - 6, tile);
            s.rect(x + 1, y + 1, t - 2, t - 2, tile);
            if i as i32 == sel {
                s.rect(x + 3, y, t - 6, 2, WHITE);
                s.rect(x + 3, y + t - 2, t - 6, 2, WHITE);
                s.rect(x, y + 3, 2, t - 6, WHITE);
                s.rect(x + t - 2, y + 3, 2, t - 6, WHITE);
            }
            if v != 0 {
                let col = if bad { WHITE } else if self.given[i] { GREY } else { WHITE };
                let mut b = [0u8; 11];
                txt(s, x + t / 2, y + 4, cmf_wp2_ui::text::int(v as i32, &mut b), 6, 5, col);
            }
        }
        // box borders
        for k in [3] {
            s.rect(X0 + k * CS - 2, Y0, 4, CS * 6, BG);
            s.rect(X0 + k * CS - 1, Y0 + 2, 2, CS * 6 - 4, MID);
        }
        for k in [2, 4] {
            s.rect(X0, Y0 + k * CS - 2, CS * 6, 4, BG);
            s.rect(X0 + 2, Y0 + k * CS - 1, CS * 6 - 4, 2, MID);
        }
        s.rect(C - 130, 386, 260, 66, BG);
        if self.solved {
            txt(s, C, 392, "SOLVED", 4, 3, WHITE);
            txt(s, C, 428, "TAP FOR NEW", 2, 2, GREY);
        } else {
            let mut b = [0u8; 24];
            txt(s, C, 408, label(&mut b, "LEFT ", left, 2), 2, 2, GREY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puzzles_are_valid_and_unique() {
        for seed in 1..20 {
            let g = Sudoku::new(seed, 0);
            let clues = g.given.iter().filter(|v| **v).count();
            assert!((10..=22).contains(&clues), "{clues} clues");
            let mut t = g.cells;
            let (mut n, mut f) = (0, None);
            solve(&mut t, 3, &mut n, &mut f);
            assert_eq!(n, 1, "seed {seed}: not unique");
            assert_eq!(f.unwrap(), g.sol);
        }
    }

    #[test]
    fn tap_steps_digits_and_givens_are_locked() {
        let mut g = Sudoku::new(5, 0);
        let given = g.given.iter().position(|v| *v).unwrap();
        let free = g.given.iter().position(|v| !*v).unwrap();
        let pos = |i: usize| (X0 + (i as i32 % 6) * CS + 20, Y0 + (i as i32 / 6) * CS + 20);
        let before = g.cells[given];
        let (x, y) = pos(given);
        g.touch(x, y, true);
        assert_eq!(g.cells[given], before);
        let (x, y) = pos(free);
        for k in 1..=6 {
            g.touch(x, y, true);
            assert_eq!(g.cells[free], k);
        }
        g.touch(x, y, true);
        assert_eq!(g.cells[free], 0);
        g.crown(1); // other way: 0 -> 6
        assert_eq!(g.cells[free], 6);
    }

    #[test]
    fn clash_shows_and_solving_ends_the_puzzle() {
        let mut g = Sudoku::new(9, 0);
        let free = g.given.iter().position(|v| !*v).unwrap();
        let wrong = (1..=6u8).find(|v| *v != g.sol[free] && !ok_place(&{ let mut t = g.cells; t[free] = 0; t }, free, *v)).unwrap();
        g.cells[free] = wrong;
        assert!(g.clash(free));
        for i in 0..36 {
            g.cells[i] = g.sol[i];
        }
        assert_eq!(g.check() & EV_DOUBLE, EV_DOUBLE);
        assert!(g.solved);
        assert_eq!(g.score(), 1);
        g.touch(233, 233, true);
        assert!(!g.solved);
    }
}
