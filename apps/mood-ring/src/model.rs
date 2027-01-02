//! The eight Moods, what the app saves, when the sensors run and how the time reads. No screen here.

/// Moody Teas' eight Moods, in their order, with their brand colors (0xRRGGBB). Sleepy and Hydrated are needs under
/// Wellness, not moods, so they are not here.
pub const MOODS: [(&str, u32); 8] = [
    ("Calm", 0x74C1E9),
    ("Cozy", 0xD76800),
    ("Focus", 0x8F0000),
    ("Invigorate", 0x9FBA81),
    ("Joyful", 0x015500),
    ("Loving", 0xF78DA7),
    ("Refreshed", 0x00C1C1),
    ("Wellness", 0x1A9983),
];

/// A picked mood shows for this long, in minutes; then the face asks again.
pub const MOOD_FRESH_MIN: u32 = 4 * 60;

/// RGB565 of 0xRRGGBB, as LVGL styles take it.
pub const fn rgb565(rgb: u32) -> i32 {
    (((rgb >> 19 & 0x1F) << 11) | ((rgb >> 10 & 0x3F) << 5) | (rgb >> 3 & 0x1F)) as i32
}

/// What survives a restart: the learned resting rate and the last mood. Heart rates are never logged; the resting
/// rate stays in the app's own storage on the watch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub resting: u32,
    pub learned_s: u32,
    /// Index into [`MOODS`], if one was picked.
    pub mood: Option<u8>,
    /// Local minutes since 2000-01-01 when it was picked.
    pub mood_at: u32,
    /// The last level read while still (0..=100), and its local minute: the face starts again often (a page on the
    /// Watch 3 Pro restarts each time it comes back), and should not forget the last reading each time.
    pub level: Option<u8>,
    pub level_at: u32,
}

const MAGIC: [u8; 3] = *b"MR1";
pub const SAVED_LEN: usize = 21;

impl Saved {
    pub fn to_bytes(&self) -> [u8; SAVED_LEN] {
        let mut b = [0u8; SAVED_LEN];
        b[..3].copy_from_slice(&MAGIC);
        b[3] = self.mood.unwrap_or(0xFF);
        b[4..8].copy_from_slice(&self.resting.to_le_bytes());
        b[8..12].copy_from_slice(&self.learned_s.to_le_bytes());
        b[12..16].copy_from_slice(&self.mood_at.to_le_bytes());
        b[16] = self.level.unwrap_or(0xFF);
        b[17..21].copy_from_slice(&self.level_at.to_le_bytes());
        b
    }

    /// The saved bytes, or a fresh start when they are not this app's.
    pub fn from_bytes(b: &[u8]) -> Saved {
        if b.len() != SAVED_LEN || b[..3] != MAGIC {
            return Saved::default();
        }
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Saved {
            mood: (usize::from(b[3]) < MOODS.len()).then_some(b[3]),
            resting: u(4),
            learned_s: u(8),
            mood_at: u(12),
            level: (b[16] <= 100).then_some(b[16]),
            level_at: u(17),
        }
    }

    /// The mood to show at local minute `now_min`: picked within [`MOOD_FRESH_MIN`].
    pub fn fresh_mood(&self, now_min: u32) -> Option<u8> {
        let m = self.mood?;
        let age = now_min.checked_sub(self.mood_at)?;
        (age < MOOD_FRESH_MIN).then_some(m)
    }
}

/// The sensors run in short spells, not all the time: the heart sensor keeps the watch out of deep sleep and costs
/// battery. Every [`CYCLE_MS`] the accelerometer runs for [`ACCEL_MS`]; the heart sensor joins it after [`HR_AFTER_MS`],
/// so the wrist has been watched for a while when the first heart rate comes.
pub const CYCLE_MS: u32 = 10 * 60_000;
pub const ACCEL_MS: u32 = 150_000;
pub const HR_AFTER_MS: u32 = 30_000;

/// (accelerometer, heart sensor) at `now` in the cycle that started at `start`.
pub fn sensors(now: u32, start: u32) -> (bool, bool) {
    let o = now.wrapping_sub(start) % CYCLE_MS;
    (o < ACCEL_MS, (HR_AFTER_MS..ACCEL_MS).contains(&o))
}

/// A cycle start that has both sensors on from `now`: the wearer looked or tapped.
pub fn spell_now(now: u32) -> u32 {
    now.wrapping_sub(HR_AFTER_MS)
}

/// When the sensors next change, from `now`, in ms.
pub fn sensors_change_in(now: u32, start: u32) -> u32 {
    let o = now.wrapping_sub(start) % CYCLE_MS;
    [HR_AFTER_MS, ACCEL_MS, CYCLE_MS].into_iter().find(|&e| e > o).unwrap_or(CYCLE_MS) - o
}

