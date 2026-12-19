//! The member card: the code, the first name, the leaves, how they are kept and how the phone sends them.
//!
//! The Moody Teas app on the phone talks to this app directly. Every message starts with `MT1`:
//!
//! | From | Message | |
//! |---|---|---|
//! | watch | `?` `has_card:u8` | the app opened, or the card left |
//! | phone | `C` `code[15]` `leaves:u32` `name` | the card of whoever is signed in |
//! | phone | `X` `code[15]` | they signed out |
//! | watch | `K` | this card is here |
//! | watch | `N` | another card is here; it has to leave first |
//!
//! Numbers are little-endian; `leaves` is all ones when the phone doesn't know it. `name` is the rest, UTF-8.

const PREFIX: &[u8] = b"042";
pub const CODE: usize = 15;
const LETTERS: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const NAME: usize = 48;

const MAGIC: [u8; 4] = *b"MTC2";
const FIXED: usize = CODE + 4;
pub const BLOB: usize = 4 + FIXED + NAME;
const UNKNOWN: u32 = u32::MAX;
pub const MOST: u32 = 9_999_999;

const HERE: &[u8] = b"MT1K";
const OTHER: &[u8] = b"MT1N";
const EMPTY: &[u8] = b"MT1?\0";
const FULL: &[u8] = b"MT1?\x01";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Name {
    buf: [u8; NAME],
    len: usize,
}

impl Name {
    pub fn new(text: &[u8]) -> Option<Name> {
        let mut buf = [0; NAME];
        buf.get_mut(..text.len())?.copy_from_slice(text);
        let good = !core::str::from_utf8(text).ok()?.chars().any(char::is_control);
        good.then_some(Name { buf, len: text.len() })
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub code: [u8; CODE],
    pub leaves: Option<u32>,
    pub name: Name,
}

impl Card {
    fn read(bytes: &[u8]) -> Option<Card> {
        let (code, rest) = bytes.split_first_chunk::<CODE>()?;
        let (leaves, name) = rest.split_first_chunk::<4>()?;
        let leaves = u32::from_le_bytes(*leaves);
        let good = code.starts_with(PREFIX) && code.iter().all(|b| LETTERS.contains(b));
        if !good || (leaves > MOST && leaves != UNKNOWN) {
            return None;
        }
        Some(Card { code: *code, leaves: (leaves != UNKNOWN).then_some(leaves), name: Name::new(name)? })
    }
}

/// Said when the app opens, so a phone that listens answers right away.
pub fn hello(card: Option<&Card>) -> &'static [u8] {
    if card.is_some() { FULL } else { EMPTY }
}

/// One message from the phone: changes `card` and gives the answer to send back.
pub fn take(card: &mut Option<Card>, m: &[u8]) -> Option<&'static [u8]> {
    let (kind, body) = m.strip_prefix(b"MT1")?.split_first()?;
    match kind {
        b'C' => {
            let mut sent = Card::read(body)?;
            if let Some(here) = card {
                if here.code != sent.code {
                    return Some(OTHER);
                }
                sent.leaves = sent.leaves.or(here.leaves);
            }
            *card = Some(sent);
            Some(HERE)
        }
        b'X' => {
            let code: &[u8; CODE] = body.try_into().ok()?;
            if card.is_some_and(|here| here.code != *code) {
                return Some(OTHER);
            }
            *card = None;
            Some(EMPTY)
        }
        _ => None,
    }
}

/// Fills `out` and gives the part to keep.
pub fn save<'a>(card: Option<&Card>, out: &'a mut [u8; BLOB]) -> &'a [u8] {
    out[..4].copy_from_slice(&MAGIC);
    let Some(card) = card else { return &out[..4] };
    out[4..4 + CODE].copy_from_slice(&card.code);
    out[4 + CODE..4 + FIXED].copy_from_slice(&card.leaves.unwrap_or(UNKNOWN).to_le_bytes());
    out[4 + FIXED..].copy_from_slice(&card.name.buf);
    &out[..4 + FIXED + card.name.len]
}

pub fn load(blob: &[u8]) -> Option<Card> {
    Card::read(blob.strip_prefix(&MAGIC)?)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const TEST: &[u8; CODE] = b"0420123456789AB";
    const ELSE: &[u8; CODE] = b"042BBBBBBBBBBBB";

    fn message(code: &[u8; CODE], leaves: u32, name: &str) -> Vec<u8> {
        [b"MT1C", &code[..], &leaves.to_le_bytes(), name.as_bytes()].concat()
    }

    fn away(code: &[u8; CODE]) -> Vec<u8> {
        [b"MT1X", &code[..]].concat()
    }

    fn test(leaves: Option<u32>, name: &str) -> Card {
        Card { code: *TEST, leaves, name: Name::new(name.as_bytes()).unwrap() }
    }

    #[test]
    fn follows_who_is_signed_in() {
        let mut card = None;
        assert_eq!(take(&mut card, &message(TEST, 245, "Jordan")), Some(HERE));
        assert_eq!(card, Some(test(Some(245), "Jordan")));
        assert_eq!(take(&mut card, &message(TEST, UNKNOWN, "José")), Some(HERE));
        assert_eq!(card, Some(test(Some(245), "José")), "the last count stays");
        assert_eq!(take(&mut card, &message(ELSE, 9, "")), Some(OTHER));
        assert_eq!(take(&mut card, &away(ELSE)), Some(OTHER));
        assert_eq!(card, Some(test(Some(245), "José")));
        assert_eq!(take(&mut card, &away(TEST)), Some(EMPTY));
        assert_eq!(card, None);
        assert_eq!(take(&mut card, &message(ELSE, 9, "")), Some(HERE));
    }

    #[test]
    fn refuses_anything_else() {
        let bad = [
            message(b"0430123456789AB", 1, ""),
            message(b"042012345678 AB", 1, ""),
            message(TEST, MOST + 1, ""),
            message(TEST, 1, "a\nb"),
            message(TEST, 1, &"a".repeat(NAME + 1)),
            [&message(TEST, 1, "")[..], &[0xFF]].concat(),
            message(TEST, 1, "")[..22].to_vec(),
            [&away(TEST)[..], b"0"].concat(),
            b"MT1L".to_vec(),
            b"R1A".to_vec(),
            vec![],
        ];
        for m in bad {
            let mut card = None;
            assert_eq!((take(&mut card, &m), card), (None, None), "{m:?}");
        }
    }

    #[test]
    fn saved_and_loaded() {
        let mut blob = [0; BLOB];
        for card in [test(None, ""), test(Some(12), &"a".repeat(NAME))] {
            assert_eq!(load(save(Some(&card), &mut blob)), Some(card));
        }
        assert_eq!(load(save(None, &mut blob)), None);
        assert_eq!(load(b"MTC2042"), None);
    }
}
