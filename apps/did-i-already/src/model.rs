//! The things, when each was last done, which one is shown. A thing counts as done while its last time is today,
//! so the answers start over at midnight without any reset.

use crate::clock::Date;
use crate::phone::{Items, MAX_ITEMS};
use companion_rpc::clock::Hours;

/// What the app starts with until the phone sends a list.
pub const DEFAULTS: [&str; 4] = ["Took meds", "Fed the cat", "Locked the door", "Stove off"];

/// The saved blob: the list, then for each thing its mark and the mark before it.
/// The list, the marks and the marks before, then one byte: the clock chosen on the phone (12, 24, 0 for none).
const MAGIC: &[u8; 2] = b"D3";
/// What 0.1.1 and 0.1.2 saved: the same without the clock byte.
const MAGIC_NO_CLOCK: &[u8; 2] = b"D2";
/// What 0.1.0 saved: the list and the marks, without the marks before them.
const MAGIC_MARKS_ONLY: &[u8; 2] = b"D1";
const MARK_LEN: usize = 6;
/// The longest saved blob.
pub const BLOB_MAX: usize = 2 + Items::ENCODED_MAX + MAX_ITEMS * 2 * MARK_LEN + 1;

/// When a thing was done; `date` none for never.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub date: Date,
    pub minute: u16,
}

impl Mark {
    pub const NEVER: Mark = Mark { date: Date::NONE, minute: 0 };

    fn encode(&self, out: &mut [u8]) {
        out[..2].copy_from_slice(&self.date.year.to_le_bytes());
        out[2] = self.date.month;
        out[3] = self.date.day;
        out[4..MARK_LEN].copy_from_slice(&self.minute.to_le_bytes());
    }

    /// An impossible date reads as never.
    fn decode(m: &[u8]) -> Mark {
        let date = Date { year: u16::from_le_bytes([m[0], m[1]]), month: m[2], day: m[3] };
        if date.is_none() || ((1..=12).contains(&date.month) && (1..=31).contains(&date.day)) {
            Mark { date, minute: u16::from_le_bytes([m[4], m[5]]) % 1440 }
        } else {
            Mark::NEVER
        }
    }
}

/// What a tap did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// Marked done now.
    Done,
    /// It was done today: asks before taking it back.
    Asked,
    /// Taken back after the question.
    Undone,
}

pub struct Model {
    pub items: Items,
    pub marks: [Mark; MAX_ITEMS],
    /// The mark before the last `Done`, so an undo puts the old "last time" back. Saved with the marks: an undo
    /// after the app was closed puts it back too.
    before: [Mark; MAX_ITEMS],
    pub at: usize,
    pub asking: bool,
    /// 12 or 24 hours, as chosen on the phone; `None` until it was.
    pub clock: Option<Hours>,
}

impl Model {
    pub fn new() -> Model {
        Model {
            items: Items::of(&DEFAULTS),
            marks: [Mark::NEVER; MAX_ITEMS],
            before: [Mark::NEVER; MAX_ITEMS],
            at: 0,
            asking: false,
            clock: None,
        }
    }

    /// How times of day are written: 12 hours unless 24 was chosen on the phone.
    pub fn hours(&self) -> Hours {
        self.clock.unwrap_or(Hours::Twelve)
    }

    /// The choice from the phone; `true` if it changed.
    pub fn set_clock(&mut self, clock: Option<Hours>) -> bool {
        core::mem::replace(&mut self.clock, clock) != clock
    }

    pub fn done_today(&self, i: usize, today: Date) -> bool {
        !today.is_none() && self.marks[i].date == today
    }

    pub fn tap(&mut self, today: Date, minute: u16) -> Tap {
        let i = self.at;
        if !self.done_today(i, today) {
            self.before[i] = self.marks[i];
            self.marks[i] = Mark { date: today, minute };
            self.asking = false;
            Tap::Done
        } else if self.asking {
            self.marks[i] = self.before[i];
            self.before[i] = Mark::NEVER;
            self.asking = false;
            Tap::Undone
        } else {
            // a second tap by accident must not take back a yes
            self.asking = true;
            Tap::Asked
        }
    }

    pub fn turn(&mut self, steps: i32) {
        self.asking = false;
        let n = self.items.len().max(1) as i32;
        self.at = (self.at as i32 + steps).rem_euclid(n) as usize;
    }

