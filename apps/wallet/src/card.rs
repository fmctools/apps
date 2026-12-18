//! The cards: what a phone link stores, and the copy the watch keeps.
//!
//! On the phone each card is one value in the app's FMC Companion store, keys `card1` to `card8`, written by a
//! link: `fmc://set?app=wallet&key=card1&value=qr|Gym|0123456789`. The value is the code's format (`qr`, `code128`
//! or `pdf417`), the card's title and the code's contents, split at the first two `|`. A value without a known
//! format, like `delete`, leaves that place empty.

use crate::symbol::Kind;

pub const CARDS: usize = 8;
pub const TITLE: usize = 24;
pub const DATA: usize = 400;
/// The copy on the watch: "W1", a count, then per card its format, title and data with their lengths.
pub const BLOB: usize = 3 + CARDS * (1 + 1 + TITLE + 2 + DATA);

const KEYS: [&str; CARDS] = ["card1", "card2", "card3", "card4", "card5", "card6", "card7", "card8"];

pub fn key(i: usize) -> &'static str {
    KEYS[i]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub kind: Kind,
    title: [u8; TITLE],
    title_len: u8,
    data: [u8; DATA],
    data_len: u16,
}

impl Card {
    pub fn new(kind: Kind, title: &[u8], data: &[u8]) -> Option<Card> {
        if data.is_empty() || data.len() > DATA {
            return None;
        }
        let title = cut(title, TITLE);
        let mut c = Card { kind, title: [0; TITLE], title_len: title.len() as u8, data: [0; DATA], data_len: 0 };
        c.title[..title.len()].copy_from_slice(title);
        c.data[..data.len()].copy_from_slice(data);
        c.data_len = data.len() as u16;
        Some(c)
    }

    /// A link's value, or `None` for an empty place.
    pub fn parse(value: &[u8]) -> Option<Card> {
        let mut parts = value.splitn(3, |&b| b == b'|');
        let kind = match parts.next()? {
            b"qr" | b"QR" => Kind::Qr,
            b"code128" | b"128" => Kind::Code128,
            b"pdf417" | b"pdf" => Kind::Pdf417,
            _ => return None,
        };
        let title = parts.next()?;
        Card::new(kind, trim(title), parts.next()?)
    }

    pub fn title(&self) -> &str {
        core::str::from_utf8(&self.title[..usize::from(self.title_len)]).unwrap_or("")
    }

    pub fn data(&self) -> &[u8] {
        &self.data[..usize::from(self.data_len)]
    }
}

fn trim(b: &[u8]) -> &[u8] {
    let start = b.iter().position(|&c| c != b' ').unwrap_or(b.len());
    let end = b.iter().rposition(|&c| c != b' ').map_or(start, |e| e + 1);
    &b[start..end]
}

/// At most `n` bytes of UTF-8, cut at a character boundary.
fn cut(b: &[u8], n: usize) -> &[u8] {
    let s = match core::str::from_utf8(b) {
        Ok(s) => s,
        Err(e) => core::str::from_utf8(&b[..e.valid_up_to()]).unwrap_or(""),
    };
    let mut end = s.len().min(n);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &b[..end]
}

/// The cards in key order, empty places left out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Wallet {
    cards: [Option<Card>; CARDS],
}

impl Wallet {
    pub const fn new() -> Wallet {
        Wallet { cards: [None; CARDS] }
    }

    /// Empty, in place.
    pub fn clear(&mut self) {
        self.cards.fill(None);
    }

    pub fn set(&mut self, place: usize, card: Option<Card>) {
        self.cards[place] = card;
    }

    pub fn len(&self) -> usize {
        self.cards.iter().flatten().count()
    }

    pub fn get(&self, i: usize) -> Option<&Card> {
        self.cards.iter().flatten().nth(i)
    }

    pub fn save<'a>(&self, out: &'a mut [u8; BLOB]) -> &'a [u8] {
        out[..2].copy_from_slice(b"W1");
        out[2] = self.len() as u8;
        let mut n = 3;
        for c in self.cards.iter().flatten() {
            let (t, d) = (c.title(), c.data());
            out[n] = c.kind as u8;
            out[n + 1] = t.len() as u8;
            out[n + 2..n + 2 + t.len()].copy_from_slice(t.as_bytes());
            n += 2 + t.len();
            out[n..n + 2].copy_from_slice(&(d.len() as u16).to_le_bytes());
            out[n + 2..n + 2 + d.len()].copy_from_slice(d);
            n += 2 + d.len();
        }
        &out[..n]
    }

    /// The saved copy, read in place (a wallet is 3.4 KiB: too big to move around the app's stack); anything
    /// unreadable is an empty wallet.
    pub fn load(&mut self, b: &[u8]) {
        if self.read(b).is_none() {
            self.clear();
        }
    }

    fn read(&mut self, b: &[u8]) -> Option<()> {
        self.clear();
        let w = self;
        if b.get(..2)? != b"W1" {
            return None;
        }
        let count = usize::from(*b.get(2)?);
        let mut n = 3;
        for place in w.cards.iter_mut().take(count) {
            let kind = match *b.get(n)? {
                0 => Kind::Qr,
                1 => Kind::Code128,
                2 => Kind::Pdf417,
                _ => return None,
            };
            let t = usize::from(*b.get(n + 1)?);
            let title = b.get(n + 2..n + 2 + t)?;
            n += 2 + t;
            let d = usize::from(u16::from_le_bytes([*b.get(n)?, *b.get(n + 1)?]));
            let data = b.get(n + 2..n + 2 + d)?;
            n += 2 + d;
            *place = Some(Card::new(kind, title, data)?);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_values() {
        let c = Card::parse(b"qr| Gym |0123456789").unwrap();
        assert_eq!((c.kind, c.title(), c.data()), (Kind::Qr, "Gym", &b"0123456789"[..]));
        let c = Card::parse(b"pdf417|Flight|M1DOE/JANE|E ABC123").unwrap();
        assert_eq!(c.data(), b"M1DOE/JANE|E ABC123");
        assert_eq!(Card::parse(b"code128||29999012345678").unwrap().title(), "");
        assert!(Card::parse(b"delete").is_none());
        assert!(Card::parse(b"qr|Empty|").is_none());
        assert!(Card::parse(b"ean13|Shop|123").is_none());
    }

    #[test]
    fn long_titles_cut_at_a_character() {
        let c = Card::parse("qr|\u{410}\u{411}\u{412}\u{413}\u{414}\u{415}\u{416}\u{417}\u{418}\u{419}\u{41a}\u{41b}\u{41c}|1".as_bytes()).unwrap();
        assert_eq!(c.title().chars().count(), 12);
    }

    #[test]
    fn saved_and_loaded() {
        let mut w = Wallet::new();
        w.set(1, Card::parse(b"qr|Gym|0123456789"));
        w.set(4, Card::new(Kind::Pdf417, b"Flight", &[b'X'; DATA]));
        let mut buf = [0; BLOB];
        let saved = w.save(&mut buf).to_vec();
        let mut back = Wallet::new();
        back.load(&saved);
        assert_eq!(back.len(), 2);
        assert_eq!(back.get(0).unwrap().title(), "Gym");
        assert_eq!(back.get(1).unwrap().data().len(), DATA);
        back.load(b"junk");
        assert_eq!(back.len(), 0);
        back.load(&saved[..saved.len() - 1]);
        assert_eq!(back.len(), 0);
    }

    const _: () = assert!(BLOB <= 4096, "a full wallet fits the watch's store");
}
