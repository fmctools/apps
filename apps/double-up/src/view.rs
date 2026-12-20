//! The board with the score at its left and the best score at its right, the New game button under it. Over the board: "No moves" when
//! nothing can move, and the question with Start over when New game was tapped; the button under the board then
//! reads Keep playing, so a second tap on New game starts nothing.

use crate::line::Line;
use crate::model::{Dir, Hit, Model, value};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);
const TRACK: Rgb = Rgb(34, 34, 34);

const CELL: i32 = 66;
const PITCH: i32 = 72;
const LEFT: i32 = C - (4 * PITCH - (PITCH - CELL)) / 2;
const TOP: i32 = 66;
/// The centre of the board: taps are read as a direction from here.
const MID_Y: i32 = TOP + (4 * PITCH - (PITCH - CELL)) / 2;
/// The score and the best score sit in the margins left and right of the board.
const SIDE_LABEL_Y: i32 = MID_Y - 30;
const SIDE_VALUE_Y: i32 = MID_Y - 2;
const SIDE_X: i32 = LEFT / 2;

const BUTTON_W: i32 = 180;
const BUTTON_H: i32 = 46;
const BUTTON_Y: i32 = 364;
/// Taps from here down are on the button.
const BUTTON_TOP: i32 = 356;

/// The box drawn over the board for "No moves" and the question: it covers the middle two rows whole.
const BOX_X: i32 = LEFT - 9;
const BOX_W: i32 = 4 * PITCH + 12;
const BOX_Y: i32 = TOP + PITCH - (PITCH - CELL) / 2;
const BOX_H: i32 = 2 * PITCH;
const START_Y: i32 = BOX_Y + 66;
const START_W: i32 = 200;
const START_H: i32 = 50;

pub fn hit(x: i32, y: i32, m: &Model) -> Hit {
    if m.asking && (x - C).abs() <= START_W / 2 && (START_Y - 8..START_Y + START_H + 8).contains(&y) {
        return Hit::StartOver;
    }
    if y >= BUTTON_TOP {
        return Hit::Button;
    }
    let (across, down) = (x - C, y - MID_Y);
    Hit::Toward(if across.abs() > down.abs() {
        if across < 0 { Dir::Left } else { Dir::Right }
    } else if down < 0 {
        Dir::Up
    } else {
        Dir::Down
    })
}

/// The colour of a tile, by its value.
fn colour(exp: u8) -> Rgb {
    match exp {
        0 | 1 => Rgb(70, 66, 60),
        2 => Rgb(98, 84, 62),
        3 => Rgb(150, 92, 40),
        4 => Rgb(186, 96, 32),
        5 => Rgb(206, 80, 40),
        6 => Rgb(216, 56, 40),
        7 => Rgb(40, 110, 130),
        8 => Rgb(40, 92, 170),
        9 => Rgb(92, 72, 180),
        10 => Rgb(146, 60, 160),
        _ => Rgb(30, 130, 70),
    }
}

fn tile(s: &mut impl Surface, x: i32, y: i32, exp: u8) {
    if exp == 0 {
        draw::rrect(s, x, y, CELL, CELL, 8, TRACK, BLACK);
        return;
    }
    draw::rrect(s, x, y, CELL, CELL, 8, colour(exp), BLACK);
    let mut n = Line::<8>::new();
    n.num(value(exp));
    if n.as_str().len() <= 2 {
        text::dots_centre(s, x + CELL / 2, y + (CELL - 24) / 2, n.as_str(), 3, 2, WHITE.rgb565());
    } else {
        font::centre(s, x + CELL / 2, y + (CELL - font::HEIGHT) / 2, n.as_str(), WHITE.rgb565());
    }
}

