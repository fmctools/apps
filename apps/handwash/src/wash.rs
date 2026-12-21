//! The wash: a 20-second countdown that runs while the hands scrub, the day's count, and the blob they are saved in.
//! Pure logic, no SDK calls, so `cargo test -p handwash` runs it on the Mac.

pub const WASH_MS: u32 = 20_000;
/// A wash paused this long starts over at 20.
pub const GIVE_UP_MS: u32 = 60_000;
/// After the buzz, "Done" stays until the hands have been still this long.
pub const DONE_MS: u32 = 3_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Waiting for scrubbing or a tap.
    Ready,
    Running,
    Paused,
    Done,
}

/// What the app must do after a step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    None,
    /// It just started or went on: a short tick.
    Started,
    /// It just finished: the long buzz, one more wash today.
    Finished,
}

#[derive(Clone, Copy, Debug)]
pub struct Wash {
    pub phase: Phase,
    /// What is left of the 20 seconds.
    left: u32,
    /// Started or paused by a tap: the countdown then ignores the hands until the next tap.
    by_hand: bool,
    /// When the phase last changed or the countdown last moved.
    at: u32,
}

impl Default for Wash {
    fn default() -> Self {
        Wash { phase: Phase::Ready, left: WASH_MS, by_hand: false, at: 0 }
    }
}

fn since(now: u32, then: u32) -> u32 {
    now.wrapping_sub(then)
}

impl Wash {
    /// Milliseconds left, as of `now`.
    pub fn left(&self, now: u32) -> u32 {
        match self.phase {
            Phase::Running => self.left.saturating_sub(since(now, self.at)),
            Phase::Done => 0,
            _ => self.left,
        }
    }

    /// Whole seconds shown: 20 at the start, 1 in the last second, 0 when done.
    pub fn seconds(&self, now: u32) -> u32 {
        self.left(now).div_ceil(1000)
    }

    /// The ring, 0..=100: full at the start, empty when done.
    pub fn ring(&self, now: u32) -> i32 {
        (self.left(now) * 100).div_ceil(WASH_MS) as i32
    }

    fn run(&mut self, now: u32, by_hand: bool) -> Cue {
        if self.phase == Phase::Done {
            self.left = WASH_MS;
        }
        self.phase = Phase::Running;
        self.by_hand = by_hand;
        self.at = now;
        Cue::Started
    }

    fn hold(&mut self, now: u32, by_hand: bool) {
        self.left = self.left(now);
        self.phase = Phase::Paused;
        self.by_hand = by_hand;
        self.at = now;
    }

    /// A step of time, with what the scrub detector says now. Call it on every event and timeout.
    pub fn step(&mut self, now: u32, scrubbing: bool) -> Cue {
        match self.phase {
            Phase::Ready if scrubbing => self.run(now, false),
            Phase::Running if self.left(now) == 0 => {
                self.phase = Phase::Done;
                self.left = 0;
                self.at = now;
                Cue::Finished
            }
            Phase::Running if !scrubbing && !self.by_hand => {
                self.hold(now, false);
                Cue::None
            }
            // scrubbing goes on after any pause, a tap's too: a stray tap never latches the timer off
            Phase::Paused if scrubbing => self.run(now, false),
            Phase::Paused if since(now, self.at) >= GIVE_UP_MS => {
                *self = Wash { at: now, ..Wash::default() };
                Cue::None
            }
            // Done stays while the hands keep going, so a long wash is counted once
            Phase::Done if scrubbing => {
                self.at = now;
                Cue::None
            }
            Phase::Done if since(now, self.at) >= DONE_MS => {
                *self = Wash { at: now, ..Wash::default() };
                Cue::None
            }
            _ => Cue::None,
        }
    }

    /// A tap: start or go on by hand, or pause.
    pub fn tap(&mut self, now: u32) -> Cue {
        match self.phase {
            Phase::Running => {
                self.hold(now, true);
                Cue::None
            }
            _ => self.run(now, true),
        }
    }

    /// A stock popup covers the app: the countdown holds, and goes on the way it was started (scrubbing, or a tap).
    pub fn interrupt(&mut self, now: u32) {
        if self.phase == Phase::Running {
            self.hold(now, self.by_hand);
        }
    }

    /// When the next [`Wash::step`] has something to do (a second ticks over, it ends, it gives up), if ever.
    pub fn wake_in(&self, now: u32) -> Option<u32> {
        match self.phase {
            Phase::Running => {
                let left = self.left(now);
                Some(if left % 1000 == 0 { 1000.min(left.max(1)) } else { left % 1000 })
            }
            Phase::Paused => Some(GIVE_UP_MS.saturating_sub(since(now, self.at)).max(1)),
            Phase::Done => Some(DONE_MS.saturating_sub(since(now, self.at)).max(1)),
            Phase::Ready => None,
        }
    }

