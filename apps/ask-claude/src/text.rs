//! Text for the round screen: an answer made plain (no markdown, characters the watch font has), cut into labels of
//! at most 128 bytes, and the short forms the history and the widget card keep.

/// What one label takes (`Batch::text`).
pub const LABEL_MAX: usize = 128;

/// A fixed buffer of text; pushes past the end are dropped at a char boundary.
#[derive(Clone, Copy)]
pub struct Buf<const N: usize> {
    pub b: [u8; N],
    pub n: usize,
}

impl<const N: usize> Buf<N> {
    pub const fn new() -> Self {
        Buf { b: [0; N], n: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }

    pub fn bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn clear(&mut self) {
        self.n = 0;
    }

    /// Whether it all fit.
    pub fn push(&mut self, s: &str) -> bool {
        let room = N - self.n;
        let take = if s.len() <= room { s.len() } else { floor_char(s, room) };
        self.b[self.n..self.n + take].copy_from_slice(&s.as_bytes()[..take]);
        self.n += take;
        take == s.len()
    }

    pub fn set(&mut self, s: &str) -> bool {
        self.n = 0;
        self.push(s)
    }
}

impl<const N: usize> core::fmt::Write for Buf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.push(s);
        Ok(())
    }
}

/// The largest index <= `at` on a char boundary of `s`.
pub fn floor_char(s: &str, at: usize) -> usize {
    let mut i = at.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// A Latin letter with an accent as its plain letter; the watch font has ASCII and Cyrillic only.
fn plain_latin(c: char) -> Option<&'static str> {
    Some(match c {
        'À'..='Å' => "A",
        'Æ' => "AE",
        'Ç' => "C",
        'È'..='Ë' => "E",
        'Ì'..='Ï' => "I",
        'Ð' => "D",
        'Ñ' => "N",
        'Ò'..='Ö' | 'Ø' => "O",
        'Ù'..='Ü' => "U",
        'Ý' => "Y",
        'ß' => "ss",
        'à'..='å' => "a",
        'æ' => "ae",
        'ç' => "c",
        'è'..='ë' => "e",
        'ì'..='ï' => "i",
        'ñ' => "n",
        'ò'..='ö' | 'ø' => "o",
        'ù'..='ü' => "u",
        'ý' | 'ÿ' => "y",
        _ => return None,
    })
}

/// One character as the watch can draw it: itself, an ASCII stand-in, or nothing.
fn drawable(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{2033}' => "\"",
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
        '\u{2026}' => "...",
        '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' => " ",
        '\u{00B0}' => " degrees",
        '\u{00D7}' => "x",
        '\u{00F7}' => "/",
        '\u{2022}' | '\u{00B7}' => "",
        '\u{200B}'..='\u{200D}' | '\u{FEFF}' => "",
        _ => return plain_latin(c),
    })
}

/// `src` made plain for the watch into `out`: markdown marks (`**`, `__`, `` ` ``, `#` headings, list bullets)
/// dropped, line breaks and runs of spaces as one space, curly quotes and dashes as ASCII, accented Latin letters
/// plain, other characters the font lacks left out. Cyrillic stays. Trimmed.
pub fn plain<const N: usize>(src: &str, out: &mut Buf<N>) {
    out.clear();
    let mut space = false;
    let mut line_start = true;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' || c == '\r' || c == '\t' || c == ' ' {
            if c == '\n' || c == '\r' {
                line_start = true;
            }
            space = true;
            continue;
        }
        if line_start {
            // a heading's or a list item's mark at the start of a line
            if c == '#' || ((c == '-' || c == '*' || c == '+') && chars.peek() == Some(&' ')) {
                while chars.peek() == Some(&'#') {
                    chars.next();
                }
                space = true;
                continue;
            }
            line_start = false;
        }
        if c == '*' || c == '`' || (c == '_' && chars.peek() == Some(&'_')) {
            continue;
        }
        if c == '_' && out.bytes().last() == Some(&b'_') {
            continue;
        }
        let mut tmp = [0u8; 4];
        let piece: &str = if c.is_ascii() && !c.is_ascii_control() {
            c.encode_utf8(&mut tmp)
        } else if ('\u{0400}'..='\u{04FF}').contains(&c) {
            c.encode_utf8(&mut tmp)
        } else {
            match drawable(c) {
                Some(s) => s,
                None => continue,
            }
        };
        if piece.is_empty() {
            continue;
        }
        if piece == " " {
            space = true;
            continue;
        }
        if space && out.n > 0 {
            out.push(" ");
        }
        space = false;
        if !out.push(piece) {
            break;
        }
    }
}

