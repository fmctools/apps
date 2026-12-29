// The crown's gearing and the buttons' cooldown. Times are `Api::now` ms, which wrap: compared by difference.

/// Clicks of the crown per step, of the highlight and of the list of names.
const CLICKS: i32 = 5;
/// Clicks further apart than this don't add up.
const REST_MS: u32 = 600;

#[derive(Default)]
pub struct Crown {
    clicks: i32,
    at: u32,
}

impl Crown {
    /// One click, `d` +1 or -1; the step it makes: -1, 0 or 1.
    pub fn turn(&mut self, d: i32, now: u32) -> i32 {
        if now.wrapping_sub(self.at) > REST_MS || self.clicks.signum() == -d.signum() {
            self.clicks = 0;
        }
        self.at = now;
        self.clicks += d;
        if self.clicks.abs() < CLICKS {
            return 0;
        }
        self.clicks = 0;
        d.signum()
    }
}

/// How long a button rests after it did something.
const COOL_MS: u32 = 10_000;
/// Its ring fills up again in this many steps.
pub const COOL_STEPS: u8 = 40;

#[derive(Default)]
pub struct Cooldown {
    from: [Option<u32>; 4],
}

impl Cooldown {
    pub fn start(&mut self, i: usize, now: u32) {
        self.from[i] = Some(now);
    }

    /// Steps left for each button, 0 = ready.
    pub fn left(&mut self, now: u32) -> [u8; 4] {
        self.from.each_mut().map(|from| {
            let gone = from.map_or(COOL_MS, |f| now.wrapping_sub(f));
            if gone >= COOL_MS {
                *from = None; // or it would be hot again when the clock wraps
                return 0;
            }
            COOL_STEPS - (gone / (COOL_MS / COOL_STEPS as u32)) as u8
        })
    }
}

/// The jump between two samples (all axes, mg) that counts as a jolt. An arm that walks or lifts stays below it.
const JOLT: i32 = 1200;
/// About a second of hard shaking; a knock or a clap fades before.
const SHAKEN: i32 = 40;

/// Tells a shaken watch from a moved one, from samples 25 times a second.
#[derive(Default)]
pub struct Shake {
    last: Option<[i16; 3]>,
    score: i32,
}

impl Shake {
    /// True once per shake.
    pub fn sample(&mut self, a: [i16; 3]) -> bool {
        let last = self.last.replace(a).unwrap_or(a);
        let jump: i32 = a.iter().zip(last).map(|(&a, b)| (a as i32 - b as i32).abs()).sum();
        self.score = if jump > JOLT { self.score + 4 } else { (self.score - 1).max(0) };
        let shaken = self.score >= SHAKEN;
        if shaken {
            self.score = 0;
        }
        shaken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaken_not_moved() {
        // a swing of `amp` mg, `hz` times a second, for `n` samples: when it counts as shaken
        let swing = |amp: f64, hz: f64, n: i32| {
            let mut s = Shake::default();
            (0..n).find(|&i| s.sample([(amp * (i as f64 * hz * std::f64::consts::TAU / 25.0).sin()) as i16, 0, 1000]))
        };
        assert!((10..40).contains(&swing(2500.0, 4.0, 100).unwrap()), "{:?}", swing(2500.0, 4.0, 100));
        assert_eq!(swing(400.0, 2.0, 1000), None, "walking");
        assert_eq!(swing(1000.0, 2.8, 1000), None, "running");
        let mut s = Shake::default();
        for i in 0..200 {
            let knock = if i % 50 < 4 { [3000 * (i % 2) as i16, 0, 1000] } else { [0, 0, 1000] };
            assert!(!s.sample(knock), "a knock every two seconds");
        }
    }

    #[test]
    fn five_clicks_a_step() {
        let mut c = Crown::default();
        let mut turns = |d: &[(i32, u32)]| d.iter().map(|&(d, t)| c.turn(d, t)).collect::<Vec<_>>();
        let run = |d: i32, from: u32, n: u32| (0..n).map(|i| (d, from + i * 50)).collect::<Vec<_>>();
        assert_eq!(turns(&run(1, 0, 10)), [0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
        assert_eq!(turns(&run(1, 500, 4)), [0; 4]);
        assert_eq!(turns(&run(-1, 700, 5)), [0, 0, 0, 0, -1], "turned back");
        assert_eq!(turns(&run(1, 950, 4)), [0; 4]);
        assert_eq!(turns(&[(1, 2500)]), [0], "a nudge later");
    }

    #[test]
    fn cools_down_once_over_the_wrap() {
        let mut c = Cooldown::default();
        assert_eq!(c.left(5), [0; 4]);
        let t = u32::MAX - 3000;
        c.start(1, t);
        assert_eq!(c.left(t), [0, COOL_STEPS, 0, 0]);
        assert_eq!(c.left(t.wrapping_add(5000))[1], COOL_STEPS / 2);
        assert_eq!(c.left(t.wrapping_add(9999))[1], 1);
        assert_eq!(c.left(t.wrapping_add(10_000))[1], 0);
        assert_eq!(c.left(t.wrapping_add(1000))[1], 0, "over is over");
    }
}
