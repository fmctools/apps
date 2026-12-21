//! The member card: the code, the first name, the leaves, how they are kept and how the phone sends them.
//!
//! The Moody Teas app on the phone talks to this app directly. Every message starts with `MT1`:
//!
//! | From | Message | |
//! |---|---|---|
//! | watch | `?` `has_card:u8` | the app opened, or the card left |
//! | phone | `E` `code[15]` `leaves:u32` `goal:u32` `gold:u8` `status_len:u8` `status` `name` | the card of whoever is signed in |
//! | phone | `D` `code[15]` `leaves:u32` `goal:u32` `name` | the same without the status, for a watch app that does not know `E` |
//! | phone | `C` `code[15]` `leaves:u32` `name` | the same from a phone app that does not send the goal yet |
//! | phone | `G` `markets_len:u8` `markets` and then all of `E` after its letter | the card with the market days (`market.rs`) |
//! | phone | `M` `markets` | the market days alone, when nobody is signed in |
//! | phone | `X` `code[15]` | they signed out |
//! | watch | `K` | this card is here |
//! | watch | `N` | another card is here; the watch asks whether the sent one takes its place |
//! | watch | `M` | the market days are here |
//!
//! Numbers are little-endian; `leaves` is all ones when the phone doesn't know it. `goal` is how many leaves one free
//! drink takes, 0 when the phone doesn't know it. `gold` is 1 for a gold card. `status` is the member's tier in the
//! rewards program, at most 24 bytes. `name` is the rest, UTF-8: the first name, or the title a gold member picked.
//!
//! A card for another member than the one on the watch is never taken by itself: anyone in range can send one. The
//! watch asks ([`Offer`]) and takes it on a touch of "Switch"; it then says `?` `1`, and the phone sends the card
//! once more and gets its `K`.
//!
//! The phone also leaves its last `G`, `E` or `X` on the watch as the app's start message (the stub's `PUSH`), so the card
//! is current when the app opens without the phone near.

use crate::market::Markets;

const PREFIX: &[u8] = b"042";
pub const CODE: usize = 15;
const LETTERS: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const NAME: usize = 48;
const STATUS: usize = 24;

/// The longest a card is when it is written out.
pub const WRITTEN: usize = CODE + 8 + 2 + STATUS + NAME;
const UNKNOWN: u32 = u32::MAX;
pub const MOST: u32 = 9_999_999;

const HERE: &[u8] = b"MT1K";
const OTHER: &[u8] = b"MT1N";
const MARKETS: &[u8] = b"MT1M";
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
    /// How many leaves one free drink takes.
    pub goal: Option<u32>,
    pub name: Name,
    /// A gold card: the card is drawn in gold.
    pub gold: bool,
    /// The member's tier in the rewards program; empty when the phone has not said.
    pub status: Name,
}

impl Card {
    /// `code[15]` `leaves:u32` `name`: what a phone app without the goal sends, and what the first version kept.
    pub fn read_without_goal(bytes: &[u8]) -> Option<Card> {
        let (code, rest) = bytes.split_first_chunk::<CODE>()?;
        let (leaves, name) = rest.split_first_chunk::<4>()?;
        let leaves = u32::from_le_bytes(*leaves);
        let good = code.starts_with(PREFIX) && code.iter().all(|b| LETTERS.contains(b));
        if !good || (leaves > MOST && leaves != UNKNOWN) {
            return None;
        }
        Some(Card { code: *code, leaves: (leaves != UNKNOWN).then_some(leaves), goal: None, name: Name::new(name)?, gold: false, status: Name::new(b"")? })
    }

    /// `code[15]` `leaves:u32` `goal:u32` `name`.
    pub fn read(bytes: &[u8]) -> Option<Card> {
        let (head, rest) = bytes.split_at_checked(CODE + 4)?;
        let (goal, name) = rest.split_first_chunk::<4>()?;
        let goal = u32::from_le_bytes(*goal);
        let mut card = Card::read_without_goal(head)?;
        card.name = Name::new(name)?;
        card.goal = (1..=MOST).contains(&goal).then_some(goal);
        (goal <= MOST).then_some(card)
    }

