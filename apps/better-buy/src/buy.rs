//! Two packages, each a price in cents and a size in any unit as long as both use the same one, and which costs
//! less for what you get. Tap zones and crown steps are those of the screen in `view`.

use crate::double::Double;

/// What the crown turns: package A (0) or B (1), the digit's worth, and whether it is in the size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub side: usize,
    pub place: u32,
    pub in_size: bool,
}

/// The price's digits left to right ($99.99 at most), and the size's (999 at most).
pub const PRICE_PLACES: [u32; 4] = [1_000, 100, 10, 1];
pub const SIZE_PLACES: [u32; 3] = [100, 10, 1];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Something is still zero.
    Open,
    Same,
    /// Package A (0) or B (1) is cheaper by this many percent, rounded.
    Cheaper(usize, u64),
}

pub struct Buy {
    pub price: [u32; 2],
    pub size: [u32; 2],
    pub field: Field,
}

pub fn digit(n: u32, place: u32) -> u32 {
    n / place % 10
}

/// A digit goes around from 9 to 0 without touching its neighbors.
fn turned(n: u32, place: u32, steps: i32) -> u32 {
    let now = digit(n, place) as i32;
    (n as i32 + ((now + steps).rem_euclid(10) - now) * place as i32) as u32
}

impl Buy {
    pub fn new() -> Buy {
        Buy { price: [0; 2], size: [0; 2], field: Field { side: 0, place: 100, in_size: false } }
    }

    pub fn verdict(&self) -> Verdict {
        if self.price.contains(&0) || self.size.contains(&0) {
            return Verdict::Open;
        }
        let a = Double::ratio(self.price[0], self.size[0]);
        let b = Double::ratio(self.price[1], self.size[1]);
        if a == b {
            return Verdict::Same;
        }
        let (side, lo, hi) = if a < b { (0, a, b) } else { (1, b, a) };
        Verdict::Cheaper(side, lo.div(hi).one_minus().times(100).round_half_up())
    }

    /// Picks the digit under a tap in the two rows; a tap below them does nothing.
    pub fn tap(&mut self, x: i32, y: i32) {
        if y >= 290 {
            return;
        }
        let side = if y < 202 { 0 } else { 1 };
        let in_size = x >= 276;
        let place = if in_size {
            if x < 334 {
                100
            } else if x < 378 {
                10
            } else {
                1
            }
        } else if x < 126 {
            1_000
        } else if x < 172 {
            100
        } else if x < 218 {
            10
        } else {
            1
        };
        self.field = Field { side, place, in_size };
    }

    pub fn crown(&mut self, steps: i32) {
        let Field { side, place, in_size } = self.field;
        let n = if in_size { &mut self.size[side] } else { &mut self.price[side] };
        *n = turned(*n, place, steps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn js_round(x: f64) -> u64 {
        let f = x.floor();
        (if x - f >= 0.5 { f + 1.0 } else { f }) as u64
    }

    /// The original's arithmetic in doubles, as a script runtime does it.
    fn reference(p: [u32; 2], s: [u32; 2]) -> Verdict {
        if p.contains(&0) || s.contains(&0) {
            return Verdict::Open;
        }
        let (e1, e2) = (p[0] as f64 / s[0] as f64, p[1] as f64 / s[1] as f64);
        if e1 == e2 {
            return Verdict::Same;
        }
        let less = js_round((1.0 - e1.min(e2) / e1.max(e2)) * 100.0);
        Verdict::Cheaper(if e1 < e2 { 0 } else { 1 }, less)
    }

    fn of(p: [u32; 2], s: [u32; 2]) -> Verdict {
        Buy { price: p, size: s, field: Field { side: 0, place: 1, in_size: false } }.verdict()
    }

    #[test]
    fn matches_the_original_on_random_packages() {
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % n) as u32
        };
        for _ in 0..500_000 {
            let (p, s) = ([next(10_000), next(10_000)], [next(1_000), next(1_000)]);
            assert_eq!(of(p, s), reference(p, s), "{p:?} {s:?}");
        }
    }

    #[test]
    fn matches_the_original_on_every_exact_half_percent() {
        // A cheaper by exactly k + 0.5 percent: pa · sb · 200 = (199 - 2k) · pb · sa
        let mut n = 0;
        for k in 0..100u64 {
            let top = 199 - 2 * k;
            for sa in (1..=999u64).step_by(11) {
                for sb in (1..=999u64).step_by(17) {
                    for pb in (200..=9_999u64).step_by(200) {
                        let num = top * pb * sa;
                        if num % (200 * sb) != 0 {
                            continue;
                        }
                        let pa = num / (200 * sb);
                        if pa == 0 || pa > 9_999 {
                            continue;
                        }
                        let (p, s) = ([pa as u32, pb as u32], [sa as u32, sb as u32]);
                        assert_eq!(of(p, s), reference(p, s), "{p:?} {s:?}");
                        n += 1;
                    }
                }
            }
        }
        assert!(n > 10_000, "{n}");
    }

    #[test]
    fn known_values() {
        // worked out by the original in a script runtime
        assert_eq!(of([4_975, 9_000], [15, 27]), Verdict::Cheaper(0, 0));
        assert_eq!(of([199, 1_600], [57, 456]), Verdict::Cheaper(0, 0));
        assert_eq!(of([995, 1_000], [1, 1]), Verdict::Cheaper(0, 1));
        assert_eq!(of([1_999, 1_000], [100, 100]), Verdict::Cheaper(1, 50));
        assert_eq!(of([350, 500], [12, 16]), Verdict::Cheaper(0, 7));
        assert_eq!(of([1, 9_999], [999, 1]), Verdict::Cheaper(0, 100));
        assert_eq!(of([9_999, 9_999], [999, 998]), Verdict::Cheaper(0, 0));
        assert_eq!(of([250, 499], [10, 20]), Verdict::Cheaper(1, 0));
        assert_eq!(of([129, 399], [16, 64]), Verdict::Cheaper(1, 23));
        assert_eq!(of([2, 1], [4, 2]), Verdict::Same);
        assert_eq!(of([0, 1], [4, 2]), Verdict::Open);
    }

    #[test]
    fn digits_wrap_alone() {
        let mut b = Buy::new();
        b.field = Field { side: 1, place: 1_000, in_size: false };
        b.crown(-1);
        assert_eq!(b.price, [0, 9_000]);
        b.field = Field { side: 0, place: 1, in_size: true };
        b.crown(12);
        assert_eq!(b.size, [2, 0]);
        b.crown(-3);
        assert_eq!(b.size, [9, 0]);
    }

    #[test]
    fn taps_pick_the_digit_under_them() {
        let mut b = Buy::new();
        assert_eq!(b.field, Field { side: 0, place: 100, in_size: false });
        for (x, place) in [(104, 1_000), (148, 100), (196, 10), (240, 1)] {
            b.tap(x, 150);
            assert_eq!(b.field, Field { side: 0, place, in_size: false });
        }
        for (x, place) in [(312, 100), (356, 10), (400, 1)] {
            b.tap(x, 240);
            assert_eq!(b.field, Field { side: 1, place, in_size: true });
        }
        b.tap(104, 300);
        assert_eq!(b.field, Field { side: 1, place: 1, in_size: true });
    }
}
