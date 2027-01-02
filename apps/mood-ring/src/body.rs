//! What the body says: how wound up or settled the wearer is, from heart rate against their own resting rate, read
//! only while the wrist is still. No screen and no `Api` here, so the computer tests it.
//!
//! - The resting rate is learned over days. It follows a low reading down within a minute or so and a high one up
//!   over hours, so it settles near the wearer's resting rate and a stressful afternoon barely moves it.
//! - The wrist has to be still for [`SETTLE_MS`] before a heart rate counts: a walk, stairs or a workout raise the
//!   heart without any feeling behind it.
//! - The level is how far the current rate is above the resting one: 0 at or below it, 100 at [`FULL_BPM`] above.

/// How long the wrist has to be still before a heart rate counts, in ms.
pub const SETTLE_MS: u32 = 90_000;
/// Beats per minute above the resting rate that make a full level.
pub const FULL_BPM: u32 = 25;
/// Seconds of still readings before the resting rate is taken as learned.
pub const LEARN_S: u32 = 30 * 60;
/// A reading older than this is shown dimmed, in ms.
pub const STALE_MS: u32 = 20 * 60_000;
/// Average wrist movement (mg per sample, change between samples) above which the wearer is moving.
const MOVING_MG: u32 = 60;
/// Resting rates outside this range are a bad reading.
const LOW_BPM: u32 = 35;
const HIGH_BPM: u32 = 120;
/// Fixed point of the resting and smoothed rates: bpm << 16.
const FX: u32 = 16;

