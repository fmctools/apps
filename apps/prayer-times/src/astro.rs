//! Prayer times from the sun's position, in integers only (the watch has no FPU; floats would pull in soft-float).
//!
//! The method is the one PrayTimes.org and api.aladhan.com use, step for step, so the times agree with theirs:
//!
//! - the sun's declination and the equation of time from the low-precision formulas of the U.S. Naval Observatory
//!   (`sun` below), evaluated once per time at a first guess of its hour (PrayTimes' single iteration);
//! - Dhuhr at the solar transit, sunrise and sunset at −0.833°, Fajr and Isha at the method's depression angle (or
//!   Isha a fixed time after Maghrib), Asr when an object's shadow is its noon shadow plus 1 (Shafi'i) or 2 (Hanafi)
//!   times its length, Maghrib at sunset;
//! - Fajr and Isha are kept within a share of the night (sunset to sunrise) after sunset and before sunrise: the
//!   high-latitude rule. PrayTimes applies it everywhere; here it applies from 48° on, and below that only on a day
//!   the sun never reaches the angle, so a seventh of the night can't move Cairo's Fajr. With the angle-based rule
//!   (Aladhan's default) both give the same times below 48°.
//!
//! Angles are i64 nanodegrees ([`ND`] per degree), sines and cosines Q30 ([`ONE`]), times milliseconds. The trig
//! is CORDIC ([`sin_cos`], [`atan2`]), good to about 1e-8°: far below the minute the times are rounded to.

/// Nanodegrees per degree.
pub const ND: i64 = 1_000_000_000;
/// 1.0 in Q30.
pub const ONE: i64 = 1 << 30;
const TURN: i64 = 360 * ND;
const HALF: i64 = 180 * ND;
const QUARTER: i64 = 90 * ND;
/// Milliseconds.
pub const MIN_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MIN_MS;
pub const DAY_MS: i64 = 24 * HOUR_MS;

/// atan(2^-i) in nanodegrees.
const ATAN: [i64; 34] = [
    45000000000, 26565051177, 14036243468, 7125016349, 3576334375, 1789910608, 895173710, 447614171, 223810500,
    111905677, 55952892, 27976453, 13988227, 6994114, 3497057, 1748528, 874264, 437132, 218566, 109283, 54642, 27321,
    13660, 6830, 3415, 1708, 854, 427, 213, 107, 53, 27, 13, 7,
];
/// The CORDIC gain's inverse, 0.60725293500888, in Q40.
const K40: i64 = 667_681_663_043;

/// `a` in [0, 360°).
fn fix_angle(a: i64) -> i64 {
    a.rem_euclid(TURN)
}

/// `a` in [-180°, 180°).
fn wrap_angle(a: i64) -> i64 {
    (a + HALF).rem_euclid(TURN) - HALF
}

/// sin and cos of `a` nanodegrees, Q30.
pub fn sin_cos(a: i64) -> (i64, i64) {
    let mut a = wrap_angle(a);
    let mut neg = false;
    if a > QUARTER {
        a -= HALF;
        neg = true;
    } else if a < -QUARTER {
        a += HALF;
        neg = true;
    }
    // rotation mode in Q40, from (K, 0) by `a`
    let (mut x, mut y, mut z) = (K40, 0i64, a);
    for (i, &t) in ATAN.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if z >= 0 {
            x -= dx;
            y += dy;
            z -= t;
        } else {
            x += dx;
            y -= dy;
            z += t;
        }
    }
    let r = |v: i64| (v + (1 << 9)) >> 10;
    let (s, c) = (r(y).clamp(-ONE, ONE), r(x).clamp(-ONE, ONE));
    if neg { (-s, -c) } else { (s, c) }
}

pub fn sin(a: i64) -> i64 {
    sin_cos(a).0
}

