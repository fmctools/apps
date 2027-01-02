//! 2048 on a 4 by 4 board: a slide moves every tile toward one side and joins two matching ones into one of double
//! the value, which scores that value; then a new 2 (or now and then a 4) shows up.
//!
//! A move is kept as its parts so the screen can draw it moving: every tile that survives says where it came from,
//! and every join says which two tiles met, so the screen can slide both into one place and pop the result.

/// Tiles are stored as exponents: 0 is empty, `k` is the tile 2^k.
pub type Board = [u8; 16];

/// The biggest tile a 4 by 4 board reaches is 2^17, so the smallest representation still fits a byte.
const MAX_EXP: u8 = 17;

/// A score cannot go past this in a game; a blob saying more is not ours.
const MAX_SCORE: u32 = 99_999_999;

const MAGIC: &[u8; 3] = b"MT1";
/// 3 B magic, 16 cells, the score, the best score.
pub const BLOB_LEN: usize = 3 + 16 + 4 + 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// A tile that ends the move somewhere: where it was, where it is now, and what it is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slide {
    /// Board index it started on.
    pub from: u8,
    /// Board index it ends on.
    pub to: u8,
    pub exp: u8,
}

/// One move, as the screen needs it.
#[derive(Clone, Copy, Debug)]
pub struct Moved {
    pub board: Board,
    /// Points this move scored.
    pub points: u32,
    pub slides: [Slide; 16],
    pub n: usize,
    /// Board indices that hold a tile that is the sum of two tiles this move: these pop.
    pub merged: [u8; 8],
    pub merges: usize,
    /// The cell the new tile was put on: it appears after the slide.
    pub born: Option<u8>,
    /// The move changed the board.
    pub moved: bool,
    /// The move left no move at all.
    pub stuck: bool,
    /// The move made a 2048.
    pub won: bool,
}

impl Moved {
    /// Nothing moved that way.
    pub fn idle(&self) -> bool {
        !self.moved
    }
}

/// A game in progress: the board, its score and the best score of the games before it.
#[derive(Clone, Copy, Debug)]
pub struct Board1 {
    pub cells: Board,
    pub score: u32,
    pub best: u32,
}

/// A small xorshift generator: the new tiles only have to differ.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(seed | 1)
    }

    /// 0 .. n
    pub fn below(&mut self, n: u32) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x % n.max(1)
    }
}

/// The value of a tile.
pub fn value(exp: u8) -> u32 {
    if exp == 0 { 0 } else { 1u32 << exp }
}

/// The four places of line `n`, starting at the side the tiles slide to.
fn line(dir: Dir, n: usize) -> [usize; 4] {
    let mut places = [0; 4];
    for (k, p) in places.iter_mut().enumerate() {
        let j = if matches!(dir, Dir::Right | Dir::Down) { 3 - k } else { k };
        *p = if matches!(dir, Dir::Left | Dir::Right) { n * 4 + j } else { j * 4 + n };
    }
    places
}

pub fn stuck(board: &Board) -> bool {
    if board.contains(&0) {
        return false;
    }
    for y in 0..4 {
        for x in 0..4 {
            let i = y * 4 + x;
            if x < 3 && board[i] == board[i + 1] {
                return false;
            }
            if y < 3 && board[i] == board[i + 4] {
                return false;
            }
        }
    }
    true
}

