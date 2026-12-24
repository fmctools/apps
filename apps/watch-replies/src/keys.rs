//! The keyboard: English, Arabic and Hindi letters plus a numbers page.
//! Holding Space switches between the phone's two chosen keyboards; tapping Space inserts a normal space.

pub const MAX_KEYS: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Letters,
    Numbers,
    ArabicLetters,
    ArabicNumbers,
    /// Hindi consonants, then more letters and the vowel signs, then the vowels: Shift steps through them.
    HindiLetters,
    HindiMore,
    HindiVowels,
    HindiNumbers,
}

/// The keyboards the phone can choose: 0 English, 1 Arabic, 2 Hindi (the second one can also be 3, none).
pub const NO_KEYBOARD: u8 = 3;

/// The keyboard to go to when Space is held: the other of the two, or none (the same one) if there is only one.
pub fn next_language(cur: u8, kb1: u8, kb2: u8) -> u8 {
    if kb2 >= NO_KEYBOARD || kb2 == kb1 || cur != kb1 { kb1.min(2) } else { kb2 }
}

impl Page {
    pub const fn lang(self) -> u8 {
        match self {
            Self::Letters | Self::Numbers => 0,
            Self::ArabicLetters | Self::ArabicNumbers => 1,
            _ => 2,
        }
    }

    pub const fn letters(lang: u8) -> Self {
        match lang {
            1 => Self::ArabicLetters,
            2 => Self::HindiLetters,
            _ => Self::Letters,
        }
    }

    pub const fn is_hindi(self) -> bool {
        self.lang() == 2
    }

    /// Shift on the Hindi keyboard: the next page of letters.
    pub const fn next_hindi(self) -> Self {
        match self {
            Self::HindiLetters => Self::HindiMore,
            Self::HindiMore => Self::HindiVowels,
            _ => Self::HindiLetters,
        }
    }
}

impl Page {
    pub const fn is_arabic(self) -> bool {
        matches!(self, Self::ArabicLetters | Self::ArabicNumbers)
    }

    pub const fn is_letters(self) -> bool {
        matches!(self, Self::Letters | Self::ArabicLetters)
    }