fn pill(s: &mut impl Surface, y: i32, w: i32, h: i32, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - w / 2, y, w, h, h / 2, fill, BLACK);
    font::centre(s, C, y + (h - font::HEIGHT) / 2, label, ink.rgb565());
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let mut score = Line::<12>::new();
    score.num(m.score);
    font::centre(s, SIDE_X, SIDE_LABEL_Y, "Score", DIM.rgb565());
    font::centre(s, SIDE_X, SIDE_VALUE_Y, score.as_str(), WHITE.rgb565());
    let mut best = Line::<12>::new();
    best.num(m.best());
    font::centre(s, SIZE - SIDE_X, SIDE_LABEL_Y, "Best", DIM.rgb565());
    font::centre(s, SIZE - SIDE_X, SIDE_VALUE_Y, best.as_str(), WHITE.rgb565());
    for (i, &exp) in m.board.iter().enumerate() {
        tile(s, LEFT + (i % 4) as i32 * PITCH, TOP + (i / 4) as i32 * PITCH, exp);
    }
    if m.stuck() {
        s.rect(BOX_X, BOX_Y, BOX_W, BOX_H, BLACK.rgb565());
        text::dots_centre(s, C, BOX_Y + 30, "No moves", 4, 3, ORANGE.rgb565());
        font::centre(s, C, BOX_Y + 90, "New game", WHITE.rgb565());
    } else if m.asking {
        s.rect(BOX_X, BOX_Y, BOX_W, BOX_H, BLACK.rgb565());
        font::centre(s, C, BOX_Y + 24, "New game?", WHITE.rgb565());
        pill(s, START_Y, START_W, START_H, "Start over", ORANGE, BLACK);
    }
    if !m.stuck() {
        if m.asking {
            pill(s, BUTTON_Y, BUTTON_W, BUTTON_H, "Keep playing", CHIP, WHITE);
        } else {
            pill(s, BUTTON_Y, BUTTON_W, BUTTON_H, "New game", CHIP, WHITE);
        }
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
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn taps_go_toward_the_side_they_are_on() {
        let mut m = Model::new(&mut Rng::new(2));
        assert_eq!(hit(60, MID_Y, &m), Hit::Toward(Dir::Left));
        assert_eq!(hit(400, MID_Y + 20, &m), Hit::Toward(Dir::Right));
        assert_eq!(hit(C + 10, 80, &m), Hit::Toward(Dir::Up));
        assert_eq!(hit(C - 10, 340, &m), Hit::Toward(Dir::Down));
        assert_eq!(hit(C, BUTTON_Y + BUTTON_H / 2, &m), Hit::Button);
        assert_eq!(hit(C, BUTTON_TOP, &m), Hit::Button);
        assert_eq!(hit(C, START_Y + START_H / 2, &m), Hit::Toward(Dir::Down));
        assert!(TOP + 4 * PITCH - (PITCH - CELL) <= BUTTON_TOP);
        // while it asks, Start over is in the box and the button stays the button
        m.asking = true;
        assert_eq!(hit(C, START_Y + START_H / 2, &m), Hit::StartOver);
        assert_eq!(hit(C - START_W / 2, START_Y, &m), Hit::StartOver);
        assert_eq!(hit(C, BUTTON_Y + BUTTON_H / 2, &m), Hit::Button);
        assert_eq!(hit(C, BUTTON_TOP, &m), Hit::Button);
        assert!(START_Y + START_H + 8 < BUTTON_TOP && START_Y + START_H <= BOX_Y + BOX_H);
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        let mut rng = Rng::new(2);
        let mut m = Model::new(&mut rng);
        stays_on_screen(&m);
        m.board = core::array::from_fn(|i| (i % 17 + 1) as u8);
        m.score = 999_999;
        m.best = 999_999;
        stays_on_screen(&m);
        m.board = [1, 2, 1, 2, 2, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 1];
        assert!(m.stuck());
        stays_on_screen(&m);
        m.board[0] = 0;
        m.asking = true;
        stays_on_screen(&m);
    }

    #[test]
    fn the_box_covers_whole_rows() {
        let (row1, row3) = (TOP + PITCH, TOP + 3 * PITCH);
        assert!(BOX_Y <= row1 && BOX_Y > row1 - PITCH + CELL);
        assert!(BOX_Y + BOX_H >= row3 - (PITCH - CELL) && BOX_Y + BOX_H <= row3);
    }

    #[test]
    fn the_widest_tile_and_score_fit() {
        assert!(font::width("131072") <= CELL);
        assert!(font::width("65536") <= CELL - 4);
        // a score of six digits stays in the margin, clear of the board and the edge
        let (x0, _) = geom::chord(SIDE_LABEL_Y, SIDE_VALUE_Y + font::HEIGHT, 2);
        let w = font::width("999999");
        assert!(SIDE_X - w / 2 >= x0 && SIDE_X + w / 2 < LEFT - 2, "{w}");
    }
}
