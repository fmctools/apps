//! The list comes from the phone: key `items` in the app's storage in FMC Companion, one thing per line. The watch
//! asks when it opens and keeps the last list it got, so it works without the phone. No value on the phone (never set,
//! or emptied in FMC Companion) means the built-in list.

use crate::model::DEFAULTS;
use companion_rpc::clock::{self, Hours};
use companion_rpc::{Call, Got, Msg, OK, storage_get, storage_length};

/// The phone storage key that holds the list.
pub const KEY: &str = "items";
/// At most this many things; more lines are left out.
pub const MAX_ITEMS: usize = 10;
/// Bytes per thing, cut at a character boundary.
pub const ITEM_MAX: usize = 28;
/// The longest list value the watch takes from the phone.
pub const VALUE_MAX: usize = MAX_ITEMS * (ITEM_MAX + 2);
/// Chunk size of `storage.get` records after the length.
const CHUNK: usize = 121;
/// The longest wait between two tries while the phone does not answer.
const LONGEST_MS: u32 = 60_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Items {
    text: [[u8; ITEM_MAX]; MAX_ITEMS],
    len: [u8; MAX_ITEMS],
    n: usize,
}

fn cut(b: &[u8], max: usize) -> &[u8] {
    if b.len() <= max {
        return b;
    }
    let mut end = max;
    while end > 0 && (b[end] & 0xC0) == 0x80 {
        end -= 1;
    }
    &b[..end]
}

impl Items {
    pub const fn empty() -> Items {
        Items { text: [[0; ITEM_MAX]; MAX_ITEMS], len: [0; MAX_ITEMS], n: 0 }
    }

    pub fn push(&mut self, item: &[u8]) {
        let item = cut(item.trim_ascii(), ITEM_MAX);
        if item.is_empty() || self.n == MAX_ITEMS || core::str::from_utf8(item).is_err() {
            return;
        }
        self.text[self.n][..item.len()].copy_from_slice(item);
        self.len[self.n] = item.len() as u8;
        self.n += 1;
    }

    pub fn of(list: &[&str]) -> Items {
        let mut items = Items::empty();
        for s in list {
            items.push(s.as_bytes());
        }
        items
    }

    /// One thing per line; blank lines are skipped.
    pub fn parse(value: &[u8]) -> Items {
        let mut items = Items::empty();
        for line in value.split(|&b| b == b'\n') {
            items.push(line);
        }
        items
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn get(&self, i: usize) -> &str {
        if i >= self.n {
            return "";
        }
        core::str::from_utf8(&self.text[i][..self.len[i] as usize]).unwrap_or("")
    }

    pub fn find(&self, s: &str) -> Option<usize> {
        (0..self.n).find(|&i| self.get(i) == s)
    }

    /// `n ‖ (len ‖ text)*` into `out`; the bytes written.
    pub fn encode(&self, out: &mut [u8]) -> usize {
        let mut at = 0;
        out[at] = self.n as u8;
        at += 1;
        for i in 0..self.n {
            let t = self.get(i).as_bytes();
            out[at] = t.len() as u8;
            out[at + 1..at + 1 + t.len()].copy_from_slice(t);
            at += 1 + t.len();
        }
        at
    }

    /// The other way; `None` for anything that does not parse.
    pub fn decode(b: &mut &[u8]) -> Option<Items> {
        let (&n, mut rest) = b.split_first()?;
        if n as usize > MAX_ITEMS {
            return None;
        }
        let mut items = Items::empty();
        for _ in 0..n {
            let (&len, r) = rest.split_first()?;
            if len as usize > ITEM_MAX || r.len() < len as usize {
                return None;
            }
            items.push(&r[..len as usize]);
            rest = &r[len as usize..];
        }
        if items.n != n as usize {
            return None;
        }
        *b = rest;
        Some(items)
    }

    /// The most bytes `encode` writes.
    pub const ENCODED_MAX: usize = 1 + MAX_ITEMS * (1 + ITEM_MAX);
}

/// Asks the phone for the list and the clock choice, and puts the answers together.
pub struct Fetch {
    call: Call,
    clock: clock::Fetch,
    ids: u8,
    value: [u8; VALUE_MAX],
    want: usize,
    too_long: bool,
}

impl Fetch {
    pub const fn new() -> Fetch {
        Fetch { call: Call::new(LONGEST_MS), clock: clock::Fetch::new(), ids: 0, value: [0; VALUE_MAX], want: 0, too_long: false }
    }

