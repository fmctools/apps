//! Rows knitted or crocheted, and the pattern repeat they fall in.

/// The saved blob: the magic, the rows, the rows in a repeat.
const MAGIC: &[u8; 2] = b"W1";
pub const BLOB_LEN: usize = 5;
pub const MAX_ROWS: i32 = 9999;
const LENGTH_MIN: i32 = 2;
const LENGTH_MAX: i32 = 99;
/// How long "Sure?" waits for the second tap on Reset, in milliseconds.
pub const ASK_MS: u32 = 6000;

/// Where a tap landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// Above the buttons: one more row.
    Row,
    /// The left button: set the repeat's length.
    Repeat,
    /// The right button: reset, after a second tap.
    Reset,
    /// The button on the repeat screen.
    Done,
}

/// What a tap did, for the motor and the storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Nothing,
    /// Only the screen changed.
    Shown,
    /// A row: `true` when it ends a repeat.
    Row(bool),
    /// The count changed without a row being added.
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub rows: u16,
    /// Rows in one repeat of the pattern.
    pub length: u8,
    /// The crown sets the repeat's length instead of the rows. Not saved.
    pub setting: bool,
    /// When Reset asked "Sure?", in the clock's milliseconds. Not saved.
    pub asked: Option<u32>,
}

impl Count {
    pub fn new() -> Count {
        Count { rows: 0, length: 8, setting: false, asked: None }
    }

    /// When "Sure?" stops waiting, if it is up.
    pub fn ask_ends(&self) -> Option<u32> {
        self.asked.map(|t| t.wrapping_add(ASK_MS))
    }

    /// Takes "Sure?" back once it has waited long enough. `true` if it went.
    pub fn expire(&mut self, now: u32) -> bool {
        let due = self.ask_ends().is_some_and(|t| (now.wrapping_sub(t) as i32) >= 0);
        if due {
            self.asked = None;
        }
        due
    }

    /// The repeat the last row is in and its row in it, from 1; `None` before the first row.
    pub fn place(&self) -> Option<(u32, u32)> {
        let (rows, length) = (u32::from(self.rows), u32::from(self.length));
        (rows > 0).then(|| (rows.div_ceil(length), (rows - 1) % length + 1))
    }

    fn set_rows(&mut self, n: i32) {
        self.rows = n.clamp(0, MAX_ROWS) as u16;
    }

    /// A tap at `now` milliseconds.
    pub fn tap(&mut self, t: Tap, now: u32) -> Did {
        self.expire(now);
        match (self.setting, t) {
            (true, Tap::Done) => {
                self.setting = false;
                Did::Shown
            }
            (true, _) | (false, Tap::Done) => Did::Nothing,
            (false, Tap::Row) => {
                self.asked = None;
                self.set_rows(i32::from(self.rows) + 1);
                Did::Row(self.place().is_some_and(|(_, row)| row == u32::from(self.length)))
            }
            (false, Tap::Repeat) => {
                self.setting = true;
                self.asked = None;
                Did::Shown
            }
            (false, Tap::Reset) if self.asked.is_some() => {
                self.rows = 0;
                self.asked = None;
                Did::Changed
            }
            (false, Tap::Reset) => {
                self.asked = Some(now);
                Did::Shown
            }
        }
    }

