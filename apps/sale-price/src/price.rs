//! The price, the discount and the sales tax, in whole cents. Tap zones and crown steps are those of the screen in
//! `view`.

/// What the crown turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The price's digit worth this many cents.
    Digit(u32),
    Off,
    Tax,
}

/// The digits of the price, left to right, by what each is worth in cents.
pub const PLACES: [u32; 5] = [10_000, 1_000, 100, 10, 1];

pub const OFF_STEP: u32 = 5;
pub const OFF_MAX: u32 = 95;
/// The tax goes up in eighths of a percent, to 20%, so rates like 8.875% can be set.
pub const TAX_STEP: u32 = 125;
pub const TAX_MAX: u32 = 20_000;

/// The saved blob: magic, the tax (u16, little-endian), in thousandths of a percent.
const MAGIC: &[u8; 2] = b"S2";
/// The first blob kept the tax in hundredths of a percent.
const MAGIC_HUNDREDTHS: &[u8; 2] = b"S1";
pub const BLOB_LEN: usize = 4;

pub struct Sale {
    pub price: u32,
    /// Percent off, 0 to 95 in fives.
    pub off: u32,
    /// Thousandths of a percent, so 8.875% is 8875; kept across restarts.
    pub tax: u32,
    pub field: Field,
}

impl Sale {
    pub fn new() -> Sale {
        Sale { price: 0, off: 20, tax: 0, field: Field::Digit(1_000) }
    }

    pub fn digit(&self, place: u32) -> u32 {
        self.price / place % 10
    }

    /// The discount, to the nearest cent, half a cent up.
    pub fn saved(&self) -> u32 {
        (self.price * self.off + 50) / 100
    }

    /// The tax on the discounted price, to the nearest cent, half a cent up.
    pub fn taxed(&self) -> u32 {
        ((self.price - self.saved()) * self.tax + 50_000) / 100_000
    }

    pub fn pay(&self) -> u32 {
        self.price - self.saved() + self.taxed()
    }

    /// Picks what the crown turns: a digit along the top, the discount or the tax in the middle.
    pub fn tap(&mut self, x: i32, y: i32) {
        if y < 182 {
            let place = if x < 133 {
                10_000
            } else if x < 193 {
                1_000
            } else if x < 258 {
                100
            } else if x < 323 {
                10
            } else {
                1
            };
            self.field = Field::Digit(place);
        } else if y < 275 {
            self.field = if x < 233 { Field::Off } else { Field::Tax };
        }
    }

    /// Turns the picked value; `true` when the tax, which is kept across restarts, was turned.
    pub fn crown(&mut self, steps: i32) -> bool {
        match self.field {
            Field::Off => {
                self.off = (self.off as i32 + steps * OFF_STEP as i32).clamp(0, OFF_MAX as i32) as u32;
                false
            }
            Field::Tax => {
                self.tax = (self.tax as i32 + steps * TAX_STEP as i32).clamp(0, TAX_MAX as i32) as u32;
                true
            }
            Field::Digit(place) => {
                // a digit goes around from 9 to 0 without touching its neighbors
                let now = self.digit(place) as i32;
                let next = (now + steps).rem_euclid(10);
                self.price = (self.price as i32 + (next - now) * place as i32) as u32;
                false
            }
        }
    }

    pub fn save(&self) -> [u8; BLOB_LEN] {
        let t = (self.tax as u16).to_le_bytes();
        [MAGIC[0], MAGIC[1], t[0], t[1]]
    }

