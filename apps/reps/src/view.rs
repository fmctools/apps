//! The three screens and what a tap on them hits.
//!
//! A ring of beads, one per rep of the target, runs round the edge while counting and between sets: it fills as
//! the reps come, so how far along the set is reads from across the room without the numbers.

use crate::count::EXERCISES;
use crate::model::{Field, Model, Screen};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, geom, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(150, 148, 150);
const TRACK: Rgb = Rgb(64, 64, 64);
const BUTTON: Rgb = Rgb(52, 52, 52);

const BEAD_R: i32 = 210;
const BUTTON_H: i32 = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Exercise,
    Target,
    Start,
    End,
    Next,
    Change,
}

// (y of the top, width) of each screen's buttons
const START: (i32, i32) = (318, 184);
const END: (i32, i32) = (336, 168);
const NEXT: (i32, i32) = (292, 200);
const CHANGE: (i32, i32) = (360, 156);

fn on(button: (i32, i32), x: i32, y: i32) -> bool {
    // a little more than the drawn button: a sweaty finger mid-set
    (x - C).abs() <= button.1 / 2 + 12 && (button.0 - 8..button.0 + BUTTON_H + 8).contains(&y)
}

pub fn hit(m: &Model, x: i32, y: i32) -> Option<Hit> {
    match m.screen {
        Screen::Pick if on(START, x, y) => Some(Hit::Start),
        Screen::Pick if y < 140 => Some(Hit::Exercise),
        Screen::Pick if y < 300 => Some(Hit::Target),
        Screen::Count if on(END, x, y) => Some(Hit::End),
        Screen::Rest if on(NEXT, x, y) => Some(Hit::Next),
        Screen::Rest if on(CHANGE, x, y) => Some(Hit::Change),
        _ => None,
    }
}

/// `missing`: the loader gave no accelerometer; the count screen says so instead of counting.
pub fn frame(s: &mut impl Surface, m: &Model, missing: bool) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    match m.screen {
        Screen::Pick => pick(s, m),
        Screen::Count if missing => {
            font::centre(s, C, 190, "No motion sensor", WHITE.rgb565());
            font::centre(s, C, 222, "Update the App Loader", DIM.rgb565());
            button(s, END, "Back", BUTTON, WHITE);
        }
        Screen::Count => {
            beads(s, m.reps, m.target());
            font::centre(s, C, 88, EXERCISES[m.ex].name, WHITE.rgb565());
            let mut n = [0u8; 11];
            text::dots_centre(s, C, 140, text::int(m.reps.into(), &mut n), 13, 11, ORANGE.rgb565());
            let mut line = Line::default();
            line.s("of ").n(m.target().into());
            font::centre(s, C, 258, line.as_str(), DIM.rgb565());
            let mut line = Line::default();
            line.s("Set ").n(u32::from(m.sets) + 1);
            font::centre(s, C, 290, line.as_str(), WHITE.rgb565());
            if m.end_armed.is_some() {
                button(s, END, "Sure?", ORANGE, BLACK);
            } else {
                button(s, END, "End set", BUTTON, WHITE);
            }
        }
        Screen::Rest => {
            beads(s, m.reps, m.target());
            let mut line = Line::default();
            line.s("Set ").n(m.sets.into()).s(" done");
            font::centre(s, C, 88, if m.reps > 0 { line.as_str() } else { "No reps" }, WHITE.rgb565());
            let mut n = [0u8; 11];
            text::dots_centre(s, C, 140, text::int(m.reps.into(), &mut n), 13, 11, WHITE.rgb565());
            font::centre(s, C, 258, if m.reps == 1 { "rep" } else { "reps" }, DIM.rgb565());
            button(s, NEXT, "Next set", ORANGE, BLACK);
            button(s, CHANGE, "Change", BUTTON, WHITE);
        }
    }
}

fn pick(s: &mut impl Surface, m: &Model) {
    let focus = |f: Field| if m.field == f { ORANGE } else { WHITE };
    font::centre(s, C, 52, "Exercise", DIM.rgb565());
    let name = EXERCISES[m.ex].name;
    font::centre(s, C, 80, name, focus(Field::Exercise).rgb565());
    let mut n = [0u8; 11];
    let target = text::int(m.target().into(), &mut n);
    text::dots_centre(s, C, 144, target, 11, 9, focus(Field::Target).rgb565());
    font::centre(s, C, 250, "reps per set", DIM.rgb565());
    // the field the crown turns, underlined as well as coloured
    let (y, w) = match m.field {
        Field::Exercise => (108, font::width(name)),
        Field::Target => (238, text::chars(target) as i32 * 88 - 22),
    };
    s.rect(C - w / 2, y, w, 3, ORANGE.rgb565());
    button(s, START, "Start", ORANGE, BLACK);
    if m.sets > 0 {
        let mut line = Line::default();
        line.n(m.sets.into()).s(if m.sets == 1 { " set done" } else { " sets done" });
        font::centre(s, C, 398, line.as_str(), DIM.rgb565());
    }
}

