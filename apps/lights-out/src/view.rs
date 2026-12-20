//! The board of lights with the moves above it and New under it, or "All out" with the moves it took. While New
//! asks, the question covers the middle of the board and the button under it reads Keep playing.

use crate::line::Line;
use crate::model::{Hit, Model, SIDE};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

const CELL: i32 = 48;
const PITCH: i32 = 54;
const LEFT: i32 = C - (SIDE as i32 * PITCH - (PITCH - CELL)) / 2;
const TOP: i32 = 110;
const MOVES_Y: i32 = 74;

/// "New game" on the All out screen.
const END_BUTTON_Y: i32 = 330;
const END_BUTTON_W: i32 = 200;
const END_BUTTON_H: i32 = 56;

/// New, or Keep playing, under the board; taps from `BUTTON_TOP` down are on it.
const BUTTON_Y: i32 = 384;
const BUTTON_W: i32 = 180;
const BUTTON_H: i32 = 44;
const BUTTON_TOP: i32 = TOP + SIDE as i32 * PITCH;

/// The question over the board: it covers the middle three lines whole.
const BOX_Y: i32 = TOP + PITCH - (PITCH - CELL) / 2;
const BOX_H: i32 = 3 * PITCH;
const START_Y: i32 = BOX_Y + 80;
const START_W: i32 = 200;
const START_H: i32 = 52;

/// "1 move", "12 moves".
pub fn moves_text(moves: u32, out: &mut Line<16>) {
    out.num(moves).push(if moves == 1 { " move" } else { " moves" });
}

/// The light under a tap at (x, y): the cell and half the gap around it.
pub fn cell(x: i32, y: i32) -> Option<(u32, u32)> {
    let half_gap = (PITCH - CELL) / 2;
    let column = (x - LEFT + half_gap).div_euclid(PITCH);
    let line = (y - TOP + half_gap).div_euclid(PITCH);
    let side = SIDE as i32;
    ((0..side).contains(&column) && (0..side).contains(&line)).then_some((column as u32, line as u32))
}

/// What a tap at (x, y) lands on.
pub fn hit(x: i32, y: i32, m: &Model) -> Hit {
    if m.asking && (x - C).abs() <= START_W / 2 && (START_Y - 8..START_Y + START_H + 8).contains(&y) {
        Hit::StartOver
    } else if y >= BUTTON_TOP {
        Hit::Button
    } else {
        cell(x, y).map_or(Hit::Nothing, |(column, line)| Hit::Light(column, line))
    }
}

fn pill(s: &mut impl Surface, y: i32, w: i32, h: i32, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - w / 2, y, w, h, h / 2, fill, BLACK);
    font::centre(s, C, y + (h - font::HEIGHT) / 2, label, ink.rgb565());
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let mut moves = Line::new();
    moves_text(m.moves, &mut moves);
    if m.all_out() {
        text::dots_centre(s, C, 140, "All out", 6, 5, ORANGE.rgb565());
        text::dots_centre(s, C, 236, moves.as_str(), 4, 3, WHITE.rgb565());
        pill(s, END_BUTTON_Y, END_BUTTON_W, END_BUTTON_H, "New game", CHIP, WHITE);
        return;
    }
    font::centre(s, C, MOVES_Y, moves.as_str(), DIM.rgb565());
    for line in 0..SIDE {
        for column in 0..SIDE {
            let x = LEFT + column as i32 * PITCH;
            let y = TOP + line as i32 * PITCH;
            draw::rrect(s, x, y, CELL, CELL, 8, if m.is_on(column, line) { ORANGE } else { CHIP }, BLACK);
        }
    }
    if m.asking {
        s.rect(0, BOX_Y, SIZE, BOX_H, BLACK.rgb565());
        font::centre(s, C, BOX_Y + 26, "New board?", WHITE.rgb565());
        pill(s, START_Y, START_W, START_H, "Start over", ORANGE, BLACK);
        pill(s, BUTTON_Y, BUTTON_W, BUTTON_H, "Keep playing", CHIP, WHITE);
    } else {
        pill(s, BUTTON_Y, BUTTON_W, BUTTON_H, "New", CHIP, WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rng;
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(m: &Model) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, m);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{m:?} outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{m:?} under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn moves_texts() {
        let t = |n| {
            let mut l = Line::new();
            moves_text(n, &mut l);
            l.as_str().to_string()
        };
        assert_eq!(t(0), "0 moves");
        assert_eq!(t(1), "1 move");
        assert_eq!(t(23), "23 moves");
    }

    #[test]
    fn lights_are_hit_where_they_are_drawn() {
        for line in 0..SIDE {
            for column in 0..SIDE {
                let x = LEFT + column as i32 * PITCH;
                let y = TOP + line as i32 * PITCH;
                assert_eq!(cell(x, y), Some((column, line)));
                assert_eq!(cell(x + CELL - 1, y + CELL - 1), Some((column, line)));
            }
        }
        assert_eq!(cell(LEFT - 4, TOP + 10), None);
        assert_eq!(cell(LEFT + 10, TOP - 4), None);
        assert_eq!(cell(LEFT + SIDE as i32 * PITCH, TOP), None);
        assert_eq!(cell(C, TOP + SIDE as i32 * PITCH), None);
    }

    #[test]
    fn new_and_its_question_are_hit_where_they_are_drawn() {
        let mut m = Model::new();
        m.deal(&mut Rng::new(4));
        let button = (C, BUTTON_Y + BUTTON_H / 2);
        assert_eq!(hit(button.0, button.1, &m), Hit::Button);
        assert_eq!(hit(C, BUTTON_TOP, &m), Hit::Button);
        assert_eq!(hit(C, BUTTON_TOP - 4, &m), Hit::Light(2, 4));
        assert_eq!(hit(C, START_Y + 10, &m), Hit::Light(2, 2));
        m.asking = true;
        // a second tap on New lands on Keep playing, nowhere near Start over
        assert_eq!(hit(button.0, button.1, &m), Hit::Button);
        assert_eq!(hit(C, START_Y + START_H / 2, &m), Hit::StartOver);
        assert_eq!(hit(C - START_W / 2, START_Y, &m), Hit::StartOver);
        assert!(START_Y + START_H + 8 < BUTTON_TOP);
        assert_eq!(hit(C, BOX_Y + 26, &m), Hit::Light(2, 1));
        // the box covers the three middle lines and the board's own lines above and below stay in view
        assert!(BOX_Y >= TOP + CELL && BOX_Y + BOX_H <= TOP + 4 * PITCH);
        assert!(START_Y + START_H <= BOX_Y + BOX_H);
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        let mut m = Model::new();
        m.moves = 1_000_000;
        stays_on_screen(&m);
        m.lights = (1 << 25) - 1;
        stays_on_screen(&m);
        m.deal(&mut Rng::new(3));
        stays_on_screen(&m);
        m.asking = true;
        stays_on_screen(&m);
        m.lights = (1 << 25) - 1;
        stays_on_screen(&m);
    }
}
