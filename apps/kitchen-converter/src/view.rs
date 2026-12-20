//! The screen: the amount, "is", the answer, and the Unit and Swap buttons.

use crate::conv::Conv;
use crate::line::Line;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, geom, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

const AMOUNT_Y: i32 = 104;
const IS_Y: i32 = 196;
const ANSWER_Y: i32 = 236;
const PITCH: i32 = 6;
/// Between the number and its unit.
const GAP: i32 = 6;
/// The buttons: Unit on the left, Swap on the right; a tap below `TAP_Y` presses one.
pub const TAP_Y: i32 = 330;
const BUTTON_Y: i32 = 346;
const BUTTON_W: i32 = 124;
const BUTTON_H: i32 = 56;
const UNIT_X: i32 = 157;
const SWAP_X: i32 = 309;

/// What a tap did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    Nothing,
    Unit,
    Swap,
}

pub fn hit(x: i32, y: i32) -> Tap {
    if y < TAP_Y {
        Tap::Nothing
    } else if x < C {
        Tap::Unit
    } else {
        Tap::Swap
    }
}

/// A number in dots and its unit in the system font after it, centred on the screen with its top at `y`; the dots
/// get smaller when the pair would not fit the round screen.
fn quantity(s: &mut impl Surface, y: i32, number: &str, unit: &str, c: Rgb) {
    let n = text::chars(number) as i32;
    let uw = font::width(unit);
    let mut p = PITCH;
    while p > 3 {
        let top = y + 4 * (PITCH - p);
        let (x0, x1) = geom::chord(top, top + 8 * p, 8);
        if n * 8 * p + GAP + uw <= x1 - x0 {
            break;
        }
        p -= 1;
    }
    let top = y + 4 * (PITCH - p);
    let x = C - (n * 8 * p + GAP + uw) / 2;
    text::dots(s, x, top, number, p, p - 1, c.rgb565());
    // the unit sits on the digits' baseline
    font::draw(s, x + n * 8 * p + GAP, top + 7 * p - 16, unit, c.rgb565());
}

fn button(s: &mut impl Surface, cx: i32, label: &str) {
    draw::rrect(s, cx - BUTTON_W / 2, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, CHIP, BLACK);
    font::centre(s, cx, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, label, WHITE.rgb565());
}

pub fn frame(s: &mut impl Surface, m: &Conv) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let (from, to) = m.units();
    let mut amount = Line::<12>::new();
    amount.hundredths(m.amount);
    quantity(s, AMOUNT_Y, amount.as_str(), from, WHITE);
    font::centre(s, C, IS_Y, "is", DIM.rgb565());
    let mut answer = Line::<12>::new();
    answer.hundredths(m.converted());
    quantity(s, ANSWER_Y, answer.as_str(), to, ORANGE);
    button(s, UNIT_X, "Unit");
    button(s, SWAP_X, "Swap");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conv::KINDS;
    use cmf_wp2_ui::Fb;

    fn stays_on_screen(m: &Conv) {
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
    fn every_kind_stays_on_the_round_screen_at_both_ends() {
        for kind in 0..KINDS {
            for metric in [false, true] {
                let mut c = Conv::new(kind);
                if metric {
                    c.swap();
                }
                stays_on_screen(&c);
                c.crown(-100_000);
                stays_on_screen(&c);
                c.crown(100_000);
                stays_on_screen(&c);
                c.crown(-1);
                stays_on_screen(&c);
            }
        }
    }

    #[test]
    fn the_buttons_are_where_they_are_drawn() {
        assert_eq!(hit(UNIT_X, BUTTON_Y + 20), Tap::Unit);
        assert_eq!(hit(SWAP_X, BUTTON_Y + 20), Tap::Swap);
        assert_eq!(hit(C, C), Tap::Nothing);
        assert!(BUTTON_Y > TAP_Y);
    }
}
