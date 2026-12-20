//! Cups, spoons, ounces, pounds and oven heat to metric and back, in fixed point: amounts in hundredths, factors in
//! hundred-thousandths, every result an exact fraction rounded the way the screen shows it.

/// What is converted.
pub const KINDS: u8 = 6;
pub const CUPS: u8 = 0;
pub const TABLESPOONS: u8 = 1;
pub const TEASPOONS: u8 = 2;
pub const OUNCES: u8 = 3;
pub const POUNDS: u8 = 4;
pub const OVEN: u8 = 5;

/// Milliliters or grams in one of the US unit, times 100 000.
const FACTOR: [i64; 5] = [23_658_800, 1_478_680, 492_892, 2_834_950, 45_359_200];

/// The largest amount, in hundredths.
const MAX: i32 = 500_000;

/// The saved blob: magic, kind.
const MAGIC: &[u8; 2] = b"K1";
pub const BLOB_LEN: usize = 3;

pub struct Conv {
    pub kind: u8,
    /// The amount is in the metric unit (milliliters, grams, degrees Celsius).
    pub metric: bool,
    /// In hundredths of the unit it is in.
    pub amount: i32,
}

/// `num / den` (den above 0) to the nearest whole number, a half up.
fn round(num: i64, den: i64) -> i64 {
    (2 * num + den).div_euclid(2 * den)
}

impl Conv {
    pub fn new(kind: u8) -> Conv {
        let mut c = Conv { kind: kind % KINDS, metric: false, amount: 0 };
        c.start();
        c
    }

