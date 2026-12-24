//! The Hijri date by the tabular (Kuwaiti) calendar: 30-year cycles of 10 631 days with leap years 2, 5, 7, 10,
//! 13, 16, 18, 21, 24, 26 and 29, months of 30 and 29 days alternating, the civil epoch (1 Muharram 1 AH = Friday
//! 16 July 622, Julian). It is an arithmetic calendar: the month a sighting committee declares can start a day or two
//! apart, which is what the user's ±2 day adjustment is for.

/// Muharram .. Dhul Hijjah, in plain ASCII (the watch's fonts draw anything else as `?`).
pub const MONTHS: [&str; 12] =
    ["Muharram", "Safar", "Rabi I", "Rabi II", "Jumada I", "Jumada II", "Rajab", "Shaban", "Ramadan", "Shawwal", "Dhul Qadah", "Dhul Hijjah"];

/// Day number 1970-01-01 = 0 to Julian Day Number.
const JDN_1970: i64 = 2_440_588;

/// The Hijri (year, month 1–12, day) of `days` from 1970-01-01, moved by `adjust` days.
pub fn hijri(days: i64, adjust: i32) -> (i32, u32, u32) {
    let jd = days + adjust as i64 + JDN_1970;
    let l = jd - 1_948_440 + 10_632;
    let n = (l - 1).div_euclid(10_631);
    let l = l - 10_631 * n + 354;
    let j = ((10_985 - l) / 5_316) * ((50 * l) / 17_719) + (l / 5_670) * ((43 * l) / 15_238);
    let l = l - ((30 - j) / 15) * ((17_719 * j) / 50) - (j / 16) * ((15_238 * j) / 43) + 29;
    let m = (24 * l) / 709;
    let d = l - (709 * m) / 24;
    let y = 30 * n + j - 30;
    (y as i32, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astro::days_from_civil;

    fn h(y: i32, m: u32, d: u32) -> (i32, u32, u32) {
        hijri(days_from_civil(y, m, d), 0)
    }

    #[test]
    fn known_dates() {
        // api.aladhan.com /v1/gToH with calendarMethod=MATHEMATICAL
        assert_eq!(h(2026, 1, 1), (1447, 7, 12));
        assert_eq!(h(2026, 3, 5), (1447, 9, 16));
        assert_eq!(h(2026, 6, 21), (1448, 1, 5));
        assert_eq!(h(2026, 12, 2), (1448, 6, 21));
        // the start of the era: 1 Muharram 1 = 16 July 622 Julian = 19 July 622 proleptic Gregorian
        assert_eq!(h(622, 7, 19), (1, 1, 1));
        // 1 Muharram 1400 = 21 November 1979 (tabular)
        assert_eq!(h(1979, 11, 21), (1400, 1, 1));
    }

    #[test]
    fn every_day_follows_the_last() {
        let start = days_from_civil(2020, 1, 1);
        let mut prev = hijri(start, 0);
        for z in start + 1..start + 4_000 {
            let cur = hijri(z, 0);
            let next = if prev.2 < 29 || (prev.2 == 29 && cur.2 == 30) {
                (prev.0, prev.1, prev.2 + 1)
            } else if prev.1 == 12 {
                (prev.0 + 1, 1, 1)
            } else {
                (prev.0, prev.1 + 1, 1)
            };
            assert_eq!(cur, next, "day {z}");
            assert!(cur.2 <= 30 && (1..=12).contains(&cur.1));
            prev = cur;
        }
    }

    #[test]
    fn adjust_moves_the_day() {
        let z = days_from_civil(2026, 3, 5);
        assert_eq!(hijri(z, 1), (1447, 9, 17));
        assert_eq!(hijri(z, -2), (1447, 9, 14));
    }

    #[test]
    fn month_names_are_ascii_and_short() {
        for m in MONTHS {
            assert!(m.is_ascii() && m.len() <= 11, "{m}");
        }
    }
}