    /// The crown: the rows, or the repeat's length while setting it.
    pub fn turn(&mut self, steps: i32) {
        self.asked = None;
        if self.setting {
            self.length = (i32::from(self.length) + steps).clamp(LENGTH_MIN, LENGTH_MAX) as u8;
        } else {
            self.set_rows(i32::from(self.rows) + steps);
        }
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2..4].copy_from_slice(&self.rows.to_le_bytes());
        out[4] = self.length;
        BLOB_LEN
    }

    /// A blob that is not a sane count is ignored.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() != BLOB_LEN || &b[..2] != MAGIC {
            return;
        }
        let rows = u16::from_le_bytes([b[2], b[3]]);
        if i32::from(rows) <= MAX_ROWS && (LENGTH_MIN..=LENGTH_MAX).contains(&i32::from(b[4])) {
            self.rows = rows;
            self.length = b[4];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fall_into_repeats() {
        let mut c = Count::new();
        assert_eq!(c.place(), None);
        for _ in 0..7 {
            assert_eq!(c.tap(Tap::Row, 0), Did::Row(false));
        }
        assert_eq!(c.place(), Some((1, 7)));
        assert_eq!(c.tap(Tap::Row, 0), Did::Row(true));
        assert_eq!(c.place(), Some((1, 8)));
        c.tap(Tap::Row, 0);
        assert_eq!(c.place(), Some((2, 1)));
        c.turn(-20);
        assert_eq!(c.rows, 0);
        c.turn(12_000);
        assert_eq!(c.rows, 9999);
        c.tap(Tap::Row, 0);
        assert_eq!(c.rows, 9999);
    }

    #[test]
    fn repeat_length_on_its_own_screen() {
        let mut c = Count::new();
        c.tap(Tap::Row, 0);
        assert_eq!(c.tap(Tap::Repeat, 0), Did::Shown);
        assert!(c.setting);
        // taps away from Done do nothing there
        assert_eq!(c.tap(Tap::Row, 0), Did::Nothing);
        c.turn(-10);
        assert_eq!(c.length, 2);
        c.turn(200);
        assert_eq!(c.length, 99);
        c.turn(-95);
        assert_eq!((c.length, c.rows), (4, 1));
        assert_eq!(c.tap(Tap::Done, 0), Did::Shown);
        assert!(!c.setting);
        for _ in 0..3 {
            c.tap(Tap::Row, 0);
        }
        assert_eq!(c.place(), Some((1, 4)));
    }

    #[test]
    fn reset_asks_first() {
        let mut c = Count::new();
        c.turn(30);
        assert_eq!(c.tap(Tap::Reset, 0), Did::Shown);
        assert!(c.asked.is_some());
        // the crown or a row takes the question back
        c.turn(1);
        assert!(c.asked.is_none());
        c.tap(Tap::Reset, 0);
        c.tap(Tap::Row, 0);
        assert_eq!((c.asked, c.rows), (None, 32));
        c.tap(Tap::Reset, 0);
        assert_eq!(c.tap(Tap::Reset, 0), Did::Changed);
        assert_eq!((c.rows, c.asked), (0, None));
        c.tap(Tap::Reset, 0);
        c.tap(Tap::Repeat, 0);
        assert!(c.asked.is_none());
    }

    #[test]
    fn sure_gives_up_after_a_few_seconds() {
        let mut c = Count::new();
        c.turn(30);
        c.tap(Tap::Reset, 1000);
        assert!(!c.expire(1000 + ASK_MS - 1));
        assert_eq!(c.ask_ends(), Some(1000 + ASK_MS));
        assert!(c.expire(1000 + ASK_MS));
        assert!(c.asked.is_none());
        // a second tap on Reset after the wait asks again instead of resetting
        c.tap(Tap::Reset, 2000);
        assert_eq!(c.tap(Tap::Reset, 2000 + ASK_MS + 10), Did::Shown);
        assert_eq!(c.rows, 30);
        assert_eq!(c.tap(Tap::Reset, 2000 + ASK_MS + 500), Did::Changed);
        assert_eq!(c.rows, 0);
        // the clock wrapping round does not keep it up
        c.tap(Tap::Reset, u32::MAX - 100);
        assert!(c.expire(ASK_MS));
    }

    #[test]
    fn saves_and_loads() {
        let mut c = Count::new();
        c.turn(123);
        c.setting = true;
        c.turn(-3);
        let mut out = [0u8; BLOB_LEN];
        let n = c.save(&mut out);
        let mut back = Count::new();
        back.load(&out[..n]);
        assert_eq!((back.rows, back.length, back.setting), (123, 5, false));
        let mut bad = out;
        bad[4] = 1;
        let mut none = Count::new();
        none.load(&bad);
        assert_eq!(none, Count::new());
        bad = out;
        bad[2..4].copy_from_slice(&10_000u16.to_le_bytes());
        none.load(&bad);
        assert_eq!(none, Count::new());
    }
}