/// Cuts plain text into labels of at most [`LABEL_MAX`] bytes: at a sentence's end when one fits, else at a space,
/// else at a char boundary. Calls `f` with each piece, trimmed.
pub fn labels(s: &str, mut f: impl FnMut(&str)) {
    let mut rest = s.trim();
    while !rest.is_empty() {
        if rest.len() <= LABEL_MAX {
            f(rest);
            return;
        }
        let head = &rest[..floor_char(rest, LABEL_MAX)];
        let sentence = head
            .char_indices()
            .filter(|&(i, c)| matches!(c, '.' | '?' | '!') && head[i + 1..].starts_with(' '))
            .map(|(i, _)| i + 1)
            .last();
        let cut = match sentence {
            // a sentence end in the last 40 % would leave a short label: a space keeps the lines fuller
            Some(i) if i >= LABEL_MAX / 3 => i,
            _ => head.rfind(' ').filter(|&i| i > 0).unwrap_or(head.len()),
        };
        f(rest[..cut].trim());
        rest = rest[cut..].trim_start();
    }
}

/// `s` cut to at most `max` bytes at a word, with "..." when cut.
pub fn short<const N: usize>(s: &str, max: usize, out: &mut Buf<N>) {
    out.clear();
    let s = s.trim();
    if s.len() <= max {
        out.push(s);
        return;
    }
    let head = &s[..floor_char(s, max.saturating_sub(3))];
    let cut = head.rfind(' ').filter(|&i| i > max / 2).unwrap_or(head.len());
    out.push(head[..cut].trim_end_matches([',', ';', ':', ' ', '.']));
    out.push("...");
}

/// The first sentence of `s`, for the widget card's line.
pub fn first_sentence(s: &str) -> &str {
    let s = s.trim();
    let end = s
        .char_indices()
        .find(|&(i, c)| matches!(c, '.' | '?' | '!') && (i + 1 == s.len() || s[i + 1..].starts_with(' ')))
        .map_or(s.len(), |(i, _)| i + 1);
    &s[..end]
}

/// `s` as the inside of a JSON string (quotes, backslashes and control characters escaped) into `out`; whether it
/// all fit.
pub fn json_escape<const N: usize>(s: &str, out: &mut Buf<N>) -> bool {
    for c in s.chars() {
        let mut tmp = [0u8; 4];
        let ok = match c {
            '"' => out.push("\\\""),
            '\\' => out.push("\\\\"),
            '\n' => out.push("\\n"),
            c if (c as u32) < 0x20 => out.push(" "),
            c => out.push(c.encode_utf8(&mut tmp)),
        };
        if !ok {
            return false;
        }
    }
    true
}

/// Bytes `s` takes as JSON string content.
pub fn json_len(s: &str) -> usize {
    s.chars().map(|c| match c {
        '"' | '\\' | '\n' => 2,
        c => c.len_utf8(),
    }).sum()
}

/// `s` as the widget card's value: at most `max` bytes in two lines of about `line` bytes, broken at a word with
/// `\n` (the card's second line), "..." where it is cut.
pub fn two_lines<const N: usize>(s: &str, line: usize, max: usize, out: &mut Buf<N>) {
    out.clear();
    let s = s.trim();
    if s.len() <= line {
        out.push(s);
        return;
    }
    let head = &s[..floor_char(s, line + 1)];
    let cut = head.rfind(' ').filter(|&i| i > 0).unwrap_or(floor_char(s, line));
    out.push(s[..cut].trim_end());
    out.push("\n");
    let mut rest = Buf::<64>::new();
    short(s[cut..].trim_start(), max.saturating_sub(out.n).min(line), &mut rest);
    out.push(rest.as_str());
}
