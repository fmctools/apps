//! A short string in a fixed buffer (no heap on the watch), and the few formats the app needs.

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text<const N: usize> {
    buf: [u8; N],
    len: u8,
}

impl<const N: usize> core::fmt::Debug for Text<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Text<N> {
    pub const fn new() -> Self {
        Text { buf: [0; N], len: 0 }
    }

    pub fn from(s: &str) -> Self {
        let mut t = Self::new();
        t.push(s);
        t
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// Appends what fits, whole chars only.
    pub fn push(&mut self, s: &str) -> &mut Self {
        for ch in s.chars() {
            let n = ch.len_utf8();
            if self.len as usize + n > N {
                break;
            }
            ch.encode_utf8(&mut self.buf[self.len as usize..]);
            self.len += n as u8;
        }
        self
    }

    /// Appends `n` in decimal, at least `digits` digits.
    pub fn num(&mut self, n: u32, digits: u32) -> &mut Self {
        let mut d = 1u32;
        let mut k = 1;
        while n / d >= 10 || k < digits {
            d *= 10;
            k += 1;
        }
        while d > 0 {
            let c = [b'0' + (n / d % 10) as u8];
            self.push(core::str::from_utf8(&c).unwrap_or("?"));
            d /= 10;
        }
        self
    }

    /// Appends `n` with its sign: "+3", "-2", "0".
    pub fn signed(&mut self, n: i32) -> &mut Self {
        if n > 0 {
            self.push("+");
        } else if n < 0 {
            self.push("-");
        }
        self.num(n.unsigned_abs(), 1)
    }
}

/// The town name as stored: at most this many bytes, printable ASCII.
pub const PLACE_MAX: usize = 32;
pub type Place = Text<PLACE_MAX>;

/// Latin Extended-A (U+0100..U+017F) without its marks; 0x132/0x133 (IJ) and 0x152/0x153 (OE) are two letters.
const EXT_A: &[u8; 128] = b"AaAaAaCcCcCcCcDdDdEeEeEeEeEeGgGgGgGgHhHhIiIiIiIiIiIiJjKkkLlLlLlLlLlNnNnNnnNnOoOoOoOoRrRrRrSsSsSsSsTtTtTtUuUuUuUuUuUuWwYyYZzZzZzs";

/// A letter with a mark as its base letter(s): Latin-1 and Latin Extended-A; `None` for anything else.
fn fold_letter(ch: char) -> Option<&'static str> {
    let c = ch as u32;
    Some(match c {
        0xC0..=0xC5 => "A",
        0xC6 => "AE",
        0xC7 => "C",
        0xC8..=0xCB => "E",
        0xCC..=0xCF => "I",
        0xD0 => "D",
        0xD1 => "N",
        0xD2..=0xD6 | 0xD8 => "O",
        0xD9..=0xDC => "U",
        0xDD => "Y",
        0xDE => "Th",
        0xDF => "ss",
        0xE0..=0xE5 => "a",
        0xE6 => "ae",
        0xE7 => "c",
        0xE8..=0xEB => "e",
        0xEC..=0xEF => "i",
        0xF0 => "d",
        0xF1 => "n",
        0xF2..=0xF6 | 0xF8 => "o",
        0xF9..=0xFC => "u",
        0xFD | 0xFF => "y",
        0xFE => "th",
        0x132 => "IJ",
        0x133 => "ij",
        0x152 => "OE",
        0x153 => "oe",
        0x100..=0x17F => {
            let i = (c - 0x100) as usize;
            core::str::from_utf8(&EXT_A[i..i + 1]).ok()?
        }
        _ => return None,
    })
}

