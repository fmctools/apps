//! Distance and bearing between two GPS positions, in integers only: the target has no FPU, and a float would link
//! the soft-float library into the watch build.
//!
//! Positions are `lat_e7`, `lon_e7` (1e-7 degrees), as `GpsFix` gives them. Angles are `u16` turns: 65536 = 360°,
//! 0 = north, clockwise (90° = east), the same unit as `cmf_wp2_ui::motion` so a bearing feeds `sin`/`cos` as is.

use cmf_wp2_ui::motion::{cos, Q14};

const E7: i64 = 10_000_000;

/// A position in 1e-7 degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pos {
    pub lat: i32,
    pub lon: i32,
}

impl Pos {
    pub const fn new(lat: i32, lon: i32) -> Self {
        Pos { lat, lon }
    }
}

/// Latitude in 1e-7° to a turn angle (360° = 65536).
fn lat_turns(lat_e7: i32) -> u16 {
    // 65536 / 3.6e9 per 1e-7 degree; negative latitudes wrap to the same cosine
    ((lat_e7 as i64 * 65_536 / (360 * E7)) as i32) as u16
}

/// The offset from `a` to `b` in mm: `(east, north)`.
///
/// Equirectangular at the mid latitude, with the WGS84 length of a degree (`111132.954 - 559.822·cos 2φ` m north,
/// `111412.84·cos φ - 93.5·cos 3φ` m east). For the few kilometres of a walk the flat-earth error is under 0.01 %;
/// the receiver's own noise (several metres) is far larger.
pub fn offset_mm(a: Pos, b: Pos) -> (i64, i64) {
    let dlat = b.lat as i64 - a.lat as i64;
    let mut dlon = b.lon as i64 - a.lon as i64;
    if dlon > 180 * E7 {
        dlon -= 360 * E7;
    } else if dlon < -180 * E7 {
        dlon += 360 * E7;
    }
    let mid = lat_turns(((a.lat as i64 + b.lat as i64) / 2) as i32);
    let q = Q14 as i64;
    let c = cos(mid) as i64;
    let c2 = cos(mid.wrapping_mul(2)) as i64;
    let c3 = cos(mid.wrapping_mul(3)) as i64;
    let north_per_deg = 111_132_954 - 559_822 * c2 / q;
    let east_per_deg = (111_412_840 * c - 93_500 * c3) / q;
    // |dlat| <= 1.8e9, |dlon| <= 1.8e9 and a degree < 1.12e8 mm: the products stay under 2.1e17
    (dlon * east_per_deg / E7, dlat * north_per_deg / E7)
}

/// Straight-line distance from `a` to `b` in mm.
pub fn distance_mm(a: Pos, b: Pos) -> u64 {
    let (e, n) = offset_mm(a, b);
    let (e, n) = (e.unsigned_abs(), n.unsigned_abs());
    (e * e + n * n).isqrt()
}

/// Straight-line distance from `a` to `b` in whole metres, rounded.
pub fn distance_m(a: Pos, b: Pos) -> u32 {
    ((distance_mm(a, b) + 500) / 1000).min(u32::MAX as u64) as u32
}

/// atan(2^-i) in 1/2^24 turns, for CORDIC.
const ATAN: [i64; 18] =
    [2097152, 1238021, 654136, 332050, 166669, 83416, 41718, 20860, 10430, 5215, 2608, 1304, 652, 326, 163, 81, 41, 20];

/// The angle of the vector `(east, north)`: 0 = north, clockwise, in turns. 0 for a zero vector.
///
/// CORDIC in vectoring mode, 18 steps: exact to about 0.002°, far below what a GPS course can tell.
pub fn heading(east: i64, north: i64) -> u16 {
    if east == 0 && north == 0 {
        return 0;
    }
    // x along north, y along east: atan2(y, x) is then the compass angle. Scale so the CORDIC gain (1.65) and the
    // shifts keep precision without overflow.
    let big = east.unsigned_abs().max(north.unsigned_abs());
    let shift = 62 - 32 - (64 - big.leading_zeros() as i32);
    let (mut x, mut y) = if shift >= 0 { (north << shift, east << shift) } else { (north >> -shift, east >> -shift) };
    let mut z: i64 = 0;
    if x < 0 {
        // rotate by 180°: CORDIC converges only for |angle| < 99°
        x = -x;
        y = -y;
        z = 1 << 23;
    }
    for (i, a) in ATAN.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if y > 0 {
            x += dx;
            y -= dy;
            z += a;
        } else {
            x -= dx;
            y += dy;
            z -= a;
        }
    }
    // 2^24 per turn to 2^16, rounded
    (((z + 128) >> 8) & 0xFFFF) as u16
}

