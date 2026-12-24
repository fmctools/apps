//! One hole per screen: its number, the par (tap to change), the strokes big, the running total against par, and Back
//! and Next. After the 18th hole a summary with the total and Back and New. Stock colors on black.

use crate::card::{Card, Tap};
use crate::line::Line;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
const GREY: u16 = 0x8C92;
const ACCENT: u16 = 0xFA23;
const ROW_BG: u16 = 0x2966;

const HOLE_Y: i32 = 70;
const PAR_Y: i32 = 106;
const PAR_W: i32 = 120;
const PAR_H: i32 = 46;
/// How far past the drawn par a tap still changes it.
const PAR_PAD: i32 = 10;
const STROKES_Y: i32 = 176;
const PITCH: i32 = 10;
const DOT: i32 = 8;
const TOTAL_Y: i32 = 276;

const SUM_TITLE_Y: i32 = 80;
const SUM_TOTAL_Y: i32 = 126;
const SUM_PITCH: i32 = 12;
const SUM_DOT: i32 = 10;
const SUM_VERSUS_Y: i32 = 248;

const BUTTON_Y: i32 = 336;
const BUTTON_W: i32 = 124;
const BUTTON_H: i32 = 56;
const BUTTON_X: [i32; 2] = [157, 309];

pub fn hit(c: &Card, x: i32, y: i32) -> Option<Tap> {
    let on_par = (x - C).abs() <= PAR_W / 2 + PAR_PAD && (PAR_Y - PAR_PAD..PAR_Y + PAR_H + PAR_PAD).contains(&y);
    if y >= BUTTON_Y - 10 {
        Some(if x < C { Tap::Back } else { Tap::Next })
    } else if !c.summary() && on_par {
        Some(Tap::Par)
    } else {
        None
    }
}

fn pill(s: &mut impl Surface, cx: i32, y: i32, w: i32, h: i32, label: &str, ink: u16) {
    draw::rrect(s, cx - w / 2, y, w, h, h / 2, Rgb::from565(ROW_BG), BLACK);
    font::centre(s, cx, y + (h - font::HEIGHT) / 2, label, ink);
}

fn total_line(c: &Card, out: &mut Line<24>) {
    if c.total() > 0 {
        let mut v = Line::<8>::new();
        c.versus_text(&mut v);
        out.push("Total ").num(c.total()).push(", ").push(v.as_str());
    }
}

pub fn frame(s: &mut impl Surface, c: &Card) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let white = WHITE.rgb565();
    if c.summary() {
        let (title, ink) = if c.asking { ("Clear this round?", white) } else { ("18 holes", GREY) };
        font::centre(s, C, SUM_TITLE_Y, title, ink);
        let mut total = Line::<4>::new();
        total.num(c.total());
        text::dots_centre(s, C, SUM_TOTAL_Y, total.as_str(), SUM_PITCH, SUM_DOT, white);
        if c.total() > 0 {
            let mut v = Line::<8>::new();
            c.versus_text(&mut v);
            font::centre(s, C, SUM_VERSUS_Y, v.as_str(), white);
        }
        if c.asking {
            pill(s, BUTTON_X[0], BUTTON_Y, BUTTON_W, BUTTON_H, "Clear", ACCENT);
            pill(s, BUTTON_X[1], BUTTON_Y, BUTTON_W, BUTTON_H, "Keep", white);
        } else {
            pill(s, BUTTON_X[0], BUTTON_Y, BUTTON_W, BUTTON_H, "Back", white);
            pill(s, BUTTON_X[1], BUTTON_Y, BUTTON_W, BUTTON_H, "New", white);
        }
        return;
    }
    let h = c.hole;
    let mut title = Line::<8>::new();
    title.push("Hole ").num(h as u32 + 1);
    font::centre(s, C, HOLE_Y, title.as_str(), white);
    let mut par = Line::<8>::new();
    par.push("Par ").num(u32::from(c.pars[h]));
    pill(s, C, PAR_Y, PAR_W, PAR_H, par.as_str(), GREY);
    let mut strokes = Line::<4>::new();
    if c.strokes[h] == 0 {
        strokes.push("-");
    } else {
        strokes.num(u32::from(c.strokes[h]));
    }
    text::dots_centre(s, C, STROKES_Y, strokes.as_str(), PITCH, DOT, white);
    let mut total = Line::<24>::new();
    total_line(c, &mut total);
    font::centre(s, C, TOTAL_Y, total.as_str(), white);
    pill(s, BUTTON_X[0], BUTTON_Y, BUTTON_W, BUTTON_H, "Back", if h > 0 { white } else { GREY });
    pill(s, BUTTON_X[1], BUTTON_Y, BUTTON_W, BUTTON_H, "Next", white);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{HOLES, MAX_STROKES};
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(c: &Card) {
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
        let mut c = Card::new();
        stays_on_screen(&c);
        c.strokes = [MAX_STROKES; HOLES];
        c.pars = [3; HOLES];
        for hole in [0, 9, HOLES - 1, HOLES] {
            c.hole = hole;
            stays_on_screen(&c);
        }
        c.asking = true;
        stays_on_screen(&c);
        assert!(font::width("Clear this round?") < 300);
        let mut total = Line::<24>::new();
        total_line(&c, &mut total);
        assert_eq!(total.as_str(), "Total 270, +216");
        assert!(font::width(total.as_str()) < 300);
    }

    #[test]
    fn taps_land_where_drawn() {
        let mut c = Card::new();
        assert_eq!(hit(&c, C, PAR_Y + PAR_H / 2), Some(Tap::Par));
        assert_eq!(hit(&c, C, STROKES_Y + 40), None);
        // only the par itself, not the row it sits in or the hole number above it
        assert_eq!(hit(&c, C + PAR_W / 2 + 20, PAR_Y + PAR_H / 2), None);
        assert_eq!(hit(&c, C, HOLE_Y), None);
        assert_eq!(hit(&c, C - PAR_W / 2, PAR_Y + PAR_H + 5), Some(Tap::Par));
        assert_eq!(hit(&c, BUTTON_X[0], BUTTON_Y + 20), Some(Tap::Back));
        assert_eq!(hit(&c, BUTTON_X[1], BUTTON_Y + 20), Some(Tap::Next));
        c.hole = HOLES;
        assert_eq!(hit(&c, C, PAR_Y), None);
        assert_eq!(hit(&c, BUTTON_X[1], BUTTON_Y + 20), Some(Tap::Next));
    }
}
