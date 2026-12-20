//! Five by five lights, one bit each. A press flips a light and its four neighbors; the game is won when all are
//! out. A new board is made from random presses, so it can always be solved. Kept across restarts.

/// After the last light goes out, taps wait this long, so a quick extra tap does not hide the result.
pub const HOLD_MS: u32 = 1_000;

pub const SIDE: u32 = 5;
const ALL: u32 = (1 << (SIDE * SIDE)) - 1;
/// Random presses that make a new board.
const DEAL_PRESSES: u32 = 8;

const MAGIC: &[u8; 3] = b"LO1";
pub const BLOB_LEN: usize = 3 + 4 + 4;

/// A small xorshift generator: the boards only have to differ.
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

/// What a tap lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The light at (column, line).
    Light(u32, u32),
    /// The button under the board: New, or Keep playing while it asks.
    Button,
    /// Start over, in the question over the board.
    StartOver,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// Lights flipped, some still on.
    Pressed,
    /// The last light went out.
    Solved,
    /// A new board was dealt.
    NewGame,
    /// New asks before it deals.
    Asking,
    /// The question went away, the board as it was.
    Kept,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub lights: u32,
    pub moves: u32,
    /// New was tapped: Start over or Keep playing.
    pub asking: bool,
    /// When the last light went out, while taps still wait.
    solved_at: Option<u32>,
}

impl Model {
    /// No lights on: the "All out" screen until a board is dealt.
    pub fn new() -> Model {
        Model { lights: 0, moves: 0, asking: false, solved_at: None }
    }

    pub fn is_on(&self, column: u32, line: u32) -> bool {
        self.lights >> (line * SIDE + column) & 1 != 0
    }

    pub fn all_out(&self) -> bool {
        self.lights == 0
    }

    fn flip(&mut self, column: i32, line: i32) {
        if (0..SIDE as i32).contains(&column) && (0..SIDE as i32).contains(&line) {
            self.lights ^= 1 << (line as u32 * SIDE + column as u32);
        }
    }

