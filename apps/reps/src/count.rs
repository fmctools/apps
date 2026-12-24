//! Rep detection from the accelerometer, pure so `cargo test` runs it on the Mac.
//!
//! Per sample (25 a second, mg): a slow average follows gravity and is taken off, two light low-pass stages smooth
//! what is left, and the axis with the most of that motion is the one counted. On that axis a peak or a valley is
//! a turn of at least `2 * threshold` from the last extreme (hysteresis, so a slow drift or an offset doesn't
//! matter). The first turn of a set tells which side lies away from rest (the bottom of a squat, the top of a
//! curl): a rep counts at each turn on that side, once a turn on the rest side came before it.
//! Reps closer together than the exercise's `gap_ms` don't count. A shake is fast motion: the second difference of
//! the raw samples grows with frequency squared, so it is large for a shake or a knock and small for a rep. While
//! it is over `SHAKE_MG` and for `QUIET_MS` after, nothing counts and a rep in progress is dropped.

pub const SAMPLE_MS: u32 = 40;

pub struct Exercise {
    pub name: &'static str,
    /// Swing, after filtering, that a rep has to reach on both sides (mg).
    pub threshold: i32,
    /// Shortest time between two reps.
    pub gap_ms: u32,
    pub target: u8,
}

pub const EXERCISES: [Exercise; 4] = [
    Exercise { name: "Squats", threshold: 100, gap_ms: 1000, target: 12 },
    Exercise { name: "Curls", threshold: 170, gap_ms: 800, target: 10 },
    Exercise { name: "Push-ups", threshold: 75, gap_ms: 800, target: 10 },
    Exercise { name: "Jumping jacks", threshold: 200, gap_ms: 350, target: 20 },
];

/// Second-difference level (mg) above which the watch is being shaken or knocked, not moved through a rep.
pub const SHAKE_MG: i32 = 1100;
pub const QUIET_MS: u32 = 500;
/// With no swing this long, the counted axis may change again.
const IDLE_MS: u32 = 3000;

/// Fixed point for the filters: values are mg << 4.
const Q: i32 = 16;

#[derive(Default)]
pub struct Counter {
    ex: usize,
    t: u32,
    primed: bool,
    gravity: [i32; 3],
    lp1: [i32; 3],
    lp2: [i32; 3],
    energy: [i32; 3],
    prev: [[i32; 3]; 2],
    jerk: i32,
    axis: usize,
    /// -1 (valleys) or 1 (peaks): the side away from rest, 0 until the first turn of the set.
    far: i8,
    /// 1 rising from a valley, -1 falling from a peak, 0 not yet known (then `lo`/`hi` are the range so far).
    dir: i8,
    ext: i32,
    lo: i32,
    hi: i32,
    armed: bool,
    last_rep: Option<u32>,
    last_swing: u32,
    quiet_until: u32,
}

impl Counter {
    pub fn new(ex: usize) -> Counter {
        let mut c = Counter { ex: ex.min(EXERCISES.len() - 1), ..Counter::default() };
        c.interrupt();
        c
    }

    /// Time since the counted axis last swung by a rep's size, by the samples' own clock.
    pub fn still_ms(&self) -> u32 {
        self.t - self.last_swing
    }

    /// A rep in progress is dropped (after a pause, or a gap in the samples).
    pub fn interrupt(&mut self) {
        self.armed = false;
        self.dir = 0;
        self.lo = i32::MAX;
        self.hi = i32::MIN;
    }

    pub fn axis(&self) -> usize {
        self.axis
    }

    pub fn shaking(&self) -> bool {
        self.t < self.quiet_until
    }

    /// One accelerometer sample; true when it completes a rep.
    pub fn push(&mut self, accel: [i16; 3]) -> bool {
        let x = accel.map(|v| i32::from(v).clamp(-8000, 8000));
        self.t += SAMPLE_MS;
        if !self.primed {
            self.primed = true;
            self.gravity = x.map(|v| v * Q);
            self.prev = [x, x];
        }
        let mut jerk = 0;
        for i in 0..3 {
            let d2 = x[i] - 2 * self.prev[1][i] + self.prev[0][i];
            jerk += d2 * d2 / 16;
            self.gravity[i] += (x[i] * Q - self.gravity[i]) >> 5;
            let moving = x[i] * Q - self.gravity[i];
            self.lp1[i] += (moving - self.lp1[i]) * 6 / 16;
            self.lp2[i] += (self.lp1[i] - self.lp2[i]) * 6 / 16;
            let s = self.lp2[i] / Q;
            self.energy[i] += (s * s - self.energy[i]) >> 6;
        }
        self.prev = [self.prev[1], x];
        self.jerk += (jerk - self.jerk) / 4;
        if self.jerk > SHAKE_MG * SHAKE_MG / 16 {
            self.quiet_until = self.t + QUIET_MS;
        }
        if self.shaking() {
            self.interrupt();
            return false;
        }
        self.pick_axis();
        self.swing()
    }