/// What the face shows under the mood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Off the wrist, or no reading yet.
    NoReading,
    /// The wrist moved within [`SETTLE_MS`]: a walk, stairs.
    Moving,
    /// The sensors just started and the wrist has not moved: waiting out [`SETTLE_MS`] before trusting a reading.
    Settling,
    /// A level from still readings, while the resting rate is still being learned.
    Learning(u8),
    /// A level from still readings.
    Level(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Body {
    /// The learned resting rate, bpm << 16; 0 = none yet.
    pub resting: u32,
    /// Seconds of still readings so far (saturating).
    pub learned_s: u32,
    /// Heart rate smoothed over the last ~8 readings, bpm << 16; 0 = none.
    hr: u32,
    worn: bool,
    /// Wrist movement: average change between samples in mg, << 3.
    activity: u32,
    last: Option<[i16; 3]>,
    /// `now` when the wrist last moved, or when the first sample came; `None` = no sample yet.
    moved_at: Option<u32>,
    /// Whether it moved since the accelerometer started (else `moved_at` is only the start).
    moved: bool,
    /// Whether any motion sample came: without an accelerometer every reading counts.
    motion_seen: bool,
    /// Last level read while still, and when.
    level: Option<(u8, u32)>,
    /// The heart sensor runs and has not answered yet: the first reading takes a few seconds.
    waiting: bool,
}

impl Body {
    pub fn new(resting: u32, learned_s: u32) -> Body {
        let resting = if (LOW_BPM << FX..=HIGH_BPM << FX).contains(&resting) { resting } else { 0 };
        Body { resting, learned_s: if resting == 0 { 0 } else { learned_s }, ..Body::default() }
    }

    /// One accelerometer sample (mg).
    pub fn motion(&mut self, a: [i16; 3], now: u32) {
        self.motion_seen = true;
        if let Some(p) = self.last {
            let jerk: u32 = (0..3).map(|i| (i32::from(a[i]) - i32::from(p[i])).unsigned_abs()).sum();
            // average over ~8 samples (about 1.6 s at 5 a second)
            self.activity = self.activity - self.activity / 8 + jerk.min(4000);
            if self.activity / 8 > MOVING_MG {
                self.moved_at = Some(now);
                self.moved = true;
            }
        } else {
            self.moved_at = Some(now); // no history yet: wait the settle time
            self.moved = false;
        }
        self.last = Some(a);
    }

    /// The accelerometer went off: the next sample starts a fresh history.
    pub fn motion_off(&mut self) {
        self.last = None;
        self.activity = 0;
    }

    /// Whether the wrist has been still for [`SETTLE_MS`] at `now`.
    pub fn still(&self, now: u32) -> bool {
        if !self.motion_seen {
            return true;
        }
        match self.moved_at {
            Some(t) => now.wrapping_sub(t) >= SETTLE_MS,
            None => true,
        }
    }

    /// The heart sensor was turned on: until a reading or a bare wrist comes, the state is [`State::Settling`].
    pub fn heart_on(&mut self) {
        self.waiting = true;
    }

    /// One `HEART` event: `bpm` 0 = no reading, `worn` = on the wrist. Returns whether the resting rate moved.
    pub fn heart(&mut self, bpm: i16, worn: bool, now: u32) -> bool {
        self.worn = worn;
        if !worn || bpm > 0 {
            self.waiting = false;
        }
        let bpm = u32::from(bpm.max(0) as u16);
        if !worn || bpm == 0 {
            self.hr = 0;
            return false;
        }
        let x = bpm.clamp(30, 220) << FX;
        self.hr = if self.hr == 0 { x } else { self.hr - self.hr / 8 + x / 8 };
        if !self.still(now) {
            return false;
        }
        let before = self.resting;
        let hr = self.hr;
        if (LOW_BPM << FX..=HIGH_BPM << FX).contains(&hr) {
            self.resting = match self.resting {
                0 => hr,
                // down within a minute or so, up over hours of still readings
                r if hr < r => r - (r - hr) / 64,
                r => r + (hr - r) / 16_384,
            };
            self.learned_s = self.learned_s.saturating_add(1);
        }
        self.level = Some((level(self.hr, self.resting), now));
        self.resting >> FX != before >> FX
    }

    /// The sensor went off or the wrist is bare: no current reading.
    pub fn heart_off(&mut self) {
        self.hr = 0;
        self.waiting = false;
    }

    pub fn learned(&self) -> bool {
        self.resting != 0 && self.learned_s >= LEARN_S
    }

    /// A level saved before a restart, read `age_ms` before `now`; a reading taken since wins.
    pub fn restore_level(&mut self, level: u8, age_ms: u32, now: u32) {
        if self.level.is_none() && age_ms < STALE_MS * 3 {
            self.level = Some((level.min(100), now.wrapping_sub(age_ms)));
        }
    }

    /// The last still level and its age in ms, if any.
    pub fn last_level(&self, now: u32) -> Option<(u8, u32)> {
        self.level.map(|(l, at)| (l, now.wrapping_sub(at)))
    }

    /// What to show now.
    pub fn state(&self, now: u32) -> State {
        if self.hr != 0 && !self.still(now) {
            return if self.moved { State::Moving } else { State::Settling };
        }
        match self.level {
            Some((l, at)) if self.hr != 0 || now.wrapping_sub(at) < STALE_MS * 3 => {
                if self.learned() { State::Level(l) } else { State::Learning(l) }
            }
            _ if self.hr != 0 || self.waiting => State::Settling,
            _ => State::NoReading,
        }
    }
}

/// 0..=100: how far `hr` is above `resting`, both bpm << 16.
pub fn level(hr: u32, resting: u32) -> u8 {
    if resting == 0 || hr <= resting {
        return 0;
    }
    ((hr - resting) * 100 / (FULL_BPM << FX)).min(100) as u8
}

/// The ring's color for a level, RGB 0xRRGGBB: deep blue when settled, through green and amber, to red when keyed up.
pub fn ring_rgb(level: u8) -> u32 {
    const STOPS: [(u32, [u32; 3]); 4] =
        [(0, [40, 80, 235]), (35, [30, 200, 150]), (70, [255, 170, 30]), (100, [240, 55, 45])];
    let l = u32::from(level.min(100));
    let i = STOPS.iter().rposition(|s| s.0 <= l).unwrap_or(0).min(STOPS.len() - 2);
    let ((l0, a), (l1, b)) = (STOPS[i], STOPS[i + 1]);
    let t = (l - l0) * 256 / (l1 - l0);
    let ch = |k: usize| (a[k] * (256 - t) + b[k] * t) / 256;
    ch(0) << 16 | ch(1) << 8 | ch(2)
}

/// The same while the resting rate is still being learned.
pub fn learning_word(level: u8) -> &'static str {
    match level {
        0..=19 => "Settled, learning",
        20..=44 => "Steady, learning",
        45..=69 => "Lifted, learning",
        _ => "Wound up, learning",
    }
}

