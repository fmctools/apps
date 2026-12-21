//! Cups, spoons, fluid ounces, ounces, pounds and oven heat to metric and back, in fixed point: US amounts in 24ths
//! of the unit (so thirds and eighths are exact), metric amounts and oven heat in hundredths, factors in
//! hundred-thousandths, every result an exact fraction rounded the way the screen shows it.

use crate::line::Line;

/// What is converted.
pub const KINDS: u8 = 7;
pub const CUPS: u8 = 0;
pub const TABLESPOONS: u8 = 1;
pub const TEASPOONS: u8 = 2;
pub const FLUID_OUNCES: u8 = 3;
pub const OUNCES: u8 = 4;
pub const POUNDS: u8 = 5;
pub const OVEN: u8 = 6;

/// Milliliters or grams in one of the US unit, times 100 000.
const FACTOR: [i64; 6] = [23_658_800, 1_478_680, 492_892, 2_957_350, 2_834_950, 45_359_200];

/// A US amount is counted in these parts of the unit.
pub const PARTS: i32 = 24;
/// The largest amount: 5000 of the unit.
const MAX_US: i32 = 5_000 * PARTS;
const MAX_HUNDREDTHS: i32 = 500_000;
/// An eighth of a teaspoon, the smallest spoon; it is offered under one teaspoon only.
const EIGHTH: i32 = PARTS / 8;

/// The saved blob: magic, kind.
const MAGIC: &[u8; 2] = b"K2";
pub const BLOB_LEN: usize = 3;

pub struct Conv {
    pub kind: u8,
    /// The amount is in the metric unit (milliliters, grams, degrees Celsius).
    pub metric: bool,
    /// In 24ths of a US unit, or in hundredths of a metric unit or a degree (see [`Conv::us`]).
    pub amount: i32,
}

/// `num / den` (den above 0) to the nearest whole number, a half up.
fn round(num: i64, den: i64) -> i64 {
    (2 * num + den).div_euclid(2 * den)
}

/// The parts of a whole the crown stops at for a US unit, in 24ths: quarters and thirds of a cup, quarters of a
/// teaspoon or a pound, halves of the rest.
fn fractions(kind: u8) -> &'static [i32] {
    match kind {
        CUPS => &[0, 6, 8, 12, 16, 18],
        TEASPOONS | POUNDS => &[0, 6, 12, 18],
        _ => &[0, 12],
    }
}

impl Conv {
    pub fn new(kind: u8) -> Conv {
        let mut c = Conv { kind: kind % KINDS, metric: false, amount: 0 };
        c.start();
        c
    }

    /// The amount is a US amount in 24ths, not hundredths.
    pub fn us(&self) -> bool {
        !self.metric && self.kind != OVEN
    }

