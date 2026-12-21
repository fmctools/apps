//! The court split down the middle: you on the left, them on the right, each with the point in the game, games and
//! sets; the winner under it; New match at the bottom. Stock grey, accent and row colors on black.

use crate::line::Line;
use crate::score::{Score, THEM, YOU};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
const GREY: u16 = 0x8C92;
const ACCENT: u16 = 0xFA23;
const ROW_BG: u16 = 0x2966;

/// The centre of each side's column.
const SIDE_X: [i32; 2] = [128, 338];
const LABEL_Y: i32 = 78;
const POINTS_Y: i32 = 118;
const PITCH: i32 = 10;
const DOT: i32 = 8;
const GAMES_Y: i32 = 228;
const SETS_Y: i32 = 264;
const SPLIT_TOP: i32 = 116;
const SPLIT_H: i32 = 180;
const WIN_Y: i32 = 312;
const BUTTON_Y: i32 = 360;
const BUTTON_W: i32 = 200;
const BUTTON_H: i32 = 56;

/// How far past the drawn button a tap still counts as on it.
const BUTTON_PAD: i32 = 8;

/// Where a tap lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Point(usize),
    NewMatch,
    /// The band around the button: neither a point nor a new match.
    Nothing,
}

pub fn hit(x: i32, y: i32) -> Hit {
    let on_button = (x - C).abs() <= BUTTON_W / 2 + BUTTON_PAD
        && (BUTTON_Y - BUTTON_PAD..BUTTON_Y + BUTTON_H + BUTTON_PAD).contains(&y);
    if y < BUTTON_Y - 2 * BUTTON_PAD {
        if x < C { Hit::Point(YOU) } else { Hit::Point(THEM) }
    } else if on_button {
        Hit::NewMatch
    } else {
        Hit::Nothing
    }
}

fn side(s: &mut impl Surface, score: &Score, who: usize) {
    let x = SIDE_X[who];
    font::centre(s, x, LABEL_Y, ["You", "Them"][who], GREY);
    let mut points = Line::<4>::new();
    score.point_name(who, &mut points);
    text::dots_centre(s, x, POINTS_Y, points.as_str(), PITCH, DOT, WHITE.rgb565());
    let mut games = Line::<12>::new();
    games.push("Games ").num(u32::from(score.games[who]));
    font::centre(s, x, GAMES_Y, games.as_str(), WHITE.rgb565());
    let mut sets = Line::<12>::new();
    sets.push("Sets ").num(u32::from(score.sets[who]));
    font::centre(s, x, SETS_Y, sets.as_str(), WHITE.rgb565());
}

pub fn frame(s: &mut impl Surface, score: &Score) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    side(s, score, YOU);
    side(s, score, THEM);
    s.rect(C - 1, SPLIT_TOP, 2, SPLIT_H, ROW_BG);
    if let Some(w) = score.winner() {
        font::centre(s, C, WIN_Y, if w == YOU { "You win" } else { "They win" }, ACCENT);
    }
    draw::rrect(s, C - BUTTON_W / 2, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, Rgb::from565(ROW_BG), BLACK);
    let ink = if score.over() { WHITE.rgb565() } else { GREY };
    font::centre(s, C, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, "New match", ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::Model;
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(score: &Score) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, score);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{score:?} outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{score:?} under the status bar at {x},{y}");
            }
        }
    }

    /// No lit pixel of one side's column crosses the middle line.
    fn sides_apart(score: &Score) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, score);
        for y in 40..SPLIT_TOP + SPLIT_H {
            for x in C - 8..C - 1 {
                assert_eq!(fb.at(x, y), 0, "{score:?} at {x},{y}");
            }
            for x in C + 1..C + 8 {
                assert_eq!(fb.at(x, y), 0, "{score:?} at {x},{y}");
            }
        }
    }

    #[test]
    fn every_score_stays_on_the_round_screen() {
        let wide = Score { points: [3, 4], games: [6, 6], sets: [2, 1] };
        let tie = Score { points: [9, 8], games: [6, 6], sets: [1, 1] };
        let long_tie = Score { points: [99, 98], games: [6, 6], sets: [1, 1] };
        for s in [Score::default(), wide, tie, long_tie] {
            stays_on_screen(&s);
            sides_apart(&s);
        }
        let mut m = Model::new();
        for _ in 0..12 {
            m.point(YOU);
            stays_on_screen(&m.score);
        }
    }

    #[test]
    fn taps_land_where_drawn() {
        assert_eq!(hit(SIDE_X[YOU], POINTS_Y + 40), Hit::Point(YOU));
        assert_eq!(hit(SIDE_X[THEM], GAMES_Y), Hit::Point(THEM));
        assert_eq!(hit(C, BUTTON_Y + BUTTON_H / 2), Hit::NewMatch);
        assert_eq!(hit(C - 60, BUTTON_Y), Hit::NewMatch);
        // only the button starts a new match: not the row beside it, not the band just above it
        assert_eq!(hit(60, BUTTON_Y + 10), Hit::Nothing);
        assert_eq!(hit(C + BUTTON_W / 2 + 20, BUTTON_Y + 20), Hit::Nothing);
        assert_eq!(hit(C, BUTTON_Y - 12), Hit::Nothing);
        assert_eq!(hit(SIDE_X[THEM], WIN_Y + 10), Hit::Point(THEM));
    }
}
