//! Story time. A tick is one minute of the watch's local clock, counted from 2000-01-01, so a wait's end is a
//! date and a time of day that survives the app closing. With the `fast` feature (emulator runs only) a tick is a
//! second and every wait lasts a few of them.

use crate::line::Line;

/// Ticks in a day.
#[cfg(not(feature = "fast"))]
pub const DAY: u32 = 1440;
#[cfg(feature = "fast")]
pub const DAY: u32 = 86_400;

pub const TICK_MS: u32 = 86_400_000 / DAY;
const MINUTE: u32 = DAY / 1440;
/// She is up again at 8:30.
pub const MORNING: u32 = (8 * 60 + 30) * MINUTE;
const LATE: u32 = 22 * 60 * MINUTE;
/// The shortest night, for a reader who is a day behind.
const NAP: u32 = 20 * MINUTE;
/// A day begun less than this before the morning hour ends at that same morning.
const DAY_MIN: u32 = 120 * MINUTE;
/// Without a clock a wait runs only while the app is open, so it is cut to this.
#[cfg(not(feature = "fast"))]
pub const BLIND: u32 = 2;
#[cfg(feature = "fast")]
pub const BLIND: u32 = 6;
/// A year the watch reports before the phone has set its clock.
const UNSET_BEFORE: u32 = 2024;

/// Days from 2000-01-01 to a civil date.
fn days(year: u32, month: u32, day: u32) -> u32 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    // 730_425 days from 0000-03-01 to 2000-01-01
    (era * 146_097 + doe).saturating_sub(730_425)
}

