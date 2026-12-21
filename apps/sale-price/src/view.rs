//! The screen: the price's digits along the top, the discount and the tax below them, then what you pay.
//! The orange bar marks what the crown turns.

use crate::line::Line;
use crate::price::{Field, PLACES, Sale};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font, geom, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);

/// Where each digit of the price is centred, by its place in `PLACES`.
const DIGIT_X: [i32; 5] = [103, 163, 223, 293, 353];
const POINT_X: i32 = 258;
const PRICE_LABEL_Y: i32 = 70;
const DIGIT_Y: i32 = 100;
const DIGIT_PITCH: i32 = 5;
const LABEL_Y: i32 = 186;
const VALUE_Y: i32 = 214;
const VALUE_PITCH: i32 = 4;
const OFF_X: i32 = 133;
const TAX_X: i32 = 333;
const PAY_LABEL_Y: i32 = 284;
const PAY_Y: i32 = 312;
const PAY_PITCH: i32 = 6;
const SUM_Y: i32 = 378;
const BAR_W: i32 = 48;
const BAR_H: i32 = 6;

/// Dot-matrix text centred on `cx`, its top at `y`; a pitch smaller than `pitch` if it would not fit the round
/// screen, centred on the same line.
pub fn dots(s: &mut impl Surface, cx: i32, y: i32, t: &str, pitch: i32, c: Rgb) {
    let n = text::chars(t) as i32;
    let mut p = pitch;
    while p > 3 {
        let top = y + 4 * (pitch - p);
        let (x0, x1) = geom::chord(top, top + 8 * p, 8);
        if cx - n * 4 * p >= x0 && cx + n * 4 * p <= x1 {
            break;
        }
        p -= 1;
    }
    text::dots_centre(s, cx, y + 4 * (pitch - p), t, p, p - 1, c.rgb565());
}

/// The bar under a value `pitch` dots high at `y`.
fn bar(s: &mut impl Surface, cx: i32, y: i32, pitch: i32) {
    s.rect(cx - BAR_W / 2, y + 8 * pitch + 4, BAR_W, BAR_H, ORANGE.rgb565());
}

pub fn frame(s: &mut impl Surface, m: &Sale) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    font::centre(s, C, PRICE_LABEL_Y, "Price", DIM.rgb565());
    for (i, &place) in PLACES.iter().enumerate() {
        let d = [b'0' + m.digit(place) as u8];
        dots(s, DIGIT_X[i], DIGIT_Y, core::str::from_utf8(&d).unwrap_or("0"), DIGIT_PITCH, WHITE);
        if m.field == Field::Digit(place) {
            bar(s, DIGIT_X[i], DIGIT_Y, DIGIT_PITCH);
        }
    }
    dots(s, POINT_X, DIGIT_Y, ".", DIGIT_PITCH, WHITE);

    font::centre(s, OFF_X, LABEL_Y, "Off", DIM.rgb565());
    let mut off = Line::<8>::new();
    off.num(m.off).push("%");
    dots(s, OFF_X, VALUE_Y, off.as_str(), VALUE_PITCH, WHITE);
    if m.field == Field::Off {
        bar(s, OFF_X, VALUE_Y, VALUE_PITCH);
    }
    font::centre(s, TAX_X, LABEL_Y, "Tax", DIM.rgb565());
    let mut tax = Line::<8>::new();
    tax.thousandths(m.tax).push("%");
    dots(s, TAX_X, VALUE_Y, tax.as_str(), VALUE_PITCH, WHITE);
    if m.field == Field::Tax {
        bar(s, TAX_X, VALUE_Y, VALUE_PITCH);
    }

    font::centre(s, C, PAY_LABEL_Y, "You pay", DIM.rgb565());
    let mut pay = Line::<16>::new();
    pay.money(m.pay());
    dots(s, C, PAY_Y, pay.as_str(), PAY_PITCH, ORANGE);
    let mut sum = Line::<40>::new();
    sum.push("Saved ").money(m.saved()).push("  Tax ").money(m.taxed());
    let (x0, x1) = geom::chord(SUM_Y, SUM_Y + font::HEIGHT, 8);
    if font::width(sum.as_str()) <= x1 - x0 {
        font::centre(s, C, SUM_Y, sum.as_str(), WHITE.rgb565());
    } else {
        // too wide for one line on the round screen: what you saved, then the tax under it
        let mut a = Line::<20>::new();
        a.push("Saved ").money(m.saved());
        let mut b = Line::<20>::new();
        b.push("Tax ").money(m.taxed());
        font::centre(s, C, SUM_Y - 6, a.as_str(), WHITE.rgb565());
        font::centre(s, C, SUM_Y - 6 + font::HEIGHT + 4, b.as_str(), WHITE.rgb565());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    fn stays_on_screen(m: &Sale) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, m);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn every_extreme_stays_on_the_round_screen() {
        let mut m = Sale::new();
        stays_on_screen(&m);
        for (price, off, tax) in [(99_999, 0, 20_000), (99_999, 95, 19_875), (88_888, 25, 10_250), (77_777, 5, 18_875), (1, 0, 0)] {
            m.price = price;
            m.off = off;
            m.tax = tax;
            for f in [Field::Digit(10_000), Field::Digit(1), Field::Off, Field::Tax] {
                m.field = f;
                stays_on_screen(&m);
            }
        }
    }

    #[test]
    fn the_bar_sits_in_the_zone_that_picks_it() {
        // the digits' zone ends at y 182, the middle row's at 275
        assert!(DIGIT_Y + 8 * DIGIT_PITCH + 4 + BAR_H < 182);
        assert!(VALUE_Y > 182 && VALUE_Y + 8 * VALUE_PITCH + 4 + BAR_H < 275);
    }
}