    /// `code[15]` `leaves:u32` `goal:u32` `gold:u8` `status_len:u8` `status` `name`.
    pub fn read_with_status(bytes: &[u8]) -> Option<Card> {
        let (head, rest) = bytes.split_at_checked(CODE + 8)?;
        let (&[gold, length], rest) = rest.split_first_chunk::<2>()?;
        let (status, name) = rest.split_at_checked(usize::from(length))?;
        if gold > 1 || status.len() > STATUS {
            return None;
        }
        let mut card = Card::read(head)?;
        card.name = Name::new(name)?;
        card.gold = gold == 1;
        card.status = Name::new(status)?;
        Some(card)
    }

    /// The bytes `read_with_status` takes; gives the part of `out` it filled.
    pub fn write<'a>(&self, out: &'a mut [u8; WRITTEN]) -> &'a [u8] {
        out[..CODE].copy_from_slice(&self.code);
        out[CODE..CODE + 4].copy_from_slice(&self.leaves.unwrap_or(UNKNOWN).to_le_bytes());
        out[CODE + 4..CODE + 8].copy_from_slice(&self.goal.unwrap_or(0).to_le_bytes());
        let status = self.status.as_str().as_bytes();
        let name = self.name.as_str().as_bytes();
        out[CODE + 8] = u8::from(self.gold);
        out[CODE + 9] = status.len() as u8;
        let at = CODE + 10;
        out[at..at + status.len()].copy_from_slice(status);
        out[at + status.len()..at + status.len() + name.len()].copy_from_slice(name);
        &out[..at + status.len() + name.len()]
    }

    /// Leaves still to earn for the next free drink.
    pub fn leaves_to_go(&self) -> Option<u32> {
        let (leaves, goal) = (self.leaves?, self.goal?);
        Some(goal - leaves % goal)
    }

    /// Free drinks that are ready with nothing on the way to the next: the leaves are a whole number of drinks. The
    /// card says so then, where "100 to a free drink" would read as none.
    pub fn ready(&self) -> Option<u32> {
        let (leaves, goal) = (self.leaves?, self.goal?);
        (leaves > 0 && leaves % goal == 0).then_some(leaves / goal)
    }

    /// Free drinks the leaves already cover.
    pub fn drinks(&self) -> u32 {
        match (self.leaves, self.goal) {
            (Some(leaves), Some(goal)) => leaves / goal,
            _ => 0,
        }
    }
}

/// Another member's card that the phone sent while a card is here. It waits for a touch on the watch.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Offer {
    /// The card that waits.
    pub card: Option<Card>,
    /// The code of a card that was turned down since the app opened: it is not asked about again.
    kept_out: Option<[u8; CODE]>,
}

impl Offer {
    /// "Switch": the card that waited is the card now. True when there was one.
    pub fn switch(&mut self, card: &mut Option<Card>) -> bool {
        let Some(offered) = self.card.take() else { return false };
        *card = Some(offered);
        true
    }

    /// "Keep": the card here stays, and the one that waited is not asked about again.
    pub fn keep(&mut self) {
        self.kept_out = self.card.take().map(|card| card.code).or(self.kept_out);
    }

    fn wait(&mut self, sent: Card) {
        if self.kept_out != Some(sent.code) {
            self.card = Some(sent);
        }
    }
}

/// Said when the app opens, so a phone that listens answers right away.
pub fn hello(card: Option<&Card>) -> &'static [u8] {
    if card.is_some() { FULL } else { EMPTY }
}

