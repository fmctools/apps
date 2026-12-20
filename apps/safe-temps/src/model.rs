//! The chart and which food is shown. From the FoodSafety.gov safe minimum internal temperature chart, last
//! reviewed December 16, 2022.

pub struct Food {
    pub name: &'static str,
    pub fahrenheit: u16,
    pub note: &'static str,
}

pub const FOODS: [Food; 10] = [
    Food { name: "Chicken, turkey", fahrenheit: 165, note: "Ground or whole" },
    Food { name: "Ground meat", fahrenheit: 160, note: "Beef, pork, lamb, veal" },
    Food { name: "Steak, chops", fahrenheit: 145, note: "Then rest 3 minutes" },
    Food { name: "Roasts", fahrenheit: 145, note: "Then rest 3 minutes" },
    Food { name: "Raw ham", fahrenheit: 145, note: "Then rest 3 minutes" },
    Food { name: "Cooked ham", fahrenheit: 165, note: "140\u{b0}F if USDA packaged" },
    Food { name: "Fish", fahrenheit: 145, note: "" },
    Food { name: "Egg dishes", fahrenheit: 160, note: "" },
    Food { name: "Casseroles", fahrenheit: 165, note: "" },
    Food { name: "Leftovers", fahrenheit: 165, note: "" },
];

/// Degrees Celsius, rounded to the nearest whole degree.
pub fn celsius(fahrenheit: u16) -> i32 {
    let tenths_x2 = (i32::from(fahrenheit) - 32) * 10;
    (tenths_x2 + 9).div_euclid(18)
}

/// The saved blob: magic, then the food shown.
const MAGIC: &[u8; 2] = b"T1";
pub const BLOB_MAX: usize = 3;

pub struct Model {
    pub pick: usize,
}

impl Model {
    pub const fn new() -> Model {
        Model { pick: 0 }
    }

    pub fn food(&self) -> &'static Food {
        &FOODS[self.pick]
    }

    /// Steps through the chart, round at either end.
    pub fn step(&mut self, steps: i32) {
        self.pick = (self.pick as i32 + steps).rem_euclid(FOODS.len() as i32) as usize;
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2] = self.pick as u8;
        BLOB_MAX
    }

    /// A saved blob; anything else leaves the first food.
    pub fn load(&mut self, blob: &[u8]) {
        if let Some(&[pick]) = blob.strip_prefix(MAGIC.as_slice()) {
            if usize::from(pick) < FOODS.len() {
                self.pick = usize::from(pick);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celsius_rounds_like_the_chart() {
        assert_eq!(celsius(165), 74);
        assert_eq!(celsius(160), 71);
        assert_eq!(celsius(145), 63);
        assert_eq!(celsius(140), 60);
        assert_eq!(celsius(32), 0);
    }

    #[test]
    fn steps_wrap_both_ways() {
        let mut m = Model::new();
        m.step(-1);
        assert_eq!(m.pick, 9);
        assert_eq!(m.food().name, "Leftovers");
        m.step(1);
        assert_eq!(m.pick, 0);
        m.step(23);
        assert_eq!(m.pick, 3);
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        m.step(7);
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.pick, 7);
        let mut bad = Model::new();
        bad.load(b"T1\x0a");
        bad.load(b"XX\x02");
        bad.load(b"T1");
        assert_eq!(bad.pick, 0);
    }

    #[test]
    fn the_chart_matches_the_source() {
        let f: Vec<u16> = FOODS.iter().map(|f| f.fahrenheit).collect();
        assert_eq!(f, [165, 160, 145, 145, 145, 165, 145, 160, 165, 165]);
    }
}
