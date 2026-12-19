//! What the watch shows and does around a fall: watching, the 30-second question, the alert. Pure: times are
//! `api.now()` ms.

/// The question waits this long for a tap.
pub const ASK_MS: u32 = 30_000;
/// A test asks for 10 s.
pub const TEST_ASK_MS: u32 = 10_000;
/// The motor buzzes this often while asking.
pub const BUZZ_MS: u32 = 1_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Watch,
    /// "Are you OK?" since `since`.
    Ask { since: u32, test: bool },
    /// Nobody answered: the alert is out (or on its way).
    Alerted { test: bool },
}

/// What the phone side should do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Do {
    /// Send the alert (or the test).
    Alert { test: bool },
    /// The user is fine before anything went out.
    Cancel,
    /// The user is fine after the alert went out: tell the service.
    AllClear,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Flow {
    pub stage: Stage,
}

impl Default for Flow {
    fn default() -> Self {
        Flow { stage: Stage::Watch }
    }
}

fn reached(now: u32, at: u32) -> bool {
    (now.wrapping_sub(at) as i32) >= 0
}

impl Flow {
    /// The detector saw a hard fall. Ignored while asking or alerted: the first one counts.
    pub fn fall(&mut self, now: u32) -> bool {
        if self.stage == Stage::Watch || matches!(self.stage, Stage::Ask { test: true, .. }) {
            self.stage = Stage::Ask { since: now, test: false };
            return true;
        }
        false
    }

    /// The Test button: the same question, shorter, and a test alert.
    pub fn test(&mut self, now: u32) {
        if self.stage == Stage::Watch {
            self.stage = Stage::Ask { since: now, test: true };
        }
    }

    fn limit(test: bool) -> u32 {
        if test { TEST_ASK_MS } else { ASK_MS }
    }

    /// Whole seconds left to answer, rounded up.
    pub fn left_s(&self, now: u32) -> u32 {
        match self.stage {
            Stage::Ask { since, test } => Self::limit(test).saturating_sub(now.wrapping_sub(since)).div_ceil(1000),
            _ => 0,
        }
    }

    /// Ms until [`Flow::tick`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        match self.stage {
            Stage::Ask { since, .. } => {
                let into = now.wrapping_sub(since);
                // the next whole second: the countdown and the buzz
                1000 - into % 1000
            }
            _ => u32::MAX,
        }
    }

    /// Time passed: the question runs out.
    pub fn tick(&mut self, now: u32) -> Option<Do> {
        if let Stage::Ask { since, test } = self.stage {
            if reached(now, since.wrapping_add(Self::limit(test))) {
                self.stage = Stage::Alerted { test };
                return Some(Do::Alert { test });
            }
        }
        None
    }

    /// "I'm OK".
    pub fn ok(&mut self) -> Option<Do> {
        let d = match self.stage {
            Stage::Watch => None,
            Stage::Ask { .. } => Some(Do::Cancel),
            Stage::Alerted { test: true } => None,
            Stage::Alerted { test: false } => Some(Do::AllClear),
        };
        self.stage = Stage::Watch;
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_answers() {
        let mut f = Flow::default();
        assert!(f.fall(5_000));
        assert_eq!(f.left_s(5_000), 30);
        assert_eq!(f.left_s(5_001), 30);
        assert_eq!(f.left_s(34_000), 1);
        assert_eq!(f.tick(34_999), None);
        assert_eq!(f.tick(35_000), Some(Do::Alert { test: false }));
        assert_eq!(f.stage, Stage::Alerted { test: false });
        assert_eq!(f.tick(99_000), None, "once");
    }

    #[test]
    fn a_tap_cancels() {
        let mut f = Flow::default();
        f.fall(0);
        assert_eq!(f.ok(), Some(Do::Cancel));
        assert_eq!(f.stage, Stage::Watch);
        assert_eq!(f.tick(60_000), None);
    }

    #[test]
    fn ok_after_the_alert_is_the_all_clear() {
        let mut f = Flow::default();
        f.fall(0);
        f.tick(30_000);
        assert_eq!(f.ok(), Some(Do::AllClear));
    }

    #[test]
    fn a_second_fall_does_not_restart_the_countdown() {
        let mut f = Flow::default();
        f.fall(0);
        assert!(!f.fall(20_000));
        assert_eq!(f.tick(30_000), Some(Do::Alert { test: false }));
    }

    #[test]
    fn a_real_fall_during_a_test_wins() {
        let mut f = Flow::default();
        f.test(0);
        assert!(f.fall(3_000));
        assert_eq!(f.tick(13_000), None);
        assert_eq!(f.tick(33_000), Some(Do::Alert { test: false }));
    }

    #[test]
    fn a_test_is_short_and_needs_no_all_clear() {
        let mut f = Flow::default();
        f.test(100);
        assert_eq!(f.left_s(100), 10);
        assert_eq!(f.tick(10_100), Some(Do::Alert { test: true }));
        assert_eq!(f.ok(), None);
    }

    #[test]
    fn the_clock_wraps() {
        let mut f = Flow::default();
        let t = u32::MAX - 10_000;
        f.fall(t);
        assert_eq!(f.tick(t.wrapping_add(29_999)), None);
        assert_eq!(f.tick(t.wrapping_add(30_000)), Some(Do::Alert { test: false }));
    }
}
