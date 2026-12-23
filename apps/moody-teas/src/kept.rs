//! What the app keeps between runs: the card, the market days, a steep that is going, the tea last steeped, and
//! what the face card last said.
//!
//! `MTC6` `blend:u8` `ends:u32` `tile:u32` `picked:u8` `markets_len:u8` `clock:u8` `markets` and then the card as
//! `Card::write` gives it, or nothing. `blend` is 255 when no tea is steeping, `picked` when none was steeped yet;
//! `clock` is 12 or 24 as chosen in the app's settings on the phone, 0 before that; `markets` is the block of
//! `market.rs`, empty before the phone sent one. `MTC5` had no `clock`, `MTC4` neither `picked` nor the markets,
//! `MTC3` also a card without the status; the first version kept `MTC2` and a card without the goal.

use crate::card::{Card, WRITTEN};
use crate::market::{self, Markets};
use crate::steep::Steep;
use crate::tea::BLENDS;
use companion_rpc::clock::Hours;

const MAGIC: [u8; 4] = *b"MTC6";
const WITHOUT_CLOCK: [u8; 4] = *b"MTC5";
const WITHOUT_MARKETS: [u8; 4] = *b"MTC4";
const WITHOUT_STATUS: [u8; 4] = *b"MTC3";
const FIRST_VERSION: [u8; 4] = *b"MTC2";
const NO_BLEND: u8 = u8::MAX;
/// After the magic: the steep and the face card's mark, as every version since `MTC3` has them.
const STEEP: usize = 1 + 4 + 4;
const HEAD: usize = 4 + STEEP + 3;
pub const BLOB: usize = HEAD + market::WRITTEN + WRITTEN;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Kept {
    pub card: Option<Card>,
    pub markets: Option<Markets>,
    pub steep: Option<Steep>,
    /// The tea last steeped: the timer offers it again.
    pub picked: Option<u8>,
    /// `tile::Tile::mark` of the record on the face card, 0 before the first.
    pub tile: u32,
    /// 12 or 24 hours for the market hours, from the phone; `None` until it answered (12 hours).
    pub clock: Option<Hours>,
}