/// A town name from the phone as the watch can draw it: printable ASCII (the app's font has no Cyrillic, Arabic or
/// CJK), accents folded to their letters ("Zürich" → "Zurich"), typographic quotes, dashes and spaces to ASCII,
/// anything else left out (and the brackets it leaves empty). Empty if no letter or digit is left; at most
/// [`PLACE_MAX`] bytes.
pub fn fold_place(s: &str) -> Place {
    let mut raw = [0u8; 4 * PLACE_MAX];
    let mut n = 0;
    for ch in s.chars() {
        let f: &[u8] = match ch {
            ' '..='~' => &[ch as u8],
            '\t' | '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' => b" ",
            '\u{2018}' | '\u{2019}' | '\u{201b}' | '\u{2032}' | '\u{b4}' | '\u{2bc}' => b"'",
            '\u{201c}' | '\u{201d}' | '\u{201e}' => b"\"",
            '\u{2010}'..='\u{2015}' | '\u{2212}' => b"-",
            '\u{2026}' => b"...",
            _ => fold_letter(ch).map_or(&[][..], str::as_bytes),
        };
        for &b in f {
            if n < raw.len() {
                raw[n] = b;
                n += 1;
            }
        }
    }
    // one space at a time, none at the start; "()" and "[]" emptied by left-out letters go too
    let mut out = [0u8; 4 * PLACE_MAX];
    let mut m = 0;
    for &b in &raw[..n] {
        match b {
            b' ' if m == 0 || out[m - 1] == b' ' => {}
            b')' | b']' => {
                let open = if b == b')' { b'(' } else { b'[' };
                let at = if m > 0 && out[m - 1] == b' ' { m - 1 } else { m };
                if at > 0 && out[at - 1] == open {
                    m = at - 1;
                } else {
                    out[m] = b;
                    m += 1;
                }
            }
            _ => {
                out[m] = b;
                m += 1;
            }
        }
    }
    let mut t = Place::new();
    if !out[..m].iter().any(u8::is_ascii_alphanumeric) {
        return t;
    }
    t.push(core::str::from_utf8(&out[..m]).unwrap_or("").trim());
    // cut at PLACE_MAX: no space at the end either
    Place::from(t.as_str().trim_end())
}

/// Whether `b` is a stored town name: [`fold_place`]'s alphabet and length.
pub fn place_ok(b: &[u8]) -> bool {
    b.len() <= PLACE_MAX && b.iter().all(|c| (b' '..=b'~').contains(c))
}

/// "HH:MM" of minutes from midnight, any day (24:14 is 00:14).
pub fn hhmm(min: i32) -> Text<8> {
    let m = min.rem_euclid(1440) as u32;
    let mut t = Text::new();
    t.num(m / 60, 2).push(":").num(m % 60, 2);
    t
}

/// "HH:MM" in 24-hour format, or compact "H:MMAM"/"H:MMPM" in 12-hour format (at most 7 chars so
/// "Maghrib 12:59PM" stays within the stock widget card's 15-char line limit).
pub fn clock_time(min: i32, h12: bool) -> Text<8> {
    if !h12 {
        return hhmm(min);
    }
    let m = min.rem_euclid(1440) as u32;
    let h24 = m / 60;
    let h = match h24 % 12 {
        0 => 12,
        h => h,
    };
    let mut t = Text::new();
    t.num(h, 1).push(":").num(m % 60, 2).push(if h24 < 12 { "AM" } else { "PM" });
    t
}

