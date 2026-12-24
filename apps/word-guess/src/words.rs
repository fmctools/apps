//! The word lists, `data/guesses.txt` and `data/answers.txt` (made by `tools/gen_words.py`; sources and licences
//! in `WORDS.md`), packed into the image at build time by the `const fn`s below: no text of them is linked in.
//!
//! A word is five letters `1..=26` (a = 1), packed five bits each into a `u32`, first letter highest, so numeric
//! order is alphabetical order and a typed word is found by binary search in [`GUESSES`] (8 636 × 4 B). The answers
//! are `u16` indices into [`GUESSES`], in the fixed shuffled order the daily word walks through; an answer that is
//! not a valid guess stops the build.

pub const LEN: usize = 5;

/// A word as letters `1..=26`.
pub type Word = [u8; LEN];

const GUESS_TXT: &[u8] = include_bytes!("../data/guesses.txt");
const ANSWER_TXT: &[u8] = include_bytes!("../data/answers.txt");

/// Words in a list: its letters over five (line ends, `\r` included, are skipped).
const fn count(t: &[u8]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < t.len() {
        if t[i].is_ascii_lowercase() {
            n += 1;
        }
        i += 1;
    }
    assert!(n % LEN == 0, "a word list has a word that is not five letters");
    n / LEN
}

pub const GUESS_COUNT: usize = count(GUESS_TXT);
pub const ANSWER_COUNT: usize = count(ANSWER_TXT);

const fn pack_list<const N: usize>(t: &[u8]) -> [u32; N] {
    let mut out = [0u32; N];
    let (mut i, mut k, mut w, mut letters) = (0, 0, 0u32, 0);
    while i < t.len() {
        let c = t[i];
        if c.is_ascii_lowercase() {
            w = w << 5 | (c - b'a' + 1) as u32;
            letters += 1;
            if letters == LEN {
                out[k] = w;
                k += 1;
                w = 0;
                letters = 0;
            }
        } else {
            assert!(letters == 0, "a word list line is not five letters");
        }
        i += 1;
    }
    out
}