    /// The word under the countdown. `sensor`: the watch feels scrubbing; without it only a tap starts the timer.
    pub fn label(&self, sensor: bool) -> &'static str {
        match self.phase {
            Phase::Ready if !sensor => "Tap to start",
            Phase::Ready => "Ready",
            Phase::Running => "Washing",
            Phase::Paused => "Paused",
            Phase::Done => "Done",
        }
    }
}

/// A calendar day.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Day {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

/// Washes counted on one day.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Tally {
    pub day: Day,
    pub count: u16,
}

pub const BLOB_LEN: usize = 9;
const MAGIC: [u8; 2] = *b"HW";
const VERSION: u8 = 1;

impl Tally {
    /// The count for `today`: the stored one if it is from today, else 0. Without a clock, the stored count.
    pub fn today(&self, today: Option<Day>) -> u16 {
        match today {
            Some(d) if d != self.day => 0,
            _ => self.count,
        }
    }

    /// One more wash today.
    pub fn add(&mut self, today: Option<Day>) {
        self.count = self.today(today).saturating_add(1).min(999);
        if let Some(d) = today {
            self.day = d;
        }
    }

    /// `"HW"`, version, year, month, day, count.
    pub fn encode(&self) -> [u8; BLOB_LEN] {
        let y = self.day.year.to_le_bytes();
        let c = self.count.to_le_bytes();
        [MAGIC[0], MAGIC[1], VERSION, y[0], y[1], self.day.month, self.day.day, c[0], c[1]]
    }

    /// A blob that is not ours loads as nothing counted.
    pub fn decode(b: &[u8]) -> Tally {
        if b.len() != BLOB_LEN || b[..2] != MAGIC || b[2] != VERSION {
            return Tally::default();
        }
        Tally {
            day: Day { year: u16::from_le_bytes([b[3], b[4]]), month: b[5], day: b[6] },
            count: u16::from_le_bytes([b[7], b[8]]).min(999),
        }
    }
}

/// "Today 12", without a heap.
pub fn today_label(count: u16, buf: &mut [u8; 9]) -> &str {
    buf[..6].copy_from_slice(b"Today ");
    let n = count.min(999);
    let digits = if n >= 100 { 3 } else if n >= 10 { 2 } else { 1 };
    for i in 0..digits {
        buf[5 + digits - i] = b'0' + (n / 10u16.pow(i as u32) % 10) as u8;
    }
    core::str::from_utf8(&buf[..6 + digits]).unwrap_or("")
}