/// "H:MM" of a duration in minutes.
pub fn countdown(min: i32) -> Text<8> {
    let m = min.max(0) as u32;
    let mut t = Text::new();
    t.num(m / 60, 1).push(":").num(m % 60, 2);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(hhmm(0).as_str(), "00:00");
        assert_eq!(hhmm(15 * 60 + 26).as_str(), "15:26");
        assert_eq!(hhmm(1454).as_str(), "00:14");
        assert_eq!(hhmm(-10).as_str(), "23:50");
        assert_eq!(clock_time(15 * 60 + 26, false).as_str(), "15:26");
        assert_eq!(clock_time(0, true).as_str(), "12:00AM");
        assert_eq!(clock_time(14, true).as_str(), "12:14AM");
        assert_eq!(clock_time(1454, true).as_str(), "12:14AM");
        assert_eq!(clock_time(4 * 60 + 50, true).as_str(), "4:50AM");
        assert_eq!(clock_time(11 * 60 + 59, true).as_str(), "11:59AM");
        assert_eq!(clock_time(12 * 60, true).as_str(), "12:00PM");
        assert_eq!(clock_time(12 * 60 + 7, true).as_str(), "12:07PM");
        assert_eq!(clock_time(15 * 60 + 26, true).as_str(), "3:26PM");
        assert_eq!(clock_time(23 * 60 + 59, true).as_str(), "11:59PM");
        assert_eq!(clock_time(-10, true).as_str(), "11:50PM");
        assert_eq!(countdown(72).as_str(), "1:12");
        assert_eq!(countdown(5).as_str(), "0:05");
        assert_eq!(countdown(680).as_str(), "11:20");
        let mut t = Text::<8>::new();
        t.signed(-2).push(" ").signed(3).push(" ").signed(0);
        assert_eq!(t.as_str(), "-2 +3 0");
        let mut t = Text::<4>::from("abc…");
        assert_eq!(t.as_str(), "abc");
        t.push("d");
        assert_eq!(t.as_str(), "abcd");
    }

    #[test]
    fn place_names_fold_to_what_the_font_draws() {
        for (from, to) in [
            ("Cairo", "Cairo"),
            ("Zürich", "Zurich"),
            ("Zu\u{308}rich", "Zurich"), // decomposed: the combining mark is left out
            ("São Paulo", "Sao Paulo"),
            ("Kraków", "Krakow"),
            ("Łódź", "Lodz"),
            ("Ærøskøbing", "AEroskobing"),
            ("Straße", "Strasse"),
            ("İstanbul", "Istanbul"),
            ("Ağrı", "Agri"),
            ("Œuf-sur-Mer", "OEuf-sur-Mer"),
            ("Đà Nẵng", "Da Nng"), // Vietnamese ẵ is past Latin Extended-A: left out
            ("St. John\u{2019}s", "St. John's"),
            ("Saint\u{2010}Denis", "Saint-Denis"),
            ("Aix\u{a0}en\u{2009}Provence", "Aix en Provence"),
            ("  Bad   Ems  ", "Bad Ems"),
            ("Cairo (القاهرة)", "Cairo"),
            ("Kyiv [Київ]", "Kyiv"),
            ("Tab\tand\u{7}bell", "Tab andbell"),
        ] {
            assert_eq!(fold_place(from).as_str(), to, "{from:?}");
        }
        // the font (Inter, Latin) has no Cyrillic, Arabic or CJK: nothing drawable is left, so no name
        for s in ["Москва", "القاهرة", "北京", "東京都", "", "   ", "(-)", "\u{2026}"] {
            assert_eq!(fold_place(s).as_str(), "", "{s:?}");
        }
        assert_eq!(fold_place("Moscow Москва").as_str(), "Moscow");
        // every char that comes out is in the font
        for s in ["Zürich ÀÿĀſ Œ “x” — …", "ÞÐ×÷¿¡©"] {
            let f = fold_place(s);
            assert!(f.as_str().bytes().all(|b| (b' '..=b'~').contains(&b)), "{f:?}");
            assert!(place_ok(f.as_str().as_bytes()));
        }
    }

    #[test]
    fn place_names_are_cut_at_32_bytes() {
        let long = "Llanfairpwllgwyngyllgogerychwyrndrobwllllantysiliogogogoch";
        assert_eq!(fold_place(long).as_str(), &long[..PLACE_MAX]);
        // 40 two-byte letters fold to 40 one-byte ones, then the cut
        let e = "é".repeat(40);
        assert_eq!(fold_place(&e).as_str(), "e".repeat(PLACE_MAX));
        // a cut just after a space leaves no space at the end
        let s = std::format!("{} b", "a".repeat(PLACE_MAX - 1));
        assert_eq!(fold_place(&s).as_str(), "a".repeat(PLACE_MAX - 1));
        assert!(!place_ok(&[b'a'; PLACE_MAX + 1]) && !place_ok("é".as_bytes()) && !place_ok(b"a\nb"));
        assert!(place_ok(b"") && place_ok(b"Cairo"));
    }
}