/// The board after a slide toward `dir`, with every tile's old place, the joins and the points.
pub fn slide(board: &Board, dir: Dir) -> Moved {
    let mut next = *board;
    let mut m = Moved {
        board: [0; 16],
        points: 0,
        slides: [Slide { from: 0, to: 0, exp: 0 }; 16],
        n: 0,
        merged: [0; 8],
        merges: 0,
        born: None,
        moved: false,
        stuck: false,
        won: false,
    };
    for n in 0..4 {
        let places = line(dir, n);
        let mut tiles = [(0u8, 0u8); 4];
        let mut count = 0;
        for &p in &places {
            if board[p] > 0 {
                tiles[count] = (board[p], p as u8);
                count += 1;
            }
        }
        let mut at = 0;
        for &p in &places {
            if at < count {
                // a join takes two tiles into one place
                if at + 1 < count && tiles[at].0 == tiles[at + 1].0 {
                    let exp = tiles[at].0.saturating_add(1).min(MAX_EXP);
                    next[p] = exp;
                    m.points = m.points.saturating_add(value(exp));
                    // both halves travel as the tiles they were; the sum appears when they arrive
                    for (exp, from) in [tiles[at], tiles[at + 1]] {
                        push(&mut m, from, p, exp);
                    }
                    if m.merges < m.merged.len() {
                        m.merged[m.merges] = p as u8;
                        m.merges += 1;
                    }
                    at += 2;
                } else {
                    let (exp, from) = tiles[at];
                    next[p] = exp;
                    push(&mut m, from, p, exp);
                    at += 1;
                }
            } else {
                next[p] = 0;
            }
        }
    }
    m.board = next;
    m.moved = next != *board;
    m.won = next.contains(&11); // a 2048 is 2^11
    m
}

/// Records a tile that ends the move on `to`. A tile already there is recorded too (`from == to`): the screen needs
/// every surviving tile's value, and a join's halves are drawn until the sum replaces them.
fn push(m: &mut Moved, from: u8, to: usize, exp: u8) {
    if m.n < m.slides.len() {
        m.slides[m.n] = Slide { from, to: to as u8, exp };
        m.n += 1;
    }
}

impl Board1 {
    pub fn new() -> Board1 {
        Board1 { cells: [0; 16], score: 0, best: 0 }
    }

    /// The best score so far, this game's as it stands included.
    pub fn best(&self) -> u32 {
        self.best.max(self.score)
    }

    /// Puts a tile on an empty place: a 2, now and then a 4. Answers its place.
    pub fn spawn(&mut self, rng: &mut Rng) -> Option<u8> {
        let free = self.cells.iter().filter(|&&t| t == 0).count() as u32;
        if free == 0 {
            return None;
        }
        let pick = rng.below(free) as usize;
        let tile = if rng.below(10) < 9 { 1 } else { 2 };
        let at = self.cells.iter().enumerate().filter(|(_, t)| **t == 0).nth(pick).map(|(i, _)| i);
        if let Some(i) = at {
            self.cells[i] = tile;
            return Some(i as u8);
        }
        None
    }

    /// A new game: the best score stays.
    pub fn deal(&mut self, rng: &mut Rng) {
        self.best = self.best();
        self.cells = [0; 16];
        self.score = 0;
        self.spawn(rng);
        self.spawn(rng);
    }

    pub fn stuck(&self) -> bool {
        stuck(&self.cells)
    }

