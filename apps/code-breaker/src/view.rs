//! The tries so far with their counts, the four digits of the next guess with the picked one underlined, and the Try
//! button; when the game is over, "Solved" or the code, and New.

use crate::line::Line;
use crate::model::{DIGITS, Hit, Model, exact, moved};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

const GUESS_X: i32 = 133;
const RIGHT_X: i32 = 243;
const MOVED_X: i32 = 333;
const HEAD_Y: i32 = 56;
const ROW_Y: i32 = 82;
const ROW_H: i32 = 23;

/// Centres of the four digits of the guess.
const WHEEL_X: [i32; DIGITS] = [113, 193, 273, 353];
const WHEEL_Y: i32 = 274;
const WHEEL_PITCH: i32 = 5;
const MARK_Y: i32 = 322;
const MARK_W: i32 = 44;
const END_Y: i32 = 282;

const BUTTON_X: i32 = C - 70;
const BUTTON_Y: i32 = 344;
const BUTTON_W: i32 = 140;
const BUTTON_H: i32 = 52;
/// Taps from here down are on the button.
const BUTTON_TOP: i32 = 336;

pub fn hit(x: i32, y: i32) -> Hit {
    if y >= BUTTON_TOP {
        Hit::Button
    } else {
        // the digit whose column the tap is in: halfway between two centres is the border
        Hit::Place(WHEEL_X.iter().take(DIGITS - 1).take_while(|&&cx| x >= cx + 40).count())
    }
}

fn code_text(code: &[u8; DIGITS], out: &mut Line<16>) {
    for &d in code {
        out.num(u32::from(d));
    }
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    font::centre(s, GUESS_X, HEAD_Y, "Guess", DIM.rgb565());
    font::centre(s, RIGHT_X, HEAD_Y, "Right", DIM.rgb565());
    font::centre(s, MOVED_X, HEAD_Y, "Moved", DIM.rgb565());
    for (i, past) in m.past.iter().take(m.tries).enumerate() {
        let y = ROW_Y + i as i32 * ROW_H;
        let mut g = Line::new();
        code_text(past, &mut g);
        font::centre(s, GUESS_X, y, g.as_str(), WHITE.rgb565());
        let mut n = Line::<16>::new();
        n.num(u32::from(exact(past, &m.code)));
        font::centre(s, RIGHT_X, y, n.as_str(), ORANGE.rgb565());
        let mut n = Line::<16>::new();
        n.num(u32::from(moved(past, &m.code)));
        font::centre(s, MOVED_X, y, n.as_str(), WHITE.rgb565());
    }
    if m.over() {
        if m.won {
            text::dots_centre(s, C, END_Y, "Solved", 4, 3, ORANGE.rgb565());
        } else {
            let mut t = Line::new();
            t.push("It was ");
            code_text(&m.code, &mut t);
            text::dots_centre(s, C, END_Y, t.as_str(), 4, 3, WHITE.rgb565());
        }
    } else {
        for (p, &cx) in WHEEL_X.iter().enumerate() {
            let mut d = Line::<16>::new();
            d.num(u32::from(m.guess[p]));
            text::dots_centre(s, cx, WHEEL_Y, d.as_str(), WHEEL_PITCH, WHEEL_PITCH - 1, WHITE.rgb565());
            if p == m.place {
                s.rect(cx - MARK_W / 2, MARK_Y, MARK_W, 6, ORANGE.rgb565());
            }
        }
    }
    draw::rrect(s, BUTTON_X, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, CHIP, BLACK);
    let label = if m.over() { "New" } else { "Try" };
    font::centre(s, C, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, label, WHITE.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Rng, TRIES};
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(m: &Model) {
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
    fn taps_pick_the_digit_drawn_there_or_the_button() {
        for (p, &cx) in WHEEL_X.iter().enumerate() {
            assert_eq!(hit(cx, WHEEL_Y + 20), Hit::Place(p));
            assert_eq!(hit(cx - 39, WHEEL_Y), Hit::Place(p));
            assert_eq!(hit(cx + 39, WHEEL_Y), Hit::Place(p));
        }
        assert_eq!(hit(0, 100), Hit::Place(0));
        assert_eq!(hit(465, 100), Hit::Place(3));
        assert_eq!(hit(C, BUTTON_Y + BUTTON_H / 2), Hit::Button);
        assert_eq!(hit(C, BUTTON_TOP), Hit::Button);
        assert_eq!(hit(C, MARK_Y), Hit::Place(2));
    }

    #[test]
    fn the_rows_end_above_the_guess() {
        assert!(ROW_Y + (TRIES as i32 - 1) * ROW_H + font::HEIGHT < WHEEL_Y);
        assert!(WHEEL_Y + 8 * WHEEL_PITCH < MARK_Y && MARK_Y + 6 < BUTTON_Y);
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        let mut rng = Rng::new(3);
        let mut m = Model::new(&mut rng);
        stays_on_screen(&m);
        m.code = [6, 6, 6, 6];
        for p in 0..DIGITS {
            m.place = p;
            stays_on_screen(&m);
        }
        for i in 0..TRIES {
            m.guess = [6, 5, (i / 5) as u8 + 1, (i % 5) as u8 + 1];
            m.tap(Hit::Button, &mut rng, 0);
            stays_on_screen(&m);
        }
        assert!(m.over() && !m.won);
        m.won = true;
        stays_on_screen(&m);
    }
}
