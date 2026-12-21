//! A value turned on the crown is saved once the crown has been still for a second, and at once when the app is left
//! or paused: one storage write per change, not one per detent.

/// How long the crown must be still before the new value is saved.
pub const SETTLE_MS: u32 = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settle {
    /// When the value was last turned, while it is not saved yet.
    turned: Option<u32>,
}

impl Settle {
    pub fn turned(&mut self, now: u32) {
        self.turned = Some(now);
    }

    /// Milliseconds until the save is due, or `u32::MAX` when nothing waits.
    pub fn wait(&self, now: u32) -> u32 {
        self.turned.map_or(u32::MAX, |t| SETTLE_MS.saturating_sub(now.wrapping_sub(t)))
    }

    /// `true` once, when the crown has been still long enough: save now.
    pub fn due(&mut self, now: u32) -> bool {
        if self.turned.is_some_and(|t| now.wrapping_sub(t) >= SETTLE_MS) {
            self.turned = None;
            return true;
        }
        false
    }

    /// `true` when a turn is not saved yet: save now, the app is being left or paused.
    pub fn flush(&mut self) -> bool {
        self.turned.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_detents_saves_once() {
        let mut s = Settle::default();
        assert_eq!(s.wait(0), u32::MAX);
        let mut saves = 0;
        for i in 0..20u32 {
            let now = 5_000 + i * 100;
            if s.due(now) {
                saves += 1;
            }
            s.turned(now);
        }
        assert_eq!(saves, 0);
        assert_eq!(s.wait(6_900), 1_000);
        assert!(!s.due(7_899));
        assert!(s.due(7_900));
        assert!(!s.due(9_000));
        assert_eq!(s.wait(9_000), u32::MAX);
    }

    #[test]
    fn leaving_saves_a_pending_turn_only() {
        let mut s = Settle::default();
        assert!(!s.flush());
        s.turned(100);
        assert!(s.flush());
        assert!(!s.flush());
        assert!(!s.due(5_000));
    }

    #[test]
    fn the_clock_wrapping_is_fine() {
        let mut s = Settle::default();
        s.turned(u32::MAX - 200);
        assert_eq!(s.wait(u32::MAX - 100), 900);
        assert!(!s.due(500));
        assert!(s.due(799));
    }
}
