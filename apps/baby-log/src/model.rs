//! The log: feeds, diapers and sleeps with their times, newest last, and the screens to log, count, look back and
//! clear. Times are local minutes since 2000 (`clock::stamp`).

use companion_rpc::clock::Hours;

pub const FEED: u8 = 0;
pub const DIAPER: u8 = 1;
pub const SLEEP: u8 = 2;
pub const KINDS: [&str; 3] = ["Feed", "Diaper", "Sleep"];

/// The most entries kept: a few weeks of a busy baby. The oldest goes when a new one comes.
pub const CAP: usize = 600;
/// How far back the history screens go.
pub const HISTORY: usize = 30;

const ENTRY_LEN: usize = 6;
/// The saved blob: magic, the count (2 B), then each entry: start with the kind in the top two bits (4 B) and, for a
/// sleep, how long it lasted in minutes (2 B, `ASLEEP` while it goes on). Then, once the phone answered, the clock
/// (1 B, `Hours::to_byte`).
const MAGIC: &[u8; 2] = b"B1";
pub const BLOB_MAX: usize = 4 + CAP * ENTRY_LEN + 1;
const ASLEEP: u16 = 0xFFFF;
const START_MASK: u32 = (1 << 30) - 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub kind: u8,
    pub start: u32,
    /// When a sleep ended; 0 while it goes on, and for feeds and diapers.
    pub end: u32,
}

impl Entry {
    const NONE: Entry = Entry { kind: 0, start: 0, end: 0 };

    pub fn asleep(&self) -> bool {
        self.kind == SLEEP && self.end == 0
    }

    fn encode(&self, out: &mut [u8]) {
        let head = (self.start & START_MASK) | u32::from(self.kind) << 30;
        let length = match self.kind {
            SLEEP if self.end == 0 => ASLEEP,
            SLEEP => self.end.saturating_sub(self.start).min(u32::from(ASLEEP) - 1) as u16,
            _ => 0,
        };
        out[..4].copy_from_slice(&head.to_le_bytes());
        out[4..ENTRY_LEN].copy_from_slice(&length.to_le_bytes());
    }

    fn decode(b: &[u8]) -> Option<Entry> {
        let head = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let length = u16::from_le_bytes([b[4], b[5]]);
        let (kind, start) = ((head >> 30) as u8, head & START_MASK);
        if kind > SLEEP || start == 0 {
            return None;
        }
        let end = match kind {
            SLEEP if length == ASLEEP => 0,
            SLEEP => start + u32::from(length),
            _ => 0,
        };
        Some(Entry { kind, start, end })
    }
}

/// What can be taken back: the last change made on the log screen or a removal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// A new entry, and the oldest it pushed out of a full log.
    Added(Option<Entry>),
    Woke(usize),
    Removed(usize, Entry),
}

/// The screens, in crown order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Log,
    Today,
    /// One entry, 0 = the newest.
    History(usize),
    Clear,
}

/// What a tap did, for the buzz and whether to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Nothing,
    Logged,
    Undone,
    Removed,
    /// Asks before clearing.
    Asked,
    /// Kept the log after the question.
    Kept,
    Cleared,
}

/// Where a tap landed, worked out by the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Row(u8),
    Undo,
    Remove,
    Clear,
    Keep,
}

pub struct Model {
    entries: [Entry; CAP],
    len: usize,
    undo: Option<Change>,
    pub page: Page,
    /// The clear screen asks "Delete everything" or "Keep it".
    pub confirming: bool,
    /// 12 or 24 hours, as chosen on the phone; `None` until it was (12 hours).
    pub clock: Option<Hours>,
}

impl Model {
    pub const fn new() -> Model {
        Model { entries: [Entry::NONE; CAP], len: 0, undo: None, page: Page::Log, confirming: false, clock: None }
    }