/// "9:05 AM" or "09:05", from 24-hour `hour`.
pub fn clock(hour: u8, minute: u8, twelve: bool, buf: &mut [u8; 8]) -> &str {
    let h = if twelve { (hour + 11) % 12 + 1 } else { hour };
    let mut n = 0;
    if !twelve || h >= 10 {
        buf[n] = b'0' + h / 10;
        n += 1;
    }
    for c in [b'0' + h % 10, b':', b'0' + minute / 10, b'0' + minute % 10] {
        buf[n] = c;
        n += 1;
    }
    if twelve {
        for c in [b' ', if hour < 12 { b'A' } else { b'P' }, b'M'] {
            buf[n] = c;
            n += 1;
        }
    }
    core::str::from_utf8(&buf[..n]).unwrap_or("")
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Tue Dec 29".
pub fn date(weekday: u8, month: u8, day: u8, buf: &mut [u8; 12]) -> &str {
    let mut n = 0;
    let mut put = |s: &[u8]| {
        for &c in s {
            buf[n] = c;
            n += 1;
        }
    };
    put(DAYS[usize::from(weekday) % 7].as_bytes());
    put(b" ");
    put(MONTHS[usize::from(month.clamp(1, 12)) - 1].as_bytes());
    put(b" ");
    if day >= 10 {
        put(&[b'0' + day / 10 % 10]);
    }
    put(&[b'0' + day % 10]);
    core::str::from_utf8(&buf[..n]).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eight_moods_exactly() {
        let names: Vec<_> = MOODS.iter().map(|m| m.0).collect();
        assert_eq!(names, ["Calm", "Cozy", "Focus", "Invigorate", "Joyful", "Loving", "Refreshed", "Wellness"]);
    }

    #[test]
    fn saved_round_trips_and_strangers_start_fresh() {
        let s = Saved { resting: 61 << 16, learned_s: 4000, mood: Some(5), mood_at: 13_700_000, level: Some(37), level_at: 13_700_010 };
        assert_eq!(Saved::from_bytes(&s.to_bytes()), s);
        assert_eq!(Saved::from_bytes(b"H1abc"), Saved::default());
        let mut b = s.to_bytes();
        b[3] = 9;
        assert_eq!(Saved::from_bytes(&b).mood, None);
    }

    #[test]
    fn a_mood_goes_stale() {
        let s = Saved { mood: Some(0), mood_at: 1000, ..Saved::default() };
        assert_eq!(s.fresh_mood(1000), Some(0));
        assert_eq!(s.fresh_mood(1000 + MOOD_FRESH_MIN - 1), Some(0));
        assert_eq!(s.fresh_mood(1000 + MOOD_FRESH_MIN), None);
        assert_eq!(s.fresh_mood(999), None, "a clock set back");
        assert_eq!(Saved::default().fresh_mood(1000), None);
    }

    #[test]
    fn sensors_run_in_spells() {
        assert_eq!(sensors(0, 0), (true, false));
        assert_eq!(sensors(HR_AFTER_MS, 0), (true, true));
        assert_eq!(sensors(ACCEL_MS, 0), (false, false));
        assert_eq!(sensors(CYCLE_MS + 1, 0), (true, false));
        assert_eq!(sensors(5, spell_now(5)), (true, true));
        assert_eq!(sensors_change_in(0, 0), HR_AFTER_MS);
        assert_eq!(sensors_change_in(ACCEL_MS, 0), CYCLE_MS - ACCEL_MS);
        // a quarter of the time at most with the heart sensor on
        let on = (0..CYCLE_MS / 1000).filter(|s| sensors(s * 1000, 0).1).count() as u32;
        assert!(on * 4 <= CYCLE_MS / 1000);
        // wraps with now()
        assert_eq!(sensors(10, u32::MAX - 100), (true, false));
    }

    #[test]
    fn clock_follows_the_watch_setting() {
        let mut b = [0; 8];
        assert_eq!(clock(9, 5, true, &mut b), "9:05 AM");
        assert_eq!(clock(0, 0, true, &mut b), "12:00 AM");
        assert_eq!(clock(23, 59, true, &mut b), "11:59 PM");
        assert_eq!(clock(12, 30, true, &mut b), "12:30 PM");
        assert_eq!(clock(9, 5, false, &mut b), "09:05");
        assert_eq!(clock(23, 59, false, &mut b), "23:59");
        let mut d = [0; 12];
        assert_eq!(date(2, 12, 29, &mut d), "Tue Dec 29");
        assert_eq!(date(0, 1, 4, &mut d), "Sun Jan 4");
    }

    #[test]
    fn colors() {
        assert_eq!(rgb565(0xFFFFFF), 0xFFFF);
        assert_eq!(rgb565(0x000000), 0);
        assert_eq!(rgb565(0xFF0000), 0xF800);
    }
}