const fn find(list: &[u32], w: u32) -> Option<usize> {
    let (mut lo, mut hi) = (0, list.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if list[mid] == w {
            return Some(mid);
        } else if list[mid] < w {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    None
}

const fn index_list<const N: usize>(answers: &[u32; N], guesses: &[u32]) -> [u16; N] {
    let mut out = [0u16; N];
    let mut i = 0;
    while i < N {
        match find(guesses, answers[i]) {
            Some(k) => out[i] = k as u16,
            None => panic!("an answer is not in the guess list"),
        }
        i += 1;
    }
    out
}

const GUESS_WORDS: [u32; GUESS_COUNT] = pack_list(GUESS_TXT);
/// Every word that may be typed, sorted.
pub static GUESSES: [u32; GUESS_COUNT] = GUESS_WORDS;
/// The hidden words as indices into [`GUESSES`], in daily order.
pub static ANSWERS: [u16; ANSWER_COUNT] = index_list(&pack_list::<ANSWER_COUNT>(ANSWER_TXT), &GUESS_WORDS);

pub fn pack(w: &Word) -> u32 {
    w.iter().fold(0u32, |acc, &l| acc << 5 | (l & 31) as u32)
}

pub fn unpack(v: u32) -> Word {
    let mut w = [0u8; LEN];
    for (i, l) in w.iter_mut().enumerate() {
        *l = (v >> (5 * (LEN - 1 - i)) & 31) as u8;
    }
    w
}

/// Is `w` a word you may guess?
pub fn is_word(w: &Word) -> bool {
    w.iter().all(|&l| (1..=26).contains(&l)) && GUESSES.binary_search(&pack(w)).is_ok()
}

/// Hidden word number `i` (taken modulo the list).
pub fn answer(i: usize) -> Word {
    unpack(GUESSES[ANSWERS[i % ANSWER_COUNT] as usize])
}

/// The answer index for day `day` (days since 2026-12-01, local date): the same for everyone on that date.
pub fn daily(day: i32) -> usize {
    day.rem_euclid(ANSWER_COUNT as i32) as usize
}

/// A letter `1..=26` as its capital.
pub fn capital(l: u8) -> char {
    if (1..=26).contains(&l) { (b'A' + l - 1) as char } else { ' ' }
}

#[cfg(test)]
pub fn word(s: &str) -> Word {
    let b = s.as_bytes();
    let mut w = [0u8; LEN];
    for i in 0..LEN {
        w[i] = b[i].to_ascii_lowercase() - b'a' + 1;
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(w: &Word) -> String {
        w.iter().map(|&l| capital(l)).collect()
    }

    #[test]
    fn lists_have_their_sizes() {
        assert!((8000..=13000).contains(&GUESS_COUNT), "{GUESS_COUNT}");
        assert!((1800..=2500).contains(&ANSWER_COUNT), "{ANSWER_COUNT}");
        assert_eq!(GUESS_COUNT, std::str::from_utf8(GUESS_TXT).unwrap().lines().count());
        assert_eq!(ANSWER_COUNT, std::str::from_utf8(ANSWER_TXT).unwrap().lines().count());
    }

    #[test]
    fn guesses_are_sorted_and_unique() {
        assert!(GUESSES.windows(2).all(|p| p[0] < p[1]));
    }

    #[test]
    fn every_answer_is_a_valid_guess_once() {
        let mut seen = std::collections::HashSet::new();
        for i in 0..ANSWER_COUNT {
            let w = answer(i);
            assert!(is_word(&w), "{}", text(&w));
            assert!(seen.insert(w), "{} twice", text(&w));
        }
    }

    #[test]
    fn packing_round_trips_and_keeps_order() {
        for s in ["aaaaa", "zzzzz", "crane", "abbey", "fuzzy"] {
            assert_eq!(text(&unpack(pack(&word(s)))), s.to_uppercase());
        }
        assert!(pack(&word("abbey")) < pack(&word("abide")));
        assert!(pack(&word("azzzz")) < pack(&word("baaaa")));
        assert_eq!(pack(&word("aaaaa")), 0b00001_00001_00001_00001_00001);
        for (i, line) in std::str::from_utf8(GUESS_TXT).unwrap().lines().enumerate().step_by(97) {
            assert_eq!(GUESSES[i], pack(&word(line.trim())), "{line}");
        }
    }

    #[test]
    fn the_answers_keep_the_file_order() {
        let lines: Vec<&str> = std::str::from_utf8(ANSWER_TXT).unwrap().lines().map(str::trim).collect();
        for (i, l) in lines.iter().enumerate() {
            assert_eq!(text(&answer(i)), l.to_uppercase());
        }
    }

    #[test]
    fn binary_search_finds_words_and_only_words() {
        for s in ["about", "crane", "zesty", "aahed", "zymes", "fjord"] {
            assert!(is_word(&word(s)), "{s}");
        }
        for s in ["aaaaa", "xqzvb", "abcde", "zzzzz", "crans"] {
            assert!(!is_word(&word(s)), "{s}");
        }
        // first and last of the list and their neighbours
        assert!(is_word(&unpack(GUESSES[0])));
        assert!(is_word(&unpack(GUESSES[GUESS_COUNT - 1])));
        assert!(!is_word(&unpack(GUESSES[0] - 1)));
        assert!(!is_word(&unpack(GUESSES[GUESS_COUNT - 1] + 1)));
        assert!(!is_word(&[0, 1, 2, 3, 4]));
    }

    #[test]
    fn days_map_to_words() {
        assert_eq!(daily(0), 0);
        assert_eq!(daily(1), 1);
        assert_eq!(daily(-1), ANSWER_COUNT - 1);
        assert_eq!(daily(ANSWER_COUNT as i32), 0);
        for d in -400..4000 {
            assert_ne!(answer(daily(d)), answer(daily(d + 1)), "day {d}");
        }
        // a whole cycle shows every answer once
        let mut seen = vec![false; ANSWER_COUNT];
        for d in 0..ANSWER_COUNT as i32 {
            seen[daily(d)] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }
}