    // the axis with the most motion, while no rep is under way
    fn pick_axis(&mut self) {
        if self.armed || (self.last_rep.is_some() && self.t - self.last_swing < IDLE_MS) {
            return;
        }
        let best = (0..3).max_by_key(|&i| self.energy[i]).unwrap_or(0);
        if best != self.axis && self.energy[best] > self.energy[self.axis] * 4 / 3 {
            self.axis = best;
            self.far = 0;
            self.interrupt();
        }
    }

    // a peak (1) or a valley (-1) confirmed by this sample, and whether it lies further from rest (0 after the
    // gravity is taken off) than where the signal is now
    fn turn(&mut self, s: i32, band: i32) -> Option<(i8, bool)> {
        let (side, extreme) = match self.dir {
            0 => {
                self.lo = self.lo.min(s);
                self.hi = self.hi.max(s);
                if s - self.lo > band {
                    (-1, self.lo)
                } else if self.hi - s > band {
                    (1, self.hi)
                } else {
                    return None;
                }
            }
            1 if s > self.ext => {
                self.ext = s;
                return None;
            }
            -1 if s < self.ext => {
                self.ext = s;
                return None;
            }
            1 if self.ext - s > band => (1, self.ext),
            -1 if s - self.ext > band => (-1, self.ext),
            _ => return None,
        };
        (self.dir, self.ext) = (-side, s);
        Some((side, extreme.abs() > s.abs()))
    }

    fn swing(&mut self) -> bool {
        let ex = &EXERCISES[self.ex];
        let s = self.lp2[self.axis] / Q;
        let Some((side, further)) = self.turn(s, 2 * ex.threshold) else { return false };
        self.last_swing = self.t;
        let first = self.far == 0;
        if first {
            self.far = if further { side } else { -side };
        }
        if side != self.far {
            self.armed = true;
            return false;
        }
        let ready = core::mem::take(&mut self.armed) || first;
        let spaced = self.last_rep.is_none_or(|r| self.t - r >= ex.gap_ms);
        if ready && spaced {
            self.last_rep = Some(self.t);
            return true;
        }
        false
    }
}

#[cfg(test)]
pub mod fake {
    //! Fake sample streams that look like a recording: gravity on a tilted wrist, an uneven rep shape and pace,
    //! sensor noise and slow drift. Deterministic, no real data.

    use super::SAMPLE_MS;

    pub struct Stream {
        pub samples: Vec<[i16; 3]>,
        seed: u32,
    }

    impl Stream {
        pub fn new(seed: u32) -> Stream {
            Stream { samples: Vec::new(), seed }
        }

        fn noise(&mut self, amp: i32) -> i32 {
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((self.seed >> 16) as i32 % (2 * amp + 1)) - amp
        }

        fn put(&mut self, v: [f64; 3], noise: i32) {
            let s = [0, 1, 2].map(|i| (v[i] as i32 + self.noise(noise)).clamp(-16000, 16000) as i16);
            self.samples.push(s);
        }

        /// The watch at rest: gravity mostly on Z, tilted a little, with noise.
        pub fn still(&mut self, ms: u32) -> &mut Self {
            for _ in 0..ms / SAMPLE_MS {
                self.put([120.0, -180.0, 975.0], 25);
            }
            self
        }

        /// `n` reps of `amp` mg on `axis` (plus a share on the others: a real arm moves on all three), each lasting
        /// about `period_ms`, the pace wandering by up to 15 %. The shape is a raised cosine with a second
        /// harmonic, so down and up are not mirror images.
        pub fn reps(&mut self, n: u32, period_ms: u32, axis: usize, amp: f64) -> &mut Self {
            for k in 0..n {
                let wobble = 1.0 + 0.15 * ((k as f64 * 2.3).sin());
                let len = ((period_ms as f64 * wobble) / SAMPLE_MS as f64) as u32;
                let depth = 1.0 + 0.1 * ((k as f64 * 1.7).cos());
                for i in 0..len {
                    let p = i as f64 / len as f64 * core::f64::consts::TAU;
                    let w = depth * amp * (0.5 - 0.5 * p.cos() + 0.18 * (2.0 * p).sin());
                    let mut v = [120.0, -180.0, 975.0];
                    v[axis] -= w;
                    v[(axis + 1) % 3] += 0.35 * w;
                    v[(axis + 2) % 3] -= 0.2 * w;
                    self.put(v, 35);
                }
            }
            self
        }

