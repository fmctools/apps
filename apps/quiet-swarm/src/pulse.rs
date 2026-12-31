//! What the game makes of the heart sensor's readings: which ones count, the starting reading, the smoothed
//! reading and how far it has to fall. Everything here lives in RAM for one session; nothing is kept or shown.

use cmf_wp2_ui::ONE;

/// Readings outside this range are taken as no reading.
pub const LOW: i32 = 30;
pub const HIGH: i32 = 220;

/// The starting reading is the median of this many valid readings, one a second.
pub const BASE_N: usize = 9;
/// The smoothed reading looks at this many readings.
const WINDOW: usize = 5;
/// A rise of this many beats above the start spreads the swarm as far as it goes.
const RISE: i32 = 10;

/// A reading that counts: on the wrist and plausible.
pub fn valid(worn: bool, bpm: i32) -> Option<u8> {
    (worn && (LOW..=HIGH).contains(&bpm)).then_some(bpm as u8)
}

pub fn median(values: &[u8]) -> u8 {
    let mut sorted = [0u8; BASE_N];
    let n = values.len().min(BASE_N);
    sorted[..n].copy_from_slice(&values[..n]);
    sorted[..n].sort_unstable();
    if n == 0 { 0 } else { sorted[n / 2] }
}

/// How many beats the reading has to fall below the start to settle the swarm.
///
/// A pulse that starts low has little room left: a resting pulse near 60 moves by a few beats when you sit still
/// and breathe slowly. A pulse that starts high (after stairs, after a walk) comes down by far more on its own in
/// the first minutes. So the drop asked for grows with the start, one beat for every 8 above 56, from 3 beats at
/// 63 and under to 8 beats at 96 and over: about 5 to 8 percent of the start. The numbers are a first guess and
/// have not been tried on a wrist.
pub fn target(start: u8) -> i32 {
    (3 + (i32::from(start) - 56) / 8).clamp(3, 8)
}

/// The last few readings. One or two wild ones among five do not move the value: it is the mean of the middle
/// three, in sixteenths of a beat.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Smooth {
    last: [u8; WINDOW],
}

impl Smooth {
    pub fn filled(with: u8) -> Self {
        Smooth { last: [with; WINDOW] }
    }

    pub fn push(&mut self, bpm: u8) {
        self.last.copy_within(1.., 0);
        self.last[WINDOW - 1] = bpm;
    }

    pub fn value_q4(&self) -> i32 {
        let mut sorted = self.last;
        sorted.sort_unstable();
        sorted[1..WINDOW - 1].iter().map(|&b| i32::from(b)).sum::<i32>() * 16 / (WINDOW as i32 - 2)
    }
}

/// How far the smoothed reading is below the start, in sixteenths of a beat (negative: above it).
pub fn drop_q4(start: u8, smooth: &Smooth) -> i32 {
    i32::from(start) * 16 - smooth.value_q4()
}

/// The drop as a share of the target: 0 at the start, `ONE` at the target, down to `-ONE` for a rise of `RISE`
/// beats or more.
pub fn level(start: u8, smooth: &Smooth) -> i32 {
    let drop = drop_q4(start, smooth);
    if drop >= 0 { (drop * ONE / (target(start) * 16)).min(ONE) } else { (drop * ONE / (RISE * 16)).max(-ONE) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_off_the_wrist_or_out_of_range_do_not_count() {
        assert_eq!(valid(true, 72), Some(72));
        assert_eq!(valid(false, 72), None);
        assert_eq!(valid(true, 0), None);
        assert_eq!(valid(true, 29), None);
        assert_eq!(valid(true, 30), Some(30));
        assert_eq!(valid(true, 220), Some(220));
        assert_eq!(valid(true, 221), None);
        assert_eq!(valid(true, -5), None);
        assert_eq!(valid(true, 255), None);
    }

    #[test]
    fn the_start_is_the_median_of_noisy_readings() {
        assert_eq!(median(&[70, 74, 71, 73, 72, 71, 72, 73, 72]), 72);
        // two wild readings among nine do not move it
        assert_eq!(median(&[72, 140, 71, 73, 72, 31, 72, 73, 71]), 72);
        assert_eq!(median(&[]), 0);
    }

    #[test]
    fn the_target_grows_with_the_start() {
        assert_eq!(target(40), 3);
        assert_eq!(target(60), 3);
        assert_eq!(target(63), 3);
        assert_eq!(target(64), 4);
        assert_eq!(target(72), 5);
        assert_eq!(target(80), 6);
        assert_eq!(target(88), 7);
        assert_eq!(target(96), 8);
        assert_eq!(target(180), 8);
        for start in 30..=219u8 {
            assert!(target(start) <= target(start + 1), "{start}");
            // always reachable: a small part of the start
            assert!(target(start) * 100 <= i32::from(start) * 11, "{start}");
        }
    }

    #[test]
    fn one_wild_reading_does_not_move_the_smoothed_value() {
        let mut s = Smooth::filled(70);
        assert_eq!(s.value_q4(), 70 * 16);
        s.push(150);
        assert_eq!(s.value_q4(), 70 * 16);
        s.push(35);
        assert_eq!(s.value_q4(), 70 * 16);
        // a real change comes through once most of the window has it
        let mut s = Smooth::filled(70);
        for _ in 0..2 {
            s.push(66);
        }
        assert!(s.value_q4() < 70 * 16 && s.value_q4() > 66 * 16);
        for _ in 0..2 {
            s.push(66);
        }
        assert_eq!(s.value_q4(), 66 * 16);
    }

    #[test]
    fn the_level_follows_the_drop_and_a_rise_goes_negative() {
        let at = |start: u8, now: u8| level(start, &Smooth::filled(now));
        assert_eq!(at(80, 80), 0);
        assert_eq!(at(80, 77), ONE / 2); // target 6
        assert_eq!(at(80, 74), ONE);
        assert_eq!(at(80, 60), ONE);
        assert_eq!(at(60, 59), ONE / 3); // target 3
        assert_eq!(at(60, 57), ONE);
        assert_eq!(at(80, 85), -ONE / 2);
        assert_eq!(at(80, 90), -ONE);
        assert_eq!(at(80, 140), -ONE);
        let mut last = ONE;
        for now in 70..=95u8 {
            assert!(at(80, now) <= last, "{now}");
            last = at(80, now);
        }
    }
}
