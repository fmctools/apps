//! Days and minutes since 2000-01-01, so dates can be added to and compared without a calendar library.

pub const MIN_PER_DAY: i64 = 1440;

/// Days since 2000-01-01 of a civil date (proleptic Gregorian).
pub fn days(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 730_425 // 2000-03-01 based era count minus the days from 0000-03-01 to 2000-01-01
}

/// The civil date of a day since 2000-01-01: (year, month, day).
pub fn civil(d: i64) -> (i32, u32, u32) {
    let z = d + 730_425;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as i32;
    (year, month, day)
}

/// 0 = Sunday.
pub fn weekday(d: i64) -> u32 {
    (d + 6).rem_euclid(7) as u32 // 2000-01-01 was a Saturday
}

pub const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        assert_eq!(days(2000, 1, 1), 0);
        assert_eq!(days(2000, 3, 1), 60);
        assert_eq!(civil(0), (2000, 1, 1));
        for d in [-400, 0, 59, 60, 365, 9_860, 9_861, 10_000, 40_000] {
            let (y, m, dd) = civil(d);
            assert_eq!(days(y, m, dd), d);
        }
        assert_eq!(civil(days(2027, 1, 3)), (2027, 1, 3));
        assert_eq!(weekday(days(2027, 1, 3)), 0); // a Sunday
        assert_eq!(weekday(days(2026, 12, 25)), 5); // a Friday
    }
}