/// The angle of the vector (`x`, `y`) in nanodegrees, (-180°, 180°]; any scale.
pub fn atan2(y: i64, x: i64) -> i64 {
    if x == 0 && y == 0 {
        return 0;
    }
    let (mut x, mut y) = (x, y);
    let mut base = 0;
    if x < 0 {
        base = if y >= 0 { HALF } else { -HALF };
        x = -x;
        y = -y;
    }
    // scale so the larger side is about 2^40: precise, and the gain (1.65) can't overflow
    let bits = 64 - x.max(y.abs()).leading_zeros() as i32;
    let (mut x, mut y) = if bits > 40 { (x >> (bits - 40), y >> (bits - 40)) } else { (x << (40 - bits), y << (40 - bits)) };
    let mut z = 0i64;
    for (i, &t) in ATAN.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if y > 0 {
            x += dx;
            y -= dy;
            z += t;
        } else {
            x -= dx;
            y += dy;
            z -= t;
        }
    }
    let r = z + base;
    if r <= -HALF { r + TURN } else { r }
}

/// √(1 − v²) for a Q30 `v` in [-1, 1].
fn co(v: i64) -> i64 {
    let v = v.clamp(-ONE, ONE);
    ((ONE * ONE - v * v) as u64).isqrt() as i64
}

/// arcsin of a Q30 value, nanodegrees.
pub fn asin(s: i64) -> i64 {
    atan2(s, co(s))
}

/// arccos of a Q30 value, nanodegrees; `None` outside [-1, 1].
pub fn acos(c: i64) -> Option<i64> {
    (c.abs() <= ONE).then(|| atan2(co(c), c))
}

fn mul(a: i64, b: i64) -> i64 {
    (a * b) >> 30
}

/// Days from 1970-01-01 to the date (proleptic Gregorian; Howard Hinnant's `days_from_civil`).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day number from [`days_from_civil`].
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m, d)
}

/// Where the sun is at `d_u` micro-days from J2000.0 (2000-01-01 12:00 UT).
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    /// Declination, nanodegrees.
    pub decl: i64,
    /// Equation of time, ms (apparent minus mean solar time).
    pub eqt_ms: i64,
}

pub fn sun(d_u: i64) -> Sun {
    // mean anomaly g and mean longitude q: 357.529° + 0.98560028°·D, 280.459° + 0.98564736°·D
    let g = fix_angle(357_529_000_000 + 98_560_028 * d_u / 100_000);
    let q = fix_angle(280_459_000_000 + 98_564_736 * d_u / 100_000);
    // ecliptic longitude: q + 1.915° sin g + 0.020° sin 2g
    let l = fix_angle(q + ((1_915_000_000 * sin(g)) >> 30) + ((20_000_000 * sin(2 * g)) >> 30));
    // obliquity: 23.439° − 0.00000036°·D
    let e = 23_439_000_000 - 360 * d_u / 1_000_000;
    let (sl, cl) = sin_cos(l);
    let (se, ce) = sin_cos(e);
    let ra = atan2(mul(ce, sl), cl);
    let decl = asin(mul(se, sl));
    // eqt = q/15 − RA/15 (hours); 1° = 4 min
    let eqt = wrap_angle(q - ra);
    Sun { decl, eqt_ms: eqt * 24 / 100_000 }
}

/// How Fajr and Isha are found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Isha {
    /// Depression angle, millidegrees.
    Angle(i32),
    /// Minutes after Maghrib (in Ramadan the second value).
    Minutes(i32, i32),
}

/// A calculation method: Fajr's depression angle (millidegrees) and Isha.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Method {
    pub fajr: i32,
    pub isha: Isha,
}

/// Egyptian General Authority of Survey, Muslim World League, Umm al-Qura (Makkah), ISNA, Karachi: the order of
/// the setting.
pub const METHODS: [Method; 5] = [
    Method { fajr: 19_500, isha: Isha::Angle(17_500) },
    Method { fajr: 18_000, isha: Isha::Angle(17_000) },
    Method { fajr: 18_500, isha: Isha::Minutes(90, 120) },
    Method { fajr: 15_000, isha: Isha::Angle(15_000) },
    Method { fajr: 18_000, isha: Isha::Angle(18_000) },
];

/// The high-latitude rule: how much of the night Fajr may come before sunrise and Isha after sunset at most.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HighLat {
    /// angle / 60 of the night (Aladhan's default).
    Angle,
    /// A seventh of the night.
    Seventh,
    /// Half the night.
    Middle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Params {
    pub method: Method,
    /// 1 Shafi'i (and Maliki, Hanbali), 2 Hanafi.
    pub asr_factor: i64,
    pub high_lat: HighLat,
    /// In Ramadan (Umm al-Qura's Isha is later then).
    pub ramadan: bool,
}