/// One message from the phone: changes `card`, `markets` and what `offer` waits with, and gives the answer to send
/// back.
pub fn take(card: &mut Option<Card>, markets: &mut Option<Markets>, offer: &mut Offer, m: &[u8]) -> Option<&'static [u8]> {
    let (kind, body) = m.strip_prefix(b"MT1")?.split_first()?;
    match kind {
        b'M' => {
            *markets = Some(Markets::read(body)?);
            Some(MARKETS)
        }
        b'G' => {
            let (&length, rest) = body.split_first()?;
            let (block, member) = rest.split_at_checked(usize::from(length))?;
            let read = Markets::read(block)?;
            // the market days are everybody's: they stay even when the card is another member's
            let answer = member_card(card, offer, b'E', member)?;
            *markets = Some(read);
            Some(answer)
        }
        b'C' | b'D' | b'E' => member_card(card, offer, *kind, body),
        b'X' => {
            let code: &[u8; CODE] = body.try_into().ok()?;
            // whoever waited signed out again
            if offer.card.is_some_and(|waiting| waiting.code == *code) {
                offer.card = None;
            }
            if card.is_some_and(|here| here.code != *code) {
                return Some(OTHER);
            }
            *card = None;
            Some(EMPTY)
        }
        _ => None,
    }
}