fn button(s: &mut impl Surface, (y, w): (i32, i32), label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - w / 2, y, w, BUTTON_H, BUTTON_H / 2, fill, BLACK);
    font::centre(s, C, y + (BUTTON_H - font::HEIGHT) / 2, label, ink.rgb565());
}

// one bead per rep of the target, clockwise from just right of the status bar round to just left of it; done
// ones orange
fn beads(s: &mut impl Surface, done: u8, target: u8) {
    const GAP: i32 = 3000; // each side of the top, in 1/65536 turns: clears the status bar
    let n = i32::from(target.max(1));
    let r = (BEAD_R * 3 / n).clamp(3, 9);
    let sweep = 65536 - 2 * GAP;
    for i in 0..n {
        let a = (49152 + GAP + if n > 1 { i * sweep / (n - 1) } else { 0 }) as u16;
        let (x, y) = geom::polar(BEAD_R, a);
        let c = if i < i32::from(done) { ORANGE } else { TRACK };
        draw::disc(s, x, y, r, c, BLACK);
    }
}

/// A short line of text without a heap.
#[derive(Default)]
struct Line {
    buf: [u8; 24],
    len: usize,
}

impl Line {
    fn s(&mut self, s: &str) -> &mut Self {
        for &b in s.as_bytes() {
            if self.len < self.buf.len() {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        self
    }

    fn n(&mut self, v: u32) -> &mut Self {
        let mut d = [0u8; 11];
        self.s(text::int(v as i32, &mut d))
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MAX_TARGET;
    use cmf_wp2_ui::Fb;

    fn screens() -> Vec<(Model, bool)> {
        let mut out = Vec::new();
        for ex in 0..EXERCISES.len() {
            for target in [1, 12, MAX_TARGET] {
                for (screen, reps, sets) in [(Screen::Pick, 0, 0), (Screen::Pick, 0, 4), (Screen::Count, 0, 0), (Screen::Count, target, 9), (Screen::Rest, target / 2, 120), (Screen::Rest, 0, 0)] {
                    for field in [Field::Exercise, Field::Target] {
                        let mut m = Model::new(&[], None);
                        (m.ex, m.screen, m.reps, m.sets, m.field) = (ex, screen, reps, sets, field);
                        m.targets[ex] = target;
                        out.push((m, false));
                    }
                }
            }
        }
        let mut m = Model::new(&[], None);
        m.screen = Screen::Count;
        out.push((m, true));
        let mut m = Model::new(&[], None);
        m.screen = Screen::Count;
        m.end_armed = Some(0);
        out.push((m, false));
        out
    }

    #[test]
    fn every_screen_stays_on_the_round_screen_and_clear_of_the_status_bar() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        for (m, missing) in screens() {
            let mut fb = Fb::new(&mut px);
            frame(&mut fb, &m, missing);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let lit = fb.at(x, y) != 0;
                    assert!(!lit || geom::inside(x, y), "{:?} target {} at {x},{y}", m.screen, m.target());
                    // the loader's status bar: about 72 px wide, centred, from y = 4
                    let bar = (x - C).abs() < 48 && y < 34;
                    assert!(!lit || !bar, "{:?}: under the status bar at {x},{y}", m.screen);
                }
            }
        }
    }

    #[test]
    fn buttons_are_hit_where_they_are_drawn() {
        let mut m = Model::new(&[], None);
        assert_eq!(hit(&m, C, START.0 + 30), Some(Hit::Start));
        assert_eq!(hit(&m, C, 90), Some(Hit::Exercise));
        assert_eq!(hit(&m, C, 200), Some(Hit::Target));
        m.screen = Screen::Count;
        assert_eq!(hit(&m, C, END.0 + 30), Some(Hit::End));
        assert_eq!(hit(&m, C, 200), None, "a tap on the count does nothing mid-set");
        m.screen = Screen::Rest;
        assert_eq!(hit(&m, C, NEXT.0 + 30), Some(Hit::Next));
        assert_eq!(hit(&m, C, CHANGE.0 + 30), Some(Hit::Change));
    }

    #[test]
    fn lines() {
        let mut l = Line::default();
        l.s("Set ").n(120).s(" done");
        assert_eq!(l.as_str(), "Set 120 done");
    }

    #[test]
    fn a_first_end_tap_shows_sure() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        let mut m = Model::new(&[], None);
        m.screen = Screen::Count;
        frame(&mut fb, &m, false);
        assert_eq!(fb.at(C - END.1 / 2 + 20, END.0 + BUTTON_H / 2), BUTTON.rgb565());
        m.end_armed = Some(0);
        frame(&mut fb, &m, false);
        assert_eq!(fb.at(C - END.1 / 2 + 20, END.0 + BUTTON_H / 2), ORANGE.rgb565());
    }
}
