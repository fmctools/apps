//! The Hacker News front page out of Algolia's search answer, without a heap, floats or a JSON library: a cursor walks
//! the top object to `"hits"` and reads each hit's `title`, `points`, `num_comments` and `created_at_i`, skipping
//! everything else whatever its order. Every byte is untrusted: nothing here indexes past a slice, recurses or panics,
//! and a hit is only taken once its closing `}` has come, so a cut body gives the whole hits before the cut and nothing
//! half-read.
//!
//! Titles are folded to ASCII on the way in ([`ascii`]): the watch's widget font has ASCII and Cyrillic, the canvas
//! font ASCII and Latin-1, so typographic quotes and dashes become plain ones, accented Latin letters their base
//! letter, and anything else (emoji, CJK, ...) is dropped rather than drawn as a box.

/// Stories kept: the URL asks for this many.
pub const N: usize = 8;
/// Bytes of a title kept; a longer one is cut at a word and ends in "...". HN titles are at most 80 characters.
pub const TITLE_MAX: usize = 90;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Story {
    title: [u8; TITLE_MAX],
    len: u8,
    pub points: u32,
    /// `None` when the answer had no count (`null`).
    pub comments: Option<u32>,
    /// Unix seconds (UTC) of the post.
    pub time: u32,
}

impl Story {
    pub const EMPTY: Story = Story { title: [0; TITLE_MAX], len: 0, points: 0, comments: None, time: 0 };

    /// A story with this title (folded to ASCII like a parsed one).
    #[cfg(test)]
    pub fn new(title: &str, points: u32, comments: Option<u32>, time: u32) -> Story {
        let mut t = Title::new();
        for ch in title.chars() {
            t.push(ch);
        }
        let mut s = Story { points, comments, time, ..Story::EMPTY };
        s.set_title(&mut t);
        s
    }

    /// From stored bytes: `None` unless they are ASCII text of at most [`TITLE_MAX`] bytes, not empty.
    pub fn with_raw_title(raw: &[u8], points: u32, comments: Option<u32>, time: u32) -> Option<Story> {
        if raw.is_empty() || raw.len() > TITLE_MAX || !raw.iter().all(|&c| (b' '..=b'~').contains(&c)) {
            return None;
        }
        let mut s = Story { points, comments, time, ..Story::EMPTY };
        s.title[..raw.len()].copy_from_slice(raw);
        s.len = raw.len() as u8;
        Some(s)
    }

    pub fn title(&self) -> &str {
        core::str::from_utf8(&self.title[..self.len as usize]).unwrap_or("")
    }

    fn set_title(&mut self, t: &mut Title) {
        let b = t.finish();
        self.title[..b.len()].copy_from_slice(b);
        self.len = b.len() as u8;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// ASCII

const PRINTABLE: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";
/// U+00C0..U+00FF to a base letter; `*` = see [`ascii`].
const LATIN1: &[u8; 64] = b"AAAAAA*CEEEEIIIIDNOOOOOxOUUUUY**aaaaaa*ceeeeiiiidnooooo/ouuuuy*y";
/// U+0100..U+017F (Latin Extended-A) to a base letter; `*` = see [`ascii`].
const EXT_A: &[u8; 128] = b"AaAaAaCcCcCcCcDdDdEeEeEeEeEeGgGgGgGgHhHhIiIiIiIiIi**JjKkkLlLlLlLlLlNnNnNnnNnOoOoOo**RrRrRrSsSsSsSsTtTtTtUuUuUuUuUuUuWwYyYZzZzZzs";

/// What `ch` is written as on the watch: itself if ASCII, its plain look-alike, its base letter, or nothing.
pub fn ascii(ch: char) -> &'static str {
    let c = ch as u32;
    let table = |t: &'static [u8], i: usize| -> &'static str {
        let b = t[i];
        if b == b'*' { "" } else { &PRINTABLE[(b - b' ') as usize..(b - b' ' + 1) as usize] }
    };
    match c {
        0x20..=0x7E => &PRINTABLE[(c - 0x20) as usize..(c - 0x1F) as usize],
        0x09 | 0x0A | 0x0D | 0xA0 => " ",
        0xAB | 0xBB => "\"",
        0xB4 => "'",
        0xB7 => "-",
        0xC6 => "AE",
        0xE6 => "ae",
        0xDE => "Th",
        0xFE => "th",
        0xDF => "ss",
        0xC0..=0xFF => table(LATIN1, (c - 0xC0) as usize),
        0x132 => "IJ",
        0x133 => "ij",
        0x152 => "OE",
        0x153 => "oe",
        0x100..=0x17F => table(EXT_A, (c - 0x100) as usize),
        0x2000..=0x200A | 0x202F | 0x205F | 0x3000 => " ",
        0x2010..=0x2015 | 0x2212 | 0x2022 | 0x2043 => "-",
        0x2018..=0x201B | 0x2032 | 0x2039 | 0x203A => "'",
        0x201C..=0x201F | 0x2033 => "\"",
        0x2026 => "...",
        0x2044 | 0x2215 => "/",
        0x2122 => "TM",
        0x2190 => "<-",
        0x2192 => "->",
        0x2194 => "<->",
        0x21D2 => "=>",
        0x2248 => "~",
        0x2260 => "!=",
        0x2264 => "<=",
        0x2265 => ">=",
        _ => "",
    }
}

/// A title being built: ASCII, spaces collapsed, none at the start; what doesn't fit is noted.
struct Title {
    buf: [u8; TITLE_MAX],
    len: usize,
    over: bool,
}

impl Title {
    const fn new() -> Title {
        Title { buf: [0; TITLE_MAX], len: 0, over: false }
    }

