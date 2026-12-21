//! Coffee and ratio side by side, the picked one underlined, then the water in grams and fluid ounces.

use crate::line::Line;
use crate::model::{Field, Model};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);

/// Centres of the two columns.
const COFFEE_X: i32 = 138;
const RATIO_X: i32 = 328;
const LABEL_Y: i32 = 84;
const VALUE_Y: i32 = 114;
const MARK_Y: i32 = 160;
const MARK_W: i32 = 56;
const WATER_LABEL_Y: i32 = 198;
const WATER_Y: i32 = 230;
const OZ_Y: i32 = 316;

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    font::centre(s, COFFEE_X, LABEL_Y, "Coffee", DIM.rgb565());
    font::centre(s, RATIO_X, LABEL_Y, "Ratio", DIM.rgb565());
    let mut coffee = Line::<8>::new();
    coffee.num(u32::from(m.coffee)).push(" g");
    text::dots_centre(s, COFFEE_X, VALUE_Y, coffee.as_str(), 4, 3, WHITE.rgb565());
    let mut ratio = Line::<8>::new();
    ratio.push("1:").num(u32::from(m.ratio));
    text::dots_centre(s, RATIO_X, VALUE_Y, ratio.as_str(), 4, 3, WHITE.rgb565());
    let mark_x = match m.field {
        Field::Coffee => COFFEE_X,
        Field::Ratio => RATIO_X,
    };
    s.rect(mark_x - MARK_W / 2, MARK_Y, MARK_W, 6, ORANGE.rgb565());
    font::centre(s, C, WATER_LABEL_Y, "Water", DIM.rgb565());
    let mut water = Line::<8>::new();
    water.num(m.water()).push(" g");
    text::dots_centre(s, C, WATER_Y, water.as_str(), 7, 6, WHITE.rgb565());
    let mut oz = Line::<16>::new();
    m.ounces(&mut oz);
    text::dots_centre(s, C, OZ_Y, oz.as_str(), 3, 2, WHITE.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{COFFEE_MAX, COFFEE_MIN, RATIO_MAX, RATIO_MIN};
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(m: &Model) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, m);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{m:?} outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{m:?} under the status bar at {x},{y}");
            }
        }
    }

    /// The columns never run into each other.
    #[test]
    fn the_widest_values_stay_apart_and_on_the_screen() {
        let coffee = text::chars("120 g") as i32 * 8 * 4;
        let ratio = text::chars("1:20") as i32 * 8 * 4;
        assert!(COFFEE_X + coffee / 2 < RATIO_X - ratio / 2 - 8);
        for coffee in [COFFEE_MIN, 64, COFFEE_MAX] {
            for ratio in [RATIO_MIN, 9, RATIO_MAX] {
                for field in [Field::Coffee, Field::Ratio] {
                    stays_on_screen(&Model { coffee, ratio, field });
                }
            }
        }
    }
}
