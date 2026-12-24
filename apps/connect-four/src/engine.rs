// The bot: Connect Four on bitboards, negamax with alpha-beta pruning, iterative deepening and a small transposition
// table. Pure: no Api, no heap, no floats, so `cargo test` runs it on the host.
//
// Bitboard layout (the classic one): column `c` takes bits `7c .. 7c + 5`, row 0 at the bottom, and bit `7c + 6` is
// a sentinel that is always empty, so shifted lines never wrap from one column into the next. A position is the side
// to move's stones (`cur`) and every stone (`mask`); the other side's stones are `cur ^ mask`.

pub const W: usize = 7;
pub const H: usize = 6;
/// Bits per column: `H` cells and the sentinel.
const H1: u32 = H as u32 + 1;
pub const CELLS: u8 = (W * H) as u8;

const fn bottom_row() -> u64 {
    let mut b = 0;
    let mut c = 0;
    while c < W {
        b |= 1 << (c as u32 * H1);
        c += 1;
    }
    b
}

/// The bottom cell of every column.
pub const BOTTOM: u64 = bottom_row();
/// Every playable cell (no sentinels).
pub const BOARD: u64 = BOTTOM * ((1 << H) - 1);

/// Columns from the centre out: the best first guess at any node.
pub const ORDER: [u8; W] = [3, 2, 4, 1, 5, 0, 6];

pub const fn bit(col: usize, row: usize) -> u64 {
    1 << (col as u32 * H1 + row as u32)
}

pub const fn column(col: usize) -> u64 {
    ((1 << H) - 1) << (col as u32 * H1)
}

const fn top_cell(col: usize) -> u64 {
    bit(col, H - 1)
}

/// Scores: a heuristic stays inside ±`WIN`; a won game scores `WIN + 42 - stones`, so a sooner win is worth more. The
/// score depends on the position only (not on the search's ply), which keeps it valid in the transposition table.
pub const WIN: i16 = 1000;
const INF: i16 = 2000;

/// The score of a win that lands with the `stones`-th stone.
pub const fn mate(stones: u8) -> i16 {
    WIN + CELLS as i16 - stones as i16
}