    pub const fn toggle_numbers(self) -> Self {
        match self {
            Self::Letters => Self::Numbers,
            Self::Numbers => Self::Letters,
            Self::ArabicLetters => Self::ArabicNumbers,
            Self::ArabicNumbers => Self::ArabicLetters,
            Self::HindiNumbers => Self::HindiLetters,
            _ => Self::HindiNumbers,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// ASCII input uses its byte value. Arabic letters and Arabic-Indic digits use private key codes
    /// which `character()` converts to Unicode before a character is appended to the reply.
    Ch(u8),
    /// A Hindi letter or sign: its place in `HINDI`.
    Hi(u8),
    Shift,
    Back,
    Space,
    Page,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub key: Key,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const KEY_H: i32 = 62;
pub const TOP: i32 = 150;

const ARABIC_LETTERS: [char; 28] = [
    'ض', 'ص', 'ث', 'ق', 'ف', 'غ', 'ع', 'ه', 'خ', 'ح',
    'ش', 'س', 'ي', 'ب', 'ل', 'ا', 'ت', 'ن', 'م',
    'ج', 'د', 'ذ', 'ر', 'ز', 'ط', 'ظ', 'ك', 'و',
];

const ARABIC_KEY_BASE: u8 = 0x80;
const ARABIC_VARIANT_BASE: u8 = 0xC0;
const ARABIC_PUNCT_BASE: u8 = 0xD0;
const ARABIC_DIGIT_BASE: u8 = 0xE0;
const ARABIC_VARIANTS: [char; 8] = ['ة', 'ى', 'ء', 'أ', 'إ', 'آ', 'ؤ', 'ئ'];
const ARABIC_PUNCTUATION: [char; 3] = ['،', '؛', '؟'];

const HINDI: &[char] = &[
    'क', 'ख', 'ग', 'घ', 'ङ', 'च', 'छ', 'ज', 'झ', 'ञ', 'ट', 'ठ', 'ड', 'ढ', 'ण', 'त', 'थ', 'द', 'ध', 'न', 'प', 'फ', 'ब', 'भ', 'म', 'य', 'र',
    'ल', 'व', 'श', 'ष', 'स', 'ह', 'ळ', 'ा', 'ि', 'ी', 'ु', 'ू', 'ृ', 'े', 'ै', 'ॅ', 'ॉ', 'ो', 'ौ', '्', 'ं', 'ँ', 'ः', '़', '।', '॥',
    'अ', 'आ', 'इ', 'ई', 'उ', 'ऊ', 'ऋ', 'ए', 'ऐ', 'ओ', 'औ', 'ऍ', 'ऑ',
];

/// The character of a Hindi key.
pub fn hindi(i: u8) -> char {
    HINDI.get(i as usize).copied().unwrap_or('?')
}

fn hi(c: char) -> Key {
    Key::Hi(HINDI.iter().position(|&v| v == c).unwrap_or(0) as u8)
}

/// Converts an internal keyboard code to the Unicode character it represents.
pub fn character(code: u8) -> char {
    if (ARABIC_KEY_BASE..ARABIC_KEY_BASE + ARABIC_LETTERS.len() as u8).contains(&code) {
        return ARABIC_LETTERS[(code - ARABIC_KEY_BASE) as usize];
    }
    if (ARABIC_VARIANT_BASE..ARABIC_VARIANT_BASE + ARABIC_VARIANTS.len() as u8).contains(&code) {
        return ARABIC_VARIANTS[(code - ARABIC_VARIANT_BASE) as usize];
    }
    if (ARABIC_PUNCT_BASE..ARABIC_PUNCT_BASE + ARABIC_PUNCTUATION.len() as u8).contains(&code) {
        return ARABIC_PUNCTUATION[(code - ARABIC_PUNCT_BASE) as usize];
    }
    if (ARABIC_DIGIT_BASE..ARABIC_DIGIT_BASE + 10).contains(&code) {
        return char::from_u32(0x0660 + (code - ARABIC_DIGIT_BASE) as u32).unwrap_or('?');
    }
    code as char
}

fn arabic_key(c: char) -> Key {
    let i = ARABIC_LETTERS.iter().position(|&v| v == c).unwrap_or(0);
    Key::Ch(ARABIC_KEY_BASE + i as u8)
}

fn row_of(page: Page, r: usize) -> ([(Key, i32); 10], usize) {
    let mut out = [(Key::Space, 0); 10];
    let mut n = 0;
    let mut put = |k: Key, w: i32| {
        out[n] = (k, w);
        n += 1;
    };

    match (page, r) {
        (Page::Letters, 0) => b"qwertyuiop".iter().for_each(|&c| put(Key::Ch(c), 43)),
        (Page::Letters, 1) => b"asdfghjkl".iter().for_each(|&c| put(Key::Ch(c), 50)),
        (Page::Letters, 2) => {
            put(Key::Shift, 52);
            b"zxcvbnm".iter().for_each(|&c| put(Key::Ch(c), 43));
            put(Key::Ch(b'.'), 52);
        }
        (Page::ArabicLetters, 0) => "ضصثقفغعهخح".chars().for_each(|c| put(arabic_key(c), 43)),
        (Page::ArabicLetters, 1) => "شسيبلاتنم".chars().for_each(|c| put(arabic_key(c), 50)),
        (Page::ArabicLetters, 2) => {
            put(arabic_key('ج'), 52);
            "دذرزطظك".chars().for_each(|c| put(arabic_key(c), 43));
            put(arabic_key('و'), 52);
        }
        // Hindi: consonants / the rest and the vowel signs / the vowels. Shift (left) goes to the next page.
        (Page::HindiLetters, 0) => "कखगघङचछजझञ".chars().for_each(|c| put(hi(c), 43)),
        (Page::HindiLetters, 1) => "टठडढणतथदध".chars().for_each(|c| put(hi(c), 50)),
        (Page::HindiLetters, 2) | (Page::HindiMore, 2) | (Page::HindiVowels, 2) => {
            put(Key::Shift, 52);
            let mids = match page { Page::HindiLetters => "नपफबभमय", Page::HindiMore => "्ंँः़।॥", _ => "ािीुूेै" };
            mids.chars().for_each(|c| put(hi(c), 43));
            put(match page { Page::HindiLetters => hi('र'), Page::HindiMore => Key::Ch(b'.'), _ => hi('ो') }, 52);
        }
        (Page::HindiMore, 0) => "लवशषसहळािी".chars().for_each(|c| put(hi(c), 43)),
        (Page::HindiMore, 1) => "ुूृेैॅॉोौ".chars().for_each(|c| put(hi(c), 50)),
        (Page::HindiVowels, 0) => "अआइईउऊऋएऐओ".chars().take(10).for_each(|c| put(hi(c), 43)),
        (Page::HindiVowels, 1) => {
            "औऍऑ".chars().for_each(|c| put(hi(c), 49));
            b"!?,'\"-".iter().for_each(|&c| put(Key::Ch(c), 49));
        }
        (Page::Numbers | Page::HindiNumbers, 0) => b"1234567890".iter().for_each(|&c| put(Key::Ch(c), 43)),
        (Page::ArabicNumbers, 0) => (0..10).for_each(|i| put(Key::Ch(ARABIC_DIGIT_BASE + i), 43)),
        (Page::Numbers | Page::HindiNumbers, 1) => b"-/:;()$&@".iter().for_each(|&c| put(Key::Ch(c), 49)),
        (Page::ArabicNumbers, 1) => (0..ARABIC_VARIANTS.len()).for_each(|i| put(Key::Ch(ARABIC_VARIANT_BASE + i as u8), 49)),
        (Page::Numbers | Page::HindiNumbers, 2) => {
            put(Key::Ch(b'#'), 52);
            b".,?!'\"+".iter().for_each(|&c| put(Key::Ch(c), 42));
            put(Key::Ch(b'%'), 52);
        }
        (Page::ArabicNumbers, 2) => {
            put(Key::Ch(b'#'), 52);
            for i in 0..3 { put(Key::Ch(ARABIC_PUNCT_BASE + i), 42); }
            b".!'\"".iter().for_each(|&c| put(Key::Ch(c), 42));
            put(Key::Ch(b'%'), 52);
        }
        (_, 3) => {
            // A smaller space bar leaves room for a bigger delete key.
            put(Key::Page, 90);
            put(Key::Space, 118);
            put(Key::Back, 110);
        }
        _ => {}
    }
    (out, n)
}

pub fn layout(page: Page) -> ( [Cell; MAX_KEYS], usize ) {
    let mut out = [Cell { key: Key::Space, x: 0, y: 0, w: 0, h: 0 }; MAX_KEYS];
    let mut n = 0;
    for r in 0..4 {
        let (row, len) = row_of(page, r);
        let total: i32 = row[..len].iter().map(|k| k.1).sum();
        let mut x = crate::C - total / 2;
        for &(key, w) in &row[..len] {
            let h = if key == Key::Space { KEY_H + 18 } else { KEY_H };
            out[n] = Cell { key, x, y: TOP + r as i32 * KEY_H, w, h };
            n += 1;
            x += w;
        }
    }
    (out, n)
}

pub fn key_at(page: Page, x: i32, y: i32) -> Option<Cell> {
    let row = (y - TOP).div_euclid(KEY_H);
    if row < 0 || y >= TOP + 4 * KEY_H + 18 { return None; }
    let row = row.min(3);
    let (cells, n) = layout(page);
    if y >= TOP + 4 * KEY_H {
        return cells[..n].iter().find(|c| c.key == Key::Space && x >= c.x && x < c.x + c.w).copied();
    }
    let mut in_row = cells[..n].iter().filter(|c| c.y == TOP + row * KEY_H);
    let first = *in_row.clone().next()?;
    let last = *in_row.clone().last()?;
    if x < first.x - 20 || x >= last.x + last.w + 20 { return None; }
    if x < first.x { return Some(first); }
    in_row.find(|c| x >= c.x && x < c.x + c.w).copied().or(Some(last))
}

pub fn sentence_start(text: &[u8]) -> bool {
    let Ok(s) = core::str::from_utf8(text) else { return false; };
    let t = s.trim_end_matches(' ');
    if t.is_empty() { return true; }
    if t.len() == s.len() { return false; }
    matches!(t.chars().last(), Some('.' | '?' | '!' | '؟' | '۔' | '।'))
}

/// The character a key types (Hindi keys too); `shift` makes English letters capitals.
pub fn typed_char(key: Key, shift: bool) -> Option<char> {
    match key {
        Key::Hi(i) => Some(hindi(i)),
        _ => typed(key, shift).map(character),
    }
}

/// The byte code for the character a key types. Arabic codes are expanded by Draft::push.
pub fn typed(key: Key, shift: bool) -> Option<u8> {
    match key {
        Key::Ch(c) if c < 0x80 => Some(if shift { c.to_ascii_uppercase() } else { c }),
        Key::Ch(c) => Some(c),
        Key::Space => Some(b' '),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{C, SIZE};

    const ALL_PAGES: [Page; 8] = [Page::Letters, Page::Numbers, Page::ArabicLetters, Page::ArabicNumbers, Page::HindiLetters, Page::HindiMore, Page::HindiVowels, Page::HindiNumbers];

    fn inside(x: i32, y: i32) -> bool {
        let (dx, dy) = (x - C, y - C);
        dx * dx + dy * dy <= (SIZE / 2 - 4) * (SIZE / 2 - 4)
    }

    #[test]
    fn all_layouts_tile_the_rows_and_stay_on_the_round_screen() {
        for page in ALL_PAGES {
            let (cells, n) = layout(page);
            for (i, c) in cells[..n].iter().enumerate() {
                assert!(inside(c.x + c.w / 2, c.y + c.h / 2), "{page:?} {:?}", c.key);
                assert!(inside(c.x + c.w / 2, c.y + 12) && inside(c.x + c.w / 2, c.y + c.h - 12), "{:?}", c.key);
                for d in &cells[i + 1..n] {
                    let apart = c.x + c.w <= d.x || d.x + d.w <= c.x || c.y + c.h <= d.y || d.y + d.h <= c.y;
                    assert!(apart, "{page:?}: {:?} overlaps {:?}", c.key, d.key);
                }
            }
            for r in 0..4 {
                let row: std::vec::Vec<_> = cells[..n].iter().filter(|c| c.y == TOP + r * KEY_H).collect();
                for w in row.windows(2) { assert_eq!(w[0].x + w[0].w, w[1].x, "{page:?} row {r}"); }
            }
        }
    }

    #[test]
    fn all_english_and_arabic_letters_are_represented_once() {
        let (cells, n) = layout(Page::Letters);
        for ch in b'a'..=b'z' { assert_eq!(cells[..n].iter().filter(|c| c.key == Key::Ch(ch)).count(), 1, "{}", ch as char); }
        let (cells, n) = layout(Page::ArabicLetters);
        assert_eq!(cells[..n].iter().filter(|c| matches!(c.key, Key::Ch(v) if v >= ARABIC_KEY_BASE && v < ARABIC_KEY_BASE + 28)).count(), 28);
        for ch in ARABIC_LETTERS {
            let key = arabic_key(ch);
            assert_eq!(character(match key { Key::Ch(code) => code, _ => 0 }), ch);
        }
    }

    #[test]
    fn arabic_digits_and_language_switch_are_correct() {
        let (cells, n) = layout(Page::ArabicNumbers);
        for i in 0..10 { assert!(cells[..n].iter().any(|c| c.key == Key::Ch(ARABIC_DIGIT_BASE + i))); }
        for i in 0..ARABIC_VARIANTS.len() { assert!(cells[..n].iter().any(|c| c.key == Key::Ch(ARABIC_VARIANT_BASE + i as u8))); }
        for i in 0..ARABIC_PUNCTUATION.len() { assert!(cells[..n].iter().any(|c| c.key == Key::Ch(ARABIC_PUNCT_BASE + i as u8))); }
        assert_eq!(character(ARABIC_DIGIT_BASE + 4), '٤');
        assert_eq!(character(ARABIC_VARIANT_BASE), 'ة');
        assert_eq!(character(ARABIC_VARIANT_BASE + 7), 'ئ');
        assert_eq!(character(ARABIC_PUNCT_BASE + 2), '؟');
        assert_eq!((Page::Letters.lang(), Page::ArabicNumbers.lang(), Page::HindiMore.lang()), (0, 1, 2));
        // hold Space: the other of the two chosen keyboards; with none as the second, nothing changes
        assert_eq!((next_language(0, 0, 1), next_language(1, 0, 1), next_language(2, 0, 1)), (1, 0, 0));
        assert_eq!((next_language(2, 2, 0), next_language(0, 2, 0), next_language(1, 2, 0)), (0, 2, 2));
        assert_eq!((next_language(1, 1, NO_KEYBOARD), next_language(0, 1, NO_KEYBOARD), next_language(2, 2, 2)), (1, 1, 2));
        assert_eq!(Page::HindiLetters.next_hindi().next_hindi().next_hindi(), Page::HindiLetters);
        assert_eq!(Page::ArabicLetters.toggle_numbers(), Page::ArabicNumbers);
    }

    #[test]
    fn touches_find_keys_in_every_layout() {
        for page in ALL_PAGES {
            let (cells, n) = layout(page);
            for c in &cells[..n] {
                let mid = key_at(page, c.x + c.w / 2, c.y + c.h / 2).unwrap();
                assert_eq!(mid.key, c.key);
                let low = key_at(page, c.x + 1, c.y + c.h - 1).unwrap();
                assert_eq!(low.key, c.key);
            }
        }
    }

    #[test]
    fn shift_only_changes_english_letters() {
        assert_eq!(typed(Key::Ch(b'a'), true), Some(b'A'));
        assert_eq!(character(typed(arabic_key('ض'), true).unwrap()), 'ض');
        assert_eq!(typed(Key::Space, false), Some(b' '));
        assert!(sentence_start("انتهى؟ ".as_bytes()));
        assert!(!sentence_start("انتهى؟".as_bytes()));
        assert_eq!(typed(Key::Back, false), None);

        // The spacebar is slightly narrower, Backspace has a larger target, and letter keys are wider.
        let (cells, n) = layout(Page::Letters);
        let page = cells[..n].iter().find(|c| c.key == Key::Page).unwrap();
        let space = cells[..n].iter().find(|c| c.key == Key::Space).unwrap();
        let back = cells[..n].iter().find(|c| c.key == Key::Back).unwrap();
        assert_eq!((page.w, space.w, back.w), (90, 118, 110));
        assert_eq!(page.x + page.w, space.x);
        assert_eq!(space.x + space.w, back.x);

        let (english, en_n) = layout(Page::Letters);
        assert_eq!(english[..en_n].iter().find(|c| c.key == Key::Ch(b'q')).unwrap().w, 43);
        assert_eq!(english[..en_n].iter().find(|c| c.key == Key::Ch(b'a')).unwrap().w, 50);
        let (arabic, ar_n) = layout(Page::ArabicLetters);
        let first_arabic = arabic[..ar_n].iter().find(|c| matches!(c.key, Key::Ch(code) if code >= 0x80)).unwrap();
        assert_eq!(first_arabic.w, 43);
    }

    #[test]
    fn every_hindi_letter_has_a_key_and_a_glyph() {
        let mut seen = std::collections::BTreeSet::new();
        for page in [Page::HindiLetters, Page::HindiMore, Page::HindiVowels] {
            let (cells, n) = layout(page);
            let mut here = std::collections::BTreeSet::new();
            for c in &cells[..n] {
                if let Key::Hi(i) = c.key { assert!(here.insert(i), "{page:?} {} twice", hindi(i)); seen.insert(i); }
            }
        }
        for c in "कखगघङचछजझञटठडढणतथदधनपफबभमयरलवशषसहळ".chars() {
            assert!(seen.contains(&(HINDI.iter().position(|&v| v == c).unwrap() as u8)), "{c} has no key");
        }
        assert_eq!(typed_char(hi('क'), false), Some('क'));
        for &c in HINDI { assert!(crate::fonts::B.covers(&std::string::String::from(c)), "{c}"); }
    }
}
