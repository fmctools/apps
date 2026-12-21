//! Grams of coffee and the brew ratio, and the water they need. Both are kept across restarts.

use crate::line::Line;

pub const COFFEE_MIN: u16 = 5;
pub const COFFEE_MAX: u16 = 120;
pub const RATIO_MIN: u16 = 2;
pub const RATIO_MAX: u16 = 20;

const MAGIC: &[u8; 3] = b"CR1";
pub const BLOB_LEN: usize = 5;

/// Which number the crown changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Coffee,
    Ratio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub coffee: u16,
    pub ratio: u16,
    pub field: Field,
}

impl Model {
    pub fn new() -> Model {
        Model { coffee: 20, ratio: 16, field: Field::Coffee }
    }

    /// Grams of water: coffee times the ratio.
    pub fn water(&self) -> u32 {
        u32::from(self.coffee) * u32::from(self.ratio)
    }

    /// The water in fluid ounces, rounded to a tenth: "10.8 fl oz", "27 fl oz" when the tenth is 0.
    pub fn ounces(&self, out: &mut Line<16>) {
        // grams / 29.5735, in tenths, half up
        let tenths = (self.water() * 200_000 + 295_735) / 591_470;
        out.num(tenths / 10);
        if tenths % 10 != 0 {
            out.push(".").num(tenths % 10);
        }
        out.push(" fl oz");
    }

    /// A tap picks the number the crown changes: the left half is the coffee, the right half the ratio.
    /// `true` if the pick changed.
    pub fn tap(&mut self, x: i32) -> bool {
        let field = if x < cmf_wp2_ui::C { Field::Coffee } else { Field::Ratio };
        let changed = field != self.field;
        self.field = field;
        changed
    }

    /// The crown moves the picked number by `steps`, within its limits. `true` if it changed.
    pub fn turn(&mut self, steps: i32) -> bool {
        let (value, lo, hi) = match self.field {
            Field::Coffee => (&mut self.coffee, COFFEE_MIN, COFFEE_MAX),
            Field::Ratio => (&mut self.ratio, RATIO_MIN, RATIO_MAX),
        };
        let next = (i32::from(*value) + steps).clamp(i32::from(lo), i32::from(hi)) as u16;
        let changed = next != *value;
        *value = next;
        changed
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..3].copy_from_slice(MAGIC);
        out[3] = self.coffee as u8;
        out[4] = self.ratio as u8;
        BLOB_LEN
    }

    pub fn load(&mut self, blob: &[u8]) {
        let Some(&[coffee, ratio]) = blob.strip_prefix(MAGIC.as_slice()) else { return };
        self.coffee = u16::from(coffee).clamp(COFFEE_MIN, COFFEE_MAX);
        self.ratio = u16::from(ratio).clamp(RATIO_MIN, RATIO_MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oz(m: &Model) -> String {
        let mut l = Line::new();
        m.ounces(&mut l);
        l.as_str().to_string()
    }

    #[test]
    fn starts_at_20_g_and_1_to_16() {
        let m = Model::new();
        assert_eq!((m.coffee, m.ratio, m.water()), (20, 16, 320));
        assert_eq!(oz(&m), "10.8 fl oz");
    }

    #[test]
    fn ounces_round_to_a_tenth_and_drop_a_zero_tenth() {
        let mut m = Model::new();
        for (coffee, ratio, want) in [(5, 2, "0.3 fl oz"), (120, 20, "81.2 fl oz"), (37, 16, "20 fl oz"), (15, 15, "7.6 fl oz")] {
            m.coffee = coffee;
            m.ratio = ratio;
            assert_eq!(oz(&m), want, "{coffee} g at 1:{ratio}");
        }
        // every value agrees with the float formula
        for coffee in COFFEE_MIN..=COFFEE_MAX {
            for ratio in RATIO_MIN..=RATIO_MAX {
                m.coffee = coffee;
                m.ratio = ratio;
                let tenths = (f64::from(m.water()) / 29.5735 * 10.0).round() as u32;
                let want = if tenths % 10 == 0 { format!("{} fl oz", tenths / 10) } else { format!("{}.{} fl oz", tenths / 10, tenths % 10) };
                assert_eq!(oz(&m), want);
            }
        }
    }

    #[test]
    fn a_tap_picks_a_side_and_the_crown_moves_it_within_limits() {
        let mut m = Model::new();
        assert!(!m.tap(100));
        assert!(m.turn(3));
        assert_eq!(m.coffee, 23);
        assert!(m.tap(300));
        assert_eq!(m.field, Field::Ratio);
        assert!(m.turn(-1));
        assert_eq!((m.coffee, m.ratio), (23, 15));
        assert!(m.turn(100));
        assert_eq!(m.ratio, RATIO_MAX);
        assert!(!m.turn(1));
        m.tap(0);
        m.turn(-500);
        assert_eq!(m.coffee, COFFEE_MIN);
        assert!(!m.turn(-1));
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        m.coffee = 118;
        m.ratio = 3;
        let mut out = [0u8; BLOB_LEN];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!((back.coffee, back.ratio), (118, 3));
        // the pick is not kept: the coffee is picked at the start, as before
        assert_eq!(back.field, Field::Coffee);
        let mut fresh = Model::new();
        fresh.load(&out[..n - 1]);
        fresh.load(b"XX1\x10\x10");
        assert_eq!(fresh, Model::new());
        fresh.load(b"CR1\xff\x00");
        assert_eq!((fresh.coffee, fresh.ratio), (COFFEE_MAX, RATIO_MIN));
    }
}