/// The card in a `C`, `D` or `E` message.
fn member_card(card: &mut Option<Card>, offer: &mut Offer, kind: u8, body: &[u8]) -> Option<&'static [u8]> {
    let mut sent = match kind {
        b'E' => Card::read_with_status(body)?,
        b'D' => Card::read(body)?,
        _ => Card::read_without_goal(body)?,
    };
    if let Some(here) = card {
        if here.code != sent.code {
            offer.wait(sent);
            return Some(OTHER);
        }
        // the member of the card here is signed in again: nobody waits
        offer.card = None;
        sent.leaves = sent.leaves.or(here.leaves);
        sent.goal = sent.goal.or(here.goal);
        // a phone app that does not send the status keeps the last one
        if kind != b'E' {
            (sent.gold, sent.status) = (here.gold, here.status);
        }
    }
    *card = Some(sent);
    Some(HERE)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    use crate::market::tests::sent;

    pub const TEST: &[u8; CODE] = b"0420123456789AB";
    const ELSE: &[u8; CODE] = b"042BBBBBBBBBBBB";

    fn message(code: &[u8; CODE], leaves: u32, name: &str) -> Vec<u8> {
        [b"MT1C", &code[..], &leaves.to_le_bytes(), name.as_bytes()].concat()
    }

    fn with_goal(code: &[u8; CODE], leaves: u32, goal: u32, name: &str) -> Vec<u8> {
        [b"MT1D", &code[..], &leaves.to_le_bytes(), &goal.to_le_bytes(), name.as_bytes()].concat()
    }

    /// A message about the card alone: the market days stay as they are.
    fn take(card: &mut Option<Card>, m: &[u8]) -> Option<&'static [u8]> {
        let mut markets = None;
        let answer = super::take(card, &mut markets, &mut Offer::default(), m);
        assert_eq!(markets, None);
        answer
    }

    #[test]
    fn another_members_card_waits_for_a_touch_on_the_watch() {
        let jordan = member(245, 100, "Jordan", "Expert", false);
        let sam = Card { code: *ELSE, ..member(7, 100, "Sam", "Legend", true) };
        let (mut card, mut markets, mut offer) = (Some(jordan), None, Offer::default());
        let mut say = |card: &mut Option<Card>, offer: &mut Offer, m: &[u8]| super::take(card, &mut markets, offer, m);
        // sent, it changes nothing but waits
        assert_eq!(say(&mut card, &mut offer, &with_status(&sam)), Some(OTHER));
        assert_eq!((card, offer.card), (Some(jordan), Some(sam)));
        // "Switch" makes it the card, with everything it came with and nothing of the card before
        assert!(offer.switch(&mut card));
        assert_eq!((card, offer.card), (Some(sam), None));
        assert!(!offer.switch(&mut card), "nothing waits any more");
        assert_eq!(say(&mut card, &mut offer, &with_status(&sam)), Some(HERE), "the phone sends it once more and hears it is here");
        // "Keep": the card stays, and the same card sent again in this run does not wait again
        assert_eq!(say(&mut card, &mut offer, &with_status(&jordan)), Some(OTHER));
        offer.keep();
        assert_eq!((card, offer.card), (Some(sam), None));
        assert_eq!(say(&mut card, &mut offer, &with_status(&jordan)), Some(OTHER));
        assert_eq!(offer.card, None, "turned down once, not asked about again");
        // a third member's card does wait, and leaves when that member signs out or the card's own member is back
        let third = Card { code: *b"042CCCCCCCCCCCC", ..jordan };
        assert_eq!(say(&mut card, &mut offer, &with_status(&third)), Some(OTHER));
        assert_eq!(say(&mut card, &mut offer, &away(&third.code)), Some(OTHER));
        assert_eq!((card, offer.card), (Some(sam), None));
        assert_eq!(say(&mut card, &mut offer, &with_status(&third)), Some(OTHER));
        assert_eq!(say(&mut card, &mut offer, &with_status(&sam)), Some(HERE));
        assert_eq!(offer.card, None);
        // a card that is no card never waits
        assert_eq!(say(&mut card, &mut offer, &message(b"0430123456789AB", 1, "")), None);
        assert_eq!(offer.card, None);
        // with no card here there is nothing to ask
        let (mut card, mut offer) = (None, Offer::default());
        assert_eq!(say(&mut card, &mut offer, &with_status(&sam)), Some(HERE));
        assert_eq!((card, offer.card), (Some(sam), None));
    }

    fn away(code: &[u8; CODE]) -> Vec<u8> {
        [b"MT1X", &code[..]].concat()
    }

    pub fn test(leaves: Option<u32>, goal: Option<u32>, name: &str) -> Card {
        Card { code: *TEST, leaves, goal, name: Name::new(name.as_bytes()).unwrap(), gold: false, status: Name::new(b"").unwrap() }
    }

    /// A member with a tier, and a gold card or not.
    pub fn member(leaves: u32, goal: u32, name: &str, status: &str, gold: bool) -> Card {
        Card { gold, status: Name::new(status.as_bytes()).unwrap(), ..test(Some(leaves), Some(goal), name) }
    }

    fn with_status(card: &Card) -> Vec<u8> {
        [b"MT1E", card.write(&mut [0; WRITTEN])].concat()
    }

    #[test]
    fn the_status_and_the_gold_card_come_with_the_newest_message_and_stay() {
        let mut card = None;
        let princess = member(245, 100, "Tea Princess", "Legend", true);
        assert_eq!(take(&mut card, &with_status(&princess)), Some(HERE));
        assert_eq!(card, Some(princess));
        assert_eq!(take(&mut card, &with_goal(TEST, 250, 100, "Jordan")), Some(HERE));
        assert_eq!(card, Some(member(250, 100, "Jordan", "Legend", true)), "an older phone app keeps the status");
        let plain = member(250, 100, "Jordan", "Expert", false);
        assert_eq!(take(&mut card, &with_status(&plain)), Some(HERE));
        assert_eq!(card, Some(plain));
        let long = [&with_status(&member(1, 100, "", "", false))[..CODE + 4 + 8], &[0, 25], &[b'a'; 25][..]].concat();
        let odd = [&with_status(&member(1, 100, "", "", false))[..CODE + 4 + 8], &[2, 0]].concat();
        for bad in [long, odd, with_status(&plain)[..CODE + 4 + 9].to_vec()] {
            assert_eq!(take(&mut None, &bad), None, "{bad:?}");
        }
    }

    #[test]
    fn follows_who_is_signed_in() {
        let mut card = None;
        assert_eq!(take(&mut card, &message(TEST, 245, "Jordan")), Some(HERE));
        assert_eq!(card, Some(test(Some(245), None, "Jordan")));
        assert_eq!(take(&mut card, &message(TEST, UNKNOWN, "José")), Some(HERE));
        assert_eq!(card, Some(test(Some(245), None, "José")), "the last count stays");
        assert_eq!(take(&mut card, &message(ELSE, 9, "")), Some(OTHER));
        assert_eq!(take(&mut card, &away(ELSE)), Some(OTHER));
        assert_eq!(card, Some(test(Some(245), None, "José")));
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
    fn the_goal_comes_with_the_newer_message_and_stays() {
        let mut card = None;
        assert_eq!(take(&mut card, &with_goal(TEST, 245, 100, "Jordan")), Some(HERE));
        assert_eq!(card, Some(test(Some(245), Some(100), "Jordan")));
        assert_eq!(take(&mut card, &message(TEST, 250, "Jordan")), Some(HERE));
        assert_eq!(card, Some(test(Some(250), Some(100), "Jordan")), "a phone without the goal keeps the last one");
        assert_eq!(take(&mut card, &with_goal(TEST, UNKNOWN, 0, "Jordan")), Some(HERE));
        assert_eq!(card, Some(test(Some(250), Some(100), "Jordan")));
        assert_eq!(take(&mut card, &with_goal(ELSE, 1, 100, "")), Some(OTHER));
        for bad in [with_goal(TEST, 1, MOST + 1, ""), with_goal(TEST, 1, 100, "")[..26].to_vec()] {
            assert_eq!(take(&mut None, &bad), None, "{bad:?}");
        }
    }

    #[test]
    fn leaves_still_to_go_and_drinks_ready() {
        let facts = |leaves, goal| (test(leaves, goal, "").leaves_to_go(), test(leaves, goal, "").drinks());
        assert_eq!(facts(Some(0), Some(100)), (Some(100), 0));
        assert_eq!(facts(Some(45), Some(100)), (Some(55), 0));
        assert_eq!(facts(Some(100), Some(100)), (Some(100), 1));
        assert_eq!(facts(Some(245), Some(100)), (Some(55), 2));
        assert_eq!(facts(Some(245), None), (None, 0));
        assert_eq!(facts(None, Some(100)), (None, 0));
        let ready = |leaves, goal| test(leaves, goal, "").ready();
        assert_eq!((ready(Some(100), Some(100)), ready(Some(300), Some(100))), (Some(1), Some(3)));
        assert_eq!((ready(Some(0), Some(100)), ready(Some(245), Some(100)), ready(Some(100), None), ready(None, Some(100))), (None, None, None, None));
    }

    #[test]
    fn written_and_read() {
        let mut out = [0; WRITTEN];
        for card in [test(None, None, ""), test(Some(12), Some(100), &"a".repeat(NAME)), member(245, 100, &"a".repeat(NAME), &"b".repeat(STATUS), true)] {
            assert_eq!(Card::read_with_status(card.write(&mut out)), Some(card));
        }
    }

    #[test]
    fn the_market_days_come_alone_or_with_the_card() {
        let mut block = [0; crate::market::WRITTEN];
        let block = sent().write(&mut block).to_vec();
        let princess = member(245, 100, "Tea Princess", "Legend", true);
        let both = [b"MT1G", &[block.len() as u8][..], &block, princess.write(&mut [0; WRITTEN])].concat();
        assert!(both.len() <= 128, "{}", both.len());
        let (mut card, mut markets) = (None, None);
        assert_eq!(super::take(&mut card, &mut markets, &mut Offer::default(), &both), Some(HERE));
        assert_eq!((card, markets), (Some(princess), Some(sent())));
        // alone, and to a watch with nobody on it
        let (mut card, mut markets) = (None, None);
        assert_eq!(super::take(&mut card, &mut markets, &mut Offer::default(), &[b"MT1M", &block[..]].concat()), Some(MARKETS));
        assert_eq!((card, markets), (None, Some(sent())));
        // another member's card stays, the market days are taken
        let mut card = Some(Card { code: *ELSE, ..princess });
        let mut markets = None;
        assert_eq!(super::take(&mut card, &mut markets, &mut Offer::default(), &both), Some(OTHER));
        assert_eq!((card.map(|card| card.code), markets), (Some(*ELSE), Some(sent())));
        // a bad half spoils the whole
        let short = &both[..both.len() - princess.name.as_str().len() - 20];
        let odd = [b"MT1G", &[block.len() as u8 + 1][..], &block, princess.write(&mut [0; WRITTEN])].concat();
        for bad in [short.to_vec(), odd, b"MT1G".to_vec(), b"MT1M".to_vec(), [b"MT1M", &block[..3]].concat()] {
            let (mut card, mut markets) = (None, None);
            assert_eq!((super::take(&mut card, &mut markets, &mut Offer::default(), &bad), card, markets), (None, None, None), "{bad:?}");
        }
    }
}
