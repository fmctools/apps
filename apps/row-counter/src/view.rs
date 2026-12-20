//! The row big, the repeat and its row under it, Repeat and Reset at the bottom; and the repeat's length on a screen
//! of its own with Done. Stock colors on black.

use crate::count::{Count, Tap};
use crate::line::Line;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
const GREY: u16 = 0x8C92;
const ACCENT: u16 = 0xFA23;
const ROW_BG: u16 = 0x2966;

const LABEL_Y: i32 = 78;
const ROWS_Y: i32 = 114;
const ROWS_PITCH: i32 = 11;
const ROWS_DOT: i32 = 9;
const PLACE_Y: i32 = 250;

const LENGTH_LABEL_Y: i32 = 84;
const LENGTH_Y: i32 = 124;
const LENGTH_PITCH: i32 = 12;
const LENGTH_DOT: i32 = 10;

const BUTTON_Y: i32 = 336;
const BUTTON_W: i32 = 150;
const BUTTON_H: i32 = 56;
const BUTTON_X: [i32; 2] = [149, 317];
const DONE_W: i32 = 180;
/// How far past a drawn button a tap still counts as on it.
const BUTTON_PAD: i32 = 6;
/// The row target ends this far above the buttons: a tap in between does nothing.
const ROW_GAP: i32 = 20;

/// Whether `x, y` is on the button centred on `cx` and `w` wide.
fn on(cx: i32, w: i32, x: i32, y: i32) -> bool {
    (x - cx).abs() <= w / 2 + BUTTON_PAD && (BUTTON_Y - BUTTON_PAD..BUTTON_Y + BUTTON_H + BUTTON_PAD).contains(&y)
}

/// Everything above the buttons is the row target; the buttons count only where they are drawn.
pub fn hit(c: &Count, x: i32, y: i32) -> Option<Tap> {
    if y < BUTTON_Y - ROW_GAP {
        Some(Tap::Row)
    } else if c.setting {
        on(C, DONE_W, x, y).then_some(Tap::Done)
    } else if on(BUTTON_X[0], BUTTON_W, x, y) {
        Some(Tap::Repeat)
    } else if on(BUTTON_X[1], BUTTON_W, x, y) {
        Some(Tap::Reset)
    } else {
        None
    }
}

fn pill(s: &mut impl Surface, cx: i32, w: i32, label: &str, fill: u16) {
    draw::rrect(s, cx - w / 2, BUTTON_Y, w, BUTTON_H, BUTTON_H / 2, Rgb::from565(fill), BLACK);
    font::centre(s, cx, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, label, WHITE.rgb565());
}

pub fn frame(s: &mut impl Surface, c: &Count) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let white = WHITE.rgb565();
    if c.setting {
        font::centre(s, C, LENGTH_LABEL_Y, "Rows in a repeat", GREY);
        let mut n = Line::<4>::new();
        n.num(u32::from(c.length));
        text::dots_centre(s, C, LENGTH_Y, n.as_str(), LENGTH_PITCH, LENGTH_DOT, white);
        pill(s, C, DONE_W, "Done", ACCENT);
        return;
    }
    font::centre(s, C, LABEL_Y, "Row", GREY);
    let mut n = Line::<6>::new();
    n.num(u32::from(c.rows));
    text::dots_centre(s, C, ROWS_Y, n.as_str(), ROWS_PITCH, ROWS_DOT, white);
    if let Some((repeat, row)) = c.place() {
        let mut place = Line::<32>::new();
        place.push("Repeat ").num(repeat).push(", row ").num(row).push(" of ").num(u32::from(c.length));
        font::centre(s, C, PLACE_Y, place.as_str(), white);
    }
    pill(s, BUTTON_X[0], BUTTON_W, "Repeat", ROW_BG);
    if c.asked.is_some() {
        pill(s, BUTTON_X[1], BUTTON_W, "Sure?", ACCENT);
    } else {
        pill(s, BUTTON_X[1], BUTTON_W, "Reset", ROW_BG);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::count::MAX_ROWS;
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(c: &Count) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, c);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{c:?} outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{c:?} under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        let mut c = Count::new();
        stays_on_screen(&c);
        c.rows = MAX_ROWS as u16;
        c.length = 99;
        stays_on_screen(&c);
        c.asked = Some(0);
        stays_on_screen(&c);
        c.setting = true;
        stays_on_screen(&c);
        c.length = 2;
        stays_on_screen(&c);
    }

    #[test]
    fn taps_land_where_drawn() {
        let mut c = Count::new();
        assert_eq!(hit(&c, C, ROWS_Y + 40), Some(Tap::Row));
        assert_eq!(hit(&c, C, PLACE_Y + 40), Some(Tap::Row));
        assert_eq!(hit(&c, BUTTON_X[0], BUTTON_Y + 20), Some(Tap::Repeat));
        assert_eq!(hit(&c, BUTTON_X[1], BUTTON_Y + 20), Some(Tap::Reset));
        // the band over the buttons, the gap between them and the rim beside them are no target at all
        assert_eq!(hit(&c, BUTTON_X[1], BUTTON_Y - 10), None);
        assert_eq!(hit(&c, C, BUTTON_Y + 20), None);
        assert_eq!(hit(&c, 50, BUTTON_Y + 20), None);
        // no point is on two targets: Repeat and Reset are apart, and both clear of the row target
        assert!(BUTTON_X[0] + BUTTON_W / 2 + BUTTON_PAD < BUTTON_X[1] - BUTTON_W / 2 - BUTTON_PAD);
        assert!(BUTTON_Y - ROW_GAP < BUTTON_Y - BUTTON_PAD);
        c.setting = true;
        assert_eq!(hit(&c, C, BUTTON_Y + 20), Some(Tap::Done));
        assert_eq!(hit(&c, C + DONE_W / 2 + 30, BUTTON_Y + 20), None);
        assert_eq!(hit(&c, C, LENGTH_Y), Some(Tap::Row));
    }
}
