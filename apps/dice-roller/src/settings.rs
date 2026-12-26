//! Roll-method and shake-threshold settings.

pub const MIN_THRESHOLD_MG: i32 = 1500;
pub const MAX_THRESHOLD_MG: i32 = 3500;
pub const THRESHOLD_STEP_MG: i32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub tap: bool,
    pub crown: bool,
    pub shake: bool,
    pub threshold_mg: i32,
}

impl Settings {
    pub const fn defaults(threshold_mg: i32) -> Self {
        Self {
            tap: true,
            crown: true,
            shake: true,
            threshold_mg,
        }
    }

    pub fn flags(&self) -> u8 {
        (self.tap as u8) | ((self.crown as u8) << 1) | ((self.shake as u8) << 2)
    }

    pub fn apply_flags(&mut self, flags: u8) {
        self.tap = flags & 1 != 0;
        self.crown = flags & 2 != 0;
        self.shake = flags & 4 != 0;
    }

    pub fn clamp_threshold(mg: i32) -> i32 {
        mg.clamp(MIN_THRESHOLD_MG, MAX_THRESHOLD_MG)
    }

    pub fn set_threshold(&mut self, mg: i32) {
        self.threshold_mg = Self::clamp_threshold(mg);
    }

    /// `steps > 0` raises the threshold, `steps < 0` lowers it; the value is clamped to the limits.
    pub fn adjust_threshold(&mut self, steps: i32) {
        self.set_threshold(self.threshold_mg + steps * THRESHOLD_STEP_MG);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_round_trip() {
        let mut s = Settings::defaults(2000);
        assert_eq!(s.flags(), 0b111);
        s.tap = false;
        assert_eq!(s.flags(), 0b110);
        let mut t = Settings::defaults(2000);
        t.apply_flags(0b101);
        assert!(t.tap);
        assert!(!t.crown);
        assert!(t.shake);
    }

    #[test]
    fn threshold_clamps_and_steps() {
        let mut s = Settings::defaults(2000);
        s.adjust_threshold(1);
        assert_eq!(s.threshold_mg, 2100);
        s.adjust_threshold(-2);
        assert_eq!(s.threshold_mg, 1900);
        s.set_threshold(99999);
        assert_eq!(s.threshold_mg, MAX_THRESHOLD_MG);
        s.set_threshold(0);
        assert_eq!(s.threshold_mg, MIN_THRESHOLD_MG);
    }
}