    /// A blob that is not ours, or a tax out of range, keeps no tax.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() != BLOB_LEN {
            return;
        }
        let saved = u32::from(u16::from_le_bytes([b[2], b[3]]));
        let tax = match &b[..2] {
            m if m == MAGIC => saved,
            m if m == MAGIC_HUNDREDTHS => saved * 10,
            _ => return,
        };
        if tax <= TAX_MAX {
            self.tax = tax;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn js_round(x: f64) -> f64 {
        let f = x.floor();
        if x - f >= 0.5 { f + 1.0 } else { f }
    }

    /// The original's arithmetic in doubles, as a script runtime does it, with the tax in thousandths of a percent.
    fn reference(price: u32, off: u32, tax: u32) -> (u32, u32, u32) {
        let saved = js_round(price as f64 * off as f64 / 100.0);
        let taxed = js_round((price as f64 - saved) * tax as f64 / 100_000.0);
        (saved as u32, taxed as u32, (price as f64 - saved + taxed) as u32)
    }

    #[test]
    fn matches_the_original_for_every_price() {
        for price in 0..100_000 {
            for (off, tax) in [(0, 0), (20, 8_250), (25, 10_250), (0, 8_875), (95, 20_000), (price % 20 * 5, price % 161 * 125)] {
                let s = Sale { price, off, tax, field: Field::Off };
                assert_eq!((s.saved(), s.taxed(), s.pay()), reference(price, off, tax), "{price} {off} {tax}");
            }
        }
        for off in (0..=OFF_MAX).step_by(5) {
            for tax in (0..=TAX_MAX).step_by(TAX_STEP as usize) {
                for price in [1, 3, 10, 50, 99, 199, 1_999, 4_321, 99_999] {
                    let s = Sale { price, off, tax, field: Field::Off };
                    assert_eq!((s.saved(), s.taxed(), s.pay()), reference(price, off, tax));
                }
            }
        }
    }

    #[test]
    fn known_values() {
        // $59.99, 30% off, 8.25% tax: $18.00 off, $3.46 tax, $45.45 to pay
        let s = Sale { price: 5_999, off: 30, tax: 8_250, field: Field::Off };
        assert_eq!((s.saved(), s.taxed(), s.pay()), (1_800, 346, 4_545));
        // $100.00, no discount, New York City's 8.875%: $8.88 tax (8.875 rounds half up), $108.88 to pay
        let s = Sale { price: 10_000, off: 0, tax: 8_875, field: Field::Off };
        assert_eq!((s.saved(), s.taxed(), s.pay()), (0, 888, 10_888));
        // $19.99 at 8.875%: 177.41 cents of tax, $1.77
        let s = Sale { price: 1_999, off: 0, tax: 8_875, field: Field::Off };
        assert_eq!(s.taxed(), 177);
    }

    #[test]
    fn eight_point_eight_seven_five_can_be_set() {
        let mut s = Sale::new();
        s.field = Field::Tax;
        s.crown(71);
        assert_eq!(s.tax, 8_875);
        s.crown(-1);
        assert_eq!(s.tax, 8_750);
    }

    #[test]
    fn crown_steps_and_limits() {
        let mut s = Sale::new();
        s.field = Field::Off;
        assert!(!s.crown(1));
        assert_eq!(s.off, 25);
        s.crown(-10);
        assert_eq!(s.off, 0);
        s.crown(30);
        assert_eq!(s.off, 95);
        s.field = Field::Tax;
        assert!(s.crown(82));
        assert_eq!(s.tax, 10_250);
        s.crown(200);
        assert_eq!(s.tax, 20_000);
        s.crown(-200);
        assert_eq!(s.tax, 0);
        s.price = 90_005;
        s.field = Field::Digit(10_000);
        s.crown(1);
        assert_eq!(s.price, 5);
        s.field = Field::Digit(1);
        s.crown(-6);
        assert_eq!(s.price, 9);
    }

    #[test]
    fn taps_pick_what_the_crown_turns() {
        let mut s = Sale::new();
        for (x, place) in [(103, 10_000), (163, 1_000), (223, 100), (293, 10), (353, 1)] {
            s.tap(x, 120);
            assert_eq!(s.field, Field::Digit(place));
        }
        s.tap(133, 212);
        assert_eq!(s.field, Field::Off);
        s.tap(333, 212);
        assert_eq!(s.field, Field::Tax);
        s.tap(233, 300);
        assert_eq!(s.field, Field::Tax);
    }

    #[test]
    fn the_tax_survives_a_restart() {
        let mut s = Sale::new();
        s.tax = 8_875;
        let mut t = Sale::new();
        t.load(&s.save());
        assert_eq!(t.tax, 8_875);
        let mut u = Sale::new();
        u.load(b"S2\xff\xff");
        u.load(b"S1\xd1\x07");
        u.load(b"XX\x19\x00");
        assert_eq!(u.tax, 0);
    }

    #[test]
    fn a_tax_saved_in_hundredths_still_loads() {
        // 10.25% as the first blob kept it: 1025 hundredths
        let mut s = Sale::new();
        s.load(b"S1\x01\x04");
        assert_eq!(s.tax, 10_250);
    }
}