    fn push(&mut self, ch: char) {
        for b in ascii(ch).bytes() {
            if b == b' ' && (self.len == 0 || self.buf[self.len - 1] == b' ') {
                continue;
            }
            if self.len == TITLE_MAX {
                self.over |= b != b' ';
                return;
            }
            self.buf[self.len] = b;
            self.len += 1;
        }
    }

    /// The title without trailing spaces; a cut one ends in "..." after its last whole word (if that isn't too far
    /// back).
    fn finish(&mut self) -> &[u8] {
        while self.len > 0 && self.buf[self.len - 1] == b' ' {
            self.len -= 1;
        }
        if self.over {
            let room = TITLE_MAX - 3;
            let mut end = room;
            if self.buf[room] != b' ' {
                if let Some(i) = self.buf[..room].iter().rposition(|&c| c == b' ').filter(|&i| i >= TITLE_MAX / 2) {
                    end = i;
                }
            }
            while end > 0 && matches!(self.buf[end - 1], b' ' | b',' | b':' | b';' | b'-') {
                end -= 1;
            }
            self.buf[end..end + 3].copy_from_slice(b"...");
            self.len = end + 3;
            self.over = false;
        }
        &self.buf[..self.len]
    }
}

// ---------------------------------------------------------------------------------------------------------------
// JSON

struct Cur<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Cur<'a> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.b.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    /// The raw bytes of a string, between its quotes (escapes left in); the cursor after the closing quote.
    fn string(&mut self) -> Option<&'a [u8]> {
        if !self.eat(b'"') {
            return None;
        }
        let start = self.i;
        loop {
            match *self.b.get(self.i)? {
                b'\\' => self.i += 2,
                b'"' => {
                    let s = self.b.get(start..self.i)?;
                    self.i += 1;
                    return Some(s);
                }
                _ => self.i += 1,
            }
        }
    }

    /// An unsigned integer that fits a `u32` (a larger one is clamped); `None` for `null`, a sign, a fraction, an
    /// exponent or a number the body cuts off. The cursor goes past the value either way, if it can.
    fn uint(&mut self) -> Option<Option<u32>> {
        match self.peek()? {
            b'0'..=b'9' => {
                let mut v: u64 = 0;
                while let Some(c) = self.b.get(self.i).filter(|c| c.is_ascii_digit()) {
                    v = (v * 10 + (c - b'0') as u64).min(u32::MAX as u64);
                    self.i += 1;
                }
                match self.b.get(self.i)? {
                    b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n' => Some(Some(v as u32)),
                    _ => {
                        self.skip()?;
                        Some(None)
                    }
                }
            }
            _ => {
                self.skip()?;
                Some(None)
            }
        }
    }

    /// Past one value of any kind; `None` if the body ends inside it.
    fn skip(&mut self) -> Option<()> {
        match self.peek()? {
            b'"' => self.string().map(|_| ()),
            b'{' | b'[' => {
                let mut depth = 0usize;
                loop {
                    match *self.b.get(self.i)? {
                        b'"' => {
                            self.string()?;
                            continue;
                        }
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                self.i += 1;
                                return Some(());
                            }
                        }
                        _ => {}
                    }
                    self.i += 1;
                }
            }
            _ => {
                // a number or a literal: up to a delimiter, which must be there
                while !matches!(*self.b.get(self.i)?, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                    self.i += 1;
                }
                Some(())
            }
        }
    }
}