pub fn is_mate(score: i16) -> bool {
    score >= WIN || score <= -WIN
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pos {
    /// Stones of the side to move.
    pub cur: u64,
    /// Every stone.
    pub mask: u64,
    pub moves: u8,
}

impl Pos {
    /// From each side's stones; `cur` is the side to move.
    pub fn new(cur: u64, other: u64) -> Pos {
        let mask = cur | other;
        Pos { cur, mask, moves: mask.count_ones() as u8 }
    }

    pub fn other(&self) -> u64 {
        self.cur ^ self.mask
    }

    pub fn can_play(&self, col: usize) -> bool {
        col < W && self.mask & top_cell(col) == 0
    }

    /// The row a stone dropped into `col` lands on (`H` when the column is full).
    pub fn height(&self, col: usize) -> usize {
        (self.mask & column(col)).count_ones() as usize
    }

    /// Drops a stone of the side to move into `col` (which must be playable); the other side moves next.
    #[cfg(test)]
    pub fn play(&mut self, col: usize) {
        self.play_bit((self.mask + bit(col, 0)) & column(col));
    }

    fn play_bit(&mut self, mv: u64) {
        self.cur ^= self.mask;
        self.mask |= mv;
        self.moves += 1;
    }

    /// Unique per position: `cur + mask` adds a bit above each column's stones, which marks its height.
    pub fn key(&self) -> u64 {
        self.cur + self.mask
    }

    /// The cell each non-full column would take next.
    pub fn possible(&self) -> u64 {
        (self.mask + BOTTOM) & BOARD
    }

    #[cfg(test)]
    pub fn is_full(&self) -> bool {
        self.moves >= CELLS
    }

    /// Would a stone in `col` complete four for the side to move?
    #[cfg(test)]
    pub fn wins_with(&self, col: usize) -> bool {
        winning_cells(self.cur, self.mask) & self.possible() & column(col) != 0
    }

    #[cfg(test)]
    pub fn can_win_next(&self) -> bool {
        winning_cells(self.cur, self.mask) & self.possible() != 0
    }

    /// The moves that don't hand the other side a win on its next stone: blocks a single threat, gives up (0) on two,
    /// and never plays right under a cell the other side wins on. Assumes the side to move can't win at once.
    pub fn non_losing(&self) -> u64 {
        let mut possible = self.possible();
        let theirs = winning_cells(self.other(), self.mask);
        let forced = possible & theirs;
        if forced != 0 {
            if forced & (forced - 1) != 0 {
                return 0; // two threats at once: lost
            }
            possible = forced;
        }
        possible & !(theirs >> 1)
    }

    /// Heuristic value for the side to move, inside ±(`WIN` − 1): open threes and twos per window of four, and the
    /// centre column. Only called where nobody has four.
    pub fn eval(&self) -> i16 {
        let empty = BOARD & !self.mask;
        let me = self.cur;
        let them = self.other();
        let mut s = lines(me, empty) - lines(them, empty);
        let centre = column(3);
        s += CENTRE * ((me & centre).count_ones() as i32 - (them & centre).count_ones() as i32);
        // threats on the rows that win the endgame's zugzwang: odd rows (1, 3, 5) for the first player, even ones for
        // the second
        let (mine, theirs) = if self.moves % 2 == 0 { (ODD_ROWS, EVEN_ROWS) } else { (EVEN_ROWS, ODD_ROWS) };
        let good = |p: u64, rows: u64| (winning_cells(p, self.mask) & rows).count_ones() as i32;
        s += PARITY * (good(me, mine) - good(them, theirs));
        s.clamp(-(WIN as i32 - 1), WIN as i32 - 1) as i16
    }
}

/// Weights of the heuristic: a window of four with three of one side and one empty cell, with two and two empty, with
/// one and three empty, and each stone in the centre column (tuned so deep searches keep to the centre early on).
pub const THREE: i32 = 8;
pub const TWO: i32 = 2;
pub const ONE: i32 = 1;
pub const CENTRE: i32 = 8;
/// An empty cell that completes four for a side, on a row of that side's parity (on top of its `THREE`).
pub const PARITY: i32 = 16;
/// Rows 1, 3, 5 counted from 1 (indices 0, 2, 4) and rows 2, 4, 6.
const ODD_ROWS: u64 = BOTTOM * 0b01_0101;
const EVEN_ROWS: u64 = BOTTOM * 0b10_1010;
/// Line directions as bit shifts: up, right, down-right, up-right.
const DIRS: [u32; 4] = [1, H1, H1 - 1, H1 + 1];

/// `THREE` × windows with 3 of `p` and 1 empty + `TWO` × windows with 2 and 2, over all 69 windows, computed for every
/// window start at once. A window that leaves the board has a cell that is neither `p` nor empty, so it never counts.
fn lines(p: u64, empty: u64) -> i32 {
    let mut threes = 0;
    let mut twos = 0;
    let mut ones = 0;
    for d in DIRS {
        let (a0, a1, a2, a3) = (p, p >> d, p >> (2 * d), p >> (3 * d));
        let (e0, e1, e2, e3) = (empty, empty >> d, empty >> (2 * d), empty >> (3 * d));
        let three = (a0 & a1 & a2 & e3) | (a0 & a1 & e2 & a3) | (a0 & e1 & a2 & a3) | (e0 & a1 & a2 & a3);
        let two = (a0 & a1 & e2 & e3)
            | (a0 & e1 & a2 & e3)
            | (a0 & e1 & e2 & a3)
            | (e0 & a1 & a2 & e3)
            | (e0 & a1 & e2 & a3)
            | (e0 & e1 & a2 & a3);
        let one = (a0 & e1 & e2 & e3) | (e0 & a1 & e2 & e3) | (e0 & e1 & a2 & e3) | (e0 & e1 & e2 & a3);
        threes += three.count_ones() as i32;
        twos += two.count_ones() as i32;
        ones += one.count_ones() as i32;
    }
    THREE * threes + TWO * twos + ONE * ones
}

/// Empty cells that would complete four for `p` (playable now or not).
pub fn winning_cells(p: u64, mask: u64) -> u64 {
    // vertical: three below
    let mut r = (p << 1) & (p << 2) & (p << 3);
    for d in [H1, H1 - 1, H1 + 1] {
        let q = (p << d) & (p << (2 * d));
        r |= q & (p << (3 * d));
        r |= q & (p >> d);
        let q = (p >> d) & (p >> (2 * d));
        r |= q & (p << d);
        r |= q & (p >> (3 * d));
    }
    r & (BOARD ^ mask)
}

/// Every stone of `p` that is part of a line of four (0 if none).
pub fn fours(p: u64) -> u64 {
    let mut r = 0;
    for d in DIRS {
        let m = p & (p >> d);
        let s = m & (m >> (2 * d));
        r |= s | s << d | s << (2 * d) | s << (3 * d);
    }
    r
}

pub fn has_four(p: u64) -> bool {
    fours(p) != 0
}

/// xorshift32; the app seeds it from the clock.
pub fn rand(state: &mut u32) -> u32 {
    let mut x = *state | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

// Transposition table: `SLOTS` entries of a full key and a packed value, 12 B each. Replace-always.

pub const SLOTS: usize = 2048;
const EXACT: u32 = 1;
const LOWER: u32 = 2;
const UPPER: u32 = 3;

pub struct Tt {
    keys: [u64; SLOTS],
    vals: [u32; SLOTS],
}

#[derive(Clone, Copy)]
struct Entry {
    score: i16,
    depth: u8,
    flag: u32,
    best: u8,
}

impl Tt {
    pub const fn new() -> Tt {
        Tt { keys: [0; SLOTS], vals: [0; SLOTS] }
    }

    pub fn clear(&mut self) {
        self.keys = [0; SLOTS];
        self.vals = [0; SLOTS];
    }

    fn slot(key: u64) -> usize {
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - SLOTS.trailing_zeros())) as usize
    }

    fn get(&self, key: u64) -> Option<Entry> {
        let i = Tt::slot(key);
        let v = self.vals[i];
        if v == 0 || self.keys[i] != key {
            return None;
        }
        Some(Entry { score: v as u16 as i16, depth: (v >> 16 & 0x3F) as u8, flag: v >> 22 & 3, best: (v >> 24 & 0xF) as u8 })
    }

    fn put(&mut self, key: u64, e: Entry) {
        let i = Tt::slot(key);
        self.keys[i] = key;
        self.vals[i] = e.score as u16 as u32 | (e.depth as u32 & 0x3F) << 16 | e.flag << 22 | (e.best as u32 & 0xF) << 24;
    }
}

