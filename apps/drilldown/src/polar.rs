//! Polar maths in fixed point. Positions are Cartesian, in 1/256 px from the centre of the field (y down); angles
//! are u16 turns (65536 = a full turn, clockwise on screen), the same as `cmf_wp2_ui::motion`.

/// Sub-pixels per pixel.
pub const FP: i32 = 256;

/// atan(i / 64) in u16 turns.
const ATAN: [u16; 65] = [
    0, 163, 326, 489, 651, 813, 975, 1136, 1297, 1457, 1617, 1775, 1933, 2090, 2246, 2401, 2555, 2708, 2860, 3010,
    3159, 3307, 3453, 3599, 3742, 3884, 4025, 4164, 4302, 4438, 4572, 4705, 4836, 4966, 5094, 5220, 5344, 5467, 5589,
    5708, 5826, 5943, 6058, 6171, 6282, 6392, 6500, 6607, 6712, 6815, 6917, 7018, 7117, 7214, 7310, 7405, 7498, 7589,
    7679, 7768, 7856, 7942, 8026, 8110, 8192,
];

pub fn isqrt(n: u32) -> u32 {
    let (mut x, mut r, mut bit) = (n, 0u32, 1u32 << 30);
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r
}

/// Distance from the centre, in the unit of `x` and `y` (each within +-60 000).
pub fn radius(x: i32, y: i32) -> i32 {
    isqrt(x.unsigned_abs().pow(2) + y.unsigned_abs().pow(2)) as i32
}

/// The angle of (x, y): 0 points right, a quarter turn points down. Good to about 1/20 000 of a turn.
pub fn angle(x: i32, y: i32) -> u16 {
    let (ax, ay) = (x.unsigned_abs(), y.unsigned_abs());
    let (lo, hi) = if ax >= ay { (ay, ax) } else { (ax, ay) };
    if hi == 0 {
        return 0;
    }
    // lo / hi in 1/16384, then the table with a straight line between its entries
    let t = ((u64::from(lo) << 14) / u64::from(hi)) as u32;
    let (i, f) = ((t >> 8) as usize, t & 255);
    let o = if i >= 64 { 8192 } else { u32::from(ATAN[i]) + ((u32::from(ATAN[i + 1] - ATAN[i]) * f) >> 8) };
    let o = if ax >= ay { o } else { 16384 - o };
    let a = match (x >= 0, y >= 0) {
        (true, true) => o,
        (false, true) => 32768 - o,
        (false, false) => 32768 + o,
        (true, false) => 65536 - o,
    };
    a as u16
}

/// How far `a` is clockwise of `from`, as a signed angle: the short way round, so it is right across the seam at 0.
pub fn turn(a: u16, from: u16) -> i32 {
    i32::from(a.wrapping_sub(from) as i16)
}

/// The angle that `px` pixels of arc span at `r` pixels from the centre.
pub fn arc_angle(px: i32, r: i32) -> i32 {
    px * 10430 / r.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_roots_round_down() {
        for n in [0u32, 1, 2, 3, 4, 15, 16, 17, 1 << 20, 3_029_401_600, u32::MAX] {
            let r = u64::from(isqrt(n));
            assert!(r * r <= u64::from(n) && (r + 1) * (r + 1) > u64::from(n), "{n}");
        }
        assert_eq!(radius(-3 * FP, 4 * FP), 5 * FP);
        assert_eq!(radius(215 * FP, 0), 215 * FP);
    }

    #[test]
    fn angles_match_floating_point_all_the_way_round() {
        for i in 0..7200 {
            let want = f64::from(i) / 7200.0;
            let (s, c) = (want * std::f64::consts::TAU).sin_cos();
            for r in [60.0, 197.0] {
                let got = f64::from(angle((c * r * 256.0) as i32, (s * r * 256.0) as i32)) / 65536.0;
                let off = (got - want + 0.5).rem_euclid(1.0) - 0.5;
                assert!(off.abs() < 1.0 / 12_000.0, "{i}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn the_axes_and_the_seam() {
        assert_eq!(angle(100, 0), 0);
        assert_eq!(angle(0, 100), 16384);
        assert_eq!(angle(-100, 0), 32768);
        assert_eq!(angle(0, -100), 49152);
        assert_eq!(angle(0, 0), 0);
        // just above the seam and just below it are a hair apart, not a turn apart
        let (below, above) = (angle(50_000, -40), angle(50_000, 40));
        assert!(below > 65_000 && above < 500);
        assert_eq!(turn(above, below), i32::from(above) + 65536 - i32::from(below));
        assert_eq!(turn(100, 65_500), 136);
        assert_eq!(turn(65_500, 100), -136);
    }

    #[test]
    fn arc_angles() {
        // a full turn of arc at 100 px is 628 px
        assert!((arc_angle(628, 100) - 65536).abs() < 100);
        assert_eq!(arc_angle(8, 0), 8 * 10430);
    }
}
