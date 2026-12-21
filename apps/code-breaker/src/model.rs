//! A hidden code of four digits, 1 to 6, found in eight tries. Each try tells how many digits are right and in the
//! right place, and how many are in the code but in another place.

pub const DIGITS: usize = 4;
pub const TRIES: usize = 8;

pub type Code = [u8; DIGITS];

/// After the game ends, New waits this long, so a quick extra tap on Try does not hide the result.
pub const HOLD_MS: u32 = 1_000;

/// A small xorshift generator: the codes only have to differ.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(seed | 1)
    }

    /// 1 ..= 6
    pub fn die(&mut self) -> u8 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x % 6) as u8 + 1
    }
}

/// Digits of `guess` that are right and in the right place.
pub fn exact(guess: &Code, code: &Code) -> u8 {
    guess.iter().zip(code).filter(|(g, c)| g == c).count() as u8
}

/// Digits of `guess` that are in `code`, but in another place.
pub fn moved(guess: &Code, code: &Code) -> u8 {
    let times = |n: &Code, d: u8| n.iter().filter(|&&x| x == d).count() as u8;
    let common: u8 = (1..=6).map(|d| times(guess, d).min(times(code, d))).sum();
    common - exact(guess, code)
}

/// What a tap lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The digit the crown turns.
    Place(usize),
    /// Try, or New when the game is over.
    Button,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Picked,
    Tried,
    Solved,
    /// The eighth try was wrong: the code is shown.
    Lost,
    NewGame,
    /// Try on a guess already in the list, or New right after the end: nothing happens.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub code: Code,
    pub guess: Code,
    pub past: [Code; TRIES],
    pub tries: usize,
    pub won: bool,
    /// The digit the crown turns.
    pub place: usize,
    /// When the game ended, while New still waits.
    ended_at: Option<u32>,
}

impl Model {
    pub fn new(rng: &mut Rng) -> Model {
        let mut m = Model { code: [1; DIGITS], guess: [1; DIGITS], past: [[0; DIGITS]; TRIES], tries: 0, won: false, place: 0, ended_at: None };
        m.deal(rng);
        m
    }

    pub fn deal(&mut self, rng: &mut Rng) {
        for d in &mut self.code {
            *d = rng.die();
        }
        self.guess = [1; DIGITS];
        self.past = [[0; DIGITS]; TRIES];
        self.tries = 0;
        self.won = false;
        self.place = 0;
        self.ended_at = None;
    }

    pub fn over(&self) -> bool {
        self.won || self.tries == TRIES
    }

    /// A tap at `now` (milliseconds).
    pub fn tap(&mut self, hit: Hit, rng: &mut Rng, now: u32) -> Tap {
        match hit {
            Hit::Button if self.over() => {
                if self.ended_at.is_some_and(|t| now.wrapping_sub(t) < HOLD_MS) {
                    return Tap::Nothing;
                }
                self.deal(rng);
                Tap::NewGame
            }
            Hit::Button if self.past[..self.tries].contains(&self.guess) => Tap::Nothing,
            Hit::Button => {
                self.past[self.tries] = self.guess;
                self.tries += 1;
                self.won = self.guess == self.code;
                if self.over() {
                    self.ended_at = Some(now);
                }
                if self.won {
                    Tap::Solved
                } else if self.tries == TRIES {
                    Tap::Lost
                } else {
                    Tap::Tried
                }
            }
            Hit::Place(p) => {
                self.place = p.min(DIGITS - 1);
                Tap::Picked
            }
        }
    }