impl Default for Tt {
    fn default() -> Self {
        Tt::new()
    }
}

/// How hard the bot thinks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Deepest iteration, in plies.
    pub depth: u8,
    /// Node budget for the whole move.
    pub nodes: u32,
    /// Root moves within this many points of the best are equally good; the bot picks one of them at random
    /// (0: only exact ties). A mate score is never within the margin of a non-mate one. Needs `exact`.
    pub margin: i16,
    /// Score every root move with a full window, so `margin` compares exact scores (costs more nodes).
    pub exact: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub col: u8,
    pub score: i16,
    /// Deepest completed iteration (0: the move was forced or found without a search).
    pub depth: u8,
    pub nodes: u32,
}

/// How often the search asks `stop`, in nodes (a power of two).
pub const POLL_NODES: u32 = 256;

/// The moves in `next` in search order: `first` (the table's move), then by how many winning cells each one makes
/// for the side to move, centre first on ties.
#[inline(always)]
pub fn order(p: &Pos, next: u64, first: u8) -> ([u8; W], usize) {
    let mut cols = [0u8; W];
    let mut keys = [0i8; W];
    let mut n = 0;
    for c in ORDER {
        let mv = next & column(c as usize);
        if mv == 0 {
            continue;
        }
        let k = if c == first { i8::MAX } else { winning_cells(p.cur | mv, p.mask | mv).count_ones() as i8 };
        let mut j = n;
        while j > 0 && keys[j - 1] < k {
            cols[j] = cols[j - 1];
            keys[j] = keys[j - 1];
            j -= 1;
        }
        cols[j] = c;
        keys[j] = k;
        n += 1;
    }
    (cols, n)
}

pub struct Search<'a, F: FnMut() -> bool> {
    tt: &'a mut Tt,
    stop: F,
    pub nodes: u32,
    cap: u32,
    aborted: bool,
}

impl<'a, F: FnMut() -> bool> Search<'a, F> {
    /// `stop` is called every `POLL_NODES` nodes; `true` ends the search, which then plays the best move of the
    /// deepest iteration it completed.
    pub fn new(tt: &'a mut Tt, stop: F) -> Self {
        Search { tt, stop, nodes: 0, cap: u32::MAX, aborted: false }
    }

