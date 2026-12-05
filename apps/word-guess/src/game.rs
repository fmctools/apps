//! The rules, the statistics, the calendar and the save blob: no `Api` here, so `wp2 test` covers all of it.

use crate::words::{self, LEN, Word};

pub const ROWS: usize = 6;

/// What a guess tells about one letter. Ordered: a better mark replaces a worse one on the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Mark {
    /// Not guessed yet.
    #[default]
    Unknown,
    /// Not in the word (or every copy of it is already accounted for).
    Absent,
    /// In the word, in another place.
    Present,
    /// In the word, in this place.
    Correct,
}

/// Marks `guess` against `answer`. Repeated letters count: a guessed letter is marked only as often as the answer
/// has it, places that match first, then from left to right.
pub fn score(guess: &Word, answer: &Word) -> [Mark; LEN] {
    let mut marks = [Mark::Absent; LEN];
    // copies of each letter in the answer not matched in place
    let mut left = [0u8; 27];
    for i in 0..LEN {
        if guess[i] == answer[i] {
            marks[i] = Mark::Correct;
        } else {
            left[answer[i] as usize % 27] += 1;
        }
    }
    for i in 0..LEN {
        let l = guess[i] as usize % 27;
        if marks[i] != Mark::Correct && left[l] > 0 {
            marks[i] = Mark::Present;
            left[l] -= 1;
        }
    }
    marks
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Playing,
    Won,
    Lost,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Submit {
    /// Fewer than five letters.
    Short,
    /// Not in the word list.
    Unknown,
    /// Counted: the row is the next one on the board.
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Game {
    /// Index into the answers.
    pub answer: u16,
    pub rows: [Word; ROWS],
    /// Rows guessed.
    pub n: u8,
    /// The row being typed: `len` letters.
    pub cur: Word,
    pub len: u8,
}

impl Game {
    pub const fn new(answer: u16) -> Game {
        Game { answer, rows: [[0; LEN]; ROWS], n: 0, cur: [0; LEN], len: 0 }
    }

    pub fn word(&self) -> Word {
        words::answer(self.answer as usize)
    }

    pub fn state(&self) -> State {
        let n = self.n as usize;
        if n > 0 && self.rows[n - 1] == self.word() {
            State::Won
        } else if n >= ROWS {
            State::Lost
        } else {
            State::Playing
        }
    }

    pub fn over(&self) -> bool {
        self.state() != State::Playing
    }

    pub fn marks(&self, row: usize) -> [Mark; LEN] {
        if row < self.n as usize { score(&self.rows[row], &self.word()) } else { [Mark::Unknown; LEN] }
    }

    /// Adds a letter `1..=26` to the row being typed; false if it is full or the game is over.
    pub fn letter(&mut self, l: u8) -> bool {
        if self.over() || self.len as usize >= LEN || !(1..=26).contains(&l) {
            return false;
        }
        self.cur[self.len as usize] = l;
        self.len += 1;
        true
    }

    /// Takes the last typed letter off; false if there is none.
    pub fn back(&mut self) -> bool {
        if self.over() || self.len == 0 {
            return false;
        }
        self.len -= 1;
        self.cur[self.len as usize] = 0;
        true
    }

    pub fn submit(&mut self) -> Submit {
        if self.over() || (self.len as usize) < LEN {
            return Submit::Short;
        }
        if !words::is_word(&self.cur) {
            return Submit::Unknown;
        }
        self.rows[self.n as usize] = self.cur;
        self.n += 1;
        self.cur = [0; LEN];
        self.len = 0;
        Submit::Done
    }

    /// What the guesses so far tell about each letter, indexed by letter (`[0]` unused): the best mark it got.
    pub fn hints(&self) -> [Mark; 27] {
        self.hints_rows(self.n as usize)
    }

    /// [`Game::hints`] from the first `rows` guesses only (while the last one is being revealed).
    pub fn hints_rows(&self, rows: usize) -> [Mark; 27] {
        let mut h = [Mark::Unknown; 27];
        for r in 0..rows.min(self.n as usize) {
            let m = self.marks(r);
            for i in 0..LEN {
                let l = self.rows[r][i] as usize % 27;
                h[l] = h[l].max(m[i]);
            }
        }
        h
    }

    pub const BYTES: usize = 2 + 1 + LEN * ROWS + 1 + LEN;

    pub fn encode(&self, out: &mut [u8]) {
        out[..2].copy_from_slice(&self.answer.to_le_bytes());
        out[2] = self.n;
        for (r, row) in self.rows.iter().enumerate() {
            out[3 + r * LEN..3 + (r + 1) * LEN].copy_from_slice(row);
        }
        out[3 + LEN * ROWS] = self.len;
        out[4 + LEN * ROWS..Self::BYTES].copy_from_slice(&self.cur);
    }

    /// `None` for anything a game can't be: an answer past the list, letters out of range, rows after the end.
    pub fn decode(b: &[u8]) -> Option<Game> {
        if b.len() < Self::BYTES {
            return None;
        }
        let answer = u16::from_le_bytes([b[0], b[1]]);
        let n = b[2];
        let len = b[3 + LEN * ROWS];
        if answer as usize >= words::ANSWER_COUNT || n as usize > ROWS || len as usize > LEN {
            return None;
        }
        let mut g = Game::new(answer);
        let letter = |v: u8, used: bool| if used { (1..=26).contains(&v) } else { v == 0 };
        for r in 0..ROWS {
            for i in 0..LEN {
                let v = b[3 + r * LEN + i];
                if !letter(v, r < n as usize) {
                    return None;
                }
                g.rows[r][i] = v;
            }
        }
        for i in 0..LEN {
            let v = b[4 + LEN * ROWS + i];
            if !letter(v, i < len as usize) {
                return None;
            }
            g.cur[i] = v;
        }
        g.n = n;
        g.len = len;
        // the word was found before the last row: nothing may follow it
        if (0..n.saturating_sub(1) as usize).any(|r| g.rows[r] == g.word()) {
            return None;
        }
        if g.over() && len > 0 {
            return None;
        }
        Some(g)
    }
}

/// Games of one kind: daily, or practice.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stats {
    pub played: u16,
    pub wins: u16,
    /// Daily: wins on consecutive days up to `last_win`. Practice: consecutive wins.
    pub streak: u16,
    pub best: u16,
    /// Daily: the day of the last win (`NO_DAY`: none).
    pub last_win: i32,
    /// Wins by the number of guesses they took.
    pub dist: [u16; ROWS],
}

pub const NO_DAY: i32 = i32::MIN;

impl Stats {
    pub const fn new() -> Stats {
        Stats { played: 0, wins: 0, streak: 0, best: 0, last_win: NO_DAY, dist: [0; ROWS] }
    }

    /// Counts a finished game: `day` for a daily one (its streak needs the days to follow each other).
    pub fn record(&mut self, g: &Game, day: Option<i32>) {
        let won = g.state() == State::Won;
        self.played = self.played.saturating_add(1);
        if won {
            self.wins = self.wins.saturating_add(1);
            let i = (g.n as usize).clamp(1, ROWS) - 1;
            self.dist[i] = self.dist[i].saturating_add(1);
            self.streak = match day {
                Some(d) if self.last_win != NO_DAY && self.last_win == d - 1 => self.streak.saturating_add(1),
                Some(_) => 1,
                None => self.streak.saturating_add(1),
            };
            if let Some(d) = day {
                self.last_win = d;
            }
            self.best = self.best.max(self.streak);
        } else {
            self.streak = 0;
        }
    }

    /// The streak as of `today`: a daily streak ends when a day goes by without a win.
    pub fn current(&self, today: Option<i32>) -> u16 {
        match today {
            Some(t) if self.last_win == NO_DAY || self.last_win < t - 1 => 0,
            _ => self.streak,
        }
    }

    /// Wins as a whole percentage of the games played.
    pub fn win_pct(&self) -> u32 {
        if self.played == 0 { 0 } else { (self.wins as u32 * 100 + self.played as u32 / 2) / self.played as u32 }
    }

    pub const BYTES: usize = 2 * 4 + 4 + 2 * ROWS;

    fn encode(&self, out: &mut [u8]) {
        for (i, v) in [self.played, self.wins, self.streak, self.best].into_iter().enumerate() {
            out[2 * i..2 * i + 2].copy_from_slice(&v.to_le_bytes());
        }
        out[8..12].copy_from_slice(&self.last_win.to_le_bytes());
        for (i, v) in self.dist.iter().enumerate() {
            out[12 + 2 * i..14 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
    }

    fn decode(b: &[u8]) -> Stats {
        let u = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let mut s = Stats {
            played: u(0),
            wins: u(2),
            streak: u(4),
            best: u(6),
            last_win: i32::from_le_bytes([b[8], b[9], b[10], b[11]]),
            dist: [0; ROWS],
        };
        for i in 0..ROWS {
            s.dist[i] = u(12 + 2 * i);
        }
        s
    }
}

/// Everything kept in storage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Save {
    /// A short buzz on every key.
    pub ticks: bool,
    pub daily: Stats,
    pub practice: Stats,
    /// The daily game of `day`, finished or not.
    pub day: i32,
    pub today: Option<Game>,
    /// The practice game, if one was left unfinished.
    pub open: Option<Game>,
}

const MAGIC: [u8; 2] = *b"WG";
const VERSION: u8 = 1;
pub const BLOB: usize = 4 + 2 * Stats::BYTES + 4 + 2 * (1 + Game::BYTES);

impl Save {
    pub const fn new() -> Save {
        Save { ticks: true, daily: Stats::new(), practice: Stats::new(), day: NO_DAY, today: None, open: None }
    }

    pub fn encode(&self) -> [u8; BLOB] {
        let mut b = [0u8; BLOB];
        b[..2].copy_from_slice(&MAGIC);
        b[2] = VERSION;
        b[3] = self.ticks as u8;
        let mut at = 4;
        self.daily.encode(&mut b[at..]);
        at += Stats::BYTES;
        self.practice.encode(&mut b[at..]);
        at += Stats::BYTES;
        b[at..at + 4].copy_from_slice(&self.day.to_le_bytes());
        at += 4;
        for g in [self.today, self.open] {
            if let Some(g) = g {
                b[at] = 1;
                g.encode(&mut b[at + 1..]);
            }
            at += 1 + Game::BYTES;
        }
        b
    }

    /// A blob from another app, another version or a broken one loads as `None`: the caller starts afresh.
    pub fn decode(b: &[u8]) -> Option<Save> {
        if b.len() < BLOB || b[..2] != MAGIC || b[2] != VERSION || b[3] > 1 {
            return None;
        }
        let mut s = Save::new();
        s.ticks = b[3] == 1;
        let mut at = 4;
        s.daily = Stats::decode(&b[at..]);
        at += Stats::BYTES;
        s.practice = Stats::decode(&b[at..]);
        at += Stats::BYTES;
        s.day = i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        at += 4;
        let mut games = [None; 2];
        for g in games.iter_mut() {
            *g = match b[at] {
                0 => None,
                1 => Some(Game::decode(&b[at + 1..])?),
                _ => return None,
            };
            at += 1 + Game::BYTES;
        }
        s.today = games[0];
        s.open = games[1];
        // a daily game whose word is not that day's (the list changed in an update): dropped
        if s.today.is_some_and(|g| s.day == NO_DAY || g.answer as usize != words::daily(s.day)) {
            s.today = None;
        }
        Some(s)
    }
}

/// Days since 1970-01-01 of a civil date (H. Hinnant's `days_from_civil`).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i32 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The daily word's day number: days from 2026-12-01 to the local date.
pub fn day_number(y: i32, m: u32, d: u32) -> i32 {
    days_from_civil(y, m, d) - days_from_civil(2026, 12, 1)
}

/// Hours and minutes to the next local midnight, from `hour:minute` (rounded up to the minute).
pub fn until_midnight(hour: u32, minute: u32) -> (u32, u32) {
    let left = (24 * 60 - (hour * 60 + minute).min(24 * 60 - 1)).min(24 * 60 - 1);
    (left / 60, left % 60)
}

/// Picks a practice word: never the one just played or today's.
pub fn practice_word(seed: u32, not: &[usize]) -> u16 {
    let mut x = seed | 1;
    loop {
        // xorshift32
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let i = (x as usize) % words::ANSWER_COUNT;
        if !not.contains(&i) {
            return i as u16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::word;
    use Mark::{Absent as A, Correct as C, Present as P};

    fn marks(guess: &str, answer: &str) -> [Mark; LEN] {
        score(&word(guess), &word(answer))
    }

    fn game_for(answer: &str) -> Game {
        let w = word(answer);
        let i = (0..words::ANSWER_COUNT).find(|&i| words::answer(i) == w).expect("an answer");
        Game::new(i as u16)
    }

    fn typed(g: &mut Game, s: &str) -> Submit {
        for c in s.bytes() {
            g.letter(c - b'a' + 1);
        }
        g.submit()
    }

    #[test]
    fn plain_scoring() {
        assert_eq!(marks("crane", "crane"), [C; 5]);
        assert_eq!(marks("ghost", "crane"), [A; 5]);
        assert_eq!(marks("nacre", "crane"), [P, P, P, P, C]);
        assert_eq!(marks("trace", "crane"), [A, C, C, P, C]);
    }

    #[test]
    fn repeated_letters_are_marked_once_per_copy() {
        // one E in the answer, two guessed: only the first is marked
        assert_eq!(marks("speed", "abide"), [A, A, P, A, P]);
        // two Es in the answer, three guessed: the two in place, the third not
        assert_eq!(marks("eerie", "speed"), [P, P, A, A, A]);
        assert_eq!(marks("geese", "speed"), [A, P, C, P, A]);
        // the in-place copies win over an earlier misplaced one
        assert_eq!(marks("lolly", "hello"), [A, P, C, C, A]);
        assert_eq!(marks("allee", "eagle"), [P, P, A, P, C]);
        // misplaced copies are marked left to right
        assert_eq!(marks("ooxxx", "xxxxo"), [P, A, C, C, P]);
        assert_eq!(marks("abbey", "babes"), [P, P, C, C, A]);
        assert_eq!(marks("kayak", "kebab"), [C, A, A, C, A]);
    }

    #[test]
    fn typing_and_submitting() {
        let mut g = game_for("crane");
        assert_eq!(g.submit(), Submit::Short);
        assert!(!g.back());
        assert_eq!(typed(&mut g, "cra"), Submit::Short);
        assert!(g.back());
        assert_eq!(g.len, 2);
        for _ in 0..5 {
            g.back();
        }
        assert_eq!(typed(&mut g, "xqzvb"), Submit::Unknown);
        assert_eq!(g.n, 0);
        assert_eq!(g.len, 5);
        assert!(!g.letter(1), "a full row takes no more letters");
        for _ in 0..5 {
            g.back();
        }
        assert_eq!(typed(&mut g, "trace"), Submit::Done);
        assert_eq!((g.n, g.len, g.state()), (1, 0, State::Playing));
        assert_eq!(typed(&mut g, "crane"), Submit::Done);
        assert_eq!(g.state(), State::Won);
        assert!(!g.letter(1));
        assert_eq!(g.submit(), Submit::Short);
    }

    #[test]
    fn six_misses_lose() {
        let mut g = game_for("crane");
        for w in ["ghost", "plumb", "dizzy", "fjord", "whisk", "vouch"] {
            assert_eq!(typed(&mut g, w), Submit::Done, "{w}");
        }
        assert_eq!(g.state(), State::Lost);
        let mut g = game_for("crane");
        for w in ["ghost", "plumb", "dizzy", "fjord", "whisk", "crane"] {
            typed(&mut g, w);
        }
        assert_eq!(g.state(), State::Won);
    }

    #[test]
    fn keyboard_hints_keep_the_best_mark() {
        let mut g = game_for("crane");
        typed(&mut g, "nacre"); // N A C R present, E correct
        typed(&mut g, "trace"); // T absent, R A correct
        let h = g.hints();
        let at = |c: u8| h[(c - b'a' + 1) as usize];
        assert_eq!(at(b'n'), Mark::Present);
        assert_eq!(at(b'r'), Mark::Correct);
        assert_eq!(at(b'a'), Mark::Correct);
        assert_eq!(at(b'c'), Mark::Present);
        assert_eq!(at(b'e'), Mark::Correct);
        assert_eq!(at(b't'), Mark::Absent);
        assert_eq!(at(b'z'), Mark::Unknown);
        // a letter marked absent as a surplus copy keeps its better mark
        let mut g = game_for("abide");
        typed(&mut g, "speed");
        let h = g.hints();
        assert_eq!(h[5], Mark::Present); // e: placed wrong, the second copy absent
        assert_eq!(h[19], Mark::Absent); // s
    }

    #[test]
    fn stats_count_streaks_by_day() {
        let mut won = game_for("crane");
        typed(&mut won, "trace");
        typed(&mut won, "crane");
        let mut lost = game_for("crane");
        for w in ["ghost", "plumb", "dizzy", "fjord", "whisk", "vouch"] {
            typed(&mut lost, w);
        }
        let mut s = Stats::new();
        assert_eq!(s.current(Some(0)), 0);
        s.record(&won, Some(10));
        s.record(&won, Some(11));
        s.record(&won, Some(12));
        assert_eq!((s.played, s.wins, s.streak, s.best), (3, 3, 3, 3));
        assert_eq!(s.dist, [0, 3, 0, 0, 0, 0]);
        assert_eq!(s.current(Some(12)), 3);
        assert_eq!(s.current(Some(13)), 3, "today not played yet");
        assert_eq!(s.current(Some(14)), 0, "a day went by");
        s.record(&won, Some(14)); // after a gap: a new streak
        assert_eq!((s.streak, s.best), (1, 3));
        s.record(&lost, Some(15));
        assert_eq!((s.played, s.wins, s.streak, s.best), (5, 4, 0, 3));
        assert_eq!(s.win_pct(), 80);
        let mut p = Stats::new();
        p.record(&won, None);
        p.record(&won, None);
        assert_eq!(p.streak, 2);
        assert_eq!(p.current(None), 2);
        assert_eq!(Stats::new().win_pct(), 0);
    }

    #[test]
    fn save_round_trips() {
        let mut s = Save::new();
        s.ticks = false;
        s.daily.played = 7;
        s.daily.last_win = 3;
        s.daily.dist = [1, 2, 3, 4, 5, 6];
        s.practice.wins = 65535;
        s.day = 42;
        let mut g = Game::new(words::daily(42) as u16);
        g.letter(3);
        g.letter(18);
        s.today = Some(g);
        let mut p = game_for("crane");
        typed(&mut p, "trace");
        typed(&mut p, "cr");
        s.open = Some(p);
        let b = s.encode();
        assert!(b.len() <= 4096);
        assert_eq!(Save::decode(&b), Some(s));
        assert_eq!(Save::decode(&Save::new().encode()), Some(Save::new()));
    }

    #[test]
    fn bad_blobs_load_as_none() {
        let good = {
            let mut s = Save::new();
            s.day = 5;
            s.today = Some(Game::new(words::daily(5) as u16));
            s.encode()
        };
        assert!(Save::decode(&good).is_some());
        assert_eq!(Save::decode(&[]), None);
        assert_eq!(Save::decode(&good[..BLOB - 1]), None);
        assert_eq!(Save::decode(&[0xFF; BLOB]), None);
        let bad = |at: usize, v: u8| {
            let mut b = good;
            b[at] = v;
            Save::decode(&b)
        };
        assert_eq!(bad(0, b'X'), None, "magic");
        assert_eq!(bad(2, 2), None, "version");
        assert_eq!(bad(3, 7), None, "flags");
        let g = 4 + 2 * Stats::BYTES + 4; // the daily game's present byte
        assert_eq!(bad(g, 2), None);
        assert_eq!(bad(g + 2, 0xFF), None, "answer index");
        assert_eq!(bad(g + 3, 7), None, "rows");
        assert_eq!(bad(g + 4, 30), None, "a letter in an unguessed row");
        assert_eq!(bad(g + 4 + LEN * ROWS, 9), None, "typed length");
        // a daily game that is not that day's word is dropped, the rest kept
        let mut s = Save::decode(&good).unwrap();
        s.day = 6;
        assert_eq!(Save::decode(&s.encode()).unwrap().today, None);
    }

    #[test]
    fn games_after_a_win_are_refused() {
        let mut g = game_for("crane");
        typed(&mut g, "crane");
        let mut b = [0u8; Game::BYTES];
        g.encode(&mut b);
        assert_eq!(Game::decode(&b), Some(g));
        // a row after the winning one
        b[2] = 2;
        b[3 + LEN..3 + 2 * LEN].copy_from_slice(&word("trace"));
        assert_eq!(Game::decode(&b), None);
    }

    #[test]
    fn calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(day_number(2026, 12, 1), 0);
        assert_eq!(day_number(2026, 12, 2), 1);
        assert_eq!(day_number(2026, 11, 30), -1);
        assert_eq!(day_number(2027, 1, 1), 31);
        assert_eq!(day_number(2028, 3, 1) - day_number(2028, 2, 28), 2, "leap day");
        assert_eq!(until_midnight(0, 0), (23, 59));
        assert_eq!(until_midnight(23, 59), (0, 1));
        assert_eq!(until_midnight(18, 30), (5, 30));
        assert_eq!(until_midnight(12, 0), (12, 0));
    }

    #[test]
    fn practice_words_skip_the_given_ones() {
        let today = words::daily(1);
        for seed in 0..500u32 {
            let i = practice_word(seed.wrapping_mul(2_654_435_761), &[today, 7]) as usize;
            assert!(i < words::ANSWER_COUNT && i != today && i != 7);
        }
        assert_ne!(practice_word(1, &[]), practice_word(2, &[]));
    }
}