    /// Ask now (start, `RESUME`).
    pub fn start(&mut self, now: u32) {
        self.call.now(now);
        self.clock.start(now);
    }

    /// The request to send now, if one is due.
    pub fn due(&mut self, now: u32) -> Option<Msg> {
        if let Some(id) = self.call.due(now, &mut self.ids) {
            return storage_get(id, KEY);
        }
        self.clock.due(now, &mut self.ids)
    }

    /// Ms until `due` has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now).min(self.clock.wait(now))
    }

    /// A message from the phone about the clock: `Some(choice)` once it answered (`Some(None)`: nothing chosen).
    /// Give every message here before [`Fetch::take`].
    pub fn take_clock(&mut self, m: &[u8]) -> Option<Option<Hours>> {
        self.clock.take(m)
    }

    /// A message from the phone. `Some(list)` once the whole list came, the built-in list when the phone has none
    /// (or only blank lines); an error keeps the old.
    pub fn take(&mut self, m: &[u8]) -> Option<Items> {
        match self.call.take(m) {
            Got::Record { index, record, last, .. } => {
                if index == 0 {
                    self.want = storage_length(record).map_or(0, usize::from);
                    self.too_long = self.want > VALUE_MAX;
                } else {
                    let at = (index as usize - 1) * CHUNK;
                    let end = (at + record.len()).min(VALUE_MAX);
                    if at < end {
                        self.value[at..end].copy_from_slice(&record[..end - at]);
                    }
                }
                if !last {
                    return None;
                }
                let n = self.want.min(VALUE_MAX);
                // a list over the limit keeps the lines that came whole
                let value = if self.too_long {
                    let end = self.value[..n].iter().rposition(|&b| b == b'\n').unwrap_or(0);
                    &self.value[..end]
                } else {
                    &self.value[..n]
                };
                let items = Items::parse(value);
                Some(if items.len() > 0 { items } else { Items::of(&DEFAULTS) })
            }
            // OK with no records: no value stored
            Got::Status(OK) => Some(Items::of(&DEFAULTS)),
            Got::Status(_) | Got::Nothing => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_rpc::OK;

    // "R1A id status index total record"
    fn reply(id: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
        let mut m = vec![b'R', b'1', b'A', id, OK, index, total];
        m.extend_from_slice(record);
        m
    }

    #[test]
    fn parses_lines() {
        let items = Items::parse(b"Took meds\n\n  Fed the cat \r\nLocked the door");
        assert_eq!(items.len(), 3);
        assert_eq!(items.get(1), "Fed the cat");
        assert_eq!(items.find("Locked the door"), Some(2));
    }

    #[test]
    fn cuts_long_lines_and_lists() {
        let long = "x".repeat(40);
        let many: Vec<String> = (0..15).map(|i| format!("Thing {i}")).collect();
        let items = Items::parse(format!("{long}\n{}", many.join("\n")).as_bytes());
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(items.get(0).len(), ITEM_MAX);
        // a multi-byte character is never cut in half
        let cyr = "Ж".repeat(20);
        assert_eq!(Items::parse(cyr.as_bytes()).get(0).len(), ITEM_MAX);
    }

    #[test]
    fn round_trips() {
        let items = Items::of(&["Keys", "Wallet", "Лекарство"]);
        let mut out = [0u8; Items::ENCODED_MAX];
        let n = items.encode(&mut out);
        let mut b = &out[..n];
        assert_eq!(Items::decode(&mut b), Some(items));
        assert!(b.is_empty());
        let mut bad: &[u8] = &[3, 4, b'K'];
        assert_eq!(Items::decode(&mut bad), None);
    }

    #[test]
    fn fetches_a_list_in_chunks() {
        let mut f = Fetch::new();
        f.start(0);
        let req = f.due(0).unwrap();
        assert_eq!(&req.as_bytes()[..3], b"R1Q");
        let id = req.as_bytes()[3];
        let value: Vec<u8> = (0..9).map(|i| format!("Thing number {i}\n")).collect::<String>().into_bytes();
        assert!(value.len() > CHUNK);
        let len = (value.len() as u16).to_le_bytes();
        assert_eq!(f.take(&reply(id, 0, 3, &len)), None);
        assert_eq!(f.take(&reply(id, 2, 3, &value[CHUNK..])), None);
        let items = f.take(&reply(id, 1, 3, &value[..CHUNK])).unwrap();
        let n = 9.min(MAX_ITEMS);
        assert_eq!(items.len(), n);
        assert_eq!(items.get(n - 1), format!("Thing number {}", n - 1));
        // then the clock; nothing more is asked until the next start
        let clock = f.due(10).unwrap();
        assert_eq!(&clock.as_bytes()[4..], b"\x60clock");
        assert_eq!(f.take_clock(&reply(clock.as_bytes()[3], 0, 0, &[])), Some(None));
        assert_eq!(f.wait(10), u32::MAX);
    }

    #[test]
    fn no_value_brings_back_the_built_in_list() {
        let mut f = Fetch::new();
        f.start(0);
        let id = f.due(0).unwrap().as_bytes()[3];
        assert_eq!(f.take(&reply(id, 0, 0, &[])), Some(Items::of(&DEFAULTS)));
        // an answer to an old request is ignored
        assert_eq!(f.take(&reply(id.wrapping_sub(1), 0, 1, &[2, 0])), None);
        // only blank lines: the built-in list too
        f.start(0);
        let id = f.due(0).unwrap().as_bytes()[3];
        assert_eq!(f.take(&reply(id, 0, 2, &[3, 0])), None);
        assert_eq!(f.take(&reply(id, 1, 2, b" \n\n")), Some(Items::of(&DEFAULTS)));
    }

    #[test]
    fn an_error_keeps_the_old_list() {
        let mut f = Fetch::new();
        f.start(0);
        let id = f.due(0).unwrap().as_bytes()[3];
        let mut m = reply(id, 0, 0, &[]);
        m[4] = companion_rpc::UNAVAILABLE;
        assert_eq!(f.take(&m), None);
    }

    #[test]
    fn retries_while_the_phone_is_silent() {
        let mut f = Fetch::new();
        f.start(0);
        assert!(f.due(0).is_some(), "the list");
        assert!(f.due(0).is_some(), "the clock");
        assert!(f.due(1000).is_none());
        assert!(f.due(3000).is_some());
        assert!(f.due(3000).is_some());
        assert_eq!(f.wait(3000), 6000);
    }

    #[test]
    fn the_clock_answer_is_not_taken_for_the_list() {
        let mut f = Fetch::new();
        f.start(0);
        let list = f.due(0).unwrap().as_bytes()[3];
        let clock = f.due(0).unwrap().as_bytes()[3];
        assert_ne!(list, clock);
        let len = 2u16.to_le_bytes();
        assert_eq!(f.take_clock(&reply(clock, 0, 2, &len)), None);
        assert_eq!(f.take_clock(&reply(clock, 1, 2, b"24")), Some(Some(Hours::TwentyFour)));
        assert_eq!(f.take_clock(&reply(list, 0, 0, &[])), None);
        assert_eq!(f.take(&reply(list, 0, 0, &[])), Some(Items::of(&DEFAULTS)));
    }
}