    /// The bot's move in `p`, which must have a playable column and no four on the board. `rng` breaks ties.
    pub fn choose(&mut self, p: &Pos, cfg: Config, rng: &mut u32) -> Choice {
        self.nodes = 0;
        self.cap = cfg.nodes;
        self.aborted = false;
        let first = |bits: u64| ORDER.iter().copied().find(|&c| bits & column(c as usize) != 0);
        let done = |col: u8, score: i16, depth: u8, nodes: u32| Choice { col, score, depth, nodes };
        if p.moves == 0 && cfg.margin == 0 {
            return done(3, 0, 0, 0); // the book: the centre is the solved game's only winning first move
        }
        let possible = p.possible();
        // a win now
        let wins = winning_cells(p.cur, p.mask) & possible;
        if let Some(c) = first(wins) {
            return done(c, mate(p.moves + 1), 0, 0);
        }
        let next = p.non_losing();
        if next == 0 {
            // lost whatever we do: block one of the threats if there is one, else anything
            let theirs = winning_cells(p.other(), p.mask) & possible;
            let c = first(theirs).or_else(|| first(possible)).unwrap_or(3);
            return done(c, -mate(p.moves + 2), 0, 0);
        }
        if next & (next - 1) == 0 {
            return done(first(next).unwrap_or(3), 0, 0, 0); // one move left that doesn't lose: no choice
        }
        let mut cols = [0u8; W];
        let mut n = 0;
        for c in ORDER {
            if next & column(c as usize) != 0 {
                cols[n] = c;
                n += 1;
            }
        }
        let mut best = Choice { col: cols[0], score: 0, depth: 0, nodes: 0 };
        let mut good = [i16::MIN; W]; // per root move, the scores of the last completed iteration
        let empty = CELLS - p.moves;
        for depth in 1..=cfg.depth.min(empty) {
            let mut scores = [i16::MIN; W];
            let mut alpha = -INF;
            for &c in &cols[..n] {
                let mut child = *p;
                child.play_bit(next & column(c as usize));
                let s = if cfg.exact {
                    -self.negamax(&child, depth - 1, -INF, INF)
                } else {
                    -self.negamax(&child, depth - 1, -INF, -alpha)
                };
                if self.aborted {
                    break;
                }
                scores[c as usize] = s;
                alpha = alpha.max(s);
            }
            if self.aborted {
                break;
            }
            good = scores;
            best.depth = depth;
            // next iteration: best first (stable, so ties keep the centre-first order)
            for i in 1..n {
                let mut j = i;
                while j > 0 && scores[cols[j] as usize] > scores[cols[j - 1] as usize] {
                    cols.swap(j, j - 1);
                    j -= 1;
                }
            }
            best.col = cols[0];
            best.score = scores[cols[0] as usize];
            if is_mate(best.score) {
                break; // proven
            }
        }
        // with a narrowed window the other moves' scores are only bounds: pick among them only when they are exact
        if best.depth > 0 && cfg.exact && cfg.margin >= 0 {
            let top = best.score;
            let near = |s: i16| s != i16::MIN && s >= top.saturating_sub(cfg.margin) && is_mate(s) == is_mate(top);
            let count = cols[..n].iter().filter(|&&c| near(good[c as usize])).count() as u32;
            if count > 1 {
                let k = rand(rng) % count;
                if let Some(&c) = cols[..n].iter().filter(|&&c| near(good[c as usize])).nth(k as usize) {
                    best.col = c;
                    best.score = good[c as usize];
                }
            }
        }
        best.nodes = self.nodes;
        best
    }