/// Fajr, sunrise, Dhuhr, Asr, Maghrib, Isha.
pub const N: usize = 6;
pub const FAJR: usize = 0;
#[cfg_attr(not(test), allow(dead_code))]
pub const SUNRISE: usize = 1;
pub const DHUHR: usize = 2;
pub const ASR: usize = 3;
pub const MAGHRIB: usize = 4;
pub const ISHA: usize = 5;

/// The day's times in ms from local midnight of that date, unrounded: Isha may be past 24 h, Fajr before 0.
pub type Raw = [i64; N];

/// From this latitude on the high-latitude rule bounds Fajr and Isha even where the sun reaches their angle.
pub const HIGH_LAT_E4: u32 = 480_000;

/// Sunrise at −0.833°: refraction and the sun's radius.
const RISE_SET: i64 = -833_000_000;

/// The day's times for a place (`lat_e4`, `lon_e4`: 1e-4°, north and east positive) and a zone `offset_min` east
/// of UTC. `None` when the sun does not rise or set that day (polar day or night).
pub fn raw(y: i32, m: u32, d: u32, lat_e4: i32, lon_e4: i32, offset_min: i32, p: &Params) -> Option<Raw> {
    raw_with(y, m, d, lat_e4, lon_e4, offset_min, p, false)
}

/// [`raw`]; `aladhan_asr` takes Asr's shadow angle from the declination api.aladhan.com uses (its PHP library's
/// `asrTime` starts from the next day's 0 h UT, `gregoriantojd` + 0.5, and ignores the longitude: about 37 h later
/// than PrayTimes). Only the tests use it, to show that this is the whole difference.
fn raw_with(y: i32, m: u32, d: u32, lat_e4: i32, lon_e4: i32, offset_min: i32, p: &Params, aladhan_asr: bool) -> Option<Raw> {
    let lat = lat_e4 as i64 * 100_000;
    let (sphi, cphi) = sin_cos(lat);
    // J2000 days to the date's 0 h UT, then to local mean midnight at this longitude
    let base = (days_from_civil(y, m, d) - 10_957) * 1_000_000 - 500_000 - lon_e4 as i64 * 10 / 36;
    let at = |hour: i64| sun(base + hour * 1_000_000 / 24);
    let noon = |s: &Sun| (12 * HOUR_MS - s.eqt_ms).rem_euclid(DAY_MS);
    // the hour angle at which the sun's altitude is `alt` (ms), from its declination
    let angle_time = |alt: i64, hour: i64, ccw: bool| -> Option<i64> {
        let s = at(hour);
        let (sd, cd) = sin_cos(s.decl);
        let den = mul(cd, cphi);
        if den <= 0 {
            return None;
        }
        let num = sin(alt) - mul(sd, sphi);
        let c = (num << 30) / den;
        let h = acos(c)?;
        let t = h * 24 / 100_000; // nanodegrees of hour angle to ms: 1° = 4 min
        let n = noon(&s);
        Some(if ccw { n - t } else { n + t })
    };
    let asr_alt = {
        let s = if aladhan_asr { sun((days_from_civil(y, m, d) - 10_957) * 1_000_000 + 500_000 + 13 * 1_000_000 / 24) } else { at(13) };
        let (sz, cz) = sin_cos((lat - s.decl).abs());
        // arccot(factor + tan z)
        let tz = if cz == 0 { i64::MAX / 4 } else { (sz << 30) / cz };
        atan2(ONE, p.asr_factor * ONE + tz)
    };
    let fajr_alt = -(p.method.fajr as i64) * 1_000_000;
    let fajr = angle_time(fajr_alt, 5, true);
    let sunrise = angle_time(RISE_SET, 6, true)?;
    let dhuhr = noon(&at(12));
    let asr = angle_time(asr_alt, 13, false)?;
    let sunset = angle_time(RISE_SET, 18, false)?;
    let isha = match p.method.isha {
        Isha::Angle(a) => angle_time(-(a as i64) * 1_000_000, 18, false),
        Isha::Minutes(..) => None,
    };
    let shift = offset_min as i64 * MIN_MS - lon_e4 as i64 * 24; // zone − longitude/15
    let (sunrise, sunset) = (sunrise + shift, sunset + shift);
    // the high-latitude rule, as PrayTimes' adjustHighLats: never further from sunrise/sunset than a share of the night
    let night = (sunrise - sunset).rem_euclid(DAY_MS);
    let portion = |angle_mdeg: i64| match p.high_lat {
        HighLat::Angle => night * angle_mdeg / 60_000,
        HighLat::Seventh => night / 7,
        HighLat::Middle => night / 2,
    };
    // below 48° only where the angle is never reached; above it always (twilight is long there all summer)
    let high = lat_e4.unsigned_abs() >= HIGH_LAT_E4;
    let fp = portion(p.method.fajr as i64);
    let fajr = match fajr.map(|f| f + shift) {
        Some(f) if !high || (sunrise - f).rem_euclid(DAY_MS) <= fp => f,
        _ => sunrise - fp,
    };
    let maghrib = sunset;
    let isha = match p.method.isha {
        Isha::Angle(a) => {
            let ip = portion(a as i64);
            match isha.map(|i| i + shift) {
                Some(i) if !high || (i - sunset).rem_euclid(DAY_MS) <= ip => i,
                _ => sunset + ip,
            }
        }
        Isha::Minutes(m, ramadan) => maghrib + if p.ramadan { ramadan } else { m } as i64 * MIN_MS,
    };
    Some([fajr, sunrise, dhuhr + shift, asr + shift, maghrib, isha])
}