    /// How times of day are written: 12 hours unless 24 was chosen on the phone.
    pub fn hours(&self) -> Hours {
        self.clock.unwrap_or(Hours::Twelve)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries[..self.len]
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    fn last(&self, kind: u8) -> Option<usize> {
        self.entries().iter().rposition(|e| e.kind == kind)
    }

    pub fn asleep(&self) -> bool {
        self.last(SLEEP).is_some_and(|i| self.entries[i].asleep())
    }

    /// Minutes since the last of `kind`: since a sleep ended, or since it began while it goes on.
    pub fn since(&self, kind: u8, now: u32) -> Option<u32> {
        let e = self.entries[self.last(kind)?];
        let from = if e.kind == SLEEP && e.end > 0 { e.end } else { e.start };
        Some(now.saturating_sub(from))
    }

    /// How many of each began on `day` (days since 2000).
    pub fn counts(&self, day: u32) -> [u32; 3] {
        let mut n = [0; 3];
        for e in self.entries().iter().filter(|e| e.start / 1440 == day) {
            n[usize::from(e.kind)] += 1;
        }
        n
    }

    /// The `n`th newest entry, as the history screens show it.
    pub fn newest(&self, n: usize) -> Option<Entry> {
        (n < self.len).then(|| self.entries[self.len - 1 - n])
    }

    pub fn history_len(&self) -> usize {
        self.len.min(HISTORY)
    }

    fn pages(&self) -> usize {
        // log, today, the history, clear while there is something to clear
        2 + self.history_len() + usize::from(self.len > 0)
    }

    fn page_index(&self) -> usize {
        match self.page {
            Page::Log => 0,
            Page::Today => 1,
            Page::History(n) => 2 + n,
            Page::Clear => 2 + self.history_len(),
        }
    }

    fn page_at(&self, i: usize) -> Page {
        match i {
            0 => Page::Log,
            1 => Page::Today,
            i if i < 2 + self.history_len() => Page::History(i - 2),
            _ => Page::Clear,
        }
    }

    /// The crown: down through today's counts, the history and clear, and back up; it stops at the ends.
    pub fn turn(&mut self, steps: i32) {
        self.confirming = false;
        let i = (self.page_index() as i32 + steps).clamp(0, self.pages() as i32 - 1);
        self.page = self.page_at(i as usize);
    }

    /// Adds `e` last; returns the oldest entry when a full log had to drop it.
    fn push(&mut self, e: Entry) -> Option<Entry> {
        let mut dropped = None;
        if self.len == CAP {
            dropped = Some(self.entries[0]);
            self.entries.copy_within(1.., 0);
            self.len -= 1;
        }
        self.entries[self.len] = e;
        self.len += 1;
        dropped
    }

    fn remove(&mut self, i: usize) -> Entry {
        let e = self.entries[i];
        self.entries.copy_within(i + 1..self.len, i);
        self.len -= 1;
        e
    }

    fn insert(&mut self, i: usize, e: Entry) {
        if self.len == CAP || i > self.len {
            return;
        }
        self.entries.copy_within(i..self.len, i + 1);
        self.entries[i] = e;
        self.len += 1;
    }

    fn take_back(&mut self) -> bool {
        match self.undo.take() {
            Some(Change::Added(dropped)) if self.len > 0 => {
                self.len -= 1;
                if let Some(e) = dropped {
                    self.insert(0, e);
                }
            }
            Some(Change::Woke(i)) if i < self.len => self.entries[i].end = 0,
            Some(Change::Removed(i, e)) => self.insert(i, e),
            _ => return false,
        }
        true
    }

    /// A tap at `now` (0 without a clock: nothing is logged then).
    pub fn tap(&mut self, target: Option<Target>, now: u32) -> Tap {
        match (self.page, target) {
            (Page::Log, Some(Target::Row(kind))) if now > 0 => {
                match self.last(SLEEP) {
                    Some(i) if kind == SLEEP && self.entries[i].asleep() => {
                        self.entries[i].end = now.max(self.entries[i].start);
                        self.undo = Some(Change::Woke(i));
                    }
                    _ => {
                        let dropped = self.push(Entry { kind, start: now, end: 0 });
                        self.undo = Some(Change::Added(dropped));
                    }
                }
                Tap::Logged
            }
            (Page::Log, Some(Target::Undo)) if self.take_back() => Tap::Undone,
            (Page::History(n), Some(Target::Remove)) if n < self.len => {
                let i = self.len - 1 - n;
                let e = self.remove(i);
                self.undo = Some(Change::Removed(i, e));
                // stay on the same place in the history, or the one before when the last went
                self.page = if self.history_len() == 0 { Page::Today } else { Page::History(n.min(self.history_len() - 1)) };
                Tap::Removed
            }
            (Page::Clear, Some(Target::Clear)) if !self.confirming => {
                self.confirming = true;
                Tap::Asked
            }
            (Page::Clear, Some(Target::Clear)) => {
                self.len = 0;
                self.undo = None;
                self.confirming = false;
                self.page = Page::Log;
                Tap::Cleared
            }
            (Page::Clear, Some(Target::Keep)) if self.confirming => {
                self.confirming = false;
                Tap::Kept
            }
            _ => Tap::Nothing,
        }
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2..4].copy_from_slice(&(self.len as u16).to_le_bytes());
        for (i, e) in self.entries().iter().enumerate() {
            e.encode(&mut out[4 + i * ENTRY_LEN..4 + (i + 1) * ENTRY_LEN]);
        }
        let n = 4 + self.len * ENTRY_LEN;
        // the clock chosen on the phone, after the log: a blob without it is a log of the same length
        match self.clock {
            Some(h) => {
                out[n] = h.to_byte();
                n + 1
            }
            None => n,
        }
    }