    /// The US unit, "cup" for exactly one cup.
    pub fn small(&self) -> &'static str {
        match self.kind {
            CUPS if !self.metric && self.amount == 100 => "cup",
            CUPS => "cups",
            TABLESPOONS => "tbsp",
            TEASPOONS => "tsp",
            OUNCES => "oz",
            POUNDS => "lb",
            _ => "\u{b0}F",
        }
    }

    /// The metric unit.
    pub fn large(&self) -> &'static str {
        match self.kind {
            CUPS | TABLESPOONS | TEASPOONS => "ml",
            OVEN => "\u{b0}C",
            _ => "g",
        }
    }

    /// The unit the amount is in, and the unit of the answer.
    pub fn units(&self) -> (&'static str, &'static str) {
        if self.metric { (self.large(), self.small()) } else { (self.small(), self.large()) }
    }

    /// One crown step, in hundredths.
    pub fn step(&self) -> i32 {
        if self.kind == OVEN {
            500
        } else if self.metric {
            match self.kind {
                TEASPOONS => 100,
                POUNDS => 5_000,
                _ => 500,
            }
        } else if self.kind == CUPS || self.kind == POUNDS {
            25
        } else {
            50
        }
    }

    /// The amount each unit starts at: 1 cup, 100 ml, 5 ml of teaspoons, 500 g of pounds, 350 F, 175 C.
    fn start(&mut self) {
        self.amount = match (self.kind, self.metric) {
            (OVEN, false) => 35_000,
            (OVEN, true) => 17_500,
            (TEASPOONS, true) => 500,
            (POUNDS, true) => 50_000,
            (_, true) => 10_000,
            (_, false) => 100,
        };
    }

    /// The answer, in hundredths: oven heat to the degree, 100 and over to the unit, 10 and over to a tenth, less to
    /// a hundredth.
    pub fn converted(&self) -> i32 {
        let a = i64::from(self.amount);
        let (num, den) = if self.kind == OVEN {
            if self.metric { (9 * a + 16_000, 500) } else { (a - 3_200, 180) }
        } else {
            let f = FACTOR[usize::from(self.kind)];
            if self.metric { (a * 1_000, f) } else { (a * f, 10_000_000) }
        };
        let h = if self.kind == OVEN || num.abs() >= 100 * den {
            round(num, den) * 100
        } else if num.abs() >= 10 * den {
            round(10 * num, den) * 10
        } else {
            round(100 * num, den)
        };
        h as i32
    }

    /// The next kind of unit; it is kept across restarts.
    pub fn next_kind(&mut self) {
        self.kind = (self.kind + 1) % KINDS;
        self.start();
    }

    /// From US to metric or back, starting over at that side's amount.
    pub fn swap(&mut self) {
        self.metric = !self.metric;
        self.start();
    }

    pub fn crown(&mut self, steps: i32) {
        let low = if self.kind == OVEN { 0 } else { self.step() };
        self.amount = self.amount.saturating_add(steps.saturating_mul(self.step())).clamp(low, MAX);
    }

    pub fn save(&self) -> [u8; BLOB_LEN] {
        [MAGIC[0], MAGIC[1], self.kind]
    }

    /// The kind from a blob of ours, else the first one.
    pub fn load(b: &[u8]) -> Conv {
        let kind = if b.len() == BLOB_LEN && &b[..2] == MAGIC && b[2] < KINDS { b[2] } else { CUPS };
        Conv::new(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::Line;

    const FACTORS: [f64; 5] = [236.588, 14.7868, 4.92892, 28.3495, 453.592];

    fn js_round(x: f64) -> f64 {
        let f = x.floor();
        if x - f >= 0.5 { f + 1.0 } else { f }
    }

    /// The original's arithmetic in doubles, as a script runtime does it, as hundredths.
    fn reference(kind: u8, metric: bool, amount: f64) -> i32 {
        let n = if kind == OVEN {
            if metric { amount * 9.0 / 5.0 + 32.0 } else { (amount - 32.0) * 5.0 / 9.0 }
        } else if metric {
            amount / FACTORS[usize::from(kind)]
        } else {
            amount * FACTORS[usize::from(kind)]
        };
        let tidy = if kind == OVEN || n.abs() >= 100.0 {
            js_round(n)
        } else if n.abs() >= 10.0 {
            js_round(n * 10.0) / 10.0
        } else {
            js_round(n * 100.0) / 100.0
        };
        (tidy * 100.0).round() as i32
    }

    fn shown(c: &Conv) -> String {
        Line::<16>::new().hundredths(c.converted()).as_str().to_string()
    }

    #[test]
    fn matches_the_original_for_every_amount_the_crown_reaches() {
        let mut n = 0;
        for kind in 0..KINDS {
            for metric in [false, true] {
                let mut c = Conv::new(kind);
                if metric {
                    c.swap();
                }
                c.crown(-1_000_000);
                let low = c.amount;
                assert_eq!(low, if kind == OVEN { 0 } else { c.step() });
                loop {
                    let amount = c.amount as f64 / 100.0;
                    assert_eq!(c.converted(), reference(kind, metric, amount), "{kind} {metric} {amount}");
                    n += 1;
                    let before = c.amount;
                    c.crown(1);
                    if c.amount == before {
                        break;
                    }
                }
                assert_eq!(c.amount, 500_000);
            }
        }
        assert_eq!(n, 80_102);
    }

    #[test]
    fn known_values() {
        // worked out by the original in a script runtime
        for (kind, metric, amount, want) in [
            (CUPS, false, 25, "59.1"),
            (CUPS, false, 100, "237"),
            (CUPS, true, 469_000, "19.8"),
            (TABLESPOONS, false, 100, "14.8"),
            (TABLESPOONS, true, 452_500, "306"),
            (TEASPOONS, true, 500, "1.01"),
            (TEASPOONS, true, 87_200, "177"),
            (OUNCES, false, 100, "28.3"),
            (OUNCES, true, 413_500, "146"),
            (POUNDS, true, 50_000, "1.1"),
            (POUNDS, false, 494_175, "2241538"),
            (OVEN, false, 35_000, "177"),
            (OVEN, true, 17_500, "347"),
            (OVEN, false, 0, "-18"),
        ] {
            let c = Conv { kind, metric, amount };
            assert_eq!(shown(&c), want, "{kind} {metric} {amount}");
        }
    }

    #[test]
    fn units_and_starting_amounts() {
        let mut c = Conv::new(CUPS);
        assert_eq!((c.amount, c.units()), (100, ("cup", "ml")));
        c.crown(1);
        assert_eq!((c.amount, c.units()), (125, ("cups", "ml")));
        c.swap();
        assert_eq!((c.amount, c.units()), (10_000, ("ml", "cups")));
        c.next_kind();
        assert_eq!((c.amount, c.metric, c.units()), (10_000, true, ("ml", "tbsp")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (500, 100, ("ml", "tsp")));
        c.next_kind();
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (50_000, 5_000, ("g", "lb")));
        c.swap();
        assert_eq!((c.amount, c.step(), c.units()), (100, 25, ("lb", "g")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (35_000, 500, ("\u{b0}F", "\u{b0}C")));
        c.next_kind();
        assert_eq!(c.kind, CUPS);
    }

    #[test]
    fn crown_limits() {
        let mut c = Conv::new(OVEN);
        c.crown(-1_000);
        assert_eq!(c.amount, 0);
        c.crown(10_000);
        assert_eq!(c.amount, 500_000);
        let mut c = Conv::new(CUPS);
        c.crown(-10);
        assert_eq!(c.amount, 25);
    }

    #[test]
    fn the_kind_survives_a_restart() {
        let mut c = Conv::new(CUPS);
        c.next_kind();
        c.next_kind();
        c.swap();
        let d = Conv::load(&c.save());
        assert_eq!((d.kind, d.metric, d.amount), (TEASPOONS, false, 100));
        assert_eq!(Conv::load(b"K1\x09").kind, CUPS);
        assert_eq!(Conv::load(b"").kind, CUPS);
    }
}