/// The countdown, "20" to "0".
pub fn seconds_label(s: u32, buf: &mut [u8; 2]) -> &str {
    let s = s.min(99) as u8;
    if s >= 10 {
        *buf = [b'0' + s / 10, b'0' + s % 10];
        core::str::from_utf8(buf).unwrap_or("")
    } else {
        buf[0] = b'0' + s;
        core::str::from_utf8(&buf[..1]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubbing_counts_down_pauses_and_finishes() {
        let mut w = Wash::default();
        assert_eq!(w.step(0, false), Cue::None);
        assert_eq!((w.phase, w.seconds(0), w.ring(0)), (Phase::Ready, 20, 100));
        assert_eq!(w.step(1000, true), Cue::Started);
        assert_eq!(w.seconds(1500), 20);
        assert_eq!(w.seconds(11_000), 10);
        assert_eq!(w.step(11_000, false), Cue::None);
        assert_eq!(w.phase, Phase::Paused);
        assert_eq!(w.seconds(40_000), 10, "a pause keeps what is left");
        assert_eq!(w.step(40_000, true), Cue::Started);
        assert_eq!(w.step(49_999, true), Cue::None);
        assert_eq!(w.seconds(49_999), 1);
        assert_eq!(w.step(50_000, true), Cue::Finished);
        assert_eq!((w.phase, w.ring(50_000), w.label(true)), (Phase::Done, 0, "Done"));
        // still scrubbing: done stays, no second count
        assert_eq!(w.step(60_000, true), Cue::None);
        assert_eq!(w.step(62_000, false), Cue::None);
        assert_eq!(w.phase, Phase::Done);
        assert_eq!(w.step(63_000, false), Cue::None);
        assert_eq!(w.phase, Phase::Ready);
        assert_eq!(w.seconds(63_000), 20);
    }

    #[test]
    fn a_tap_runs_it_without_scrubbing_and_a_second_tap_pauses() {
        let mut w = Wash::default();
        assert_eq!(w.tap(0), Cue::Started);
        assert_eq!(w.step(5000, false), Cue::None);
        assert_eq!((w.phase, w.seconds(5000)), (Phase::Running, 15));
        assert_eq!(w.tap(5000), Cue::None);
        assert_eq!(w.phase, Phase::Paused);
        assert_eq!(w.step(6000, false), Cue::None, "paused by hand: it holds while the hands are still");
        assert_eq!(w.phase, Phase::Paused);
        assert_eq!(w.tap(7000), Cue::Started);
        assert_eq!(w.step(22_000, false), Cue::Finished);
        assert_eq!(w.tap(22_500), Cue::Started, "a tap on Done starts a new one");
        assert_eq!(w.seconds(22_500), 20);
    }

    #[test]
    fn a_popup_holds_the_countdown() {
        let mut w = Wash::default();
        w.step(0, true);
        w.interrupt(4000);
        assert_eq!((w.phase, w.seconds(9000)), (Phase::Paused, 16));
        assert_eq!(w.step(9000, true), Cue::Started, "scrubbing again goes on");
        let mut w = Wash::default();
        w.tap(0);
        w.interrupt(4000);
        assert_eq!(w.step(9000, false), Cue::None, "started by hand: still hands keep it held");
        assert_eq!(w.tap(9000), Cue::Started);
    }

    #[test]
    fn a_long_pause_starts_over() {
        let mut w = Wash::default();
        w.step(0, true);
        w.step(8000, false);
        assert_eq!(w.step(8000 + GIVE_UP_MS - 1, false), Cue::None);
        assert_eq!(w.phase, Phase::Paused);
        w.step(8000 + GIVE_UP_MS, false);
        assert_eq!((w.phase, w.seconds(70_000)), (Phase::Ready, 20));
    }

    #[test]
    fn wake_in_lands_on_the_next_second_and_the_end() {
        let mut w = Wash::default();
        assert_eq!(w.wake_in(0), None);
        w.step(0, true);
        assert_eq!(w.wake_in(0), Some(1000));
        assert_eq!(w.wake_in(300), Some(700));
        assert_eq!(w.wake_in(19_500), Some(500));
        assert_eq!(w.wake_in(25_000), Some(1), "overdue: step at once");
    }

    #[test]
    fn the_count_starts_over_each_day() {
        let mon = Day { year: 2026, month: 12, day: 14 };
        let tue = Day { year: 2026, month: 12, day: 15 };
        let mut t = Tally::default();
        t.add(Some(mon));
        t.add(Some(mon));
        assert_eq!(t.today(Some(mon)), 2);
        assert_eq!(t.today(Some(tue)), 0);
        t.add(Some(tue));
        assert_eq!((t.day, t.count), (tue, 1));
        t.add(None);
        assert_eq!(t.today(None), 2, "no clock: keep counting");
    }

    #[test]
    fn the_blob_round_trips_and_junk_loads_as_nothing() {
        let t = Tally { day: Day { year: 2026, month: 12, day: 18 }, count: 7 };
        assert_eq!(Tally::decode(&t.encode()), t);
        assert_eq!(Tally::decode(b""), Tally::default());
        assert_eq!(Tally::decode(b"FT\x01\x00\x05"), Tally::default());
        let mut bad = t.encode();
        bad[2] = 9;
        assert_eq!(Tally::decode(&bad), Tally::default());
    }

    #[test]
    fn labels() {
        assert_eq!(today_label(0, &mut [0; 9]), "Today 0");
        assert_eq!(today_label(42, &mut [0; 9]), "Today 42");
        assert_eq!(today_label(5000, &mut [0; 9]), "Today 999");
        assert_eq!(seconds_label(20, &mut [0; 2]), "20");
        assert_eq!(seconds_label(7, &mut [0; 2]), "7");
        assert_eq!(seconds_label(0, &mut [0; 2]), "0");
    }

    #[test]
    fn a_stray_tap_does_not_latch_the_timer_off() {
        let mut w = Wash::default();
        w.step(0, true);
        assert_eq!(w.tap(3000), Cue::None, "a stray tap mid-wash");
        assert_eq!(w.phase, Phase::Paused);
        assert_eq!(w.step(3200, true), Cue::Started, "the hands are still scrubbing: it goes on");
        assert_eq!(w.step(8000, true), Cue::None);
        assert_eq!(w.seconds(8000), 13, "3 s, the stray tap's 0.2 s held, then 4.8 s");
        assert_eq!(w.step(8000, false), Cue::None, "and holds when they stop, as a scrubbing wash does");
        assert_eq!(w.phase, Phase::Paused);
    }

    #[test]
    fn without_a_sensor_ready_says_tap_to_start() {
        let w = Wash::default();
        assert_eq!(w.label(false), "Tap to start");
        assert_eq!(w.label(true), "Ready");
        let mut w = Wash::default();
        w.tap(0);
        assert_eq!(w.label(false), "Washing");
    }
}