/// Bearing from `a` to `b` (0 = north, clockwise, turns).
pub fn bearing(a: Pos, b: Pos) -> u16 {
    let (e, n) = offset_mm(a, b);
    heading(e, n)
}

/// A turn angle in whole degrees, 0..=359, rounded.
#[cfg(test)]
pub fn degrees(a: u16) -> u16 {
    (((a as u32 * 360 + 32_768) >> 16) % 360) as u16
}

/// The eight compass points for a bearing.
pub fn cardinal(a: u16) -> &'static str {
    const NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    NAMES[(a.wrapping_add(4096) >> 13) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEG: i32 = 10_000_000;

    /// Degrees (f64, tests only) to turns.
    fn turns(d: f64) -> u16 {
        ((d / 360.0 * 65536.0).round() as i64 & 0xFFFF) as u16
    }

    /// Smallest difference between two turn angles, in degrees.
    fn off_deg(a: u16, b: u16) -> f64 {
        (a.wrapping_sub(b) as i16) as f64 * 360.0 / 65536.0
    }

    /// Haversine on a sphere of the mean radius, f64: the reference for the integer code.
    fn haversine_m(a: Pos, b: Pos) -> f64 {
        let r = 6_371_008.8;
        let (la1, la2) = ((a.lat as f64 / 1e7).to_radians(), (b.lat as f64 / 1e7).to_radians());
        let dla = la2 - la1;
        let dlo = ((b.lon - a.lon) as f64 / 1e7).to_radians();
        let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
        2.0 * r * h.sqrt().asin()
    }

    fn initial_bearing_deg(a: Pos, b: Pos) -> f64 {
        let (la1, la2) = ((a.lat as f64 / 1e7).to_radians(), (b.lat as f64 / 1e7).to_radians());
        let dlo = ((b.lon - a.lon) as f64 / 1e7).to_radians();
        let y = dlo.sin() * la2.cos();
        let x = la1.cos() * la2.sin() - la1.sin() * la2.cos() * dlo.cos();
        y.atan2(x).to_degrees().rem_euclid(360.0)
    }

    #[test]
    fn same_point_is_zero() {
        let p = Pos::new(45 * DEG, 7 * DEG);
        assert_eq!(distance_mm(p, p), 0);
        assert_eq!(bearing(p, p), 0);
    }

    #[test]
    fn one_degree_of_latitude() {
        // WGS84: 110.574 km at the equator, 111.132 km at 45°, 111.694 km at the pole
        let eq = distance_mm(Pos::new(0, 0), Pos::new(DEG, 0)) as f64 / 1e6;
        assert!((eq - 110.574).abs() < 0.05, "{eq}");
        let mid = distance_mm(Pos::new(44 * DEG + DEG / 2, 0), Pos::new(45 * DEG + DEG / 2, 0)) as f64 / 1e6;
        assert!((mid - 111.132).abs() < 0.05, "{mid}");
    }

    #[test]
    fn one_degree_of_longitude() {
        // WGS84: 111.320 km at the equator, 78.847 km at 45°, 55.800 km at 60°
        for (lat, km) in [(0, 111.320), (45, 78.847), (60, 55.800), (-45, 78.847)] {
            let d = distance_mm(Pos::new(lat * DEG, 0), Pos::new(lat * DEG, DEG)) as f64 / 1e6;
            assert!((d - km).abs() < 0.06, "lat {lat}: {d} km, want {km}");
        }
    }

    #[test]
    fn walking_distances_match_haversine() {
        // legs of a walk, up to 5 km, at several latitudes and in every direction
        let starts = [Pos::new(0, 0), Pos::new(30 * DEG, -97 * DEG), Pos::new(52 * DEG, 13 * DEG), Pos::new(-34 * DEG, 151 * DEG), Pos::new(64 * DEG, -21 * DEG)];
        for s in starts {
            for k in 0..16 {
                for dist_e7 in [90, 900, 9_000, 45_000] {
                    let a = k as f64 / 16.0 * core::f64::consts::TAU;
                    let b = Pos::new(s.lat + (dist_e7 as f64 * a.cos()) as i32, s.lon + (dist_e7 as f64 * a.sin()) as i32);
                    let want = haversine_m(s, b);
                    let got = distance_mm(s, b) as f64 / 1000.0;
                    // the sphere differs from the ellipsoid by up to 0.6 %: compare to 0.7 % plus 5 cm
                    assert!((got - want).abs() <= want * 0.007 + 0.05, "{s:?} -> {b:?}: {got} m, haversine {want} m");
                }
            }
        }
    }

    #[test]
    fn crossing_the_date_line_takes_the_short_way() {
        let a = Pos::new(0, 179 * DEG + 9 * DEG / 10);
        let b = Pos::new(0, -179 * DEG - 9 * DEG / 10);
        let d = distance_m(a, b);
        assert!((22_200..22_300).contains(&d), "{d}");
        assert_eq!(degrees(bearing(a, b)), 90);
    }

    #[test]
    fn compass_points() {
        let o = Pos::new(40 * DEG, -100 * DEG);
        let m = 5_000; // ~55 m
        assert_eq!(degrees(bearing(o, Pos::new(o.lat + m, o.lon))), 0);
        assert_eq!(degrees(bearing(o, Pos::new(o.lat, o.lon + m))), 90);
        assert_eq!(degrees(bearing(o, Pos::new(o.lat - m, o.lon))), 180);
        assert_eq!(degrees(bearing(o, Pos::new(o.lat, o.lon - m))), 270);
        assert_eq!(cardinal(bearing(o, Pos::new(o.lat + m, o.lon))), "N");
        assert_eq!(cardinal(bearing(o, Pos::new(o.lat - m, o.lon - m))), "SW");
    }

    #[test]
    fn heading_is_precise_all_round() {
        for tenth in 0..3600 {
            let d = tenth as f64 / 10.0;
            let r = d.to_radians();
            for len in [1_000.0, 25_000.0, 3_000_000.0, 2.0e9] {
                let (e, n) = ((len * r.sin()).round() as i64, (len * r.cos()).round() as i64);
                let got = heading(e, n);
                let err = off_deg(got, turns(d)).abs();
                // a 1 m vector can only resolve about 0.06° in whole mm
                let tol = if len < 10_000.0 { 0.1 } else { 0.01 };
                assert!(err <= tol, "{d}° len {len}: got {}°", got as f64 * 360.0 / 65536.0);
            }
        }
    }

    #[test]
    fn bearing_matches_the_great_circle() {
        let starts = [Pos::new(0, 0), Pos::new(30 * DEG, -97 * DEG), Pos::new(60 * DEG, 25 * DEG), Pos::new(-33 * DEG, 18 * DEG)];
        for s in starts {
            for k in 0..24 {
                let a = k as f64 / 24.0 * core::f64::consts::TAU;
                let b = Pos::new(s.lat + (20_000.0 * a.cos()) as i32, s.lon + (20_000.0 * a.sin()) as i32);
                let want = initial_bearing_deg(s, b);
                let err = off_deg(bearing(s, b), turns(want)).abs();
                // the ellipsoid's scale vs the sphere's: a few hundredths of a degree
                assert!(err < 0.2, "{s:?} -> {b:?}: {}° want {want}°", degrees(bearing(s, b)));
            }
        }
    }

    #[test]
    fn rounding_to_degrees_and_metres() {
        assert_eq!(degrees(0), 0);
        assert_eq!(degrees(65535), 0);
        assert_eq!(degrees(16384), 90);
        assert_eq!(degrees(turns(359.4)), 359);
        assert_eq!(degrees(turns(359.6)), 0);
        assert_eq!(cardinal(turns(22.0)), "N");
        assert_eq!(cardinal(turns(23.0)), "NE");
        assert_eq!(cardinal(turns(338.0)), "N");
        assert_eq!(cardinal(turns(337.0)), "NW");
    }
}