/// One word for a level. None of them is a mood name: the ring says how strong, the wearer says which.
pub fn level_word(level: u8) -> &'static str {
    match level {
        0..=19 => "Settled",
        20..=44 => "Steady",
        45..=69 => "Lifted",
        _ => "Wound up",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u32 = 1000;

    /// A still wrist for `secs` seconds from `t`, 5 samples and 1 heart reading a second.
    fn still(b: &mut Body, t: &mut u32, secs: u32, bpm: i16) {
        for _ in 0..secs {
            for _ in 0..5 {
                b.motion([10, -20, 1000], *t);
                *t += 200;
            }
            b.heart(bpm, true, *t);
        }
    }

    fn walk(b: &mut Body, t: &mut u32, secs: u32, bpm: i16) {
        for i in 0..secs * 5 {
            let s = if i % 2 == 0 { 400 } else { -400 };
            b.motion([s, 200, 1000 + s], *t);
            *t += 200;
            if i % 5 == 4 {
                b.heart(bpm, true, *t);
            }
        }
    }

    #[test]
    fn learns_the_resting_rate_and_reads_settled_there() {
        let mut b = Body::new(0, 0);
        let mut t = 0;
        still(&mut b, &mut t, 100, 80); // first still readings start it high
        still(&mut b, &mut t, 600, 62);
        assert_eq!(b.resting >> FX, 62);
        assert!(matches!(b.state(t), State::Learning(0..=5)));
        assert_eq!(learning_word(3), "Settled, learning");
        still(&mut b, &mut t, LEARN_S, 62);
        assert_eq!(b.state(t), State::Level(0));
    }

    #[test]
    fn a_raised_heart_at_rest_reads_wound_up_and_barely_moves_the_resting_rate() {
        let mut b = Body::new(60 << FX, LEARN_S);
        let mut t = 0;
        still(&mut b, &mut t, 120, 60);
        still(&mut b, &mut t, 600, 85);
        assert!(matches!(b.state(t), State::Level(90..=100)), "{:?}", b.state(t));
        assert!(b.resting >> FX <= 61, "resting rose to {}", b.resting >> FX);
        assert_eq!(level_word(100), "Wound up");
    }

    #[test]
    fn a_walk_is_not_stress() {
        let mut b = Body::new(60 << FX, LEARN_S);
        let mut t = 0;
        still(&mut b, &mut t, 120, 62);
        assert!(matches!(b.state(t), State::Level(0..=19)));
        walk(&mut b, &mut t, 300, 110);
        assert_eq!(b.state(t), State::Moving);
        assert_eq!(b.resting >> FX, 60, "the walk taught the resting rate");
        // just stopped: the heart is still high, the wrist only just still
        still(&mut b, &mut t, 60, 100);
        assert_eq!(b.state(t), State::Moving);
        // the sensors stop and start again: a fresh history, still wrist, waiting out the settle time
        b.motion_off();
        still(&mut b, &mut t, 30, 63);
        assert_eq!(b.state(t), State::Settling);
        still(&mut b, &mut t, 300, 63);
        assert!(matches!(b.state(t), State::Level(0..=19)), "{:?}", b.state(t));
    }

    #[test]
    fn off_the_wrist_is_no_reading() {
        let mut b = Body::new(60 << FX, LEARN_S);
        let mut t = 0;
        assert_eq!(b.state(t), State::NoReading);
        b.heart_on();
        assert_eq!(b.state(t), State::Settling, "the first reading takes a few seconds");
        b.heart(0, true, t);
        assert_eq!(b.state(t), State::Settling, "on the wrist, no reading yet");
        still(&mut b, &mut t, 120, 0);
        assert_eq!(b.state(t), State::Settling);
        b.heart(70, false, t);
        assert_eq!(b.state(t), State::NoReading, "off the wrist");
        b.heart_off();
        b.heart(0, true, t);
        assert_eq!(b.state(t), State::NoReading, "the sensor is off");
    }

    #[test]
    fn a_reading_holds_for_a_while_after_the_sensor_stops() {
        let mut b = Body::new(60 << FX, LEARN_S);
        let mut t = 0;
        still(&mut b, &mut t, 120, 72);
        b.heart_off();
        let l = b.last_level(t).unwrap().0;
        assert!((45..=48).contains(&l), "{l}");
        assert_eq!(b.state(t + 10 * 60 * S), State::Level(l));
        assert_eq!(b.last_level(t + STALE_MS + S).map(|x| x.1 > STALE_MS), Some(true));
        assert_eq!(b.state(t + STALE_MS * 3 + S), State::NoReading);
    }

    #[test]
    fn a_saved_level_survives_a_restart_until_stale() {
        let mut b = Body::new(60 << FX, LEARN_S);
        b.restore_level(40, 5 * 60 * S, 100 * 60 * S);
        assert_eq!(b.state(100 * 60 * S), State::Level(40));
        let mut b = Body::new(60 << FX, LEARN_S);
        b.restore_level(40, STALE_MS * 3, 100 * 60 * S);
        assert_eq!(b.state(100 * 60 * S), State::NoReading);
    }

    #[test]
    fn no_accelerometer_means_every_reading_counts() {
        let mut b = Body::new(60 << FX, LEARN_S);
        b.heart(75, true, 0);
        assert!(matches!(b.state(0), State::Level(_)));
    }

    #[test]
    fn bad_saved_resting_rates_start_over() {
        assert_eq!(Body::new(10 << FX, 999).resting, 0);
        assert_eq!(Body::new(10 << FX, 999).learned_s, 0);
        assert_eq!(Body::new(58 << FX, 999).resting, 58 << FX);
    }

    #[test]
    fn ring_runs_blue_green_amber_red() {
        assert_eq!(ring_rgb(0), 0x2850EB);
        assert_eq!(ring_rgb(100), 0xF0372D);
        let mid = ring_rgb(35);
        assert!(mid >> 8 & 0xFF > 150, "green at the middle: {mid:06x}");
        let amber = ring_rgb(70);
        assert!(amber >> 16 > 200 && amber >> 8 & 0xFF > 120);
        for l in 0..=100 {
            let _ = ring_rgb(l);
        }
        assert_eq!(level(0, 60 << FX), 0);
        assert_eq!(level(70 << FX, 60 << FX), 40);
    }
}