    /// 3 B magic + the 16 cells + the score + the best: the blob the app saves.
    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..3].copy_from_slice(MAGIC);
        out[3..19].copy_from_slice(&self.cells);
        out[19..23].copy_from_slice(&self.score.to_le_bytes());
        out[23..27].copy_from_slice(&self.best().to_le_bytes());
        BLOB_LEN
    }

    /// Answers `false` for a blob it did not write: the game then starts fresh.
    pub fn load(&mut self, blob: &[u8]) -> bool {
        if blob.len() < BLOB_LEN || &blob[..3] != MAGIC {
            return false;
        }
        let cells: Board = blob[3..19].try_into().unwrap_or([0; 16]);
        if cells.iter().any(|&t| t > MAX_EXP) {
            return false;
        }
        self.cells = cells;
        self.score = u32::from_le_bytes(blob[19..23].try_into().unwrap_or([0; 4])).min(MAX_SCORE);
        self.best = u32::from_le_bytes(blob[23..27].try_into().unwrap_or([0; 4])).min(MAX_SCORE);
        true
    }

    /// A slide toward `dir`, with its new tile.
    pub fn play(&mut self, dir: Dir, rng: &mut Rng) -> Moved {
        let mut m = slide(&self.cells, dir);
        if !m.moved {
            m.stuck = self.stuck();
            return m;
        }
        self.cells = m.board;
        self.score = self.score.saturating_add(m.points);
        m.born = self.spawn(rng);
        // the board the screen animates to is the one with the new tile on it
        m.board = self.cells;
        m.stuck = self.stuck();
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(cells: Board, dir: Dir) -> Moved {
        slide(&cells, dir)
    }

    #[test]
    fn left_merges_once_and_scores() {
        // 2 2 2 2 joins into 4 4, and a lone 4 4 joins into 8
        let m = at([1, 1, 1, 1, 0, 0, 0, 0, 2, 0, 2, 0, 0, 0, 0, 0], Dir::Left);
        assert_eq!(&m.board[0..4], &[2, 2, 0, 0]);
        assert_eq!(&m.board[8..12], &[3, 0, 0, 0]);
        assert_eq!(m.points, 4 + 4 + 8);
        assert_eq!(m.merges, 3);
    }

    #[test]
    fn a_tile_joins_only_once_per_move() {
        // 4 4 8: the two 4s join into 8, but that new 8 does not then join the 8 behind it
        let m = at([2, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Left);
        assert_eq!(&m.board[0..3], &[3, 3, 0]);
        assert_eq!(m.points, 8);
    }

    #[test]
    fn every_slide_knows_where_it_came_from() {
        let m = at([0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Left);
        assert_eq!(m.board[0], 1);
        let s = m.slides[..m.n].iter().find(|s| s.exp == 1).expect("the tile slid");
        assert_eq!((s.from, s.to, s.exp), (3, 0, 1));
        // a join records both halves going to the same place, which is what the screen slides
        let j = at([1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Left);
        let into = heapless_count(&j, 0);
        assert_eq!(into, 2);
        assert_eq!(j.merged[0], 0);
    }

    fn heapless_count(m: &Moved, to: u8) -> usize {
        m.slides[..m.n].iter().filter(|s| s.to == to).count()
    }

    #[test]
    fn vertical_and_reverse_moves() {
        let m = at([1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0], Dir::Up);
        assert_eq!(&m.board[0..4], &[2, 0, 0, 0]);
        assert_eq!(&m.board[4..8], &[2, 0, 0, 0]);
        let r = at([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Right);
        assert_eq!(&r.board[0..4], &[0, 0, 0, 2]);
    }

    #[test]
    fn a_move_that_changes_nothing_is_idle() {
        let m = at([1, 2, 3, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Left);
        assert!(m.idle());
        let full = [1, 2, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1];
        assert!(stuck(&full));
        // every row is full of different neighbours, but the first row still has an empty cell
        assert!(!stuck(&[0, 3, 11, 4, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]));
    }

    #[test]
    fn a_slide_that_only_merges_is_not_idle() {
        // every row full and unmoved, but two rows join: the board changes
        let m = at([1, 1, 2, 3, 2, 3, 4, 5, 3, 4, 5, 6, 4, 5, 6, 7], Dir::Left);
        assert!(!m.idle());
        assert_eq!(m.board[0], 2);
    }

    #[test]
    fn deal_keeps_the_best_and_adds_two_tiles() {
        let mut b = Board1::new();
        b.best = 2048;
        b.score = 99;
        let mut rng = Rng::new(7);
        b.deal(&mut rng);
        assert_eq!(b.cells.iter().filter(|&&v| v != 0).count(), 2);
        assert_eq!(b.score, 0);
        assert_eq!(b.best, 2048);
        assert!(b.cells.iter().all(|&v| v <= 2), "only empty cells and a 2 or a 4");
    }

    #[test]
    fn play_adds_one_tile_and_scores() {
        let mut b = Board1::new();
        b.cells = [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut rng = Rng::new(3);
        let m = b.play(Dir::Left, &mut rng);
        assert_eq!(b.cells[0], 2);
        assert_eq!(b.score, 4);
        assert_eq!(b.cells.iter().filter(|&&v| v != 0).count(), 2, "the joined tile and the new one");
        assert!(m.born.is_some(), "the new tile landed somewhere");
    }

    #[test]
    fn a_2048_announces_once() {
        let mut b = Board1::new();
        b.cells = [10, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut rng = Rng::new(3);
        let m = b.play(Dir::Left, &mut rng);
        assert_eq!(b.cells[0], 11);
        assert!(m.won);
        b.cells = [11, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let again = b.play(Dir::Left, &mut rng);
        assert!(!again.won, "only the move that makes it says so");
    }

    #[test]
    fn the_same_seed_deals_the_same_board() {
        let deal = |seed| {
            let mut b = Board1::new();
            b.deal(&mut Rng::new(seed));
            b.cells
        };
        assert_eq!(deal(11), deal(11));
        assert_ne!(deal(11), deal(12));
    }

    #[test]
    fn a_saved_game_comes_back() {
        let mut b = Board1::new();
        b.cells = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0, 0, 0, 0];
        b.score = 1234;
        b.best = 5678;
        let mut blob = [0u8; BLOB_LEN];
        assert_eq!(b.save(&mut blob), BLOB_LEN);
        let mut back = Board1::new();
        assert!(back.load(&blob));
        assert_eq!(back.cells, b.cells);
        assert_eq!(back.score, 1234);
        assert_eq!(back.best, 5678);
    }

    #[test]
    fn each_half_of_a_join_keeps_its_own_value() {
        // two 4s joining: both slide in as 4s; neither may travel as the 8 they make
        let m = slide(&[2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Left);
        assert_eq!(m.n, 2, "both 4s travel");
        for s in &m.slides[..m.n] {
            assert_eq!(s.exp, 2, "the halves travel as 4s, not as the 8 they make");
        }
        assert_eq!(m.board[0], 3, "and the cell becomes an 8");
    }

    #[test]
    fn the_board_a_move_lands_on_has_the_new_tile() {
        let mut b = Board1::new();
        b.cells = [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut rng = Rng::new(5);
        let m = b.play(Dir::Left, &mut rng);
        assert!(m.born.is_some());
        assert_eq!(m.board, b.cells, "the animated board is the one with the new tile");
        let born = m.born.unwrap() as usize;
        assert_ne!(m.board[born], 0, "and the new tile is on it, not drawn from nothing");
    }

    #[test]
    fn a_vertical_join_travels_down_its_own_column() {
        // 2 over 2, swiped up: both travel up column 0, as 2s
        let m = slide(&[1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Up);
        for s in &m.slides[..m.n] {
            assert_eq!(s.to % 4, s.from % 4, "a tile never leaves its column on a vertical move");
            assert_eq!(s.exp, 1);
        }
        // both tiles are recorded: the one already at the top is drawn where it stands
        assert_eq!(m.n, 2);
        assert_eq!(m.slides[..m.n].iter().filter(|s| s.from == s.to).count(), 1);
        assert_eq!(m.board[0], 2);
    }

    #[test]
    fn a_vertical_merge_keeps_its_column() {
        let m = slide(&[1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Dir::Down);
        for s in &m.slides[..m.n] {
            assert_eq!(s.to % 4, s.from % 4, "no sideways drift on a vertical swipe");
        }
        assert_eq!(m.board[12], 2);
    }

    #[test]
    fn a_blob_that_is_not_ours_loads_nothing() {
        let mut b = Board1::new();
        assert!(!b.load(b""));
        assert!(!b.load(b"XYZ......................."), "other magic");
        let mut bad = [0u8; BLOB_LEN];
        bad[..3].copy_from_slice(MAGIC);
        bad[3] = 200; // no such tile
        assert!(!b.load(&bad));
        let mut short = [0u8; BLOB_LEN - 1];
        short[..3].copy_from_slice(MAGIC);
        assert!(!b.load(&short));
    }
}