    /// Value of `p` for the side to move, which can't win with its next stone. Keep the frame small: the stack is
    /// 8 KiB and this recurses once per ply.
    fn negamax(&mut self, p: &Pos, depth: u8, mut alpha: i16, mut beta: i16) -> i16 {
        self.nodes += 1;
        if self.nodes & (POLL_NODES - 1) == 0 && (self.nodes >= self.cap || (self.stop)()) {
            self.aborted = true;
        }
        if self.aborted {
            return 0;
        }
        let next = p.non_losing();
        if next == 0 {
            return -mate(p.moves + 2);
        }
        if p.moves >= CELLS - 2 {
            return 0; // nobody can win in the last two stones
        }
        // we can't win before stone moves + 3, and the other side can't before moves + 4
        let hi = mate(p.moves + 3);
        if beta > hi {
            beta = hi;
            if alpha >= beta {
                return beta;
            }
        }
        if depth == 0 {
            return p.eval();
        }
        let key = p.key();
        let mut tt_move = 0xFF;
        if let Some(e) = self.tt.get(key) {
            tt_move = e.best;
            if e.depth >= depth {
                match e.flag {
                    EXACT => return e.score,
                    LOWER => alpha = alpha.max(e.score),
                    _ => beta = beta.min(e.score),
                }
                if alpha >= beta {
                    return e.score;
                }
            }
        }
        let (cols, n) = order(p, next, tt_move);
        let low = alpha;
        let mut best = -INF;
        let mut best_col = cols[0];
        for &c in &cols[..n] {
            let mut child = *p;
            child.play_bit(next & column(c as usize));
            let s = -self.negamax(&child, depth - 1, -beta, -alpha);
            if self.aborted {
                return 0;
            }
            if s > best {
                best = s;
                best_col = c;
            }
            if s > alpha {
                alpha = s;
                if alpha >= beta {
                    break;
                }
            }
        }
        let flag = if best <= low {
            UPPER
        } else if best >= beta {
            LOWER
        } else {
            EXACT
        };
        self.tt.put(key, Entry { score: best, depth, flag, best: best_col });
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A position from a move string of columns 1-7 (the usual notation), first player to move first.
    fn pos(moves: &str) -> Pos {
        let mut p = Pos::default();
        for ch in moves.bytes() {
            let c = (ch - b'1') as usize;
            assert!(p.can_play(c), "{moves}: column {} full", c + 1);
            assert!(!has_four(p.other()), "{moves}: game over before {}", c + 1);
            p.play(c);
        }
        p
    }

    fn solve(p: &Pos, depth: u8) -> Choice {
        let mut tt = Box::new(Tt::new());
        let mut rng = 1;
        let cfg = Config { depth, nodes: u32::MAX, margin: 0, exact: false };
        Search::new(&mut tt, || false).choose(p, cfg, &mut rng)
    }

    /// The naive heuristic, window by window, to check the bit-parallel one.
    fn naive_lines(p: u64, empty: u64) -> i32 {
        let mut s = 0;
        let dirs: [(i32, i32); 4] = [(0, 1), (1, 0), (1, -1), (1, 1)];
        for c in 0..W as i32 {
            for r in 0..H as i32 {
                for (dc, dr) in dirs {
                    let (ec, er) = (c + 3 * dc, r + 3 * dr);
                    if !(0..W as i32).contains(&ec) || !(0..H as i32).contains(&er) {
                        continue;
                    }
                    let (mut mine, mut free) = (0, 0);
                    for k in 0..4 {
                        let b = bit((c + k * dc) as usize, (r + k * dr) as usize);
                        mine += (p & b != 0) as i32;
                        free += (empty & b != 0) as i32;
                    }
                    if mine + free == 4 {
                        s += match mine {
                            3 => THREE,
                            2 => TWO,
                            1 => ONE,
                            _ => 0,
                        };
                    }
                }
            }
        }
        s
    }

    #[test]
    fn layout_constants() {
        assert_eq!(BOARD.count_ones(), 42);
        assert_eq!(BOARD & (0x7F << 49), 0);
        for c in 0..W {
            assert_eq!(column(c).count_ones(), 6);
            assert_eq!(column(c) & BOARD, column(c));
        }
    }

    #[test]
    fn there_are_69_windows() {
        // every empty window counts as a "two" of nobody; count them via a full board of one side minus...
        // simpler: on an empty board with p = empty set, two/three counts are 0; with all cells of p, none either.
        // Count windows directly with the naive walker: 24 horizontal, 21 vertical, 12 + 12 diagonal.
        let mut n = 0;
        for c in 0..W as i32 {
            for r in 0..H as i32 {
                for (dc, dr) in [(0, 1), (1, 0), (1, -1), (1, 1)] {
                    let (ec, er) = (c + 3 * dc, r + 3 * dr);
                    if (0..W as i32).contains(&ec) && (0..H as i32).contains(&er) {
                        n += 1;
                    }
                }
            }
        }
        assert_eq!(n, 69);
    }

    #[test]
    fn heuristic_matches_window_by_window_count() {
        let mut rng = 12345u32;
        for _ in 0..2000 {
            let mut p = Pos::default();
            let stones = rand(&mut rng) % 30;
            for _ in 0..stones {
                let cols: Vec<usize> = (0..W).filter(|&c| p.can_play(c)).collect();
                let c = cols[rand(&mut rng) as usize % cols.len()];
                if p.wins_with(c) {
                    break;
                }
                p.play(c);
            }
            let empty = BOARD & !p.mask;
            assert_eq!(lines(p.cur, empty), naive_lines(p.cur, empty), "{p:?}");
            assert_eq!(lines(p.other(), empty), naive_lines(p.other(), empty), "{p:?}");
        }
    }

    #[test]
    fn eval_is_symmetric_and_likes_the_centre() {
        assert_eq!(Pos::default().eval(), 0);
        let centre = pos("4");
        let edge = pos("1");
        // after one stone the side to move is the other player: negative is good for the first player
        assert!(centre.eval() < edge.eval());
        // mirror image scores the same
        assert_eq!(pos("12").eval(), pos("76").eval());
    }

    #[test]
    fn detects_vertical_win() {
        let p = pos("1212121");
        assert!(has_four(p.other())); // the player who just moved
        assert!(!has_four(p.cur));
        assert_eq!(fours(p.other()), bit(0, 0) | bit(0, 1) | bit(0, 2) | bit(0, 3));
    }

    #[test]
    fn detects_horizontal_win() {
        let p = pos("1122334");
        assert_eq!(fours(p.other()), bit(0, 0) | bit(1, 0) | bit(2, 0) | bit(3, 0));
        let p = pos("4455667"); // touching the right edge
        assert_eq!(fours(p.other()), bit(3, 0) | bit(4, 0) | bit(5, 0) | bit(6, 0));
    }

    #[test]
    fn detects_rising_diagonal_win() {
        // first player: (0,0) (1,1) (2,2) (3,3)
        let p = pos("12233434414");
        let f = fours(p.other());
        assert_eq!(f, bit(0, 0) | bit(1, 1) | bit(2, 2) | bit(3, 3), "{f:x}");
    }

    #[test]
    fn detects_falling_diagonal_win() {
        // mirror of the rising one: (6,0) (5,1) (4,2) (3,3)
        let p = pos("76655454474");
        let f = fours(p.other());
        assert_eq!(f, bit(6, 0) | bit(5, 1) | bit(4, 2) | bit(3, 3), "{f:x}");
    }

    #[test]
    fn no_wrap_between_columns() {
        // stones at the top of column 1 and the bottom of column 2 are bit-adjacent through the sentinel: no line
        let a = bit(0, 4) | bit(0, 5) | bit(1, 0) | bit(1, 1);
        assert!(!has_four(a));
        let b = bit(0, 3) | bit(1, 4) | bit(2, 5) | bit(3, 0);
        assert!(!has_four(b));
        assert_eq!(winning_cells(bit(0, 3) | bit(0, 4) | bit(0, 5), bit(0, 3) | bit(0, 4) | bit(0, 5)), 0);
    }

    #[test]
    fn five_in_a_row_highlights_all_five() {
        let p = bit(0, 0) | bit(1, 0) | bit(2, 0) | bit(3, 0) | bit(4, 0);
        assert_eq!(fours(p), p);
    }

    #[test]
    fn play_and_heights() {
        let mut p = Pos::default();
        p.play(3);
        p.play(3);
        assert_eq!(p.height(3), 2);
        assert_eq!(p.other(), bit(3, 1)); // second player just moved
        assert_eq!(p.cur, bit(3, 0));
        assert_eq!(p.moves, 2);
        for _ in 0..4 {
            p.play(3);
        }
        assert!(!p.can_play(3));
        assert!(p.can_play(2));
        assert!(!p.can_play(7));
        assert_eq!(Pos::new(p.cur, p.other()), p);
    }

    #[test]
    fn keys_are_unique_on_small_trees() {
        use std::collections::HashMap;
        let mut seen: HashMap<u64, (u64, u64)> = HashMap::new();
        fn walk(p: Pos, d: u8, seen: &mut HashMap<u64, (u64, u64)>) {
            let prev = seen.insert(p.key(), (p.cur, p.mask));
            if let Some(prev) = prev {
                assert_eq!(prev, (p.cur, p.mask));
            }
            if d == 0 {
                return;
            }
            for c in 0..W {
                if p.can_play(c) && !p.wins_with(c) {
                    let mut q = p;
                    q.play(c);
                    walk(q, d - 1, seen);
                }
            }
        }
        walk(Pos::default(), 5, &mut seen);
        assert!(seen.len() > 1000);
    }

    #[test]
    fn move_order_is_centre_first_on_an_empty_board() {
        assert_eq!(ORDER, [3, 2, 4, 1, 5, 0, 6]);
        let mut seen = [false; W];
        for c in ORDER {
            seen[c as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
        let p = Pos::default();
        assert_eq!(order(&p, p.possible(), 0xFF), (ORDER, 7));
        // the table's move goes first, the rest keep their order
        assert_eq!(order(&p, p.possible(), 6), ([6, 3, 2, 4, 1, 5, 0], 7));
        // full columns and moves outside `next` are left out
        let q = pos("111111");
        assert_eq!(order(&q, q.possible(), 0xFF), ([3, 2, 4, 1, 5, 6, 0], 6));
        assert_eq!(order(&q, bit(5, 0) | bit(1, 0), 0xFF), ([1, 5, 0, 0, 0, 0, 0], 2));
        // a move that makes a threat comes before the centre: (1,0),(2,0) and an open (3,0)... (0,0) makes three
        let t = Pos::new(bit(1, 0) | bit(2, 0), bit(1, 1) | bit(2, 1));
        let (cols, _) = order(&t, t.possible(), 0xFF);
        assert!(cols[0] == 0 || cols[0] == 3, "{cols:?}");
        assert_eq!(cols[0], 3); // (3,0) makes two winning cells ((0,0) and (4,0)), (0,0) only one
        // with no tactics at all, a depth-1 search picks the centre
        assert_eq!(solve(&pos("1"), 1).col, 3);
    }

    #[test]
    fn non_losing_blocks_and_avoids_cells_below_threats() {
        // second player threatens column 1 (three in column 1 at rows 0..2)? use a horizontal threat instead
        let p = pos("1213"); // first: c1 r0, c1 r1? -> "1213": 1(F) 2(S) 1(F) 3(S)
        // first to move: F has (0,0),(0,1); S has (1,0),(2,0): S threatens nothing yet
        assert_eq!(p.non_losing(), p.possible());
        let p = pos("12131"); // F: (0,0),(0,1),(0,2); S: (1,0),(2,0); S to move must block column 1
        assert_eq!(p.non_losing(), bit(0, 3));
        // two threats at once: lost
        let p = pos("4455"); // F: (3,0),(4,0); S: (3,1),(4,1)
        let mut q = p;
        q.play(5); // F: (3,0),(4,0),(5,0): wins at (2,0) and (6,0)
        assert_eq!(q.non_losing(), 0);
    }

    #[test]
    fn finds_an_immediate_win() {
        let p = pos("121212"); // first player has three in column 1
        for depth in [1, 2, 6, 12] {
            let c = solve(&p, depth);
            assert_eq!(c.col, 0, "depth {depth}");
            assert_eq!(c.score, mate(7));
        }
        // horizontal: first player has (1,0),(2,0),(3,0); both ends win, centre-first picks column 5 (index 4)
        let p = pos("2233445");
        assert!(has_four(p.other()));
        let p = pos("223344");
        let c = solve(&p, 4);
        assert!(c.col == 0 || c.col == 4, "{c:?}");
    }

    #[test]
    fn blocks_an_immediate_threat() {
        // second player to move; the first threatens to complete column 1
        let p = pos("12131");
        for depth in [1, 2, 6, 10] {
            assert_eq!(solve(&p, depth).col, 0, "depth {depth}");
        }
        // a single horizontal threat: the other side has (1,0),(2,0),(3,0), (0,0) is taken, (4,0) must be blocked
        let p = Pos::new(bit(0, 0) | bit(6, 0) | bit(6, 1), bit(1, 0) | bit(2, 0) | bit(3, 0));
        for depth in [1, 3, 8] {
            assert_eq!(solve(&p, depth).col, 4, "depth {depth}");
        }
        // two threats at once ((0,0) and (4,0)): lost, but it still blocks one of them
        let p = Pos::new(bit(6, 0) | bit(6, 1) | bit(5, 0), bit(1, 0) | bit(2, 0) | bit(3, 0));
        assert_eq!(p.non_losing(), 0);
        let c = solve(&p, 6);
        assert!(c.col == 0 || c.col == 4, "{c:?}");
        assert_eq!(c.score, -mate(p.moves + 2));
    }

    #[test]
    fn sees_a_double_threat_coming() {
        // F to move with (2,0),(3,0) and empty (1,0),(4,0),(5,0): playing (4,0) makes _XXX_ on the bottom row
        let p = Pos::new(bit(2, 0) | bit(3, 0), bit(2, 1) | bit(3, 1));
        let c = solve(&p, 3);
        assert!(c.col == 1 || c.col == 4, "{c:?}");
        assert_eq!(c.score, mate(p.moves + 3));
    }

    #[test]
    fn known_positions_are_solved() {
        // first player to move with (3,0),(4,0),(5,0) and both ends open: wins at once
        let p = pos("445566");
        let c = solve(&p, 8);
        assert_eq!(c.score, mate(7));
        assert!(c.col == 2 || c.col == 6, "{c:?}");
        // (2,0) and (4,0) with (1,0), (3,0), (5,0) empty: (3,0) makes an open three, a win in 3 plies
        let p = Pos::new(bit(2, 0) | bit(4, 0), bit(0, 0) | bit(6, 0));
        let c = solve(&p, 5);
        assert_eq!(c.col, 3);
        assert_eq!(c.score, mate(p.moves + 3));
        // the opening: the book plays the centre, and a search answers a centre opening in the centre too
        assert_eq!(solve(&Pos::default(), 8).col, 3);
        for depth in [4, 8, 12] {
            let c = solve(&pos("4"), depth);
            assert_eq!(c.col, 3, "depth {depth}");
            assert!(!is_mate(c.score));
        }
    }

    /// Plain minimax to the end of the game, for small endgames.
    fn brute(p: &Pos) -> i16 {
        if p.moves >= CELLS {
            return 0;
        }
        if p.can_win_next() {
            return mate(p.moves + 1);
        }
        let mut best = -INF;
        for c in 0..W {
            if p.can_play(c) {
                let mut q = *p;
                q.play(c);
                best = best.max(-brute(&q));
            }
        }
        best
    }

    /// A random game that nobody has won yet, `stones` long (None if it ran into a win first).
    fn random_game(seed: u32, stones: u8) -> Option<Pos> {
        let mut rng = seed;
        let mut p = Pos::default();
        while p.moves < stones {
            let cols: Vec<usize> = (0..W).filter(|&c| p.can_play(c) && !p.wins_with(c)).collect();
            if cols.is_empty() {
                return None;
            }
            p.play(cols[rand(&mut rng) as usize % cols.len()]);
        }
        Some(p)
    }

    #[test]
    fn endgames_are_solved_exactly() {
        let mut checked = 0;
        for seed in 1..400u32 {
            let Some(p) = random_game(seed.wrapping_mul(0x9E37_79B9), 33) else { continue };
            if p.can_win_next() {
                continue;
            }
            let want = brute(&p);
            let got = solve(&p, 42);
            if got.depth > 0 {
                assert_eq!(got.score, want, "seed {seed} {p:?} {got:?}"); // else a forced move: no score
            }
            let mut q = p;
            q.play(got.col as usize);
            assert_eq!(-brute(&q), want, "seed {seed}: the move doesn't keep the score");
            checked += 1;
            if checked == 25 {
                break;
            }
        }
        assert!(checked >= 10, "{checked}");
    }

    #[test]
    fn full_board_and_last_move_do_not_crash() {
        // a full board with no four for either side: a draw
        let rows = ["1121122", "2212211", "1121122", "2212211", "1121122", "2212211"];
        let (mut a, mut b) = (0u64, 0u64);
        for (r, row) in rows.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                if ch == b'1' {
                    a |= bit(c, r);
                } else {
                    b |= bit(c, r);
                }
            }
        }
        assert_eq!(a | b, BOARD);
        assert!(!has_four(a) && !has_four(b));
        let full = Pos::new(a, b);
        assert!(full.is_full());
        assert_eq!(full.possible(), 0);
        assert!((0..W).all(|c| !full.can_play(c)));
        assert_eq!(full.non_losing(), 0);
        assert_eq!(full.eval(), 0);
        // one empty cell left: the search plays it and calls it a draw
        let last = Pos::new(a & !bit(6, 5), b);
        assert_eq!(last.moves, 41);
        let c = solve(&last, 42);
        assert_eq!(c.col, 6);
        // two left, in different columns
        let two = Pos::new(a & !bit(6, 5), b & !bit(4, 5));
        assert_eq!(two.moves, 40);
        let c = solve(&two, 42);
        assert!(c.col == 4 || c.col == 6, "{c:?}");
        assert_eq!(c.score, brute(&two));
    }

    #[test]
    fn transposition_table_round_trip() {
        let mut tt = Box::new(Tt::new());
        let key = pos("4433").key();
        assert!(tt.get(key).is_none());
        tt.put(key, Entry { score: -1041, depth: 20, flag: LOWER, best: 6 });
        let e = tt.get(key).unwrap();
        assert_eq!((e.score, e.depth, e.flag, e.best), (-1041, 20, LOWER, 6));
        assert!(tt.get(key + 1).is_none());
        tt.clear();
        assert!(tt.get(key).is_none());
    }

    #[test]
    fn stop_and_node_cap_end_the_search_with_a_legal_move() {
        let p = pos("4453");
        let mut tt = Box::new(Tt::new());
        let mut rng = 7;
        let mut calls = 0;
        let cfg = Config { depth: 30, nodes: u32::MAX, margin: 0, exact: false };
        let c = Search::new(&mut tt, || {
            calls += 1;
            calls > 20
        })
        .choose(&p, cfg, &mut rng);
        assert!(p.can_play(c.col as usize));
        assert!(c.nodes <= 21 * POLL_NODES + 64, "{c:?}");
        let cfg = Config { depth: 30, nodes: 10_000, margin: 0, exact: false };
        let c = Search::new(&mut tt, || false).choose(&p, cfg, &mut rng);
        assert!(c.nodes <= 10_000 + POLL_NODES, "{c:?}");
        assert!(c.depth >= 4, "{c:?}");
    }

    #[test]
    fn easy_varies_but_never_blunders_a_win_or_a_block() {
        let cfg = Config { depth: 2, nodes: 50_000, margin: 12, exact: true };
        let mut tt = Box::new(Tt::new());
        let mut seen = [false; W];
        for seed in 1..60u32 {
            let mut rng = seed.wrapping_mul(2_654_435_761);
            let c = Search::new(&mut tt, || false).choose(&Pos::default(), cfg, &mut rng);
            seen[c.col as usize] = true;
            let mut rng = seed;
            assert_eq!(Search::new(&mut tt, || false).choose(&pos("12131"), cfg, &mut rng).col, 0);
            assert_eq!(Search::new(&mut tt, || false).choose(&pos("121212"), cfg, &mut rng).col, 0);
        }
        assert!(seen.iter().filter(|&&s| s).count() >= 2, "{seen:?}");
    }

    /// Node rate and depth reached on the host, for the report (`cargo test --release -- --nocapture speed`).
    #[test]
    fn speed() {
        let mut tt = Box::new(Tt::new());
        let mut rng = 3;
        let mut shown = 0;
        for seed in 1..200u32 {
            let stones = [1u8, 6, 12, 20][shown % 4];
            let Some(p) = random_game(seed.wrapping_mul(0x2545_F491), stones) else { continue };
            if p.can_win_next() || p.non_losing().count_ones() < 2 {
                continue; // no search there
            }
            tt.clear();
            let t = std::time::Instant::now();
            let cfg = Config { depth: 20, nodes: 200_000, margin: 0, exact: false };
            let c = Search::new(&mut tt, || false).choose(&p, cfg, &mut rng);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            println!("{stones:>2} stones: col {} score {} depth {} nodes {} in {ms:.1} ms ({:.0} k/s)", c.col, c.score, c.depth, c.nodes, c.nodes as f64 / ms);
            shown += 1;
            if shown == 8 {
                break;
            }
        }
    }
}