    /// The light at (column, line) and its neighbors flip.
    pub fn press(&mut self, column: u32, line: u32) {
        let (c, l) = (column as i32, line as i32);
        for (dc, dl) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            self.flip(c + dc, l + dl);
        }
    }

    /// A new board from random presses, never an empty one.
    pub fn deal(&mut self, rng: &mut Rng) {
        self.moves = 0;
        self.asking = false;
        self.lights = 0;
        while self.lights == 0 {
            for _ in 0..DEAL_PRESSES {
                self.press(rng.below(SIDE), rng.below(SIDE));
            }
        }
    }

    /// A tap at `now` (milliseconds).
    pub fn tap(&mut self, hit: Hit, rng: &mut Rng, now: u32) -> Tap {
        if self.all_out() {
            if self.solved_at.is_some_and(|t| now.wrapping_sub(t) < HOLD_MS) {
                return Tap::Nothing;
            }
            self.solved_at = None;
            self.deal(rng);
            return Tap::NewGame;
        }
        if self.asking {
            self.asking = false;
            if hit == Hit::StartOver {
                self.deal(rng);
                return Tap::NewGame;
            }
            return Tap::Kept;
        }
        let (column, line) = match hit {
            Hit::Light(column, line) => (column, line),
            Hit::Button => {
                self.asking = true;
                return Tap::Asking;
            }
            Hit::StartOver | Hit::Nothing => return Tap::Nothing,
        };
        self.press(column, line);
        self.moves = self.moves.saturating_add(1);
        if self.all_out() {
            self.solved_at = Some(now);
            Tap::Solved
        } else {
            Tap::Pressed
        }
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..3].copy_from_slice(MAGIC);
        out[3..7].copy_from_slice(&self.lights.to_le_bytes());
        out[7..11].copy_from_slice(&self.moves.to_le_bytes());
        BLOB_LEN
    }

    pub fn load(&mut self, blob: &[u8]) {
        let Some(&[l0, l1, l2, l3, m0, m1, m2, m3]) = blob.strip_prefix(MAGIC.as_slice()) else { return };
        self.lights = u32::from_le_bytes([l0, l1, l2, l3]) & ALL;
        self.moves = u32::from_le_bytes([m0, m1, m2, m3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lights left after pressing every light of the top four lines that sits under a lit one ("chasing"):
    /// zero means the board can be solved.
    fn solvable(lights: u32) -> bool {
        // a board is solvable exactly when it is orthogonal to the two null patterns of the 5x5 game
        const NULL: [u32; 2] = [0b10101_10101_00000_10101_10101, 0b11011_00000_11011_00000_11011];
        NULL.iter().all(|n| (lights & n).count_ones() % 2 == 0)
    }

    #[test]
    fn a_press_flips_the_cross_and_stops_at_the_edges() {
        let mut m = Model::new();
        m.press(2, 2);
        assert_eq!(m.lights.count_ones(), 5);
        assert!(m.is_on(2, 2) && m.is_on(1, 2) && m.is_on(3, 2) && m.is_on(2, 1) && m.is_on(2, 3));
        m.press(2, 2);
        assert_eq!(m.lights, 0);
        m.press(0, 0);
        assert_eq!(m.lights.count_ones(), 3);
        m.press(0, 0);
        m.press(4, 4);
        assert!(m.is_on(4, 4) && m.is_on(3, 4) && m.is_on(4, 3));
        assert_eq!(m.lights.count_ones(), 3);
    }

    #[test]
    fn dealt_boards_are_never_empty_and_always_solvable() {
        let mut rng = Rng::new(12345);
        for _ in 0..2000 {
            let mut m = Model::new();
            m.moves = 9;
            m.deal(&mut rng);
            assert!(!m.all_out());
            assert_eq!(m.moves, 0);
            assert!(solvable(m.lights));
        }
    }

    #[test]
    fn playing_to_the_end_and_starting_over() {
        let mut rng = Rng::new(7);
        let mut m = Model::new();
        assert_eq!(m.tap(Hit::Nothing, &mut rng, 0), Tap::NewGame);
        assert!(!m.all_out());
        assert_eq!(m.tap(Hit::Nothing, &mut rng, 0), Tap::Nothing);
        assert_eq!(m.moves, 0);
        // a board of one press: the same press solves it
        m.lights = 0;
        m.press(1, 3);
        assert_eq!(m.tap(Hit::Light(1, 3), &mut rng, 5_000), Tap::Solved);
        assert_eq!(m.moves, 1);
        assert!(m.all_out());
        m.press(0, 0);
        m.moves = 0;
        assert_eq!(m.tap(Hit::Light(4, 0), &mut rng, 0), Tap::Pressed);
        assert_eq!(m.moves, 1);
    }

    #[test]
    fn a_quick_tap_after_the_last_light_keeps_the_result() {
        let mut rng = Rng::new(7);
        let mut m = Model::new();
        m.press(1, 3);
        m.moves = 11;
        assert_eq!(m.tap(Hit::Light(1, 3), &mut rng, u32::MAX - 100), Tap::Solved);
        // the time wraps around in between
        assert_eq!(m.tap(Hit::Light(1, 3), &mut rng, (u32::MAX - 100).wrapping_add(HOLD_MS - 1)), Tap::Nothing);
        assert_eq!((m.lights, m.moves), (0, 12));
        assert_eq!(m.tap(Hit::Light(1, 3), &mut rng, (u32::MAX - 100).wrapping_add(HOLD_MS)), Tap::NewGame);
        assert!(!m.all_out());
        assert_eq!(m.moves, 0);
    }

    #[test]
    fn new_asks_first_and_a_second_tap_on_it_keeps_the_board() {
        let mut rng = Rng::new(21);
        let mut m = Model::new();
        m.deal(&mut rng);
        m.tap(Hit::Light(2, 2), &mut rng, 0);
        let (lights, moves) = (m.lights, m.moves);
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Asking);
        assert!(m.asking);
        // the same spot again is Keep playing
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Kept);
        assert_eq!((m.lights, m.moves, m.asking), (lights, moves, false));
        // a light while it asks only closes the question
        m.tap(Hit::Button, &mut rng, 0);
        assert_eq!(m.tap(Hit::Light(0, 0), &mut rng, 0), Tap::Kept);
        assert_eq!((m.lights, m.moves), (lights, moves));
        // Start over only counts while it asks
        assert_eq!(m.tap(Hit::StartOver, &mut rng, 0), Tap::Nothing);
        m.tap(Hit::Button, &mut rng, 0);
        assert_eq!(m.tap(Hit::StartOver, &mut rng, 0), Tap::NewGame);
        assert_eq!((m.moves, m.asking), (0, false));
        assert!(!m.all_out());
        assert!(solvable(m.lights));
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        m.deal(&mut Rng::new(99));
        m.moves = 70_000;
        let mut out = [0u8; BLOB_LEN];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back, m);
        let mut fresh = Model::new();
        fresh.load(&out[..n - 1]);
        fresh.load(b"XX1\x01\x00\x00\x00\x00\x00\x00\x00");
        assert_eq!(fresh, Model::new());
        fresh.load(b"LO1\xff\xff\xff\xff\x00\x00\x00\x00");
        assert_eq!(fresh.lights, ALL);
    }
}
