//! The things, when each was last done, which one is shown. A thing counts as done while its last time is today,
//! so the answers start over at midnight without any reset.

use crate::clock::Date;
use crate::phone::{Items, MAX_ITEMS};

/// What the app starts with until the phone sends a list.
pub const DEFAULTS: [&str; 4] = ["Took meds", "Fed the cat", "Locked the door", "Stove off"];

const MAGIC: &[u8; 2] = b"D1";
/// The longest saved blob.
pub const BLOB_MAX: usize = 2 + Items::ENCODED_MAX + MAX_ITEMS * 6;

/// When a thing was done; `date` none for never.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub date: Date,
    pub minute: u16,
}

impl Mark {
    pub const NEVER: Mark = Mark { date: Date::NONE, minute: 0 };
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
    /// The mark before the last `Done`, so an undo puts the old "last time" back.
    before: [Mark; MAX_ITEMS],
    pub at: usize,
    pub asking: bool,
}

impl Model {
    pub fn new() -> Model {
        Model {
            items: Items::of(&DEFAULTS),
            marks: [Mark::NEVER; MAX_ITEMS],
            before: [Mark::NEVER; MAX_ITEMS],
            at: 0,
            asking: false,
        }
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
        for (i, mark) in marks.iter_mut().enumerate().take(items.len()) {
            if let Some(old) = self.items.find(items.get(i)) {
                *mark = self.marks[old];
            }
        }
        self.items = items;
        self.marks = marks;
        self.before = [Mark::NEVER; MAX_ITEMS];
        self.at = self.at.min(items.len().saturating_sub(1));
        self.asking = false;
        true
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        let mut at = 2 + self.items.encode(&mut out[2..]);
        for m in &self.marks[..self.items.len()] {
            out[at..at + 2].copy_from_slice(&m.date.year.to_le_bytes());
            out[at + 2] = m.date.month;
            out[at + 3] = m.date.day;
            out[at + 4..at + 6].copy_from_slice(&m.minute.to_le_bytes());
            at += 6;
        }
        at
    }

    /// A saved blob; anything that does not parse leaves the model as it is.
    pub fn load(&mut self, blob: &[u8]) {
        let Some(mut b) = blob.strip_prefix(MAGIC.as_slice()) else { return };
        let Some(items) = Items::decode(&mut b) else { return };
        if b.len() != items.len() * 6 {
            return;
        }
        self.items = items;
        self.marks = [Mark::NEVER; MAX_ITEMS];
        for (i, m) in b.chunks_exact(6).enumerate() {
            let date = Date { year: u16::from_le_bytes([m[0], m[1]]), month: m[2], day: m[3] };
            let valid = date.is_none() || ((1..=12).contains(&date.month) && (1..=31).contains(&date.day));
            if valid {
                self.marks[i] = Mark { date, minute: u16::from_le_bytes([m[4], m[5]]) % 1440 };
            }
        }
        self.at = 0;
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