impl Kept {
    /// Fills `out` and gives the part to keep.
    pub fn save<'a>(&self, out: &'a mut [u8; BLOB]) -> &'a [u8] {
        out[..4].copy_from_slice(&MAGIC);
        out[4] = self.steep.map_or(NO_BLEND, |steep| steep.blend);
        out[5..9].copy_from_slice(&self.steep.map_or(0, |steep| steep.ends).to_le_bytes());
        out[9..13].copy_from_slice(&self.tile.to_le_bytes());
        out[13] = self.picked.unwrap_or(NO_BLEND);
        let mut block = [0; market::WRITTEN];
        let markets = self.markets.as_ref().map_or(&[][..], |markets| markets.write(&mut block));
        out[14] = markets.len() as u8;
        out[15] = self.clock.map_or(0, Hours::to_byte);
        out[HEAD..HEAD + markets.len()].copy_from_slice(markets);
        let at = HEAD + markets.len();
        let mut written = [0; WRITTEN];
        let card = self.card.as_ref().map_or(&[][..], |card| card.write(&mut written));
        out[at..at + card.len()].copy_from_slice(card);
        &out[..at + card.len()]
    }

    /// Anything it cannot read is an empty start.
    pub fn load(blob: &[u8]) -> Kept {
        Kept::read(blob).unwrap_or_default()
    }

    fn read(blob: &[u8]) -> Option<Kept> {
        let (magic, rest) = blob.split_first_chunk::<4>()?;
        if *magic == FIRST_VERSION {
            return Some(Kept { card: Card::read_without_goal(rest), ..Kept::default() });
        }
        let (head, rest) = rest.split_first_chunk::<STEEP>()?;
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let steep = (head[0] != NO_BLEND).then_some(Steep { blend: head[0], ends: number(1) });
        let kept = Kept { steep, tile: number(5), ..Kept::default() };
        match *magic {
            MAGIC | WITHOUT_CLOCK => {
                let (&[picked, length], rest) = rest.split_first_chunk::<2>()?;
                let (clock, rest) = if *magic == MAGIC { rest.split_first().map(|(&c, r)| (c, r))? } else { (0, rest) };
                let (markets, card) = rest.split_at_checked(usize::from(length))?;
                let picked = (usize::from(picked) < BLENDS.len()).then_some(picked);
                let clock = Hours::from_byte(clock);
                Some(Kept { card: Card::read_with_status(card), markets: Markets::read(markets), picked, clock, ..kept })
            }
            WITHOUT_MARKETS => Some(Kept { card: Card::read_with_status(rest), ..kept }),
            WITHOUT_STATUS => Some(Kept { card: Card::read(rest), ..kept }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::tests::{member, test};
    use crate::market::tests::sent;

    #[test]
    fn saved_and_loaded() {
        let mut blob = [0; BLOB];
        let full = Kept { card: Some(member(12, 100, &"a".repeat(48), &"b".repeat(24), true)), markets: Some(sent()), steep: Some(Steep { blend: 3, ends: 9 }), picked: Some(22), tile: 77, clock: Some(Hours::TwentyFour) };
        let plain = Kept { card: Some(test(None, None, "")), ..Kept::default() };
        let nobody = Kept { markets: Some(sent()), picked: Some(0), tile: 5, clock: Some(Hours::Twelve), ..Kept::default() };
        for kept in [full, plain, nobody, Kept::default()] {
            assert_eq!(Kept::load(kept.save(&mut blob)), kept);
        }
    }

    #[test]
    fn the_blobs_of_the_versions_before_still_load() {
        let steep = [&[3][..], &9u32.to_le_bytes(), &77u32.to_le_bytes()].concat();
        let mut block = [0; market::WRITTEN];
        let markets = sent().write(&mut block).to_vec();
        let jordan = test(Some(245), Some(100), "Jordan");
        let without_clock = [&b"MTC5"[..], &steep, &[22, markets.len() as u8], &markets, jordan.write(&mut [0; WRITTEN])].concat();
        let kept5 = Kept { card: Some(jordan), markets: Some(sent()), steep: Some(Steep { blend: 3, ends: 9 }), picked: Some(22), tile: 77, clock: None };
        assert_eq!(Kept::load(&without_clock), kept5);
        let gold = member(245, 100, "Tea Princess", "Legend", true);
        let without_markets = [&b"MTC4"[..], &steep, gold.write(&mut [0; WRITTEN])].concat();
        let kept = Kept { card: Some(gold), steep: Some(Steep { blend: 3, ends: 9 }), tile: 77, ..Kept::default() };
        assert_eq!(Kept::load(&without_markets), kept);
        let without_status = [&b"MTC3"[..], &steep, b"0420123456789AB", &245u32.to_le_bytes(), &100u32.to_le_bytes(), b"Jordan"].concat();
        assert_eq!(Kept::load(&without_status), Kept { card: Some(test(Some(245), Some(100), "Jordan")), ..kept });
        let first = [&b"MTC2"[..], b"0420123456789AB", &245u32.to_le_bytes(), b"Jordan"].concat();
        assert_eq!(Kept::load(&first), Kept { card: Some(test(Some(245), None, "Jordan")), ..Kept::default() });
    }

    #[test]
    fn nonsense_is_an_empty_start() {
        for blob in [&b""[..], b"MTC3", b"MTC5", b"MTC6", b"MTC5\xFF\0\0\0\0\0\0\0\0\xFF\x09", b"MTC6\xFF\0\0\0\0\0\0\0\0\xFF\x09\x0C", b"MTC3\xFF\0\0\0\0\0\0\0\0junk", b"MTC2042", b"XXXX\xFF\0\0\0\0\0\0\0\0"] {
            assert_eq!(Kept::load(blob).card, None, "{blob:?}");
        }
        let odd = Kept::load(b"MTC5\xFF\0\0\0\0\0\0\0\0\x63\0");
        assert_eq!(odd, Kept::default(), "a tea that is not on the list");
    }
}
