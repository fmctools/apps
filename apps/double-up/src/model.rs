//! Sixteen tiles on a 4 by 4 board. A slide moves every tile toward one side and joins two matching ones into one
//! of double the value, which scores that value; then a new 2 (or now and then a 4) shows up. The last move can be
//! taken back. The board, the score and the best score are kept across restarts.

/// After the move that leaves no move, taps wait this long, so a quick extra tap does not hide the board.
pub const HOLD_MS: u32 = 1_000;

/// Tiles are stored as exponents: 0 is empty, `k` is the tile 2^k.
pub type Board = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

pub const DIRS: [Dir; 4] = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];

const MAGIC: &[u8; 3] = b"DU1";
pub const BLOB_LEN: usize = 3 + 16 + 4 + 4;
/// The biggest tile a 4 by 4 board can reach is 2^17.
const MAX_EXP: u8 = 17;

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
        x % n
    }
}

/// The value of a tile.
pub fn value(exp: u8) -> u32 {
    if exp == 0 { 0 } else { 1 << exp }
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

/// The board after a slide toward `dir`, and the points it scores.
pub fn slide(board: &Board, dir: Dir) -> (Board, u32) {
    let mut next = *board;
    let mut points = 0;
    for n in 0..4 {
        let places = line(dir, n);
        let mut tiles = [0u8; 4];
        let mut count = 0;
        for &p in &places {
            if board[p] > 0 {
                tiles[count] = board[p];
                count += 1;
            }
        }
        let mut at = 0;
        for &p in &places {
            let mut tile = 0;
            if at < count {
                tile = tiles[at];
                at += 1;
                if at < count && tiles[at] == tile {
                    at += 1;
                    tile += 1;
                    points += value(tile);
                }
            }
            next[p] = tile;
        }
    }
    (next, points)
}

pub fn stuck(board: &Board) -> bool {
    DIRS.iter().all(|&d| slide(board, d).0 == *board)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A tap toward a side of the board.
    Toward(Dir),
    /// The button under the board: New game, or Keep playing while it asks.
    Button,
    /// Start over, in the question over the board.
    StartOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// Tiles moved, nothing joined.
    Moved,
    /// Tiles moved and some joined.
    Joined,
    /// The move left no move after it.
    Stuck,
    /// Nothing can move that way, or the board that just locked up is still showing.
    Nothing,
    /// "New game" asks before it starts over.
    Asking,
    /// Keep playing: the question went away.
    Kept,
    NewGame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub board: Board,
    pub score: u32,
    /// The best score of the games before this one: the score of this game counts only as it stands, so points
    /// taken back with the crown never make it in.
    pub best: u32,
    /// The board and score before the last move.
    pub back: Option<(Board, u32)>,
    /// "New game" was tapped: Start over or Keep playing.
    pub asking: bool,
    /// When the last move locked the board up, while taps still wait.
    stuck_at: Option<u32>,
}

impl Model {
    pub fn new(rng: &mut Rng) -> Model {
        let mut m = Model { board: [0; 16], score: 0, best: 0, back: None, asking: false, stuck_at: None };
        m.deal(rng);
        m
    }

    fn add(&mut self, rng: &mut Rng) {
        let free = self.board.iter().filter(|&&t| t == 0).count() as u32;
        if free == 0 {
            return;
        }
        let pick = rng.below(free) as usize;
        let tile = if rng.below(10) < 9 { 1 } else { 2 };
        if let Some(t) = self.board.iter_mut().filter(|t| **t == 0).nth(pick) {
            *t = tile;
        }
    }

    pub fn deal(&mut self, rng: &mut Rng) {
        self.board = [0; 16];
        self.score = 0;
        self.back = None;
        self.asking = false;
        self.stuck_at = None;
        self.add(rng);
        self.add(rng);
    }

    pub fn stuck(&self) -> bool {
        stuck(&self.board)
    }

    /// The best score so far, this game included.
    pub fn best(&self) -> u32 {
        self.best.max(self.score)
    }

    /// A tap at `now` (milliseconds).
    pub fn tap(&mut self, hit: Hit, rng: &mut Rng, now: u32) -> Tap {
        if self.stuck() {
            if self.stuck_at.is_some_and(|t| now.wrapping_sub(t) < HOLD_MS) {
                return Tap::Nothing;
            }
            self.best = self.best();
            self.deal(rng);
            return Tap::NewGame;
        }
        if self.asking {
            self.asking = false;
            if hit == Hit::StartOver {
                self.best = self.best();
                self.deal(rng);
                return Tap::NewGame;
            }
            return Tap::Kept;
        }
        let dir = match hit {
            Hit::Button => {
                self.asking = true;
                return Tap::Asking;
            }
            Hit::Toward(dir) => dir,
            Hit::StartOver => return Tap::Nothing,
        };
        let (next, points) = slide(&self.board, dir);
        if next == self.board {
            return Tap::Nothing;
        }
        self.back = Some((self.board, self.score));
        self.board = next;
        self.score += points;
        self.add(rng);
        if self.stuck() {
            self.stuck_at = Some(now);
            Tap::Stuck
        } else if points > 0 {
            Tap::Joined
        } else {
            Tap::Moved
        }
    }

    /// Turning the crown back takes off the last move; any turn closes the New game question. `true` if the
    /// screen changed.
    pub fn turn(&mut self, steps: i32) -> bool {
        let was_asking = core::mem::replace(&mut self.asking, false);
        if steps >= 0 {
            return was_asking;
        }
        let Some((board, score)) = self.back.take() else { return was_asking };
        self.board = board;
        self.score = score;
        true
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..3].copy_from_slice(MAGIC);
        out[3..19].copy_from_slice(&self.board);
        out[19..23].copy_from_slice(&self.score.to_le_bytes());
        out[23..27].copy_from_slice(&self.best.to_le_bytes());
        BLOB_LEN
    }

    /// A saved game; a broken one leaves the new game in place.
    pub fn load(&mut self, blob: &[u8]) {
        let Some(b) = blob.strip_prefix(MAGIC.as_slice()) else { return };
        if b.len() != BLOB_LEN - 3 || b[..16].iter().any(|&t| t > MAX_EXP) {
            return;
        }
        self.board.copy_from_slice(&b[..16]);
        self.score = u32::from_le_bytes([b[16], b[17], b[18], b[19]]);
        self.best = u32::from_le_bytes([b[20], b[21], b[22], b[23]]);
        self.back = None;
        self.asking = false;
        self.stuck_at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board from tile values, row by row.
    fn of(values: [u32; 16]) -> Board {
        values.map(|v| if v == 0 { 0 } else { v.trailing_zeros() as u8 })
    }

    fn values(b: &Board) -> [u32; 16] {
        b.map(value)
    }

    #[test]
    fn slides_join_each_pair_once_from_the_side_it_goes_to() {
        let b = of([2, 2, 2, 2, 4, 0, 4, 8, 2, 2, 4, 4, 0, 0, 0, 2]);
        let (left, points) = slide(&b, Dir::Left);
        assert_eq!(values(&left), [4, 4, 0, 0, 8, 8, 0, 0, 4, 8, 0, 0, 2, 0, 0, 0]);
        assert_eq!(points, 4 + 4 + 8 + 4 + 8);
        let (right, _) = slide(&b, Dir::Right);
        assert_eq!(values(&right), [0, 0, 4, 4, 0, 0, 8, 8, 0, 0, 4, 8, 0, 0, 0, 2]);
        // three in a line: the two nearest the side join
        let b = of([2, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        let (up, points) = slide(&b, Dir::Up);
        assert_eq!(values(&up)[..12], [4, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(points, 4);
        let (down, _) = slide(&b, Dir::Down);
        assert_eq!(values(&down)[4..], [0, 0, 0, 0, 2, 0, 0, 0, 4, 0, 0, 0]);
    }

    #[test]
    fn stuck_only_when_no_slide_changes_anything() {
        let full = of([2, 4, 2, 4, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2]);
        assert!(stuck(&full));
        let mut joinable = full;
        joinable[15] = joinable[14];
        assert!(!stuck(&joinable));
        let mut gap = full;
        gap[0] = 0;
        assert!(!stuck(&gap));
    }

    #[test]
    fn a_new_game_has_two_small_tiles() {
        let mut rng = Rng::new(77);
        for _ in 0..200 {
            let m = Model::new(&mut rng);
            let tiles: Vec<u8> = m.board.iter().copied().filter(|&t| t > 0).collect();
            assert_eq!(tiles.len(), 2);
            assert!(tiles.iter().all(|&t| t == 1 || t == 2));
            assert_eq!((m.score, m.back, m.asking), (0, None, false));
        }
    }

    #[test]
    fn a_move_scores_adds_a_tile_and_can_be_taken_back_once() {
        let mut rng = Rng::new(3);
        let mut m = Model::new(&mut rng);
        m.board = of([2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let before = m.board;
        assert_eq!(m.tap(Hit::Toward(Dir::Up), &mut rng, 0), Tap::Nothing);
        assert_eq!(m.back, None);
        assert_eq!(m.tap(Hit::Toward(Dir::Left), &mut rng, 0), Tap::Joined);
        assert_eq!((value(m.board[0]), m.score, m.best()), (4, 4, 4));
        assert_eq!(m.board.iter().filter(|&&t| t > 0).count(), 2);
        // forward does nothing, back undoes, a second back has nothing left
        assert!(!m.turn(1));
        assert!(m.turn(-1));
        assert_eq!((m.board, m.score), (before, 0));
        assert!(!m.turn(-1));
    }

    #[test]
    fn points_taken_back_never_count_for_the_best() {
        let mut rng = Rng::new(3);
        let mut m = Model::new(&mut rng);
        m.best = 50;
        m.score = 48;
        m.board = of([2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(m.tap(Hit::Toward(Dir::Left), &mut rng, 0), Tap::Joined);
        assert_eq!((m.score, m.best()), (52, 52));
        assert!(m.turn(-1));
        assert_eq!((m.score, m.best()), (48, 50));
        // not after a restart either
        let mut out = [0u8; BLOB_LEN];
        let n = m.save(&mut out);
        let mut back = Model::new(&mut rng);
        back.load(&out[..n]);
        assert_eq!(back.best(), 50);
        // nor when the game ends
        m.board = of([2, 4, 2, 4, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2]);
        assert_eq!(m.tap(Hit::Toward(Dir::Up), &mut rng, 0), Tap::NewGame);
        assert_eq!((m.score, m.best()), (0, 50));
        // a score that stands does count, also into the next game
        m.score = 70;
        m.tap(Hit::Button, &mut rng, 0);
        assert_eq!(m.tap(Hit::StartOver, &mut rng, 0), Tap::NewGame);
        assert_eq!((m.score, m.best()), (0, 70));
    }

    #[test]
    fn new_game_asks_first() {
        let mut rng = Rng::new(11);
        let mut m = Model::new(&mut rng);
        m.board = of([2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        m.tap(Hit::Toward(Dir::Left), &mut rng, 0);
        let board = m.board;
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Asking);
        assert!(m.asking);
        // anywhere but the button keeps playing, without a move
        assert_eq!(m.tap(Hit::Toward(Dir::Right), &mut rng, 0), Tap::Kept);
        assert_eq!((m.board, m.asking), (board, false));
        m.tap(Hit::Button, &mut rng, 0);
        assert!(m.turn(1));
        assert!(!m.asking);
        // a second tap on New game lands on Keep playing
        m.tap(Hit::Button, &mut rng, 0);
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Kept);
        assert_eq!((m.board, m.asking), (board, false));
        // Start over only counts while it asks
        assert_eq!(m.tap(Hit::StartOver, &mut rng, 0), Tap::Nothing);
        assert_eq!(m.board, board);
        m.tap(Hit::Button, &mut rng, 0);
        assert_eq!(m.tap(Hit::StartOver, &mut rng, 0), Tap::NewGame);
        assert_eq!((m.score, m.best, m.back), (0, 4, None));
    }

    #[test]
    fn stuck_then_any_tap_starts_over() {
        let mut rng = Rng::new(5);
        let mut m = Model::new(&mut rng);
        // one move left: the 2 slides left into the gap and the board locks up
        m.board = of([0, 2, 4, 2, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2]);
        m.score = 100;
        let t = m.tap(Hit::Toward(Dir::Left), &mut rng, 0);
        assert!(t == Tap::Stuck || t == Tap::Moved, "{t:?}");
        if t == Tap::Stuck {
            assert!(m.stuck());
            assert_eq!(m.tap(Hit::Toward(Dir::Up), &mut rng, HOLD_MS), Tap::NewGame);
            assert_eq!((m.score, m.best), (0, 100));
        }
        m.board = of([2, 4, 2, 4, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2]);
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::NewGame);
    }

    #[test]
    fn a_quick_tap_after_the_board_locks_up_keeps_it_showing() {
        let mut rng = Rng::new(5);
        // a full board whose last free square is filled by the new tile, so the move always locks it up
        let start = of([0, 2, 4, 2, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2]);
        let mut seen = 0;
        for seed in 1..50 {
            let mut rng = Rng::new(seed);
            let mut m = Model::new(&mut rng);
            m.board = start;
            m.score = 30;
            let t0 = u32::MAX - 10;
            if m.tap(Hit::Toward(Dir::Left), &mut rng, t0) != Tap::Stuck {
                continue;
            }
            seen += 1;
            let board = m.board;
            assert_eq!(m.tap(Hit::Toward(Dir::Left), &mut rng, t0.wrapping_add(HOLD_MS - 1)), Tap::Nothing);
            assert_eq!(m.tap(Hit::Button, &mut rng, t0.wrapping_add(300)), Tap::Nothing);
            assert_eq!((m.board, m.score), (board, 30));
            assert_eq!(m.tap(Hit::Toward(Dir::Up), &mut rng, t0.wrapping_add(HOLD_MS)), Tap::NewGame);
            assert_eq!((m.score, m.best()), (0, 30));
        }
        assert!(seen > 0);
        // a locked board that was loaded takes the first tap
        let mut m = Model::new(&mut rng);
        m.board = of([2, 4, 2, 4, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2]);
        assert_eq!(m.tap(Hit::Toward(Dir::Up), &mut rng, 0), Tap::NewGame);
    }

    #[test]
    fn saves_and_loads_the_game_and_the_best() {
        let mut rng = Rng::new(8);
        let mut m = Model::new(&mut rng);
        m.board = of([2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536]);
        m.score = 123_456;
        m.best = 99;
        m.back = Some(([0; 16], 0));
        let mut out = [0u8; BLOB_LEN];
        let n = m.save(&mut out);
        let mut back = Model::new(&mut rng);
        back.load(&out[..n]);
        assert_eq!((back.board, back.score, back.best(), back.back), (m.board, 123_456, 123_456, None));
        let fresh = Model::new(&mut Rng::new(1));
        let mut broken = fresh;
        broken.load(&out[..n - 1]);
        assert_eq!(broken, fresh);
        out[3] = 40;
        broken.load(&out[..n]);
        assert_eq!(broken, fresh);
    }
}
