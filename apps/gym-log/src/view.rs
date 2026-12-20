//! Four values in a square, the one the crown turns underlined, and the button under them.

use crate::big;
use crate::line::Line;
use crate::model::{Field, Model};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

const LEFT_X: i32 = 138;
const RIGHT_X: i32 = 328;
const TOP_Y: i32 = 88;
const BOTTOM_Y: i32 = 200;
/// From a label to its value, and to the bar under the picked one.
const VALUE_DY: i32 = 26;
const BAR_DY: i32 = 94;
const BAR_W: i32 = 56;
const BAR_H: i32 = 6;
const SCALE: i32 = 3;

const BUTTON_X: i32 = 123;
const BUTTON_Y: i32 = 322;
const BUTTON_W: i32 = 220;
const BUTTON_H: i32 = 64;
/// Taps from here down are the button, as wide as the screen: a sweaty finger between sets.
const BUTTON_HIT_Y: i32 = 306;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Field(Field),
    Button,
}

pub fn hit(x: i32, y: i32) -> Hit {
    if y >= BUTTON_HIT_Y {
        return Hit::Button;
    }
    Hit::Field(match (y < BOTTOM_Y, x < C) {
        (true, true) => Field::Weight,
        (true, false) => Field::Reps,
        (false, true) => Field::Sets,
        (false, false) => Field::Rest,
    })
}

/// "1:30" for seconds.
pub fn clock(seconds: u32, out: &mut Line<8>) {
    out.num(seconds / 60).push(":");
    if seconds % 60 < 10 {
        out.push("0");
    }
    out.num(seconds % 60);
}

fn wheel(s: &mut impl Surface, label: &str, value: &str, cx: i32, y: i32, picked: bool) {
    font::centre(s, cx, y, label, DIM.rgb565());
    big::centre(s, cx, y + VALUE_DY, value, SCALE, WHITE.rgb565());
    if picked {
        s.rect(cx - BAR_W / 2, y + BAR_DY, BAR_W, BAR_H, ORANGE.rgb565());
    }
}

pub fn frame(s: &mut impl Surface, m: &Model, now: u32) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let mut n = Line::<8>::new();
    n.num(m.weight.into());
    wheel(s, "Pounds", n.as_str(), LEFT_X, TOP_Y, m.field == Field::Weight);
    let mut n = Line::<8>::new();
    n.num(m.reps.into());
    wheel(s, "Reps", n.as_str(), RIGHT_X, TOP_Y, m.field == Field::Reps);
    let mut n = Line::<8>::new();
    n.num(m.sets.into());
    wheel(s, "Sets", n.as_str(), LEFT_X, BOTTOM_Y, m.field == Field::Sets);
    let mut t = Line::<8>::new();
    clock(if m.resting() { m.left(now) } else { m.rest.into() }, &mut t);
    wheel(s, "Rest", t.as_str(), RIGHT_X, BOTTOM_Y, m.field == Field::Rest);

    let (fill, ink, label) = if m.resting() { (CHIP, WHITE, "Skip rest") } else { (ORANGE, BLACK, "Set done") };
    draw::rrect(s, BUTTON_X, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, fill, BLACK);
    font::centre(s, C, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, label, ink.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{REPS_MAX, REST_MAX, SETS_MAX, WEIGHT_MAX};
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(m: &Model, now: u32) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, m, now);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let lit = fb.at(x, y) != 0;
                assert!(!lit || geom::inside(x, y), "outside at {x},{y}");
                assert!(!lit || y > 32, "under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn every_state_stays_on_the_round_screen() {
        let mut m = Model::new();
        for field in [Field::Weight, Field::Reps, Field::Sets, Field::Rest] {
            m.pick(field);
            stays_on_screen(&m, 0);
        }
        m.pick(Field::Weight);
        m.turn(WEIGHT_MAX, 0);
        m.pick(Field::Reps);
        m.turn(REPS_MAX, 0);
        m.pick(Field::Sets);
        m.turn(SETS_MAX, 0);
        m.pick(Field::Rest);
        m.turn(REST_MAX, 0);
        stays_on_screen(&m, 0);
        m.press(0);
        stays_on_screen(&m, 1);
    }

    #[test]
    fn the_widest_values_stay_in_their_column() {
        assert!(big::width("995", SCALE) < 2 * (C - LEFT_X) - 16);
        assert!(big::width("10:00", SCALE) < 2 * (RIGHT_X - C) - 16);
    }

    #[test]
    fn taps_pick_where_the_values_are_drawn() {
        assert_eq!(hit(LEFT_X, TOP_Y + 40), Hit::Field(Field::Weight));
        assert_eq!(hit(RIGHT_X, TOP_Y + 40), Hit::Field(Field::Reps));
        assert_eq!(hit(LEFT_X, BOTTOM_Y + 40), Hit::Field(Field::Sets));
        assert_eq!(hit(RIGHT_X, BOTTOM_Y + 40), Hit::Field(Field::Rest));
        assert_eq!(hit(C, BUTTON_Y + BUTTON_H / 2), Hit::Button);
        assert_eq!(hit(60, BUTTON_HIT_Y), Hit::Button);
    }

    #[test]
    fn clocks() {
        let mut l = Line::new();
        clock(90, &mut l);
        assert_eq!(l.as_str(), "1:30");
        let mut l = Line::new();
        clock(600, &mut l);
        assert_eq!(l.as_str(), "10:00");
        let mut l = Line::new();
        clock(5, &mut l);
        assert_eq!(l.as_str(), "0:05");
    }
}
