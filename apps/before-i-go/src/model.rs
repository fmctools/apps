//! The checklist: which things are ticked and when the last tick was. A list left half done for hours is stale and
//! starts over, so it is ready the next time you leave.

use crate::phone::{Items, MAX_ITEMS};

/// What the app starts with until the phone sends a list.
pub const DEFAULTS: [&str; 4] = ["Keys", "Wallet", "Phone", "Charger"];
/// Ticks older than this (minutes) are cleared when the app opens.
pub const STALE_MIN: i32 = 3 * 60;

const MAGIC: &[u8; 2] = b"B1";
pub const BLOB_MAX: usize = 2 + Items::ENCODED_MAX + 1 + 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Ticked,
    Unticked,
    /// The last one: everything is ticked.
    AllSet,
    /// A tap on "All set" clears the list.
    Reset,
    Nothing,
}

pub struct Model {
    pub items: Items,
    pub ticked: u8,
    /// Minutes since 2000 of the last change.
    pub changed: i32,
}

impl Model {
    pub fn new() -> Model {
        Model { items: Items::of(&DEFAULTS), ticked: 0, changed: 0 }
    }

    pub fn is_ticked(&self, i: usize) -> bool {
        self.ticked >> i & 1 != 0
    }

    pub fn all_set(&self) -> bool {
        let n = self.items.len();
        n > 0 && self.ticked == ((1u16 << n) - 1) as u8
    }

    /// A tap on row `row` (or on no row), `now` in minutes since 2000.
    pub fn tap(&mut self, row: Option<usize>, now: i32) -> Tap {
        if self.all_set() {
            self.ticked = 0;
            self.changed = now;
            return Tap::Reset;
        }
        let Some(i) = row.filter(|&i| i < self.items.len()) else { return Tap::Nothing };
        self.ticked ^= 1 << i;
        self.changed = now;
        if self.all_set() {
            Tap::AllSet
        } else if self.is_ticked(i) {
            Tap::Ticked
        } else {
            Tap::Unticked
        }
    }

    /// Clears ticks left for hours; `true` if it did.
    pub fn freshen(&mut self, now: i32) -> bool {
        let stale = self.ticked != 0 && (now - self.changed >= STALE_MIN || now < self.changed);
        if stale {
            self.ticked = 0;
        }
        stale
    }

    /// A new list from the phone; ticks go when the list changes. `true` if anything changed.
    pub fn set_items(&mut self, items: Items) -> bool {
        if items == self.items {
            return false;
        }
        self.items = items;
        self.ticked = 0;
        true
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        let mut at = 2 + self.items.encode(&mut out[2..]);
        out[at] = self.ticked;
        out[at + 1..at + 5].copy_from_slice(&self.changed.to_le_bytes());
        at += 5;
        at
    }

    pub fn load(&mut self, blob: &[u8]) {
        let Some(mut b) = blob.strip_prefix(MAGIC.as_slice()) else { return };
        let Some(items) = Items::decode(&mut b) else { return };
        let [ticked, c0, c1, c2, c3] = *b else { return };
        self.items = items;
        self.ticked = ticked & ((1u16 << items.len()) - 1) as u8;
        self.changed = i32::from_le_bytes([c0, c1, c2, c3]);
    }
}

const _: () = assert!(MAX_ITEMS <= 8, "the ticks are one byte");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_and_unticks() {
        let mut m = Model::new();
        assert_eq!(m.tap(Some(1), 10), Tap::Ticked);
        assert!(m.is_ticked(1));
        assert_eq!(m.tap(Some(1), 11), Tap::Unticked);
        assert_eq!(m.ticked, 0);
        assert_eq!(m.tap(None, 12), Tap::Nothing);
        assert_eq!(m.tap(Some(9), 12), Tap::Nothing);
    }

    #[test]
    fn the_last_tick_is_all_set_and_the_next_tap_starts_over() {
        let mut m = Model::new();
        for i in 0..3 {
            m.tap(Some(i), 0);
        }
        assert!(!m.all_set());
        assert_eq!(m.tap(Some(3), 1), Tap::AllSet);
        assert!(m.all_set());
        assert_eq!(m.tap(None, 2), Tap::Reset);
        assert_eq!(m.ticked, 0);
    }

    #[test]
    fn a_list_left_for_hours_starts_over() {
        let mut m = Model::new();
        m.tap(Some(0), 1000);
        assert!(!m.freshen(1000 + STALE_MIN - 1));
        assert!(m.is_ticked(0));
        assert!(m.freshen(1000 + STALE_MIN));
        assert_eq!(m.ticked, 0);
        // a clock that went back also clears it
        m.tap(Some(0), 1000);
        assert!(m.freshen(900));
    }

    #[test]
    fn a_new_list_clears_the_ticks() {
        let mut m = Model::new();
        m.tap(Some(0), 0);
        assert!(m.set_items(Items::of(&["Badge", "Lunch"])));
        assert_eq!(m.ticked, 0);
        assert!(!m.set_items(Items::of(&["Badge", "Lunch"])));
        m.tap(Some(0), 0);
        assert_eq!(m.tap(Some(1), 0), Tap::AllSet);
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        m.set_items(Items::of(&["A", "B", "C", "D", "E", "F"]));
        m.tap(Some(5), 123_456);
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.items, m.items);
        assert_eq!((back.ticked, back.changed), (m.ticked, m.changed));
        let mut fresh = Model::new();
        fresh.load(&out[..n - 1]);
        fresh.load(b"B1");
        assert_eq!(fresh.items, Items::of(&DEFAULTS));
    }
}