    /// The crown turns the picked digit through 1 to 6 and around. `true` if it changed.
    pub fn turn(&mut self, steps: i32) -> bool {
        if self.over() {
            return false;
        }
        let d = &mut self.guess[self.place];
        let next = ((i32::from(*d) - 1 + steps).rem_euclid(6) + 1) as u8;
        let changed = next != *d;
        *d = next;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_and_moved_count_each_digit_once() {
        assert_eq!((exact(&[1, 2, 3, 4], &[1, 2, 3, 4]), moved(&[1, 2, 3, 4], &[1, 2, 3, 4])), (4, 0));
        assert_eq!((exact(&[4, 3, 2, 1], &[1, 2, 3, 4]), moved(&[4, 3, 2, 1], &[1, 2, 3, 4])), (0, 4));
        assert_eq!((exact(&[1, 1, 1, 1], &[1, 2, 3, 4]), moved(&[1, 1, 1, 1], &[1, 2, 3, 4])), (1, 0));
        assert_eq!((exact(&[2, 1, 1, 5], &[1, 1, 2, 2]), moved(&[2, 1, 1, 5], &[1, 1, 2, 2])), (1, 2));
        assert_eq!((exact(&[6, 6, 6, 6], &[1, 2, 3, 4]), moved(&[6, 6, 6, 6], &[1, 2, 3, 4])), (0, 0));
    }

    #[test]
    fn codes_use_1_to_6_only() {
        let mut rng = Rng::new(42);
        let mut seen = [false; 7];
        for _ in 0..500 {
            let m = Model::new(&mut rng);
            for d in m.code {
                assert!((1..=6).contains(&d));
                seen[usize::from(d)] = true;
            }
        }
        assert!(seen[1..].iter().all(|&s| s));
    }

    #[test]
    fn the_crown_turns_the_picked_digit_around() {
        let mut rng = Rng::new(1);
        let mut m = Model::new(&mut rng);
        assert_eq!(m.guess, [1, 1, 1, 1]);
        assert!(m.turn(-1));
        assert_eq!(m.guess, [6, 1, 1, 1]);
        assert_eq!(m.tap(Hit::Place(2), &mut rng, 0), Tap::Picked);
        m.turn(3);
        assert_eq!(m.guess, [6, 1, 4, 1]);
        m.turn(3);
        assert_eq!(m.guess, [6, 1, 1, 1]);
        assert!(!m.turn(6));
    }

    #[test]
    fn solving_and_starting_over() {
        let mut rng = Rng::new(5);
        let mut m = Model::new(&mut rng);
        m.code = [2, 3, 4, 5];
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Tried);
        assert_eq!((m.tries, m.past[0]), (1, [1, 1, 1, 1]));
        m.guess = [2, 3, 4, 5];
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Solved);
        assert!(m.over() && m.won);
        assert!(!m.turn(1));
        assert_eq!(m.tap(Hit::Button, &mut rng, HOLD_MS), Tap::NewGame);
        assert!(!m.over());
        assert_eq!((m.tries, m.guess, m.place), (0, [1, 1, 1, 1], 0));
    }

    #[test]
    fn eight_wrong_tries_lose() {
        let mut rng = Rng::new(9);
        let mut m = Model::new(&mut rng);
        m.code = [6, 6, 6, 6];
        for i in 0..TRIES - 1 {
            m.guess = [1, 2, (i / 5) as u8 + 1, (i % 5) as u8 + 1];
            assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Tried);
        }
        m.guess = [5, 5, 5, 5];
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Lost);
        assert!(m.over() && !m.won);
        assert_eq!(m.past[TRIES - 1], m.guess);
        // a tap on a digit still picks it but changes nothing that matters
        assert_eq!(m.tap(Hit::Place(3), &mut rng, 0), Tap::Picked);
        assert!(m.over());
    }

    #[test]
    fn a_quick_tap_after_the_end_keeps_the_result() {
        let mut rng = Rng::new(9);
        let mut m = Model::new(&mut rng);
        m.code = [2, 2, 2, 2];
        m.guess = [2, 2, 2, 2];
        let t = u32::MAX - 300;
        assert_eq!(m.tap(Hit::Button, &mut rng, t), Tap::Solved);
        assert_eq!(m.tap(Hit::Button, &mut rng, t.wrapping_add(HOLD_MS - 1)), Tap::Nothing);
        assert!(m.over() && m.won);
        assert_eq!(m.code, [2, 2, 2, 2]);
        assert_eq!(m.tap(Hit::Button, &mut rng, t.wrapping_add(HOLD_MS)), Tap::NewGame);
        assert!(!m.over());
        // the same after the last try
        m.code = [6, 6, 6, 6];
        for i in 0..TRIES {
            m.guess = [1, 1, (i / 5) as u8 + 1, (i % 5) as u8 + 1];
            m.tap(Hit::Button, &mut rng, 50);
        }
        assert!(m.over() && !m.won);
        assert_eq!(m.tap(Hit::Button, &mut rng, 50 + 200), Tap::Nothing);
        assert_eq!(m.code, [6, 6, 6, 6]);
    }

    #[test]
    fn trying_a_guess_again_wastes_no_try() {
        let mut rng = Rng::new(9);
        let mut m = Model::new(&mut rng);
        m.code = [6, 6, 6, 6];
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Tried);
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Nothing);
        assert_eq!(m.tries, 1);
        m.turn(1);
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Tried);
        // an older guess too
        m.turn(-1);
        assert_eq!(m.tap(Hit::Button, &mut rng, 0), Tap::Nothing);
        assert_eq!(m.tries, 2);
    }
}