    /// A saved blob; one that does not parse leaves the log as it is, a bad entry is skipped.
    pub fn load(&mut self, blob: &[u8]) {
        let Some(b) = blob.strip_prefix(MAGIC.as_slice()) else { return };
        if b.len() < 2 {
            return;
        }
        let n = usize::from(u16::from_le_bytes([b[0], b[1]]));
        let body = &b[2..];
        if n > CAP || !(n * ENTRY_LEN..=n * ENTRY_LEN + 1).contains(&body.len()) {
            return;
        }
        let (body, rest) = body.split_at(n * ENTRY_LEN);
        self.clock = rest.first().and_then(|&b| Hours::from_byte(b));
        self.len = 0;
        for chunk in body.chunks_exact(ENTRY_LEN) {
            if let Some(e) = Entry::decode(chunk) {
                self.push(e);
            }
        }
        self.undo = None;
        self.page = Page::Log;
        self.confirming = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u32 = 9850;
    const NOON: u32 = DAY * 1440 + 720;

    fn row(kind: u8) -> Option<Target> {
        Some(Target::Row(kind))
    }

    #[test]
    fn logs_and_counts_how_long_ago() {
        let mut m = Model::new();
        assert_eq!(m.since(FEED, NOON), None);
        assert_eq!(m.tap(row(FEED), NOON), Tap::Logged);
        assert_eq!(m.tap(row(DIAPER), NOON + 10), Tap::Logged);
        assert_eq!(m.since(FEED, NOON + 95), Some(95));
        assert_eq!(m.since(DIAPER, NOON + 95), Some(85));
        assert_eq!(m.counts(DAY), [1, 1, 0]);
        assert_eq!(m.counts(DAY + 1), [0, 0, 0]);
    }

    #[test]
    fn sleep_starts_and_ends_with_the_same_row() {
        let mut m = Model::new();
        m.tap(row(SLEEP), NOON);
        assert!(m.asleep());
        assert_eq!(m.since(SLEEP, NOON + 30), Some(30), "asleep for");
        m.tap(row(SLEEP), NOON + 90);
        assert!(!m.asleep());
        assert_eq!(m.entries().len(), 1);
        assert_eq!(m.entries()[0].end, NOON + 90);
        assert_eq!(m.since(SLEEP, NOON + 100), Some(10), "awake for");
        m.tap(row(SLEEP), NOON + 120);
        assert_eq!(m.entries().len(), 2);
    }

    #[test]
    fn no_clock_logs_nothing() {
        let mut m = Model::new();
        assert_eq!(m.tap(row(FEED), 0), Tap::Nothing);
        assert!(m.entries().is_empty());
    }

    #[test]
    fn undo_takes_back_the_last_change_once() {
        let mut m = Model::new();
        assert_eq!(m.tap(Some(Target::Undo), NOON), Tap::Nothing);
        m.tap(row(FEED), NOON);
        m.tap(row(SLEEP), NOON + 1);
        assert_eq!(m.tap(Some(Target::Undo), NOON + 2), Tap::Undone);
        assert_eq!(m.entries().len(), 1);
        assert!(!m.can_undo());
        assert_eq!(m.tap(Some(Target::Undo), NOON + 2), Tap::Nothing);
        m.tap(row(SLEEP), NOON + 3);
        m.tap(row(SLEEP), NOON + 60);
        m.tap(Some(Target::Undo), NOON + 61);
        assert!(m.asleep(), "the wake is taken back, the sleep goes on");
    }

    #[test]
    fn the_crown_walks_the_pages_and_stops_at_the_ends() {
        let mut m = Model::new();
        m.turn(-1);
        assert_eq!(m.page, Page::Log);
        m.turn(5);
        assert_eq!(m.page, Page::Today, "nothing logged: no history and nothing to clear");
        for i in 0..3 {
            m.page = Page::Log;
            m.tap(row(FEED), NOON + i);
        }
        m.page = Page::Log;
        m.turn(2);
        assert_eq!(m.page, Page::History(0));
        m.turn(2);
        assert_eq!(m.page, Page::History(2));
        m.turn(1);
        assert_eq!(m.page, Page::Clear);
        m.turn(9);
        assert_eq!(m.page, Page::Clear);
        m.turn(-100);
        assert_eq!(m.page, Page::Log);
    }

    #[test]
    fn the_history_goes_back_thirty() {
        let mut m = Model::new();
        for i in 0..40 {
            m.tap(row(DIAPER), NOON + i);
        }
        assert_eq!(m.history_len(), HISTORY);
        m.turn(100);
        assert_eq!(m.page, Page::Clear);
        m.turn(-1);
        assert_eq!(m.page, Page::History(HISTORY - 1));
        assert_eq!(m.newest(HISTORY - 1).unwrap().start, NOON + 10);
    }

    #[test]
    fn remove_takes_the_shown_entry_and_undo_puts_it_back() {
        let mut m = Model::new();
        m.tap(row(FEED), NOON);
        m.tap(row(DIAPER), NOON + 1);
        m.tap(row(SLEEP), NOON + 2);
        m.page = Page::History(1);
        assert_eq!(m.tap(Some(Target::Remove), NOON + 3), Tap::Removed);
        let kinds: Vec<u8> = m.entries().iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [FEED, SLEEP]);
        assert_eq!(m.page, Page::History(1), "the next older one is shown");
        assert_eq!(m.tap(Some(Target::Remove), NOON + 3), Tap::Removed);
        assert_eq!(m.page, Page::History(0));
        m.page = Page::Log;
        m.tap(Some(Target::Undo), NOON + 4);
        let kinds: Vec<u8> = m.entries().iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [FEED, SLEEP]);
        m.page = Page::History(0);
        m.tap(Some(Target::Remove), NOON + 5);
        m.tap(Some(Target::Remove), NOON + 5);
        assert!(m.entries().is_empty());
        assert_eq!(m.page, Page::Today);
        assert_eq!(m.tap(Some(Target::Remove), NOON + 5), Tap::Nothing);
    }

    #[test]
    fn clear_asks_first_and_the_crown_or_keep_cancels() {
        let mut m = Model::new();
        m.tap(row(FEED), NOON);
        m.page = Page::Clear;
        assert_eq!(m.tap(Some(Target::Clear), NOON), Tap::Asked);
        assert_eq!(m.tap(Some(Target::Keep), NOON), Tap::Kept);
        assert_eq!(m.entries().len(), 1);
        m.tap(Some(Target::Clear), NOON);
        m.turn(-1);
        assert!(!m.confirming);
        m.turn(1);
        assert_eq!(m.tap(Some(Target::Keep), NOON), Tap::Nothing, "no question asked");
        m.tap(Some(Target::Clear), NOON);
        assert_eq!(m.tap(Some(Target::Clear), NOON), Tap::Cleared);
        assert!(m.entries().is_empty());
        assert_eq!(m.page, Page::Log);
        assert!(!m.can_undo());
    }

    #[test]
    fn the_oldest_goes_when_full() {
        let mut m = Model::new();
        for i in 0..CAP as u32 + 5 {
            m.tap(row((i % 2) as u8), NOON + i);
        }
        assert_eq!(m.entries().len(), CAP);
        assert_eq!(m.entries()[0].start, NOON + 5);
        let newest = m.entries()[CAP - 2];
        m.tap(Some(Target::Undo), NOON + 700);
        assert_eq!(m.entries().len(), CAP, "undo brings back the entry the last one pushed out");
        assert_eq!(m.entries()[0].start, NOON + 4);
        assert_eq!(m.entries()[CAP - 1], newest);
    }

    #[test]
    fn saves_and_loads_the_full_log_within_the_blob() {
        let mut m = Model::new();
        for i in 0..CAP as u32 - 1 {
            m.tap(row((i % 2) as u8), NOON + i);
        }
        m.tap(row(SLEEP), NOON + 700);
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        assert_eq!(n, BLOB_MAX - 1, "no clock byte until the phone answered");
        assert!(BLOB_MAX <= 4096);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.entries(), m.entries());
        assert!(back.asleep());
        back.tap(row(SLEEP), NOON + 800);
        let n = back.save(&mut out);
        let mut again = Model::new();
        again.load(&out[..n]);
        assert_eq!(again.entries().last().unwrap().end, NOON + 800);
    }

    #[test]
    fn a_bad_blob_loads_nothing() {
        let mut m = Model::new();
        m.tap(row(FEED), NOON);
        m.load(b"XX\x00\x00");
        m.load(b"B1\x02\x00\x01\x02");
        m.load(b"B1");
        assert_eq!(m.entries().len(), 1);
        m.load(b"B1\x00\x00");
        assert!(m.entries().is_empty());
    }

    #[test]
    fn keeps_the_clock_after_the_log_and_reads_old_blobs() {
        let mut m = Model::new();
        m.tap(row(FEED), NOON);
        assert_eq!(m.hours(), Hours::Twelve);
        let mut out = [0u8; BLOB_MAX];
        let old = m.save(&mut out);
        m.clock = Some(Hours::TwentyFour);
        let n = m.save(&mut out);
        assert_eq!(n, old + 1);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!((back.clock, back.entries()), (Some(Hours::TwentyFour), m.entries()));
        let mut back = Model::new();
        back.load(&out[..old]);
        assert_eq!((back.clock, back.entries().len()), (None, 1), "a blob from before the choice");
    }
}