    /// The US unit, "cup" for one cup or less.
    pub fn small(&self) -> &'static str {
        match self.kind {
            CUPS if self.us() && self.amount <= PARTS => "cup",
            CUPS => "cups",
            TABLESPOONS => "tbsp",
            TEASPOONS => "tsp",
            FLUID_OUNCES => "fl oz",
            OUNCES => "oz",
            POUNDS => "lb",
            _ => "\u{b0}F",
        }
    }

    /// The metric unit.
    pub fn large(&self) -> &'static str {
        match self.kind {
            CUPS | TABLESPOONS | TEASPOONS | FLUID_OUNCES => "ml",
            OVEN => "\u{b0}C",
            _ => "g",
        }
    }

    /// The unit the amount is in, and the unit of the answer.
    pub fn units(&self) -> (&'static str, &'static str) {
        if self.metric { (self.large(), self.small()) } else { (self.small(), self.large()) }
    }

    /// One crown step of a metric amount or oven heat, in hundredths.
    fn step(&self) -> i32 {
        if self.kind == OVEN {
            500
        } else {
            match self.kind {
                TEASPOONS => 100,
                POUNDS => 5_000,
                _ => 500,
            }
        }
    }

    /// A US amount (in 24ths) the crown stops at.
    fn stop(&self, a: i32) -> bool {
        (a > 0 && fractions(self.kind).contains(&(a % PARTS))) || (self.kind == TEASPOONS && a == EIGHTH)
    }

    /// The amount each unit starts at: 1 of a US unit, 100 ml, 5 ml of teaspoons, 500 g of pounds, 350 F, 175 C.
    fn start(&mut self) {
        self.amount = match (self.kind, self.metric) {
            (OVEN, false) => 35_000,
            (OVEN, true) => 17_500,
            (_, false) => PARTS,
            (TEASPOONS, true) => 500,
            (POUNDS, true) => 50_000,
            (_, true) => 10_000,
        };
    }

    /// The amount as the screen shows it: "1 1/3", "3/4", "2" for a US amount, "177.5" for the others.
    pub fn amount_text(&self, out: &mut Line<12>) {
        if !self.us() {
            out.hundredths(self.amount);
            return;
        }
        let (whole, part) = (self.amount / PARTS, self.amount % PARTS);
        if whole > 0 || part == 0 {
            out.num(whole as u32);
        }
        if part > 0 {
            let mut d = PARTS;
            let mut n = part;
            for p in [2, 2, 2, 3] {
                if n % p == 0 && d % p == 0 {
                    n /= p;
                    d /= p;
                }
            }
            if whole > 0 {
                out.push(" ");
            }
            out.num(n as u32).push("/").num(d as u32);
        }
    }

    /// The answer, in hundredths: oven heat to the degree, 100 and over to the unit, 10 and over to a tenth, less to
    /// a hundredth.
    pub fn converted(&self) -> i32 {
        let a = i64::from(self.amount);
        let (num, den) = if self.kind == OVEN {
            if self.metric { (9 * a + 16_000, 500) } else { (a - 3_200, 180) }
        } else {
            let f = FACTOR[usize::from(self.kind)];
            if self.metric { (a * 1_000, f) } else { (a * f, i64::from(PARTS) * 100_000) }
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
        if !self.us() {
            let low = if self.kind == OVEN { 0 } else { self.step() };
            let a = self.amount.saturating_add(steps.saturating_mul(self.step()));
            self.amount = a.clamp(low, MAX_HUNDREDTHS);
            return;
        }
        // US amounts move from one stop to the next; past either end they stay put
        let dir = steps.signum();
        for _ in 0..steps.unsigned_abs() {
            let mut a = self.amount + dir;
            while (1..=MAX_US).contains(&a) && !self.stop(a) {
                a += dir;
            }
            if !(1..=MAX_US).contains(&a) {
                return;
            }
            self.amount = a;
        }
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

    const FACTORS: [f64; 6] = [236.588, 14.7868, 4.92892, 29.5735, 28.3495, 453.592];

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

    fn text_of(c: &Conv) -> String {
        let mut l = Line::new();
        c.amount_text(&mut l);
        l.as_str().to_string()
    }

    fn at(kind: u8, metric: bool, amount: i32) -> Conv {
        Conv { kind, metric, amount }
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
                let parts = if c.us() { f64::from(PARTS) } else { 100.0 };
                loop {
                    let amount = f64::from(c.amount) / parts;
                    assert_eq!(c.converted(), reference(kind, metric, amount), "{kind} {metric} {amount}");
                    assert!(text_of(&c).len() <= 8, "{}", text_of(&c));
                    n += 1;
                    let before = c.amount;
                    c.crown(1);
                    if c.amount == before {
                        break;
                    }
                }
                assert_eq!(f64::from(c.amount) / parts, 5_000.0);
            }
        }
        assert_eq!(n, 111_103);
    }

    #[test]
    fn known_values() {
        // worked out by the original in a script runtime
        for (kind, metric, amount, want) in [
            (CUPS, false, 6, "59.1"),
            (CUPS, false, 24, "237"),
            (CUPS, true, 469_000, "19.8"),
            (TABLESPOONS, false, 24, "14.8"),
            (TABLESPOONS, true, 452_500, "306"),
            (TEASPOONS, true, 500, "1.01"),
            (TEASPOONS, true, 87_200, "177"),
            (OUNCES, false, 24, "28.3"),
            (OUNCES, true, 413_500, "146"),
            (POUNDS, true, 50_000, "1.1"),
            (POUNDS, false, 118_602, "2241538"),
            (OVEN, false, 35_000, "177"),
            (OVEN, true, 17_500, "347"),
            (OVEN, false, 0, "-18"),
        ] {
            assert_eq!(shown(&at(kind, metric, amount)), want, "{kind} {metric} {amount}");
        }
    }

    #[test]
    fn thirds_eighths_and_fluid_ounces() {
        for (kind, amount, text, want) in [
            (CUPS, 8, "1/3", "78.9"),
            (CUPS, 16, "2/3", "158"),
            (CUPS, 32, "1 1/3", "315"),
            (CUPS, 18, "3/4", "177"),
            (TEASPOONS, 6, "1/4", "1.23"),
            (TEASPOONS, 3, "1/8", "0.62"),
            (TEASPOONS, 36, "1 1/2", "7.39"),
            (FLUID_OUNCES, 24, "1", "29.6"),
            (FLUID_OUNCES, 8 * 24, "8", "237"),
            (FLUID_OUNCES, 12, "1/2", "14.8"),
        ] {
            let c = at(kind, false, amount);
            assert_eq!((text_of(&c).as_str(), shown(&c).as_str()), (text, want), "{kind} {amount}");
        }
        assert_eq!(at(FLUID_OUNCES, true, 10_000).units(), ("ml", "fl oz"));
        assert_eq!(shown(&at(FLUID_OUNCES, true, 10_000)), "3.38");
    }

    #[test]
    fn the_crown_stops_at_kitchen_measures() {
        let walk = |kind: u8, from: i32, steps: i32, n: usize| {
            let mut c = at(kind, false, from);
            (0..n)
                .map(|_| {
                    c.crown(steps);
                    text_of(&c)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(walk(CUPS, 24, -1, 6), ["3/4", "2/3", "1/2", "1/3", "1/4", "1/4"]);
        assert_eq!(walk(CUPS, 24, 1, 6), ["1 1/4", "1 1/3", "1 1/2", "1 2/3", "1 3/4", "2"]);
        assert_eq!(walk(TEASPOONS, 24, -1, 5), ["3/4", "1/2", "1/4", "1/8", "1/8"]);
        assert_eq!(walk(TEASPOONS, 24, 1, 2), ["1 1/4", "1 1/2"]);
        assert_eq!(walk(TABLESPOONS, 24, -1, 2), ["1/2", "1/2"]);
        assert_eq!(walk(FLUID_OUNCES, 24, 1, 2), ["1 1/2", "2"]);
        assert_eq!(walk(POUNDS, 24, -1, 4), ["3/4", "1/2", "1/4", "1/4"]);
        assert_eq!(walk(CUPS, 24, 2, 1), ["1 1/3"]);
    }

    #[test]
    fn units_and_starting_amounts() {
        let mut c = Conv::new(CUPS);
        assert_eq!((text_of(&c).as_str(), c.units()), ("1", ("cup", "ml")));
        c.crown(-1);
        assert_eq!((text_of(&c).as_str(), c.units()), ("3/4", ("cup", "ml")));
        c.crown(2);
        assert_eq!((text_of(&c).as_str(), c.units()), ("1 1/4", ("cups", "ml")));
        c.swap();
        assert_eq!((c.amount, c.units()), (10_000, ("ml", "cups")));
        assert_eq!(text_of(&c), "100");
        c.next_kind();
        assert_eq!((c.amount, c.metric, c.units()), (10_000, true, ("ml", "tbsp")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (500, 100, ("ml", "tsp")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (10_000, 500, ("ml", "fl oz")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (10_000, 500, ("g", "oz")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (50_000, 5_000, ("g", "lb")));
        c.swap();
        assert_eq!((text_of(&c).as_str(), c.units()), ("1", ("lb", "g")));
        c.next_kind();
        assert_eq!((c.amount, c.step(), c.units()), (35_000, 500, ("\u{b0}F", "\u{b0}C")));
        assert_eq!(text_of(&c), "350");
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
        assert_eq!(text_of(&c), "1/4");
        c.crown(i32::MAX);
        assert_eq!(text_of(&c), "5000");
        c.crown(-1);
        assert_eq!(text_of(&c), "4999 3/4");
        let mut c = Conv::new(TEASPOONS);
        c.crown(i32::MIN);
        assert_eq!(text_of(&c), "1/8");
    }

    #[test]
    fn the_kind_survives_a_restart() {
        let mut c = Conv::new(CUPS);
        c.next_kind();
        c.next_kind();
        c.swap();
        let d = Conv::load(&c.save());
        assert_eq!((d.kind, d.metric, d.amount), (TEASPOONS, false, PARTS));
        assert_eq!(Conv::load(b"K2\x06").kind, OVEN);
        assert_eq!(Conv::load(b"K2\x07").kind, CUPS);
        assert_eq!(Conv::load(b"K1\x03").kind, CUPS);
        assert_eq!(Conv::load(b"").kind, CUPS);
    }
}
