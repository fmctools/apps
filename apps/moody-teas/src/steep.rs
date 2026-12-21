//! One steep: which tea, and when it is done.
//!
//! Times are seconds on the watch's own clock, so a steep goes on while the app is closed and is still right when it
//! opens again.

use crate::tea::{BLENDS, Blend};
use cmf_wp2_app::Time;

/// How long a finished steep stays on the screen for whoever comes back to it.
const KEPT_AFTER: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Phase {
    Steeping,
    /// The shortest time has passed: it can be poured, or left for a stronger cup.
    Ready,
    /// The longest time has passed.
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Steep {
    pub blend: u8,
    pub ends: u32,
}

impl Steep {
    pub fn start(blend: u8, now: u32) -> Option<Steep> {
        let tea = BLENDS.get(usize::from(blend))?;
        Some(Steep { blend, ends: now.checked_add(tea.longest())? })
    }

    pub fn tea(&self) -> &'static Blend {
        &BLENDS[usize::from(self.blend) % BLENDS.len()]
    }

    pub fn left(&self, now: u32) -> u32 {
        self.ends.saturating_sub(now)
    }

    pub fn phase(&self, now: u32) -> Phase {
        let tea = self.tea();
        let left = self.left(now);
        if left == 0 {
            Phase::Done
        } else if left <= tea.longest() - tea.shortest() {
            Phase::Ready
        } else {
            Phase::Steeping
        }
    }

    /// Worth showing at `now`: a tea from the list, not due later than its longest time, not long finished.
    pub fn current(&self, now: u32) -> bool {
        usize::from(self.blend) < BLENDS.len() && self.left(now) <= self.tea().longest() && now.saturating_sub(self.ends) < KEPT_AFTER
    }
}

/// Seconds since the start of 2000, on the watch's clock.
pub fn seconds(time: &Time) -> u32 {
    let (year, month) = (u32::from(time.year).saturating_sub(2000), u32::from(time.month).clamp(1, 12));
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap_days = year.div_ceil(4) + u32::from(year % 4 == 0 && month > 2);
    let days = year * 365 + leap_days + BEFORE[month as usize - 1] + u32::from(time.day).saturating_sub(1);
    days * 86_400 + u32::from(time.hour) * 3600 + u32::from(time.minute) * 60 + u32::from(time.second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> u32 {
        seconds(&Time { year, month, day, hour, minute, second, ..Time::default() })
    }

    #[test]
    fn the_clock_counts_every_second() {
        assert_eq!(at(2000, 1, 1, 0, 0, 0), 0);
        assert_eq!(at(2000, 3, 1, 0, 0, 0), 60 * 86_400);
        assert_eq!(at(2001, 1, 1, 0, 0, 0), 366 * 86_400);
        assert_eq!(at(2026, 12, 31, 23, 59, 59) + 1, at(2027, 1, 1, 0, 0, 0));
        assert_eq!(at(2028, 2, 29, 23, 59, 59) + 1, at(2028, 3, 1, 0, 0, 0));
        assert_eq!(at(2026, 12, 20, 10, 0, 0) - at(2026, 12, 19, 10, 0, 0), 86_400);
    }

    #[test]
    fn ready_at_the_shortest_time_and_done_at_the_longest() {
        // Blueberry Lemon-Aid: 2 to 4 minutes
        let steep = Steep::start(0, 1000).unwrap();
        assert_eq!((steep.left(1000), steep.phase(1000)), (240, Phase::Steeping));
        assert_eq!(steep.phase(1119), Phase::Steeping);
        assert_eq!(steep.phase(1120), Phase::Ready);
        assert_eq!((steep.left(1239), steep.phase(1239)), (1, Phase::Ready));
        assert_eq!((steep.left(1240), steep.phase(1240)), (0, Phase::Done));
        // Kumaon Black: 3 to 4 minutes; Cool as a Cucumber and friends have a range too
        assert_eq!(Steep::start(8, 0).unwrap().phase(180), Phase::Ready);
        assert_eq!(Steep::start(200, 0), None);
    }

    #[test]
    fn an_old_or_odd_steep_is_dropped() {
        let steep = Steep::start(0, 1000).unwrap();
        assert!(steep.current(1000) && steep.current(1240) && steep.current(1240 + KEPT_AFTER - 1));
        assert!(!steep.current(1240 + KEPT_AFTER), "finished long ago");
        assert!(!steep.current(999), "the clock went back: it would run longer than the tea's time");
        assert!(!Steep { blend: 99, ends: 1000 }.current(1000));
    }
}
