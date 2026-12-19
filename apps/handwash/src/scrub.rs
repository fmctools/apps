//! Tells scrubbing hands from everything else, from the accelerometer alone (the Watch Pro 2 has no gyroscope).
//!
//! Scrubbing is a fast, steady back-and-forth of the wrist: about 3 to 5 swings a second, each well over 0.2 g, for
//! as long as the hands are washed. Each axis is high-passed (the sample minus a slow running mean, so gravity and
//! the arm's tilt drop out) and fed to a trigger with a dead band of +/-[`BAND`] mg; every crossing from one side
//! to the other is a flip. The detector looks at the last [`WINDOW`] samples (1.6 s at 25 a second):
//!
//! - on: [`ON_FLIPS`] flips on one axis (2.8 swings a second or more) that span at least [`SPAN`] samples, so one
//!   hard shake of the hand, however fast, is not enough;
//! - stays on while that axis keeps [`HOLD_FLIPS`] flips in the window, and goes off about a second after the
//!   hands stop.
//!
//! Walking swings the arm about once a second and bumps it twice a second at each step: too slow either way.
//! Integers only: floats are soft-float calls on the watch.

/// Samples a second the stock delivers.
pub const RATE: u32 = 25;
/// Dead band around the running mean, mg.
pub const BAND: i32 = 200;
/// How far back the detector looks, in samples.
pub const WINDOW: u32 = 40;
/// Flips in the window to start.
pub const ON_FLIPS: usize = 9;
/// Flips in the window to keep going.
pub const HOLD_FLIPS: usize = 6;
/// The flips that start it spread over at least this many samples (1 s).
pub const SPAN: u32 = 25;
/// The running mean follows the signal by 1/2^MEAN_SHIFT a sample (a time constant of about 0.3 s).
const MEAN_SHIFT: u32 = 3;
/// Flip times kept per axis: more than any window can hold at the fastest swing the sample rate shows.
const KEEP: usize = 24;

#[derive(Clone, Copy)]
struct Axis {
    /// Running mean in mg << 8.
    mean: i32,
    /// Which side of the band the signal was last seen on: -1, 1, or 0 before the first.
    side: i8,
    /// Sample numbers of the latest flips, a ring.
    flips: [u32; KEEP],
    head: usize,
    len: usize,
}

impl Axis {
    const fn new() -> Self {
        Axis { mean: 0, side: 0, flips: [0; KEEP], head: 0, len: 0 }
    }

    fn feed(&mut self, n: u32, v: i32, first: bool) {
        let v8 = v << 8;
        if first {
            self.mean = v8;
            return;
        }
        self.mean += (v8 - self.mean) >> MEAN_SHIFT;
        let hp = (v8 - self.mean) >> 8;
        let side = if hp > BAND {
            1
        } else if hp < -BAND {
            -1
        } else {
            return;
        };
        if self.side != 0 && side != self.side {
            self.flips[self.head] = n;
            self.head = (self.head + 1) % KEEP;
            self.len = (self.len + 1).min(KEEP);
        }
        self.side = side;
    }

    /// Flips in the window ending at sample `n`, and how many samples they spread over.
    fn recent(&self, n: u32) -> (usize, u32) {
        let (mut count, mut oldest, mut newest) = (0, n, 0);
        for i in 0..self.len {
            let at = self.flips[(self.head + KEEP - 1 - i) % KEEP];
            if n.wrapping_sub(at) >= WINDOW {
                break;
            }
            count += 1;
            oldest = at;
            if i == 0 {
                newest = at;
            }
        }
        (count, if count > 1 { newest.wrapping_sub(oldest) } else { 0 })
    }
}

/// The scrub detector. Feed it every sample in order; [`Scrub::on`] says whether the hands are scrubbing.
pub struct Scrub {
    axes: [Axis; 3],
    n: u32,
    on: bool,
}

impl Default for Scrub {
    fn default() -> Self {
        Self::new()
    }
}

impl Scrub {
    pub const fn new() -> Self {
        Scrub { axes: [Axis::new(); 3], n: 0, on: false }
    }

