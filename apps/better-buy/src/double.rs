//! Just enough of IEEE 754 double arithmetic, in integers, to work out "how much cheaper" bit for bit the way a
//! script runtime does: the watch has no FPU, and on an exact half percent the rounding error of the doubles decides
//! which way the answer goes (25.5% can come out as 25 or as 26 depending on the prices).

/// A positive double, `m · 2^e` with `m` in [2^52, 2^53).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Double {
    m: u64,
    e: i32,
}

const LOW: u128 = 1 << 52;
const HIGH: u128 = 1 << 53;

fn bits(x: u128) -> i32 {
    128 - x.leading_zeros() as i32
}

impl Double {
    /// `num / den · 2^e` rounded to the nearest double, ties to even; `num` and `den` above 0.
    fn round(num: u128, den: u128, e: i32) -> Double {
        let mut k = 53 - (bits(num) - bits(den));
        loop {
            let (n, d) = if k >= 0 { (num << k, den) } else { (num, den << -k) };
            let (q, r) = (n / d, n % d);
            if q >= HIGH {
                k -= 1;
                continue;
            }
            if q < LOW {
                k += 1;
                continue;
            }
            let up = 2 * r > d || (2 * r == d && q & 1 == 1);
            let q = q + u128::from(up);
            return if q == HIGH { Double { m: LOW as u64, e: e - k + 1 } } else { Double { m: q as u64, e: e - k } };
        }
    }

    /// `a / b` for whole numbers above 0.
    pub fn ratio(a: u32, b: u32) -> Double {
        Double::round(u128::from(a), u128::from(b), 0)
    }

    pub fn div(self, o: Double) -> Double {
        Double::round(u128::from(self.m), u128::from(o.m), self.e - o.e)
    }

    /// `1 - self` for `self` in (0, 1).
    pub fn one_minus(self) -> Double {
        let shift = -self.e;
        debug_assert!(shift >= 53 && shift < 120);
        Double::round((1u128 << shift) - u128::from(self.m), 1, self.e)
    }

    pub fn times(self, k: u32) -> Double {
        Double::round(u128::from(self.m) * u128::from(k), 1, self.e)
    }

    /// The nearest whole number, a half up (a script's `Math.round`).
    pub fn round_half_up(self) -> u64 {
        if self.e >= 0 {
            return self.m << self.e;
        }
        let s = -self.e;
        if s > 64 {
            return 0;
        }
        ((u128::from(self.m) + (1u128 << (s - 1))) >> s) as u64
    }
}

impl PartialOrd for Double {
    fn partial_cmp(&self, o: &Double) -> Option<core::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Double {
    fn cmp(&self, o: &Double) -> core::cmp::Ordering {
        (self.e, self.m).cmp(&(o.e, o.m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(d: Double) -> f64 {
        d.m as f64 * 2f64.powi(d.e)
    }

    #[test]
    fn same_bits_as_hardware_doubles() {
        let mut seed = 0x2545_f491_u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n + 1
        };
        for _ in 0..200_000 {
            let (a, b, c, d) = (next(9_999) as u32, next(999) as u32, next(9_999) as u32, next(999) as u32);
            let (x, y) = (Double::ratio(a, b), Double::ratio(c, d));
            assert_eq!(value(x), a as f64 / b as f64);
            let (lo, hi) = if x < y { (x, y) } else { (y, x) };
            assert_eq!(x < y, (a as f64 / b as f64) < (c as f64 / d as f64));
            let q = lo.div(hi);
            let fq = value(lo) / value(hi);
            assert_eq!(value(q), fq);
            if fq < 1.0 {
                assert_eq!(value(q.one_minus()), 1.0 - fq);
                assert_eq!(value(q.one_minus().times(100)), (1.0 - fq) * 100.0);
            }
        }
    }

    #[test]
    fn rounds_a_half_up() {
        assert_eq!(Double::ratio(5, 2).round_half_up(), 3);
        assert_eq!(Double::ratio(1, 2).round_half_up(), 1);
        assert_eq!(Double::ratio(49, 100).round_half_up(), 0);
        assert_eq!(Double::ratio(100, 1).round_half_up(), 100);
    }
}