/// The tick of a local date and time, or `None` for a clock that was never set or is nonsense.
pub fn tick_of(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<u32> {
    let sane = (UNSET_BEFORE..2200).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    if !sane || hour > 23 || minute > 59 {
        return None;
    }
    let seconds = hour * 3600 + minute * 60 + second.min(59);
    Some(days(year, month, day) * DAY + seconds / (86_400 / DAY))
}

/// How long a wait of this many story minutes is.
pub fn span(minutes: u16) -> u32 {
    #[cfg(not(feature = "fast"))]
    return u32::from(minutes).max(1);
    #[cfg(feature = "fast")]
    return if minutes <= 30 { 8 } else { 4 };
}

fn morning_after(t: u32) -> u32 {
    let m = t / DAY * DAY + MORNING;
    if m > t { m } else { m + DAY }
}

/// When a night that starts at `now` ends: the first morning after the story day began (`day_start`, 0 if not
/// known). For a reader who is a whole day behind it is a short nap by day, and the coming morning by night, so
/// she is never back between 22:00 and the morning hour.
pub fn night_end(now: u32, day_start: u32) -> u32 {
    #[cfg(feature = "fast")]
    {
        let _ = day_start;
        return now + 4;
    }
    #[cfg(not(feature = "fast"))]
    {
        // a day that began before the morning hour still runs to the next one, or an early reader loses a day
        let from = if day_start == 0 || day_start > now { now } else { (day_start + DAY_MIN).max(day_start / DAY * DAY + MORNING) };
        let t = morning_after(from);
        if t >= now + NAP {
            return t;
        }
        let of_day = now % DAY;
        if of_day >= LATE || of_day < MORNING { morning_after(now).max(now + NAP) } else { now + NAP }
    }
}

/// A wait in progress. `left_ms` only ever shrinks: by the time the app is open, and to what the clock says is left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wait {
    /// The tick she is back, 0 while the watch has no clock.
    pub deadline: u32,
    pub left_ms: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Poll {
    pub done: bool,
    /// The deadline moved: worth saving.
    pub moved: bool,
}

fn ticks_up(ms: u32) -> u32 {
    ms.div_ceil(TICK_MS)
}

impl Wait {
    /// A wait of `minutes` (`None`: the night) starting now.
    pub fn start(minutes: Option<u16>, wall: Option<u32>, day_start: u32) -> Wait {
        let Some(now) = wall else {
            return Wait { deadline: 0, left_ms: minutes.map_or(BLIND, |m| span(m).min(BLIND)) * TICK_MS };
        };
        let deadline = match minutes {
            Some(m) => now + span(m),
            None => night_end(now, day_start),
        };
        Wait { deadline, left_ms: (deadline - now) * TICK_MS }
    }

    /// From a save: the deadline, and the ticks that were left when it was written.
    pub fn resume(deadline: u32, left: u32) -> Wait {
        Wait { deadline, left_ms: left.min(2 * DAY) * TICK_MS }
    }

    pub fn left_ticks(&self) -> u32 {
        ticks_up(self.left_ms)
    }

    /// `open_ms` more of the app being open have passed, and the clock reads `wall`.
    pub fn poll(&mut self, open_ms: u32, wall: Option<u32>) -> Poll {
        self.left_ms = self.left_ms.saturating_sub(open_ms);
        let mut moved = false;
        if let Some(now) = wall {
            let left = self.left_ticks();
            if self.deadline == 0 {
                // the clock arrived during the wait
                self.deadline = now + left;
                moved = true;
            }
            let by_clock = self.deadline.saturating_sub(now);
            if by_clock > left + 1 {
                // the clock went back: the wait keeps the length it had left
                self.deadline = now + left;
                moved = true;
            } else if by_clock < left {
                self.left_ms = by_clock * TICK_MS;
            }
        }
        Poll { done: self.left_ms == 0, moved }
    }
}

/// "4:10 PM".
pub fn clock_text<const N: usize>(tick: u32, out: &mut Line<N>) {
    let minute_of_day = tick % DAY / MINUTE;
    let (h, m) = (minute_of_day / 60, minute_of_day % 60);
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    out.num(h12).push(":");
    if m < 10 {
        out.push("0");
    }
    out.num(m).push(if h < 12 { " AM" } else { " PM" });
}

/// "Back around 4:10 PM", "Back tomorrow, 8:30 AM", or with no clock "Back in about 2 min".
pub fn away_text<const N: usize>(w: &Wait, wall: Option<u32>, out: &mut Line<N>) {
    match wall {
        Some(now) if w.deadline != 0 => {
            if w.deadline / DAY > now / DAY {
                out.push("Back tomorrow, ");
            } else {
                out.push("Back around ");
            }
            clock_text(w.deadline, out);
        }
        _ => {
            let minutes = (w.left_ms.div_ceil(60_000)).max(1);
            out.push("Back in about ").num(minutes).push(" min");
        }
    }
}

/// "Back since 4:10 PM", "Back since yesterday, 4:10 PM", "Back since 3 days ago, 4:10 PM".
pub fn since_text<const N: usize>(back: u32, now: u32, out: &mut Line<N>) {
    let days = (now / DAY).saturating_sub(back / DAY);
    out.push("Back since ");
    match days {
        0 => {}
        1 => {
            out.push("yesterday, ");
        }
        n => {
            out.num(n).push(" days ago, ");
        }
    }
    clock_text(back, out);
}

#[cfg(all(test, not(feature = "fast")))]
mod tests {
    use super::*;

    fn at(day: u32, h: u32, m: u32) -> u32 {
        day * DAY + h * 60 + m
    }

    fn text(f: impl Fn(&mut Line<40>)) -> String {
        let mut l = Line::new();
        f(&mut l);
        l.as_str().to_string()
    }

    #[test]
    fn ticks_count_minutes_from_2000() {
        assert_eq!(tick_of(2024, 1, 1, 0, 0, 0), Some(8766 * 1440));
        assert_eq!(tick_of(2026, 12, 21, 16, 10, 59), Some(days(2026, 12, 21) * 1440 + 16 * 60 + 10));
        assert_eq!(days(2024, 3, 1) - days(2024, 2, 28), 2, "a leap day");
        assert_eq!(days(2027, 1, 1) - days(2026, 12, 31), 1);
        assert_eq!(days(2000, 1, 1), 0);
    }

    #[test]
    fn an_unset_or_broken_clock_is_no_clock() {
        assert_eq!(tick_of(2000, 1, 1, 0, 3, 0), None);
        assert_eq!(tick_of(1970, 1, 1, 0, 0, 0), None);
        assert_eq!(tick_of(2026, 13, 1, 0, 0, 0), None);
        assert_eq!(tick_of(2026, 0, 0, 0, 0, 0), None);
        assert_eq!(tick_of(2026, 5, 5, 24, 0, 0), None);
    }

    #[test]
    fn a_wait_ends_at_its_wall_clock_minute() {
        let now = at(9000, 15, 0);
        let mut w = Wait::start(Some(70), Some(now), 0);
        assert_eq!(w.deadline, at(9000, 16, 10));
        assert_eq!(text(|l| away_text(&w, Some(now), l)), "Back around 4:10 PM");
        assert!(!w.poll(1000, Some(now + 69)).done);
        assert!(w.poll(0, Some(now + 70)).done);
    }

    #[test]
    fn a_wait_needs_no_open_app_and_a_far_jump_just_ends_it() {
        let now = at(9000, 15, 0);
        let w = Wait::start(Some(70), Some(now), 0);
        // saved, closed, opened three days later
        let mut again = Wait::resume(w.deadline, w.left_ticks());
        assert!(again.poll(0, Some(now + 3 * DAY)).done);
        assert_eq!(again.deadline, w.deadline, "she is back since the time the wait ended");
    }

    #[test]
    fn a_clock_set_back_never_makes_a_wait_longer_than_it_had_left() {
        let now = at(9000, 15, 0);
        let mut w = Wait::start(Some(60), Some(now), 0);
        assert!(!w.poll(20 * 60_000, Some(now + 20)).done);
        // the phone sets the watch back a day
        let earlier = now + 20 - DAY;
        let p = w.poll(0, Some(earlier));
        assert!(p.moved && !p.done);
        assert_eq!(w.deadline, earlier + 40);
        // and across a restart: what was left when it was saved is the most it can be
        let mut again = Wait::resume(at(9000, 16, 0), 60);
        assert!(again.poll(0, Some(at(8990, 3, 0))).moved);
        assert_eq!(again.deadline, at(8990, 4, 0));
    }

    #[test]
    fn with_no_clock_a_wait_is_short_and_runs_on_open_time() {
        let mut w = Wait::start(Some(180), None, 0);
        assert_eq!((w.deadline, w.left_ms), (0, BLIND * 60_000));
        assert_eq!(text(|l| away_text(&w, None, l)), "Back in about 2 min");
        assert!(!w.poll(119_000, None).done);
        assert_eq!(text(|l| away_text(&w, None, l)), "Back in about 1 min");
        assert!(w.poll(1000, None).done);
        assert_eq!(Wait::start(None, None, 0).left_ms, BLIND * 60_000, "a night too");
    }

    #[test]
    fn a_clock_that_arrives_mid_wait_anchors_what_is_left() {
        let mut w = Wait::start(Some(180), None, 0);
        w.poll(30_000, None);
        let now = at(9000, 10, 0);
        let p = w.poll(0, Some(now));
        assert!(p.moved && !p.done);
        assert_eq!(w.deadline, now + 2);
        assert!(w.poll(0, Some(now + 2)).done);
    }

    #[test]
    fn the_night_ends_at_half_past_eight() {
        // a day that began at 8:30 and ends in the afternoon or late at night
        let start = at(9000, 8, 30);
        assert_eq!(night_end(at(9000, 15, 0), start), at(9001, 8, 30));
        assert_eq!(night_end(at(9000, 23, 50), start), at(9001, 8, 30));
        assert_eq!(night_end(at(9001, 2, 0), start), at(9001, 8, 30));
        // a first day begun in the evening, or before dawn
        assert_eq!(night_end(at(9000, 21, 0), at(9000, 20, 0)), at(9001, 8, 30));
        assert_eq!(night_end(at(9000, 6, 0), at(9000, 5, 0)), at(9001, 8, 30));
        // a first day begun at 8:00 is not over at 8:30
        assert_eq!(night_end(at(9000, 9, 0), at(9000, 8, 0)), at(9001, 8, 30));
        // no known start: the coming morning
        assert_eq!(night_end(at(9000, 13, 0), 0), at(9001, 8, 30));
    }

    #[test]
    fn a_reader_a_day_behind_gets_a_nap_but_never_a_return_in_the_small_hours() {
        let start = at(9000, 8, 30);
        assert_eq!(night_end(at(9001, 14, 0), start), at(9001, 14, 20));
        assert_eq!(night_end(at(9001, 23, 0), start), at(9002, 8, 30));
        assert_eq!(night_end(at(9002, 3, 40), start), at(9002, 8, 30));
        assert_eq!(night_end(at(9002, 8, 25), start), at(9002, 8, 45));
        for minute in 0..3 * DAY {
            let end = night_end(at(9000, 9, 0) + minute, start);
            let of_day = end % DAY;
            assert!((MORNING..=LATE + NAP).contains(&of_day), "back at {}:{:02}", of_day / 60, of_day % 60);
            assert!(end >= at(9000, 9, 0) + minute + NAP.min(5) && end <= at(9000, 9, 0) + minute + DAY);
        }
    }

    #[test]
    fn the_night_shows_tomorrow_and_a_late_return_says_since_when() {
        let now = at(9000, 21, 5);
        let w = Wait::start(None, Some(now), at(9000, 8, 30));
        assert_eq!(text(|l| away_text(&w, Some(now), l)), "Back tomorrow, 8:30 AM");
        assert_eq!(text(|l| since_text(at(9000, 16, 10), at(9000, 18, 0), l)), "Back since 4:10 PM");
        assert_eq!(text(|l| since_text(at(9000, 0, 5), at(9001, 7, 0), l)), "Back since yesterday, 12:05 AM");
        assert_eq!(text(|l| since_text(at(9000, 12, 0), at(9004, 7, 0), l)), "Back since 4 days ago, 12:00 PM");
    }
}
