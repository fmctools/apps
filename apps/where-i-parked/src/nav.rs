//! Distance and direction between two GPS fixes in integers (the watch has no FPU), and the way you are walking
//! from successive fixes, since apps get no compass.

use cmf_wp2_ui::motion::{angle, cos};

/// A position in 1e-7 degrees, as `GpsFix` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub lat_e7: i32,
    pub lon_e7: i32,
}

/// Centimetres per 1e-7 degree of latitude, times 100 000.
const CM_PER_E7_X1E5: i64 = 111_319;

/// (east, north) in centimetres from `a` to `b`, on a plane around `a` (good to well under 1 % for a walk).
pub fn offset_cm(a: Pos, b: Pos) -> (i64, i64) {
    let north = i64::from(b.lat_e7 - a.lat_e7) * CM_PER_E7_X1E5 / 100_000;
    // the longitude difference wraps at 180°
    let dlon = (i64::from(b.lon_e7) - i64::from(a.lon_e7) + 1_800_000_000).rem_euclid(3_600_000_000) - 1_800_000_000;
    let mid = (i64::from(a.lat_e7) + i64::from(b.lat_e7)) / 2;
    // degrees to turns of a u16 circle
    let turns = (mid * 65_536 / 3_600_000_000) as i32 as u16;
    let east = dlon * CM_PER_E7_X1E5 / 100_000 * i64::from(cos(turns)) / 16_384;
    (east, north)
}

fn isqrt(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

pub fn distance_cm(a: Pos, b: Pos) -> u32 {
    let (e, n) = offset_cm(a, b);
    let d = isqrt((e * e + n * n) as u64);
    d.min(u64::from(u32::MAX)) as u32
}

/// Compass bearing from `a` to `b` in u16 turns: 0 north, 16384 east.
pub fn bearing(a: Pos, b: Pos) -> u16 {
    let (mut e, mut n) = offset_cm(a, b);
    while e.abs() > 1 << 20 || n.abs() > 1 << 20 {
        e /= 2;
        n /= 2;
    }
    // angle() counts from +x towards +y with y down; north is -y on the screen
    angle(e as i32, -(n as i32)).wrapping_add(16_384)
}

const COMPASS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

/// One of eight compass points.
pub fn compass(bearing: u16) -> &'static str {
    COMPASS[(usize::from(bearing.wrapping_add(4096)) / 8192) % 8]
}

/// Closer than this the car is "Here".
pub const HERE_CM: u32 = 1500;

/// "240 ft", "0.4 mi", "12 mi" into `out`.
pub fn distance_text(cm: u32, out: &mut crate::clock::Line<16>) {
    let feet = u64::from(cm) * 100 / 3048;
    if feet < 1000 {
        let rounded = ((feet + 5) / 10 * 10).max(10);
        out.num(rounded as u32).push(" ft");
    } else {
        let tenths = (feet * 10 + 2640) / 5280;
        if tenths < 100 {
            out.num((tenths / 10) as u32).push(".").num((tenths % 10) as u32).push(" mi");
        } else {
            out.num(((tenths + 5) / 10).min(99_999) as u32).push(" mi");
        }
    }
}

/// Walking this far between two fixes sets the way you are going.
pub const STRIDE_CM: u32 = 1000;
/// The way you were going is forgotten this long after the last stride.
pub const COURSE_MS: u32 = 30_000;

/// The way you are walking, from fixes at least a stride apart.
#[derive(Clone, Copy, Debug, Default)]
pub struct Track {
    anchor: Option<Pos>,
    course: Option<(u16, u32)>,
}

impl Track {
    pub fn update(&mut self, at: Pos, now: u32) {
        match self.anchor {
            Some(a) if distance_cm(a, at) >= STRIDE_CM => {
                self.course = Some((bearing(a, at), now));
                self.anchor = Some(at);
            }
            Some(_) => {}
            None => self.anchor = Some(at),
        }
    }

    /// The compass bearing you are walking in, while it is fresh.
    pub fn course(&self, now: u32) -> Option<u16> {
        let (c, at) = self.course?;
        (now.wrapping_sub(at) < COURSE_MS).then_some(c)
    }

    pub fn clear(&mut self) {
        *self = Track::default();
    }
}

/// A position this old is no longer where you are: the fixes come about once a second, so they have stopped.
pub const FIX_MAX_AGE_MS: u32 = 5_000;

/// Where you are now: the last position the GPS gave, until it loses the fix or stops reporting.
#[derive(Clone, Copy, Debug, Default)]
pub struct LastFix {
    at: Option<(Pos, u32)>,
}

impl LastFix {
    /// One GPS reading, read at `ms`: `quality` 0 is no fix, and so is the 0, 0 the receiver gives without one.
    /// A reading without a fix forgets the position (it must not stand in for where you are now); `Some` when the
    /// reading is a position.
    pub fn reading(&mut self, quality: u8, at: Pos, ms: u32) -> Option<Pos> {
        if quality == 0 || (at.lat_e7 == 0 && at.lon_e7 == 0) {
            self.at = None;
            return None;
        }
        self.at = Some((at, ms));
        Some(at)
    }