        /// Shaking the wrist: `hz` back and forth with `amp` mg on every axis.
        pub fn shake(&mut self, ms: u32, hz: f64, amp: f64) -> &mut Self {
            for i in 0..ms / SAMPLE_MS {
                let p = i as f64 * SAMPLE_MS as f64 / 1000.0 * hz * core::f64::consts::TAU;
                self.put([120.0 + amp * p.sin(), -180.0 + amp * 0.8 * (p + 1.0).sin(), 975.0 + amp * 0.6 * p.cos()], 35);
            }
            self
        }

        /// One knock: a single spike, as from hitting the watch on something.
        pub fn knock(&mut self, mg: f64) -> &mut Self {
            self.put([120.0 + mg, -180.0 - mg / 2.0, 975.0], 0);
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Stream;
    use super::*;

    const SQUATS: usize = 0;
    const CURLS: usize = 1;
    const PUSH_UPS: usize = 2;
    const JACKS: usize = 3;

    fn count(ex: usize, s: &Stream) -> u32 {
        let mut c = Counter::new(ex);
        s.samples.iter().filter(|&&a| c.push(a)).count() as u32
    }

    #[test]
    fn counts_every_exercise() {
        // (exercise, reps, ms per rep, main axis, mg)
        for (ex, n, ms, axis, amp) in [
            (SQUATS, 12, 2600, 2, 450.0),
            (SQUATS, 8, 1800, 1, 300.0),
            (CURLS, 10, 2000, 0, 900.0),
            (CURLS, 15, 1500, 2, 700.0),
            (PUSH_UPS, 10, 1800, 1, 320.0),
            (PUSH_UPS, 6, 2400, 0, 250.0),
            (JACKS, 20, 900, 0, 1300.0),
            (JACKS, 30, 750, 1, 1100.0),
        ] {
            let mut s = Stream::new(n * 31 + axis as u32);
            s.still(2000).reps(n, ms, axis, amp).still(2000);
            assert_eq!(count(ex, &s), n, "{} x{n} on axis {axis}", EXERCISES[ex].name);
        }
    }

    #[test]
    fn counts_across_sizes_paces_and_axes() {
        // (exercise, typical ms per rep, typical mg, fastest pace that must still count)
        for (ex, ms, amp, fastest) in [(SQUATS, 2400, 450.0, 0.6), (CURLS, 1800, 800.0, 0.6), (PUSH_UPS, 2000, 300.0, 0.6), (JACKS, 800, 1200.0, 0.8)] {
            for scale in [1.0, 1.5, 2.5] {
                for pace in [fastest, 1.0, 1.6] {
                    for seed in 0..6u32 {
                        for axis in 0..3 {
                            let mut s = Stream::new(seed * 7 + 1);
                            s.still(2000).reps(10, (ms as f64 * pace) as u32, axis, amp * scale).still(2000);
                            assert_eq!(count(ex, &s), 10, "{} size x{scale} pace x{pace} axis {axis} seed {seed}", EXERCISES[ex].name);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn still_with_noise_counts_nothing() {
        for (ex, e) in EXERCISES.iter().enumerate() {
            let mut s = Stream::new(7);
            s.still(30_000);
            assert_eq!(count(ex, &s), 0, "{}", e.name);
        }
    }

    #[test]
    fn a_shake_does_not_count() {
        for (ex, e) in EXERCISES.iter().enumerate() {
            for hz in [5.0, 7.0, 9.0] {
                let mut s = Stream::new(3);
                s.still(1500).shake(2000, hz, 1500.0).still(1500);
                assert_eq!(count(ex, &s), 0, "{} at {hz} Hz", e.name);
            }
        }
    }

    #[test]
    fn a_knock_does_not_count() {
        for (ex, e) in EXERCISES.iter().enumerate() {
            let mut s = Stream::new(5);
            s.still(1500).knock(2500.0).still(1500).knock(-2500.0).still(1500);
            assert_eq!(count(ex, &s), 0, "{}", e.name);
        }
    }

    #[test]
    fn a_shake_mid_set_costs_at_most_the_rep_it_hit() {
        let mut s = Stream::new(11);
        s.still(1000).reps(5, 2400, 2, 450.0).shake(1200, 8.0, 1600.0).still(600).reps(5, 2400, 2, 450.0).still(1500);
        let n = count(SQUATS, &s);
        assert!((9..=10).contains(&n), "{n}");
    }

    #[test]
    fn reps_closer_than_the_gap_count_once() {
        // a squat's swing repeated every 0.6 s: faster than any real squat, the 1 s gap lets every other one through
        let mut s = Stream::new(13);
        s.still(1000).reps(10, 600, 2, 600.0).still(1500);
        assert!(count(SQUATS, &s) <= 6);
    }

    #[test]
    fn small_movements_do_not_count() {
        // fidgeting: a quarter of a push-up's swing
        let mut s = Stream::new(17);
        s.still(1000).reps(10, 1500, 1, 60.0).still(1000);
        assert_eq!(count(PUSH_UPS, &s), 0);
    }
}
