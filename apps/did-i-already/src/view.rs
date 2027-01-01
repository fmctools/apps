//! One thing per screen: its name, a big Yes or No, when, and where in the list.

use crate::clock::{Date, Line, short_date};
use crate::model::Model;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);

const NAME_Y: i32 = 82;
const NAME_W: i32 = 330;
const ANSWER_Y: i32 = 158;
const PITCH: i32 = 13;
const DOT: i32 = 11;
const WHEN_Y: i32 = 284;
const UNDO_Y: i32 = 330;
const COUNT_Y: i32 = 392;
/// Shown while the watch has no clock time, so a tap marks nothing.
pub const NO_TIME: &str = "Watch time not set";

pub fn frame(s: &mut impl Surface, m: &Model, today: Date) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let i = m.at;
    let mut lines = [""; 2];
    let n = font::wrap(m.items.get(i), NAME_W, &mut lines);
    let top = if n == 1 { NAME_Y + font::HEIGHT / 2 } else { NAME_Y };
    for (k, line) in lines[..n].iter().enumerate() {
        let y = top + k as i32 * (font::HEIGHT + 6);
        if font::width(line) > NAME_W {
            font::fitted(s, C - NAME_W / 2, y, line, NAME_W, WHITE.rgb565());
        } else {
            font::centre(s, C, y, line, WHITE.rgb565());
        }
    }
    let mark = m.marks[i];
    if m.done_today(i, today) {
        text::dots_centre(s, C, ANSWER_Y, "Yes", PITCH, DOT, ORANGE.rgb565());
        let when = cmf_wp2_app::time_of_day::of_day(m.hours, i32::from(mark.minute));
        font::centre(s, C, WHEN_Y, when.as_str(), WHITE.rgb565());
    } else {
        text::dots_centre(s, C, ANSWER_Y, "No", PITCH, DOT, WHITE.rgb565());
        if !mark.date.is_none() {
            let mut when = Line::<32>::new();
            when.push("Last ");
            short_date(mark.date, &mut when);
            when.push(", ");
            when.push(cmf_wp2_app::time_of_day::of_day(m.hours, i32::from(mark.minute)).as_str());
            font::centre(s, C, WHEN_Y, when.as_str(), DIM.rgb565());
        }
    }
    if today.is_none() {
        // the watch has no clock time: a tap can't be marked
        font::centre(s, C, UNDO_Y, NO_TIME, ORANGE.rgb565());
    } else if m.asking {
        font::centre(s, C, UNDO_Y, "Undo?", ORANGE.rgb565());
    }
    let mut count = Line::<32>::new();
    count.num(i as u32 + 1).push(" of ").num(m.items.len() as u32);
    font::centre(s, C, COUNT_Y, count.as_str(), DIM.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone::{ITEM_MAX, Items};
    use cmf_wp2_ui::{Fb, geom};

    const DAY: Date = Date { year: 2026, month: 12, day: 18 };

    fn stays_on_screen(m: &Model, today: Date) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, m, today);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn every_state_stays_on_the_round_screen() {
        let mut m = Model::new();
        stays_on_screen(&m, DAY);
        m.tap(DAY, 23 * 60 + 59);
        stays_on_screen(&m, DAY);
        m.tap(DAY, 0);
        stays_on_screen(&m, DAY);
        stays_on_screen(&m, Date { year: 2026, month: 12, day: 28 });
        let long = "W".repeat(ITEM_MAX);
        let words = "Watered the plants on the porch";
        m.set_items(Items::of(&[long.as_str(), words]));
        stays_on_screen(&m, DAY);
        m.turn(1);
        stays_on_screen(&m, DAY);
        stays_on_screen(&m, Date::NONE);
        m.hours = cmf_wp2_app::HourFormat::TwentyFour;
        m.turn(-1);
        stays_on_screen(&m, DAY);
        stays_on_screen(&m, Date { year: 2026, month: 12, day: 28 });
    }

    #[test]
    fn no_clock_time_says_so() {
        let row = |today: Date| {
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut fb = Fb::new(&mut px);
            frame(&mut fb, &Model::new(), today);
            (UNDO_Y..UNDO_Y + font::HEIGHT).flat_map(|y| (0..SIZE).map(move |x| (x, y))).filter(|&(x, y)| fb.at(x, y) != 0).count()
        };
        assert_eq!(row(DAY), 0);
        assert!(row(Date::NONE) > 0);
        assert!(font::width(NO_TIME) < 300);
    }
}
