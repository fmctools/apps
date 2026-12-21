//! The race on top, the goal time as hours, minutes and seconds, a line under the part the crown changes, and the
//! pace a mile and a kilometer under it. Stock colors on black.

use crate::line::Line;
use crate::pace::{Field, Plan, clock};
use cmf_wp2_ui::color::{BLACK, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

/// `stock::GREY`, `stock::ACCENT`.
const GREY: u16 = 0x8C92;
const ACCENT: u16 = 0xFA23;

const NAME_Y: i32 = 80;
const NAME_PITCH: i32 = 5;
const NAME_DOT: i32 = 4;
const NAME_MARK_Y: i32 = 132;

const TIME_Y: i32 = 164;
const TIME_PITCH: i32 = 6;
const TIME_DOT: i32 = 5;
/// The centres of the hours, minutes and seconds, and of the colons between them.
const HOURS_X: i32 = 137;
const MINUTES_X: i32 = C;
const SECONDS_X: i32 = 353;
const COLON_X: [i32; 2] = [173, 293];
const TIME_MARK_Y: i32 = 226;

const MARK_H: i32 = 6;

/// Taps above this line pick the race, below it up to `TIME_BOTTOM` a part of the time.
const NAME_BOTTOM: i32 = 148;
const TIME_BOTTOM: i32 = 256;

const PACE_LABEL_Y: i32 = 258;
const MILE_Y: i32 = 292;
const KM_Y: i32 = 340;
const PACE_PITCH: i32 = 4;
const PACE_DOT: i32 = 3;

pub fn hit(x: i32, y: i32) -> Option<Field> {
    if y < NAME_BOTTOM {
        Some(Field::Race)
    } else if y < TIME_BOTTOM {
        Some(if x < COLON_X[0] {
            Field::Hours
        } else if x < COLON_X[1] {
            Field::Minutes
        } else {
            Field::Seconds
        })
    } else {
        None
    }
}

/// The chosen part's centre and width, for the line under it.
fn mark(f: Field, name: &str) -> (i32, i32, i32) {
    let cell = 8 * TIME_PITCH;
    match f {
        Field::Race => (C, NAME_MARK_Y, text::chars(name) as i32 * 8 * NAME_PITCH),
        Field::Hours => (HOURS_X, TIME_MARK_Y, cell),
        Field::Minutes => (MINUTES_X, TIME_MARK_Y, 2 * cell),
        Field::Seconds => (SECONDS_X, TIME_MARK_Y, 2 * cell),
    }
}

/// "7:43 a mile": the figures in dots, the unit in the system font, centred together.
fn pace_line(s: &mut impl Surface, y: i32, seconds: u32, unit: &str) {
    let mut figures = Line::<12>::new();
    clock(seconds, &mut figures);
    let fw = text::chars(figures.as_str()) as i32 * 8 * PACE_PITCH;
    let w = fw + font::width(unit);
    let x = C - w / 2;
    text::dots(s, x, y, figures.as_str(), PACE_PITCH, PACE_DOT, WHITE.rgb565());
    font::draw(s, x + fw, y + 8 * PACE_PITCH - font::HEIGHT - 2, unit, GREY);
}

pub fn frame(s: &mut impl Surface, p: &Plan) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let white = WHITE.rgb565();
    text::dots_centre(s, C, NAME_Y, p.name(), NAME_PITCH, NAME_DOT, white);
    let g = u32::from(p.goal);
    let mut part = Line::<4>::new();
    part.num(g / 3600);
    text::dots_centre(s, HOURS_X, TIME_Y, part.as_str(), TIME_PITCH, TIME_DOT, white);
    let mut part = Line::<4>::new();
    part.two(g / 60 % 60);
    text::dots_centre(s, MINUTES_X, TIME_Y, part.as_str(), TIME_PITCH, TIME_DOT, white);
    let mut part = Line::<4>::new();
    part.two(g % 60);
    text::dots_centre(s, SECONDS_X, TIME_Y, part.as_str(), TIME_PITCH, TIME_DOT, white);
    for x in COLON_X {
        text::dots_centre(s, x, TIME_Y, ":", TIME_PITCH, TIME_DOT, GREY);
    }
    let (mx, my, mw) = mark(p.field, p.name());
    s.rect(mx - mw / 2, my, mw, MARK_H, ACCENT);
    font::centre(s, C, PACE_LABEL_Y, "Pace", GREY);
    pace_line(s, MILE_Y, p.per_mile(), " a mile");
    pace_line(s, KM_Y, p.per_km(), " a km");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(p: &Plan) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, p);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{p:?} outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{p:?} under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn every_race_and_field_stays_on_the_round_screen() {
        let mut p = Plan::new();
        for field in [Field::Race, Field::Hours, Field::Minutes, Field::Seconds] {
            p.field = field;
            for race in 0..crate::pace::RACES {
                p.race = race;
                for goal in [60, 1800, 35_999] {
                    p.goal = goal;
                    stays_on_screen(&p);
                }
            }
        }
    }

    #[test]
    fn taps_land_where_drawn() {
        assert_eq!(hit(C, NAME_Y + 20), Some(Field::Race));
        assert_eq!(hit(HOURS_X, TIME_Y + 24), Some(Field::Hours));
        assert_eq!(hit(MINUTES_X, TIME_Y + 24), Some(Field::Minutes));
        assert_eq!(hit(SECONDS_X, TIME_MARK_Y), Some(Field::Seconds));
        assert_eq!(hit(C, MILE_Y), None);
    }
}
