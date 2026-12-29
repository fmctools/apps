//! What the watch shows and does around a fall: watching, the 30-second question, the alert. Pure: times are
//! `api.now()` ms.

/// The question waits this long for a tap.
pub const ASK_MS: u32 = 30_000;
/// A test asks for 10 s.
pub const TEST_ASK_MS: u32 = 10_000;
/// The motor buzzes this often while asking.
pub const BUZZ_MS: u32 = 1_000;
/// After the screen changes under the finger, touches are ignored this long: the second tap of a double tap, or a
/// tap meant for the question as it runs out, must not land on the button that took the old one's place. Measured:
/// the new screen is on the panel within 125 ms of the lift, plus the 300 ms a double tap may take (Android's
/// `ViewConfiguration.DOUBLE_TAP_TIMEOUT`).
pub const SETTLE_MS: u32 = 425;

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

/// Which screen a stage shows, for [`Guard`]: watching, the question, the alert (each as a test or not).
fn screen(stage: Stage) -> (u8, bool) {
    match stage {
        Stage::Watch => (0, false),
        Stage::Ask { test, .. } => (1, test),
        Stage::Alerted { test } => (2, test),
    }
}

/// Keeps touches on the screen they were aimed at. Every change of screen ignores touches for [`SETTLE_MS`],
/// except a fall opening the question: the user's first tap on it always counts.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    shown: (u8, bool),
    quiet_until: Option<u32>,
}

impl Default for Guard {
    fn default() -> Self {
        Guard { shown: screen(Stage::Watch), quiet_until: None }
    }
}

impl Guard {
    /// After anything that may change the stage.
    pub fn seen(&mut self, stage: Stage, now: u32) {
        let s = screen(stage);
        if s == self.shown {
            return;
        }
        self.shown = s;
        // a fall's question is opened by the fall, not by a tap: nothing to settle, and any settle still running
        // must not eat the first tap on it
        self.quiet_until = if matches!(stage, Stage::Ask { test: false, .. }) {
            None
        } else {
            Some(now.wrapping_add(SETTLE_MS))
        };
    }

    /// Whether a touch at `now` counts.
    pub fn counts(&self, now: u32) -> bool {
        !self.quiet_until.is_some_and(|t| (t.wrapping_sub(now) as i32) > 0)
    }
}

impl Flow {
    /// A touch at `now`: the countdown is decided first, by the clock rather than by which came first in the queue,
    /// then whether the touch counts. Returns what the countdown did and whether to act on the touch.
    pub fn touch(&mut self, guard: &mut Guard, now: u32) -> (Option<Do>, bool) {
        let d = self.tick(now);
        guard.seen(self.stage, now);
        (d, guard.counts(now))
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

    /// A tap on the screen at `now`, as the app handles it: the countdown, then the guard, then the tap.
    fn tap(f: &mut Flow, g: &mut Guard, now: u32) -> (Option<Do>, Option<Do>) {
        let (timer, counts) = f.touch(g, now);
        let mut tapped = None;
        if counts {
            tapped = match f.stage {
                Stage::Watch => {
                    f.test(now);
                    Some(Do::Alert { test: true })
                }
                _ => f.ok(),
            };
            g.seen(f.stage, now);
        }
        (timer, tapped)
    }

    #[test]
    fn a_double_tap_on_im_ok_after_the_alert_sends_one_all_clear_and_starts_no_test() {
        let (mut f, mut g) = (Flow::default(), Guard::default());
        f.fall(0);
        g.seen(f.stage, 0);
        assert_eq!(f.tick(30_000), Some(Do::Alert { test: false }));
        g.seen(f.stage, 30_000);
        assert_eq!(tap(&mut f, &mut g, 33_000), (None, Some(Do::AllClear)));
        assert_eq!(tap(&mut f, &mut g, 33_120), (None, None), "the second tap lands on Test");
        assert_eq!(f.stage, Stage::Watch);
    }

    #[test]
    fn a_double_tap_on_the_question_starts_no_test() {
        let (mut f, mut g) = (Flow::default(), Guard::default());
        f.fall(0);
        g.seen(f.stage, 0);
        assert_eq!(tap(&mut f, &mut g, 5_000), (None, Some(Do::Cancel)));
        assert_eq!(tap(&mut f, &mut g, 5_120), (None, None));
        assert_eq!(f.stage, Stage::Watch);
    }

    #[test]
    fn a_tap_as_the_question_runs_out_leaves_the_alert_standing() {
        // the touch was queued before the countdown was checked: the clock decides, and the alert stands
        for at in [30_000, 30_001, 30_125, 30_250, 30_424] {
            let (mut f, mut g) = (Flow::default(), Guard::default());
            f.fall(0);
            g.seen(f.stage, 0);
            assert_eq!(tap(&mut f, &mut g, at), (Some(Do::Alert { test: false }), None), "{at}");
            assert_eq!(f.stage, Stage::Alerted { test: false });
        }
        // a tap before it ran out answers it, and nothing goes out
        let (mut f, mut g) = (Flow::default(), Guard::default());
        f.fall(0);
        g.seen(f.stage, 0);
        assert_eq!(tap(&mut f, &mut g, 29_999), (None, Some(Do::Cancel)));
        assert_eq!(f.tick(30_000), None);
        // a deliberate I'm OK once the alert has been up a moment is the all clear
        let (mut f, mut g) = (Flow::default(), Guard::default());
        f.fall(0);
        g.seen(f.stage, 0);
        f.tick(30_000);
        g.seen(f.stage, 30_000);
        assert_eq!(tap(&mut f, &mut g, 30_425), (None, Some(Do::AllClear)));
    }

    #[test]
    fn the_first_tap_on_a_fall_question_counts() {
        // right as it opens, even just after a tap that changed the screen
        let (mut f, mut g) = (Flow::default(), Guard::default());
        f.fall(0);
        g.seen(f.stage, 0);
        assert_eq!(tap(&mut f, &mut g, 0), (None, Some(Do::Cancel)));
        let (mut f, mut g) = (Flow::default(), Guard::default());
        f.fall(0);
        g.seen(f.stage, 0);
        assert_eq!(tap(&mut f, &mut g, 20_000), (None, Some(Do::Cancel)));
        // a fall during a test's question: the first tap on the fall's question counts
        let (mut f, mut g) = (Flow::default(), Guard::default());
        assert_eq!(tap(&mut f, &mut g, 1_000), (None, Some(Do::Alert { test: true })));
        assert!(f.fall(1_100));
        g.seen(f.stage, 1_100);
        assert_eq!(tap(&mut f, &mut g, 1_150).1, Some(Do::Cancel));
    }

    #[test]
    fn a_double_tap_on_test_does_not_answer_the_test() {
        let (mut f, mut g) = (Flow::default(), Guard::default());
        assert_eq!(tap(&mut f, &mut g, 1_000), (None, Some(Do::Alert { test: true })));
        assert_eq!(tap(&mut f, &mut g, 1_120), (None, None));
        assert!(matches!(f.stage, Stage::Ask { test: true, .. }));
    }
}