/// One UTF-8 character at the start of `b` and its length; a broken sequence is one byte of nothing.
fn utf8(b: &[u8]) -> (Option<char>, usize) {
    let n = match b.first() {
        None => return (None, 0),
        Some(0x00..=0x7F) => 1,
        Some(0xC2..=0xDF) => 2,
        Some(0xE0..=0xEF) => 3,
        Some(0xF0..=0xF4) => 4,
        Some(_) => return (None, 1),
    };
    match b.get(..n).and_then(|s| core::str::from_utf8(s).ok()).and_then(|s| s.chars().next()) {
        Some(ch) => (Some(ch), n),
        None => (None, 1),
    }
}

fn hex4(b: &[u8]) -> Option<u32> {
    let s = core::str::from_utf8(b.get(..4)?).ok()?;
    if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

/// The characters of a JSON string's raw bytes, escapes resolved (`🚀` pairs too), into `t`.
fn unescape(raw: &[u8], t: &mut Title) {
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'\\' {
            let (ch, n) = utf8(&raw[i..]);
            if let Some(ch) = ch {
                t.push(ch);
            }
            i += n.max(1);
            continue;
        }
        let Some(&e) = raw.get(i + 1) else { return };
        i += 2;
        let ch = match e {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' | b'f' => continue,
            b'n' | b'r' | b't' => ' ',
            b'u' => {
                let Some(hi) = hex4(&raw[i..]) else { continue };
                i += 4;
                let cp = if (0xD800..0xDC00).contains(&hi) {
                    match (raw.get(i..i + 2), hex4(raw.get(i + 2..).unwrap_or(&[]))) {
                        (Some(b"\\u"), Some(lo)) if (0xDC00..0xE000).contains(&lo) => {
                            i += 6;
                            0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                        }
                        _ => continue,
                    }
                } else {
                    hi
                };
                match char::from_u32(cp) {
                    Some(ch) => ch,
                    None => continue,
                }
            }
            _ => continue,
        };
        t.push(ch);
    }
}

/// One hit object at the cursor (its `{` next): a story, or `None` for one without a title. `Err` if the body ends
/// inside it.
fn hit(c: &mut Cur) -> Result<Option<Story>, ()> {
    if !c.eat(b'{') {
        c.skip().ok_or(())?;
        return Ok(None);
    }
    let mut s = Story::EMPTY;
    let mut title = Title::new();
    let mut has_title = false;
    if c.eat(b'}') {
        return Ok(None);
    }
    loop {
        let key = c.string().ok_or(())?;
        if !c.eat(b':') {
            return Err(());
        }
        match key {
            b"title" => {
                if c.peek() == Some(b'"') {
                    unescape(c.string().ok_or(())?, &mut title);
                    has_title = true;
                } else {
                    c.skip().ok_or(())?;
                }
            }
            b"points" => s.points = c.uint().ok_or(())?.unwrap_or(0),
            b"num_comments" => s.comments = c.uint().ok_or(())?,
            b"created_at_i" => s.time = c.uint().ok_or(())?.unwrap_or(0),
            _ => c.skip().ok_or(())?,
        }
        if c.eat(b',') {
            continue;
        }
        if c.eat(b'}') {
            break;
        }
        return Err(());
    }
    s.set_title(&mut title);
    if !has_title || s.len == 0 {
        return Ok(None);
    }
    Ok(Some(s))
}

