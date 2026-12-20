//! One food per screen: its name, the temperature big in Fahrenheit, Celsius under it, a note and where in the chart.

use crate::big;
use crate::line::Line;
use crate::model::{FOODS, Model, celsius};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);

const NAME_Y: i32 = 84;
const NAME_W: i32 = 340;
const DEGREES_Y: i32 = 146;
const PITCH: i32 = 11;
const DOT: i32 = 9;
/// The degree sign after the number: a ring this big, this far from the digits.
const RING_R: i32 = 13;
const RING_W: i32 = 6;
const RING_GAP: i32 = 4;
const CELSIUS_Y: i32 = 262;
const NOTE_Y: i32 = 330;
const NOTE_W: i32 = 340;
const COUNT_Y: i32 = 392;

/// Half the screen: a tap on the left goes back, on the right forward.
pub fn hit(x: i32) -> i32 {
    if x < C { -1 } else { 1 }
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let f = m.food();
    if big::width(f.name, 2) <= NAME_W {
        big::centre(s, C, NAME_Y, f.name, 2, WHITE.rgb565());
    } else {
        let w = font::width(f.name).min(NAME_W);
        font::fitted(s, C - w / 2, NAME_Y + font::HEIGHT / 2, f.name, NAME_W, WHITE.rgb565());
    }

    let mut n = [0u8; 11];
    let digits = text::int(i32::from(f.fahrenheit), &mut n);
    let digits_w = text::chars(digits) as i32 * 8 * PITCH;
    let unit_w = 8 * PITCH;
    let ring_w = RING_GAP + 2 * RING_R + RING_GAP;
    let x = C - (digits_w + ring_w + unit_w) / 2;
    text::dots(s, x, DEGREES_Y, digits, PITCH, DOT, ORANGE.rgb565());
    let ring_x = x + digits_w + RING_GAP + RING_R;
    draw::ring(s, ring_x, DEGREES_Y + RING_R, RING_R - RING_W, RING_R, ORANGE, BLACK);
    text::dots(s, x + digits_w + ring_w, DEGREES_Y, "F", PITCH, DOT, ORANGE.rgb565());

    let mut c = Line::<16>::new();
    c.num(celsius(f.fahrenheit).max(0) as u32).push("\u{b0}C");
    big::centre(s, C, CELSIUS_Y, c.as_str(), 2, WHITE.rgb565());

    if !f.note.is_empty() {
        let w = font::width(f.note).min(NOTE_W);
        font::fitted(s, C - w / 2, NOTE_Y, f.note, NOTE_W, WHITE.rgb565());
    }

    let mut count = Line::<16>::new();
    count.num(m.pick as u32 + 1).push(" of ").num(FOODS.len() as u32);
    font::centre(s, C, COUNT_Y, count.as_str(), DIM.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, geom};

    #[test]
    fn every_food_stays_on_the_round_screen_and_clear_of_the_status_bar() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut m = Model::new();
        for _ in 0..FOODS.len() {
            let mut fb = Fb::new(&mut px);
            frame(&mut fb, &m);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let lit = fb.at(x, y) != 0;
                    assert!(!lit || geom::inside(x, y), "{} outside at {x},{y}", m.food().name);
                    assert!(!lit || y > 32, "{} under the status bar at {x},{y}", m.food().name);
                }
            }
            m.step(1);
        }
    }

    #[test]
    fn halves_go_back_and_forward() {
        assert_eq!(hit(10), -1);
        assert_eq!(hit(C - 1), -1);
        assert_eq!(hit(C), 1);
        assert_eq!(hit(450), 1);
    }
}