/// [`raw`] rounded to whole minutes (as Aladhan rounds), each moved by its `tune` minutes.
pub fn times(y: i32, m: u32, d: u32, lat_e4: i32, lon_e4: i32, offset_min: i32, p: &Params, tune: &[i8; N]) -> Option<[i32; N]> {
    rounded(raw(y, m, d, lat_e4, lon_e4, offset_min, p)?, tune)
}

fn rounded(r: Raw, tune: &[i8; N]) -> Option<[i32; N]> {
    let mut out = [0i32; N];
    for i in 0..N {
        out[i] = (r[i] + MIN_MS / 2).div_euclid(MIN_MS) as i32 + tune[i] as i32;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;
    use std::string::String;
    use std::vec::Vec;

    fn deg(nd: i64) -> f64 {
        nd as f64 / ND as f64
    }

    #[test]
    fn trig_matches_f64() {
        let mut a = -720 * ND;
        let mut worst = (0f64, 0f64);
        while a <= 720 * ND {
            let (s, c) = sin_cos(a);
            let r = deg(a).to_radians();
            worst.0 = worst.0.max((s as f64 / ONE as f64 - r.sin()).abs());
            worst.0 = worst.0.max((c as f64 / ONE as f64 - r.cos()).abs());
            a += 1_234_567_891;
        }
        for i in -100..=100 {
            for j in -100..=100 {
                let (y, x) = (i * 12_345_678i64, j * 9_876_543i64);
                if x == 0 && y == 0 {
                    continue;
                }
                let want = (y as f64).atan2(x as f64).to_degrees();
                let mut d = deg(atan2(y, x)) - want;
                if d > 180.0 {
                    d -= 360.0;
                } else if d < -180.0 {
                    d += 360.0;
                }
                worst.1 = worst.1.max(d.abs());
            }
        }
        assert!(worst.0 < 3e-9, "sin/cos off by {}", worst.0);
        assert!(worst.1 < 1e-7, "atan2 off by {}°", worst.1);
        // arccos near ±1, where sunrise at high latitudes lives
        for v in [-ONE, -ONE + 1000, -ONE / 2, 0, 1, ONE / 3, ONE - 100_000, ONE - 1, ONE] {
            let want = (v as f64 / ONE as f64).acos().to_degrees();
            let got = deg(acos(v).unwrap());
            assert!((got - want).abs() < 1e-6, "acos({v}) {got} vs {want}");
        }
        assert_eq!(acos(ONE + 1), None);
        assert!((deg(asin(ONE / 2)) - 30.0).abs() < 1e-7);
    }

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 1, 1), 10_957);
        assert_eq!(days_from_civil(2026, 12, 2), 20_789);
        for z in [-800_000, -1, 0, 59, 10_957, 20_789, 100_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(civil_from_days(20_789), (2026, 12, 2));
        assert_eq!(civil_from_days(days_from_civil(2028, 2, 29) + 1), (2028, 3, 1));
    }

    #[test]
    fn sun_matches_almanac() {
        // 2026-06-21 12:00 UT: declination +23.44°, equation of time about −1.6 min
        let d = (days_from_civil(2026, 6, 21) - 10_957) * 1_000_000;
        let s = sun(d);
        assert!((deg(s.decl) - 23.44).abs() < 0.02, "{}", deg(s.decl));
        assert!((s.eqt_ms as f64 / 60_000.0 + 1.6).abs() < 0.3, "{}", s.eqt_ms);
        // early November: the equation of time's maximum, about +16.4 min
        let s = sun((days_from_civil(2026, 11, 3) - 10_957) * 1_000_000);
        assert!((s.eqt_ms as f64 / 60_000.0 - 16.4).abs() < 0.3, "{}", s.eqt_ms);
    }

    /// One fixture line: city, lat_e4, lon_e4, date, offset, Aladhan method id, school, six times.
    pub struct Case {
        pub city: String,
        pub lat: i32,
        pub lon: i32,
        pub date: (i32, u32, u32),
        pub offset: i32,
        pub method: u32,
        pub school: u32,
        pub want: [i32; N],
    }

    pub fn cases() -> Vec<Case> {
        include_str!("fixtures/aladhan.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                let dp: Vec<u32> = f[3].split('-').map(|x| x.parse().unwrap()).collect();
                let mut want = [0; N];
                for (i, t) in f[7..13].iter().enumerate() {
                    let (h, m) = t.split_once(':').unwrap();
                    want[i] = h.parse::<i32>().unwrap() * 60 + m.parse::<i32>().unwrap();
                }
                Case {
                    city: f[0].into(),
                    lat: f[1].parse().unwrap(),
                    lon: f[2].parse().unwrap(),
                    date: (dp[0] as i32, dp[1], dp[2]),
                    offset: f[4].parse().unwrap(),
                    method: f[5].parse().unwrap(),
                    school: f[6].parse().unwrap(),
                    want,
                }
            })
            .collect()
    }

    /// Aladhan's method id → the index in [`METHODS`].
    pub fn method_index(id: u32) -> usize {
        match id {
            5 => 0,
            3 => 1,
            4 => 2,
            2 => 3,
            1 => 4,
            _ => panic!("method {id}"),
        }
    }

    /// Fixture cases where twilight never ends or the night is short: the high-latitude rule decides Fajr and
    /// Isha there, a share of a night whose length both sides compute slightly differently.
    fn high_latitude(c: &Case) -> bool {
        c.lat.abs() > 480_000
    }

    /// The largest |difference| in minutes from the fixtures, per method (Egyptian, MWL, Umm al-Qura, ISNA, Karachi)
    /// and time (Fajr .. Isha), and the cases over `limit(case)`.
    fn compare(aladhan_asr: bool, limit: impl Fn(&Case) -> i32) -> ([[i32; N]; 5], String) {
        let mut worst = [[0i32; N]; 5];
        let mut report = String::new();
        for c in &cases() {
            let (y, m, d) = c.date;
            let h = crate::hijri::hijri(days_from_civil(y, m, d), 0);
            let p = Params {
                method: METHODS[method_index(c.method)],
                asr_factor: c.school as i64 + 1,
                high_lat: HighLat::Angle,
                ramadan: h.1 == 9,
            };
            let r = raw_with(y, m, d, c.lat, c.lon, c.offset, &p, aladhan_asr).expect(&c.city);
            let got = rounded(r, &[0; N]).unwrap();
            for i in 0..N {
                // Aladhan writes a time past midnight as 00:14; ours is 24:14
                let diff = (got[i] - c.want[i] + 720).rem_euclid(1440) - 720;
                if diff.abs() > limit(c) {
                    report += &format!("{} {:?} method {} school {} time {i}: {diff:+}
", c.city, c.date, c.method, c.school);
                }
                let w = &mut worst[method_index(c.method)][i];
                *w = (*w).max(diff.abs());
            }
        }
        (worst, report)
    }

    /// Against api.aladhan.com for 10 cities, 5 dates, 5 methods and both Asr schools: within a minute, two above
    /// 48° (Oslo, London). Only Asr differs at all, by Aladhan's declination for it (the test below).
    #[test]
    fn times_match_aladhan() {
        assert!(cases().len() >= 350, "{}", cases().len());
        let (worst, report) = compare(false, |c| if high_latitude(c) { 2 } else { 1 });
        std::println!("max |error| in minutes, method x (Fajr, Sunrise, Dhuhr, Asr, Maghrib, Isha): {worst:?}");
        assert!(report.is_empty(), "{report}");
        // everything but Asr to the minute
        for w in worst {
            assert_eq!([w[FAJR], w[SUNRISE], w[DHUHR], w[MAGHRIB], w[ISHA]], [0; 5]);
        }
    }

    /// With Aladhan's Asr declination every time of every case is the same minute: the method is the same.
    #[test]
    fn aladhans_asr_declination_explains_the_rest() {
        let (worst, report) = compare(true, |_| 0);
        assert!(report.is_empty(), "{report}");
        assert_eq!(worst, [[0; N]; 5]);
    }

    #[test]
    fn umm_al_qura_isha_is_after_maghrib() {
        let p = |ramadan| Params { method: METHODS[2], asr_factor: 1, high_lat: HighLat::Angle, ramadan };
        let t = times(2026, 6, 21, 214_225, 398_262, 180, &p(false), &[0; N]).unwrap();
        assert_eq!(t[ISHA] - t[MAGHRIB], 90);
        let t = times(2026, 6, 21, 214_225, 398_262, 180, &p(true), &[0; N]).unwrap();
        assert_eq!(t[ISHA] - t[MAGHRIB], 120);
    }

    #[test]
    fn tune_moves_each_time() {
        let p = Params { method: METHODS[0], asr_factor: 1, high_lat: HighLat::Angle, ramadan: false };
        let a = times(2026, 3, 5, 300_444, 312_357, 120, &p, &[0; N]).unwrap();
        let b = times(2026, 3, 5, 300_444, 312_357, 120, &p, &[-2, 0, 1, 3, 0, -30]).unwrap();
        assert_eq!([b[0] - a[0], b[1] - a[1], b[2] - a[2], b[3] - a[3], b[4] - a[4], b[5] - a[5]], [-2, 0, 1, 3, 0, -30]);
    }

    #[test]
    fn the_high_latitude_rules() {
        // Oslo at midsummer: twilight never ends, Fajr and Isha come from the rule
        let p = |high_lat| Params { method: METHODS[1], asr_factor: 1, high_lat, ramadan: false };
        let r = |h| raw(2026, 6, 21, 599_139, 107_522, 120, &p(h)).unwrap();
        let (a, s, m) = (r(HighLat::Angle), r(HighLat::Seventh), r(HighLat::Middle));
        let night = (a[SUNRISE] - a[MAGHRIB]).rem_euclid(DAY_MS);
        assert_eq!(s[SUNRISE] - s[FAJR], night / 7);
        assert_eq!(s[ISHA] - s[MAGHRIB], night / 7);
        assert_eq!(m[ISHA] - m[MAGHRIB], night / 2);
        assert_eq!(a[SUNRISE] - a[FAJR], night * 18 / 60);
        // Cairo: the rules change nothing there
        let c = |h| raw(2026, 6, 21, 300_444, 312_357, 180, &p(h)).unwrap();
        assert_eq!(c(HighLat::Angle), c(HighLat::Seventh));
        assert_eq!(c(HighLat::Angle), c(HighLat::Middle));
    }

    #[test]
    fn polar_day_and_night_have_no_times() {
        let p = Params { method: METHODS[1], asr_factor: 1, high_lat: HighLat::Angle, ramadan: false };
        // Tromsø-ish, 70°N: midnight sun in June, polar night in December
        assert_eq!(raw(2026, 6, 21, 700_000, 190_000, 120, &p), None);
        assert_eq!(raw(2026, 12, 21, 700_000, 190_000, 60, &p), None);
        // the equator always has them, also at the date line
        assert!(raw(2026, 12, 21, 0, 1_799_000, 720, &p).is_some());
        assert!(raw(2026, 12, 21, 0, -1_799_000, -660, &p).is_some());
    }
}