/// The stories of the answer, in its order, into `out`; how many. Hits without a title are left out; a body cut short
/// gives the hits that ended before the cut.
pub fn front_page(b: &[u8], out: &mut [Story; N]) -> usize {
    let mut c = Cur { b, i: 0 };
    let mut n = 0;
    if !c.eat(b'{') {
        return 0;
    }
    loop {
        let Some(key) = c.string() else { return n };
        if !c.eat(b':') {
            return n;
        }
        if key == b"hits" && c.eat(b'[') {
            if c.eat(b']') {
                return n;
            }
            loop {
                match hit(&mut c) {
                    Ok(Some(s)) if n < N => {
                        out[n] = s;
                        n += 1;
                    }
                    Ok(_) => {}
                    Err(()) => return n,
                }
                if !c.eat(b',') {
                    return n;
                }
            }
        }
        if c.skip().is_none() || !c.eat(b',') {
            return n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRONT: &[u8] = include_bytes!("fixtures/front.json");

    fn parse(b: &[u8]) -> std::vec::Vec<Story> {
        let mut out = [Story::EMPTY; N];
        let n = front_page(b, &mut out);
        out[..n].to_vec()
    }

    fn titles(b: &[u8]) -> std::vec::Vec<std::string::String> {
        parse(b).iter().map(|s| s.title().into()).collect()
    }

    #[test]
    fn the_real_answer() {
        let s = parse(FRONT);
        assert_eq!(s.len(), 8);
        assert_eq!(s[0], Story::new("Amazon Ergo: A fast, cost-effective open-weights model", 780, Some(335), 1_796_147_550));
        assert_eq!(s[1].title(), "Cryptopocalypse");
        assert_eq!(s[3].title(), "Goals don't work. Rely on your values");
        assert_eq!((s[6].points, s[6].comments, s[6].time), (297, Some(486), 1_796_039_570));
        // "–" is an en dash
        assert_eq!(s[7].title(), "Micromorts - visualizing your chances of dying doing everyday activities");
    }

    #[test]
    fn key_order_and_extra_fields_dont_matter() {
        let b = br#"{"hits" : [ {"_highlightResult":{"title":{"value":"x\"}]","matchLevel":"none"}},"objectID":"1",
            "points": 5 ,"title":"B","num_comments":null,"created_at_i":7,"tags":["a",{"b":[1,2]}]},
            {"title":"C","points":1.5,"num_comments":-1,"created_at_i":1e3}, 3, "x", null,
            {"points":9}, {}, {"title":null}, {"title":"D"} ],"nbHits":3}"#;
        let s = parse(b);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], Story::new("B", 5, None, 7));
        // numbers we can't read are 0 / unknown, the story stays
        assert_eq!(s[1], Story::new("C", 0, None, 0));
        assert_eq!(s[2], Story::new("D", 0, None, 0));
        // hits after other keys, and nothing at all
        assert_eq!(titles(br#"{"a":{"hits":[{"title":"no"}]},"b":[],"hits":[{"title":"yes"}]}"#), ["yes"]);
        assert!(parse(br#"{"hits":[]}"#).is_empty());
        assert!(parse(br#"{"message":"rate limited"}"#).is_empty());
        assert!(parse(b"<html>").is_empty());
        assert!(parse(b"").is_empty());
        // more than N: the first N
        let many = std::format!("{{\"hits\":[{}]}}", std::vec![r#"{"title":"t"}"#; 12].join(","));
        assert_eq!(parse(many.as_bytes()).len(), N);
    }

    #[test]
    fn escapes_and_non_ascii() {
        let b = r#"{"hits":[{"title":"Say \"hi\" \\ back\/slash\ttab étÉ Straße naïve ‘q’ “dq” a—b 1–2 wait… 🚀 rocket 中 x y"}]}"#;
        assert_eq!(titles(b.as_bytes()), [r#"Say "hi" \ back/slash tab etE Strasse naive 'q' "dq" a-b 1-2 wait... rocket x y"#]);
        // the same as raw UTF-8, as a server may send it
        let b = "{\"hits\":[{\"title\":\"Café — “Zürich” 🚀 Łódź Œuvre №5 ½\"}]}";
        assert_eq!(titles(b.as_bytes()), ["Cafe - \"Zurich\" Lodz OEuvre 5"]);
        // broken escapes, lone surrogates and invalid UTF-8 drop out without taking their neighbours
        let b = b"{\"hits\":[{\"title\":\"a\\ud83d b\\udc00c\\u12 d\\q e\xff\xc3f \xe2\x80g\"}]}";
        assert_eq!(titles(b), ["a bc12 d ef g"]);
        // a title of nothing we can draw is no story
        assert!(parse("{\"hits\":[{\"title\":\"🚀 中文\"}]}".as_bytes()).is_empty());
    }

    #[test]
    fn folding() {
        for c in ' '..='~' {
            assert_eq!(ascii(c), c.encode_utf8(&mut [0; 4]));
        }
        for (c, a) in [('é', "e"), ('Ñ', "N"), ('ø', "o"), ('ÿ', "y"), ('ß', "ss"), ('Æ', "AE"), ('č', "c"), ('ł', "l"), ('ő', "o"), ('ž', "z"), ('Ş', "S"), ('ı', "i"), ('ĸ', "k"), ('ſ', "s"), ('×', "x"), ('÷', "/")] {
            assert_eq!(ascii(c), a, "{c}");
        }
        for c in ['\u{1F680}', '中', 'Ж', '\u{7}', '\u{200B}', '©', '°'] {
            assert_eq!(ascii(c), "", "{c:?}");
        }
        // every letter of both tables is a letter
        for cp in (0xC0u32..0x180).filter(|&c| c != 0xD7 && c != 0xF7) {
            let a = ascii(char::from_u32(cp).unwrap());
            assert!(!a.is_empty() && a.bytes().all(|b| b.is_ascii_alphabetic()), "{cp:x} {a:?}");
        }
    }

    #[test]
    fn long_titles_are_cut_at_a_word() {
        let long = "word ".repeat(40);
        let s = Story::new(&long, 0, None, 0);
        assert!(s.title().len() <= TITLE_MAX && s.title().ends_with("word..."), "{:?}", s.title());
        let b = std::format!("{{\"hits\":[{{\"title\":\"{}\"}}]}}", "x".repeat(200));
        let t = &titles(b.as_bytes())[0];
        assert_eq!(t.len(), TITLE_MAX);
        assert!(t.ends_with("x..."));
        // exactly TITLE_MAX stays whole
        let exact = "y".repeat(TITLE_MAX);
        assert_eq!(Story::new(&exact, 0, None, 0).title(), exact);
        let with_space = std::format!("{} ", exact);
        assert_eq!(Story::new(&with_space, 0, None, 0).title(), exact);
    }

    #[test]
    fn every_cut_gives_whole_hits_only() {
        let full = parse(FRONT);
        // the body arrives in 121-byte records: every cut, inside and across them
        for n in 0..FRONT.len() {
            let got = parse(&FRONT[..n]);
            assert!(got.len() <= full.len());
            assert_eq!(&got[..], &full[..got.len()], "cut at {n}");
        }
        // a cut right after a hit's `}` gives that hit
        let at = FRONT.windows(3).position(|w| w == b"\"},").unwrap() + 2;
        assert_eq!(parse(&FRONT[..at]).len(), 1);
        assert_eq!(parse(&FRONT[..at - 1]).len(), 0);
    }

    #[test]
    fn junk_never_panics() {
        let mut seed = 1u32;
        let alphabet = b"{}[]\":,\\u0123456789abcdefnulltrue \xc3\xa9\xff";
        for _ in 0..3000 {
            let mut v = std::vec::Vec::new();
            v.extend_from_slice(br#"{"hits":["#);
            for _ in 0..(seed % 200) {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                v.push(alphabet[(seed >> 16) as usize % alphabet.len()]);
            }
            let _ = parse(&v);
        }
        // deep nesting is no recursion
        let deep = std::format!("{{\"hits\":[{{\"x\":{}1{}, \"title\":\"ok\"}}]}}", "[".repeat(5000), "]".repeat(5000));
        assert_eq!(titles(deep.as_bytes()), ["ok"]);
    }
}