    /// One sample, X Y Z in mg. Returns [`Scrub::on`] after it.
    pub fn feed(&mut self, accel: [i16; 3]) -> bool {
        let first = self.n == 0;
        self.n = self.n.wrapping_add(1);
        for (axis, &v) in self.axes.iter_mut().zip(&accel) {
            axis.feed(self.n, i32::from(v), first);
        }
        self.on = self.axes.iter().any(|a| {
            let (flips, span) = a.recent(self.n);
            if self.on { flips >= HOLD_FLIPS } else { flips >= ON_FLIPS && span >= SPAN }
        });
        self.on
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// Forgets everything, as after a pause: old flips must not count against new samples.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::f64::consts::TAU;
    use std::vec::Vec;

    /// `secs` of samples at 25 a second from `f(t)` in seconds, gravity on Z.
    fn stream(secs: f64, f: impl Fn(f64) -> [f64; 3]) -> Vec<[i16; 3]> {
        (0..(secs * RATE as f64) as usize)
            .map(|i| {
                let v = f(i as f64 / RATE as f64);
                [v[0] as i16, v[1] as i16, v[2] as i16]
            })
            .collect()
    }

    /// The on/off result after each sample.
    fn run(d: &mut Scrub, s: &[[i16; 3]]) -> Vec<bool> {
        s.iter().map(|&a| d.feed(a)).collect()
    }

    /// A small, steady jitter so "still" is not perfectly flat.
    fn noise(t: f64) -> f64 {
        ((t * 137.0).sin() * 25.0).round()
    }

    fn scrubbing(hz: f64, mg: f64) -> impl Fn(f64) -> [f64; 3] {
        move |t| [mg * (TAU * hz * t).sin() + noise(t), 0.4 * mg * (TAU * hz * t + 1.0).sin(), 950.0 + noise(t + 3.0)]
    }

    #[test]
    fn still_is_never_scrubbing() {
        let mut d = Scrub::new();
        let s = stream(30.0, |t| [noise(t), noise(t + 1.0), 1000.0 + noise(t + 2.0)]);
        assert!(run(&mut d, &s).iter().all(|on| !on));
        // tilted and still: gravity on another axis changes nothing
        let s = stream(10.0, |t| [700.0 + noise(t), -700.0, noise(t + 2.0)]);
        assert!(run(&mut d, &s).iter().all(|on| !on));
    }

    #[test]
    fn scrubbing_turns_on_within_two_seconds_and_stays_on() {
        for (hz, mg) in [(2.8, 500.0), (3.5, 900.0), (5.0, 400.0), (6.0, 1500.0)] {
            let mut d = Scrub::new();
            let mut s = stream(1.0, |t| [noise(t), 0.0, 1000.0]);
            s.extend(stream(15.0, scrubbing(hz, mg)));
            let on = run(&mut d, &s);
            let first = on.iter().position(|&o| o).unwrap_or_else(|| panic!("{hz} Hz {mg} mg never on"));
            assert!(first < 25 + 50, "{hz} Hz {mg} mg: on after {} samples of scrubbing", first - 25);
            assert!(on[first..].iter().all(|&o| o), "{hz} Hz {mg} mg dropped out");
        }
    }

    #[test]
    fn stopping_turns_off_within_a_second_and_a_half() {
        let mut d = Scrub::new();
        let mut s = stream(6.0, scrubbing(4.0, 800.0));
        let end = s.len();
        s.extend(stream(5.0, |t| [noise(t), 0.0, 1000.0]));
        let on = run(&mut d, &s);
        assert!(on[end - 1]);
        let off = on[end..].iter().position(|&o| !o).expect("never off");
        assert!(off <= 38, "off {off} samples after the hands stopped");
        assert!(on[end + off..].iter().all(|&o| !o));
    }

    #[test]
    fn walking_is_not_scrubbing() {
        // the arm swings once a second (about 1 g at the wrist) and each step jolts it twice a second
        for (swing, step) in [(0.9, 1.8), (1.0, 2.0), (1.1, 2.3)] {
            let mut d = Scrub::new();
            let s = stream(60.0, |t| {
                let jolt = 350.0 * (TAU * step * t).sin().max(0.0).powi(4);
                [600.0 * (TAU * swing * t).sin() + noise(t), 300.0 * (TAU * swing * t + 0.5).cos(), 900.0 + jolt]
            });
            assert!(run(&mut d, &s).iter().all(|on| !on), "walking at {swing} Hz swing, {step} Hz steps");
        }
    }

    #[test]
    fn one_shake_is_not_scrubbing() {
        // shaking water off: three hard swings at 6 a second, then still
        for cycles in [1.0, 2.0, 3.0] {
            let mut d = Scrub::new();
            let mut s = stream(1.0, |t| [noise(t), 0.0, 1000.0]);
            s.extend(stream(cycles / 6.0, |t| [1800.0 * (TAU * 6.0 * t).sin(), 0.0, 1000.0]));
            s.extend(stream(3.0, |t| [noise(t), 0.0, 1000.0]));
            assert!(run(&mut d, &s).iter().all(|on| !on), "{cycles} shakes");
        }
        // and one jolt (a knock on the sink)
        let mut d = Scrub::new();
        let mut s = stream(1.0, |_| [0.0, 0.0, 1000.0]);
        s.push([1900, 1900, 0]);
        s.extend(stream(3.0, |_| [0.0, 0.0, 1000.0]));
        assert!(run(&mut d, &s).iter().all(|on| !on));
    }

    #[test]
    fn small_slow_rubbing_and_a_pause_with_reset() {
        // too gentle to count: 100 mg never leaves the band
        let mut d = Scrub::new();
        assert!(run(&mut d, &stream(10.0, scrubbing(4.0, 100.0))).iter().all(|on| !on));
        // a square wave, as the emulator feeds it: +/-600 mg on X, switched every 0.125 s
        let mut d = Scrub::new();
        let on = run(&mut d, &stream(4.0, |t| [if (t * 8.0) as i64 % 2 == 0 { 600.0 } else { -600.0 }, 0.0, 1000.0]));
        assert!(on.last().copied().unwrap_or(false));
        d.reset();
        assert!(!d.on());
        assert!(!d.feed([600, 0, 1000]));
    }
}