    /// A new list from the phone; things that keep their name keep their times. `true` if anything changed.
    pub fn set_items(&mut self, items: Items) -> bool {
        if items == self.items {
            return false;
        }
        let mut marks = [Mark::NEVER; MAX_ITEMS];
        let mut before = [Mark::NEVER; MAX_ITEMS];
        for i in 0..items.len() {
            if let Some(old) = self.items.find(items.get(i)) {
                marks[i] = self.marks[old];
                before[i] = self.before[old];
            }
        }
        self.items = items;
        self.marks = marks;
        self.before = before;
        self.at = self.at.min(items.len().saturating_sub(1));
        self.asking = false;
        true
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        let mut at = 2 + self.items.encode(&mut out[2..]);
        for i in 0..self.items.len() {
            self.marks[i].encode(&mut out[at..at + MARK_LEN]);
            self.before[i].encode(&mut out[at + MARK_LEN..at + 2 * MARK_LEN]);
            at += 2 * MARK_LEN;
        }
        out[at] = self.clock.map_or(0, Hours::to_byte);
        at + 1
    }

    /// A saved blob; anything that does not parse leaves the model as it is.
    pub fn load(&mut self, blob: &[u8]) {
        let (mut b, with_before, with_clock) = if let Some(b) = blob.strip_prefix(MAGIC.as_slice()) {
            (b, true, true)
        } else if let Some(b) = blob.strip_prefix(MAGIC_NO_CLOCK.as_slice()) {
            (b, true, false)
        } else if let Some(b) = blob.strip_prefix(MAGIC_MARKS_ONLY.as_slice()) {
            (b, false, false)
        } else {
            return;
        };
        let Some(items) = Items::decode(&mut b) else { return };
        let each = if with_before { 2 * MARK_LEN } else { MARK_LEN };
        if b.len() != items.len() * each + with_clock as usize {
            return;
        }
        if with_clock {
            let (rest, clock) = b.split_at(b.len() - 1);
            self.clock = Hours::from_byte(clock[0]);
            b = rest;
        }
        self.items = items;
        self.marks = [Mark::NEVER; MAX_ITEMS];
        self.before = [Mark::NEVER; MAX_ITEMS];
        for (i, m) in b.chunks_exact(each).enumerate() {
            self.marks[i] = Mark::decode(&m[..MARK_LEN]);
            if with_before {
                self.before[i] = Mark::decode(&m[MARK_LEN..]);
            }
        }
        self.at = 0;
        self.asking = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Date = Date { year: 2026, month: 12, day: 18 };
    const NEXT: Date = Date { year: 2026, month: 12, day: 19 };

    #[test]
    fn a_tap_marks_it_done_with_the_time() {
        let mut m = Model::new();
        assert!(!m.done_today(0, DAY));
        assert_eq!(m.tap(DAY, 9 * 60 + 12), Tap::Done);
        assert!(m.done_today(0, DAY));
        assert_eq!(m.marks[0].minute, 9 * 60 + 12);
    }

    #[test]
    fn it_starts_over_the_next_day() {
        let mut m = Model::new();
        m.tap(DAY, 600);
        assert!(!m.done_today(0, NEXT));
        // the last time stays to show "Last Dec 18"
        assert_eq!(m.marks[0].date, DAY);
        assert_eq!(m.tap(NEXT, 30), Tap::Done);
    }

    #[test]
    fn undo_needs_a_second_tap_and_puts_the_old_time_back() {
        let mut m = Model::new();
        m.tap(DAY, 600);
        m.tap(NEXT, 30);
        assert_eq!(m.tap(NEXT, 31), Tap::Asked);
        assert!(m.done_today(0, NEXT));
        assert_eq!(m.tap(NEXT, 32), Tap::Undone);
        assert!(!m.done_today(0, NEXT));
        assert_eq!(m.marks[0], Mark { date: DAY, minute: 600 });
    }

    #[test]
    fn the_crown_cancels_the_question_and_wraps() {
        let mut m = Model::new();
        m.tap(DAY, 1);
        m.tap(DAY, 2);
        m.turn(-1);
        assert!(!m.asking);
        assert_eq!(m.at, 3);
        m.turn(1);
        assert_eq!(m.at, 0);
        assert!(m.done_today(0, DAY));
    }

    #[test]
    fn a_new_list_keeps_times_by_name() {
        let mut m = Model::new();
        m.turn(1);
        m.tap(DAY, 480); // Fed the cat
        m.turn(2);
        assert!(m.set_items(Items::of(&["Fed the cat", "Vitamins"])));
        assert!(m.done_today(0, DAY));
        assert!(!m.done_today(1, DAY));
        assert_eq!(m.at, 1);
        assert!(!m.set_items(Items::of(&["Fed the cat", "Vitamins"])));
        // the time before goes with it: marked again the next day and undone, the first day is back
        m.turn(-1);
        m.tap(NEXT, 500);
        assert!(m.set_items(Items::of(&["Vitamins", "Fed the cat"])));
        m.turn(1 - m.at as i32);
        assert_eq!(m.tap(NEXT, 501), Tap::Asked);
        assert_eq!(m.tap(NEXT, 502), Tap::Undone);
        assert_eq!(m.marks[1], Mark { date: DAY, minute: 480 });
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        m.tap(DAY, 1439);
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.set_items(Items::of(&["Other"]));
        back.load(&out[..n]);
        assert_eq!(back.items, m.items);
        assert_eq!(back.marks, m.marks);
        // garbage and a cut blob load nothing
        let mut fresh = Model::new();
        fresh.load(b"XX123");
        fresh.load(&out[..n - 1]);
        assert_eq!(fresh.items, Items::of(&DEFAULTS));
        assert_eq!(fresh.marks, [Mark::NEVER; MAX_ITEMS]);
    }

    fn reloaded(m: &Model) -> Model {
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        back
    }

    #[test]
    fn undo_after_a_save_and_reload_keeps_the_day_before() {
        let mut m = Model::new();
        m.turn(1);
        assert_eq!(m.tap(DAY, 600), Tap::Done);
        assert_eq!(m.tap(NEXT, 30), Tap::Done);

        let mut back = reloaded(&m);
        back.turn(1);
        assert!(back.done_today(1, NEXT));
        assert_eq!(back.tap(NEXT, 31), Tap::Asked);
        assert_eq!(back.tap(NEXT, 32), Tap::Undone);
        assert!(!back.done_today(1, NEXT), "today's mark is cleared");
        assert_eq!(back.marks[1], Mark { date: DAY, minute: 600 }, "yesterday's stays");

        // and the undone state itself round-trips
        let again = reloaded(&back);
        assert_eq!(again.marks[1], Mark { date: DAY, minute: 600 });
        assert_eq!(again.marks[0], Mark::NEVER);
    }

    #[test]
    fn loads_what_the_first_version_saved() {
        let items = Items::of(&["Took meds", "Fed the cat"]);
        let mut blob = Vec::from(*b"D1");
        let mut list = [0u8; Items::ENCODED_MAX];
        let n = items.encode(&mut list);
        blob.extend_from_slice(&list[..n]);
        blob.extend_from_slice(&[0xEA, 0x07, 12, 18, 0x58, 0x02]); // 2026-12-18, minute 600
        blob.extend_from_slice(&[0; 6]);
        let mut m = Model::new();
        m.load(&blob);
        assert_eq!(m.items, items);
        assert_eq!(m.marks[0], Mark { date: DAY, minute: 600 });
        assert_eq!(m.marks[1], Mark::NEVER);
        // nothing was saved to go back to: an undo of that mark clears it, as it did
        m.tap(DAY, 601);
        assert_eq!(m.tap(DAY, 602), Tap::Undone);
        assert_eq!(m.marks[0], Mark::NEVER);
    }

    #[test]
    fn the_clock_choice_is_saved_and_old_blobs_still_load() {
        let mut m = Model::new();
        assert_eq!(m.hours(), Hours::Twelve, "12 hours until the phone says otherwise");
        assert!(m.set_clock(Some(Hours::TwentyFour)));
        assert!(!m.set_clock(Some(Hours::TwentyFour)));
        m.tap(DAY, 600);
        let back = reloaded(&m);
        assert_eq!((back.clock, back.marks[0]), (Some(Hours::TwentyFour), Mark { date: DAY, minute: 600 }));
        // what 0.1.2 saved: D2 without the byte
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut old = Vec::from(*b"D2");
        old.extend_from_slice(&out[2..n - 1]);
        let mut back = Model::new();
        back.load(&old);
        assert_eq!((back.clock, back.marks[0]), (None, Mark { date: DAY, minute: 600 }));
    }

    #[test]
    fn the_largest_list_fits_the_blob() {
        let long = "x".repeat(crate::phone::ITEM_MAX);
        let list: Vec<&str> = (0..MAX_ITEMS).map(|_| long.as_str()).collect();
        let mut m = Model::new();
        m.set_items(Items::of(&list));
        let mut out = [0u8; BLOB_MAX];
        assert_eq!(m.save(&mut out), BLOB_MAX);
        assert!(BLOB_MAX <= 4096);
    }
}