    /// The position, while it is no older than [`FIX_MAX_AGE_MS`].
    pub fn current(&self, now: u32) -> Option<Pos> {
        let (at, ms) = self.at?;
        (now.wrapping_sub(ms) < FIX_MAX_AGE_MS).then_some(at)
    }

    /// How long until the position is too old, while there is one: when the screen has to be drawn again.
    pub fn expires_in(&self, now: u32) -> Option<u32> {
        let (_, ms) = self.at?;
        FIX_MAX_AGE_MS.checked_sub(now.wrapping_sub(ms)).filter(|&left| left > 0)
    }

    pub fn clear(&mut self) {
        self.at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Line;

    // made-up places, not anyone's
    const A: Pos = Pos { lat_e7: 100_000_000, lon_e7: 200_000_000 };

    fn moved(p: Pos, north_e7: i32, east_e7: i32) -> Pos {
        Pos { lat_e7: p.lat_e7 + north_e7, lon_e7: p.lon_e7 + east_e7 }
    }

    #[test]
    fn distances() {
        // 0.001° of latitude is 111.3 m
        let d = distance_cm(A, moved(A, 10_000, 0));
        assert!((11_120..=11_140).contains(&d), "{d}");
        // a degree of longitude is shorter by cos(latitude): at 10° that is 0.985
        let d = distance_cm(A, moved(A, 0, 10_000));
        assert!((10_950..=10_980).contains(&d), "{d}");
        assert_eq!(distance_cm(A, A), 0);
    }

    #[test]
    fn bearings() {
        let near = |b: u16, want: u16| (b.wrapping_sub(want) as i16).unsigned_abs() < 300;
        assert!(near(bearing(A, moved(A, 1000, 0)), 0));
        assert!(near(bearing(A, moved(A, 0, 1000)), 16_384));
        assert!(near(bearing(A, moved(A, -1000, 0)), 32_768));
        assert!(near(bearing(A, moved(A, 0, -1000)), 49_152));
        assert_eq!(compass(bearing(A, moved(A, 1000, 1015))), "NE");
        assert_eq!(compass(bearing(A, moved(A, -1000, -1015))), "SW");
        assert_eq!(compass(65_000), "N");
    }

    #[test]
    fn across_the_date_line() {
        let w = Pos { lat_e7: 0, lon_e7: 1_799_999_000 };
        let e = Pos { lat_e7: 0, lon_e7: -1_799_999_000 };
        assert!(distance_cm(w, e) < 30_000);
        assert_eq!(compass(bearing(w, e)), "E");
    }

    #[test]
    fn distance_texts() {
        let t = |cm| {
            let mut l = Line::new();
            distance_text(cm, &mut l);
            l.as_str().to_string()
        };
        assert_eq!(t(100), "10 ft");
        assert_eq!(t(7_315), "240 ft");
        assert_eq!(t(30_000), "980 ft");
        assert_eq!(t(64_374), "0.4 mi");
        assert_eq!(t(160_934), "1.0 mi");
        assert_eq!(t(1_609_344), "10 mi");
        assert_eq!(t(1_931_213 * 10), "120 mi");
    }

    #[test]
    fn course_from_strides() {
        let mut t = Track::default();
        t.update(A, 0);
        assert_eq!(t.course(0), None);
        t.update(moved(A, 300, 0), 1000); // 3 m: jitter, no course
        assert_eq!(t.course(1000), None);
        t.update(moved(A, 0, 1000), 2000); // 11 m east
        assert_eq!(compass(t.course(2000).unwrap()), "E");
        assert_eq!(t.course(2000 + COURSE_MS), None);
    }

    #[test]
    fn the_last_fix_goes_with_the_fix_and_with_time() {
        let mut f = LastFix::default();
        assert_eq!((f.current(0), f.expires_in(0)), (None, None));
        assert_eq!(f.reading(1, A, 1000), Some(A));
        assert_eq!(f.current(1000), Some(A));
        assert_eq!(f.expires_in(1000), Some(FIX_MAX_AGE_MS));
        // no reading after it: still there just before the limit, gone at it
        assert_eq!(f.current(1000 + FIX_MAX_AGE_MS - 1), Some(A));
        assert_eq!(f.expires_in(1000 + FIX_MAX_AGE_MS - 1), Some(1));
        assert_eq!((f.current(1000 + FIX_MAX_AGE_MS), f.expires_in(1000 + FIX_MAX_AGE_MS)), (None, None));
        // a new reading brings it back
        assert_eq!(f.reading(2, A, 9000), Some(A));
        assert_eq!(f.current(9500), Some(A));
        // a reading without a fix, or with the receiver's 0, 0, forgets it at once
        assert_eq!(f.reading(0, A, 10_000), None);
        assert_eq!(f.current(10_000), None);
        f.reading(1, A, 11_000);
        assert_eq!(f.reading(1, Pos { lat_e7: 0, lon_e7: 0 }, 12_000), None);
        assert_eq!(f.current(12_000), None);
        // the millisecond clock wrapping is not an old fix
        f.reading(1, A, u32::MAX - 500);
        assert_eq!(f.current(1000), Some(A));
    }
}
