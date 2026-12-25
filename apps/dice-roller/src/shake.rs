//! Shake detector over the accelerometer (samples in mg, 25 Hz).

/// Default "peak" threshold: acceleration magnitude at which a sample counts as a shake impact.
/// At rest it is about 1000 mg (1 g); ordinary gestures and walking reach about 1500 mg,
/// so 2000 mg rejects everyday shaking and catches a deliberate shake.
pub const SHAKE_MG: i32 = 2000;

/// How many peaks are needed to count as a shake.
pub const SHAKE_PEAKS: u8 = 2;

/// Window in which the peaks must fit.
pub const SHAKE_WINDOW_MS: u32 = 900;

/// Minimum gap between peaks: one impact must not be counted twice.
pub const SHAKE_MIN_GAP_MS: u32 = 100;

/// Post-trigger cooldown: one shake gives one roll.
pub const SHAKE_COOLDOWN_MS: u32 = 1500;

pub struct ShakeDetector {
    threshold_mg: i32,
    peaks: u8,
    first_ms: u32,
    last_ms: u32,
    last_fire_ms: u32,
    fired: bool,
}

impl ShakeDetector {
    pub const fn new(threshold_mg: i32) -> Self {
        Self {
            threshold_mg,
            peaks: 0,
            first_ms: 0,
            last_ms: 0,
            last_fire_ms: 0,
            fired: false,
        }
    }

    pub fn reset(&mut self) {
        self.peaks = 0;
    }

    pub fn set_threshold_mg(&mut self, mg: i32) {
        self.threshold_mg = mg;
        self.peaks = 0;
    }

    fn since(now: u32, then: u32) -> u32 {
        now.wrapping_sub(then)
    }

    /// One acceleration sample. `true` means the shake is confirmed, time to roll.
    pub fn feed(&mut self, ms: u32, ax: i16, ay: i16, az: i16) -> bool {
        let (x, y, z) = (ax as i64, ay as i64, az as i64);
        let m2 = x * x + y * y + z * z;
        let thr = self.threshold_mg as i64;
        let over = m2 >= thr * thr;

        if self.fired && Self::since(ms, self.last_fire_ms) < SHAKE_COOLDOWN_MS {
            if !over {
                self.peaks = 0;
            }
            return false;
        }

        if !over {
            if self.peaks > 0 && Self::since(ms, self.first_ms) >= SHAKE_WINDOW_MS {
                self.peaks = 0;
            }
            return false;
        }

        if self.peaks > 0 {
            if Self::since(ms, self.last_ms) < SHAKE_MIN_GAP_MS {
                return false;
            }
            if Self::since(ms, self.first_ms) >= SHAKE_WINDOW_MS {
                self.peaks = 1;
                self.first_ms = ms;
                self.last_ms = ms;
                return false;
            }
            self.peaks = self.peaks.saturating_add(1);
        } else {
            self.peaks = 1;
            self.first_ms = ms;
        }
        self.last_ms = ms;

        if self.peaks >= SHAKE_PEAKS {
            self.peaks = 0;
            self.last_fire_ms = ms;
            self.fired = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn det() -> ShakeDetector {
        ShakeDetector::new(SHAKE_MG)
    }

    fn rest(d: &mut ShakeDetector, ms: u32) {
        assert!(!d.feed(ms, 0, 0, 1000));
    }

    #[test]
    fn rest_never_fires() {
        let mut d = det();
        let mut ms = 0;
        for _ in 0..500 {
            rest(&mut d, ms);
            ms += 40;
        }
    }

    #[test]
    fn ordinary_wrist_motion_does_not_fire() {
        let mut d = det();
        let mut ms = 0;
        // 1.5 g — a brisk arm swing, but below the threshold
        for _ in 0..50 {
            assert!(!d.feed(ms, 1100, 900, 400));
            ms += 40;
        }
        for _ in 0..20 {
            assert!(!d.feed(ms, 20, 30, 1000));
            ms += 40;
        }
    }

    #[test]
    fn single_knock_does_not_fire() {
        let mut d = det();
        assert!(!d.feed(0, 0, 0, 1000));
        assert!(!d.feed(40, 2500, 0, 0));
        assert!(!d.feed(80, 0, 0, 1000));
        assert!(!d.feed(120, 0, 0, 1000));
    }

    #[test]
    fn two_strong_peaks_fire_once() {
        let mut d = det();
        rest(&mut d, 0);
        assert!(!d.feed(40, 2200, 0, 0));
        assert!(!d.feed(80, 0, 0, 1000));
        assert!(!d.feed(200, 0, 0, 1000));
        assert!(d.feed(240, -2200, 0, 0));
        // cooldown: the next pair of peaks does not fire right away
        assert!(!d.feed(400, 2200, 0, 0));
        assert!(!d.feed(560, -2200, 0, 0));
    }

    #[test]
    fn cooldown_expires_and_fires_again() {
        let mut d = det();
        assert!(!d.feed(0, 2100, 0, 0));
        assert!(d.feed(160, -2100, 0, 0));
        let later = 160 + SHAKE_COOLDOWN_MS + 40;
        assert!(!d.feed(later, 2100, 0, 0));
        assert!(d.feed(later + 160, -2100, 0, 0));
    }

    #[test]
    fn peaks_too_far_apart_reset() {
        let mut d = det();
        assert!(!d.feed(0, 2100, 0, 0));
        // a late peak opens a new window instead of combining with the first
        let second = SHAKE_WINDOW_MS + 200;
        assert!(!d.feed(second, 2100, 0, 0));
        assert!(!d.feed(second + 40, 0, 0, 1000));
        // and that window has expired too
        assert!(!d.feed(second + SHAKE_WINDOW_MS + 100, 2100, 0, 0));
    }

    #[test]
    fn same_impact_is_not_counted_twice() {
        let mut d = det();
        assert!(!d.feed(0, 2300, 0, 0));
        assert!(!d.feed(40, 2300, 0, 0));
        assert!(!d.feed(80, 2300, 0, 0));
        assert!(!d.feed(120, 0, 0, 1000));
    }

    #[test]
    fn custom_threshold_is_respected() {
        let mut d = ShakeDetector::new(3000);
        assert!(!d.feed(0, 2300, 0, 0));
        assert!(!d.feed(160, -2300, 0, 0));
        assert!(!d.feed(320, 3100, 0, 0));
        assert!(d.feed(480, -3100, 0, 0));
        // lowered the threshold — the old pair no longer counts
        let mut d = ShakeDetector::new(3000);
        assert!(!d.feed(0, 2200, 0, 0));
        d.set_threshold_mg(1800);
        assert!(!d.feed(160, -2200, 0, 0));
        assert!(d.feed(320, -2200, 0, 0));
    }

    #[test]
    fn extreme_samples_do_not_overflow() {
        let mut d = det();
        assert!(!d.feed(0, i16::MAX, i16::MAX, i16::MAX));
        assert!(d.feed(160, i16::MIN, i16::MIN, i16::MIN));
    }
}
