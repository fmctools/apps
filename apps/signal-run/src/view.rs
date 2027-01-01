//! The screens. The board is four signal lamps, each a lens in a dark backplate with a hood over its top half, and the
//! middle of the board says what is going on. Start and the result are text screens with the four lamp colors as a
//! row of small lit lenses.

use crate::game::{End, Game, Hit, LAMPS, Phase};
use crate::line::Line;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

/// Rail signal colors: red, amber, green and lunar white (a cold, blue-tinted white).
pub const LIT: [Rgb; 4] = [Rgb(236, 44, 32), Rgb(255, 168, 0), Rgb(24, 206, 118), Rgb(196, 214, 255)];
/// The same lenses, dark.
pub const DARK: [Rgb; 4] = [Rgb(64, 16, 14), Rgb(70, 46, 6), Rgb(10, 56, 34), Rgb(46, 52, 70)];

const PLATE: Rgb = Rgb(24, 24, 26);
const HOOD: Rgb = Rgb(52, 52, 56);
const DIM: Rgb = Rgb(140, 140, 146);
const CHIP: Rgb = Rgb(58, 58, 60);

/// Lamp centres sit this far from the screen centre on each axis (on the diagonals).
const OFFSET: i32 = 104;
const PLATE_R: i32 = 80;
const HOOD_R: i32 = 74;
const LENS_R: i32 = 60;
/// A tap this close to a lamp's centre is on it.
const HIT_R: i32 = 88;
/// The clear disc in the middle of the board.
const MIDDLE_R: i32 = 64;

/// Start, Play again: the big button, and Sound under it.
const BUTTON_Y: i32 = 288;
const BUTTON_W: i32 = 210;
const BUTTON_H: i32 = 58;
const SOUND_Y: i32 = 364;
const SOUND_W: i32 = 160;
const SOUND_H: i32 = 44;
/// Go on, in the middle of the held board.
const GO_W: i32 = 116;
const GO_H: i32 = 48;

pub fn centre(lamp: u8) -> (i32, i32) {
    let (dx, dy) = match lamp {
        0 => (-OFFSET, -OFFSET),
        1 => (OFFSET, -OFFSET),
        2 => (OFFSET, OFFSET),
        _ => (-OFFSET, OFFSET),
    };
    (C + dx, C + dy)
}

fn near(x: i32, y: i32, (cx, cy): (i32, i32), r: i32) -> bool {
    (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r
}

fn in_box(x: i32, y: i32, top: i32, w: i32, h: i32) -> bool {
    (x - C).abs() <= w / 2 + 8 && (top - 8..top + h + 8).contains(&y)
}

/// What a tap at (x, y) lands on, on the screen the game shows.
pub fn hit(x: i32, y: i32, g: &Game) -> Hit {
    match g.phase {
        Phase::Start | Phase::Over => {
            if in_box(x, y, BUTTON_Y, BUTTON_W, BUTTON_H) {
                Hit::Button
            } else if g.audio && in_box(x, y, SOUND_Y, SOUND_W, SOUND_H) {
                Hit::Sound
            } else {
                Hit::Nothing
            }
        }
        Phase::Held => {
            if in_box(x, y, C - GO_H / 2, GO_W, GO_H) {
                Hit::Button
            } else {
                Hit::Nothing
            }
        }
        _ => (0..LAMPS).find(|&l| near(x, y, centre(l), HIT_R)).map_or(Hit::Nothing, Hit::Lamp),
    }
}

fn pill(s: &mut impl Surface, y: i32, w: i32, h: i32, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - w / 2, y, w, h, h / 2, fill, BLACK);
    font::centre(s, C, y + (h - font::HEIGHT) / 2, label, ink.rgb565());
}

fn lens(s: &mut impl Surface, lamp: u8, on: bool) {
    let (cx, cy) = centre(lamp);
    let i = lamp as usize;
    draw::disc(s, cx, cy, LENS_R, if on { LIT[i] } else { DARK[i] }, PLATE);
    if on {
        // the bright core of a lit lens, a little above centre where the bulb sits
        draw::disc(s, cx, cy - 8, 22, mix(LIT[i], WHITE), LIT[i]);
    }
}

fn mix(a: Rgb, b: Rgb) -> Rgb {
    Rgb(((a.0 as u16 + b.0 as u16) / 2) as u8, ((a.1 as u16 + b.1 as u16) / 2) as u8, ((a.2 as u16 + b.2 as u16) / 2) as u8)
}

fn middle(s: &mut impl Surface, g: &Game) {
    draw::disc(s, C, C, MIDDLE_R, BLACK, BLACK);
    let caption = match g.phase {
        Phase::Lead | Phase::Show { .. } => "Watch",
        Phase::Input { .. } => "Your turn",
        Phase::Between => "Got it",
        Phase::Miss { .. } if g.end == End::Slow => "Too slow",
        Phase::Miss { .. } => "Missed",
        Phase::Held => {
            pill(s, C - GO_H / 2, GO_W, GO_H, "Go on", WHITE, BLACK);
            return;
        }
        Phase::Start | Phase::Over => "",
    };
    let mut n = Line::<4>::new();
    n.num(g.len as u32);
    text::dots_centre(s, C, C - 40, n.as_str(), 5, 4, WHITE.rgb565());
    font::centre(s, C, C + 12, caption, DIM.rgb565());
}

/// The lenses and the middle: what changes while a game runs.
pub fn board(s: &mut impl Surface, g: &Game) {
    for l in 0..LAMPS {
        lens(s, l, g.lit == Some(l));
    }
    middle(s, g);
}

fn plates(s: &mut impl Surface) {
    for l in 0..LAMPS {
        let (cx, cy) = centre(l);
        draw::disc(s, cx, cy, PLATE_R, PLATE, BLACK);
        // the hood over the top half of the lens, from 9 o'clock to 3 o'clock
        draw::arc(s, cx, cy, LENS_R + 2, HOOD_R, 32768, 32768, HOOD, None, PLATE);
    }
}

/// A row of the four lenses, lit, as on a signal mast turned on its side.
fn emblem(s: &mut impl Surface, y: i32) {
    for l in 0..LAMPS {
        let x = C - 87 + 58 * l as i32;
        draw::disc(s, x, y, 24, PLATE, BLACK);
        draw::disc(s, x, y, 18, LIT[l as usize], PLATE);
    }
}

fn sound(s: &mut impl Surface, g: &Game) {
    if g.audio {
        pill(s, SOUND_Y, SOUND_W, SOUND_H, if g.record.sound { "Sound on" } else { "Sound off" }, CHIP, WHITE);
    }
}

pub fn frame(s: &mut impl Surface, g: &Game) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    match g.phase {
        Phase::Start => {
            text::dots_centre(s, C, 84, "Signal Run", 4, 3, WHITE.rgb565());
            emblem(s, 166);
            let mut best = Line::<16>::new();
            if g.record.best > 0 {
                best.push("Best run ").num(u32::from(g.record.best));
            } else {
                best.push("Repeat the lamps");
            }
            font::centre(s, C, 222, best.as_str(), DIM.rgb565());
            pill(s, BUTTON_Y, BUTTON_W, BUTTON_H, "Start", LIT[1], BLACK);
            sound(s, g);
        }
        Phase::Over => {
            let title = match g.end {
                End::Wrong => "Missed",
                End::Slow => "Too slow",
                End::Cleared => "All clear",
            };
            font::centre(s, C, 70, title, DIM.rgb565());
            let mut n = Line::<4>::new();
            n.num(u32::from(g.score));
            text::dots_centre(s, C, 112, n.as_str(), 9, 7, WHITE.rgb565());
            let mut best = Line::<16>::new();
            if g.new_best {
                best.push("New best");
            } else if g.record.best > 0 {
                best.push("Best run ").num(u32::from(g.record.best));
            }
            font::centre(s, C, 220, best.as_str(), (if g.new_best { LIT[1] } else { DIM }).rgb565());
            pill(s, BUTTON_Y, BUTTON_W, BUTTON_H, "Play again", LIT[1], BLACK);
            sound(s, g);
        }
        _ => {
            plates(s);
            board(s, g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{MAX_RUN, Record};
    use cmf_wp2_ui::{Fb, geom};

    fn render(g: &Game) -> std::vec::Vec<u16> {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, g);
        px
    }

    fn stays_on_screen(g: &Game) {
        let px = render(g);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let p = px[(y * SIZE + x) as usize];
                assert!(p == 0 || geom::inside(x, y), "{:?} outside at {x},{y}", g.phase);
                assert!(p == 0 || y > 32, "{:?} under the status bar at {x},{y}", g.phase);
            }
        }
    }

    fn game(phase: Phase) -> Game {
        let mut g = Game::new(Record { best: 42, sound: true }, 1, 0);
        g.audio = true;
        g.phase = phase;
        g.len = MAX_RUN;
        g.score = MAX_RUN as u16;
        g
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        for phase in [
            Phase::Start,
            Phase::Lead,
            Phase::Show { i: 0, on: true },
            Phase::Input { i: 3 },
            Phase::Between,
            Phase::Miss { due: 2, step: 1 },
            Phase::Over,
            Phase::Held,
        ] {
            let mut g = game(phase);
            for lit in [None, Some(0), Some(1), Some(2), Some(3)] {
                g.lit = lit;
                stays_on_screen(&g);
            }
            g.new_best = true;
            g.record.best = 0;
            stays_on_screen(&g);
        }
    }

    #[test]
    fn lamps_are_hit_where_they_are_drawn_and_not_between() {
        let g = game(Phase::Input { i: 0 });
        for l in 0..LAMPS {
            let (cx, cy) = centre(l);
            assert_eq!(hit(cx, cy, &g), Hit::Lamp(l));
            assert_eq!(hit(cx + PLATE_R - 4, cy, &g), Hit::Lamp(l));
            assert_eq!(hit(cx, cy - PLATE_R + 4, &g), Hit::Lamp(l));
        }
        assert_eq!(hit(C, C, &g), Hit::Nothing);
        assert_eq!(hit(C, C - OFFSET, &g), Hit::Nothing, "between the two top lamps");
        // hit circles never overlap
        assert!(2 * OFFSET > 2 * HIT_R);
    }

    #[test]
    fn buttons_are_hit_where_they_are_drawn() {
        let mut g = game(Phase::Start);
        assert_eq!(hit(C, BUTTON_Y + BUTTON_H / 2, &g), Hit::Button);
        assert_eq!(hit(C - BUTTON_W / 2, BUTTON_Y, &g), Hit::Button);
        assert_eq!(hit(C, SOUND_Y + SOUND_H / 2, &g), Hit::Sound);
        assert_eq!(hit(C, 166, &g), Hit::Nothing);
        assert!(BUTTON_Y + BUTTON_H + 8 < SOUND_Y - 8, "the two never share a tap");
        g.audio = false;
        assert_eq!(hit(C, SOUND_Y + SOUND_H / 2, &g), Hit::Nothing);
        g.phase = Phase::Over;
        assert_eq!(hit(C, BUTTON_Y + 10, &g), Hit::Button);
        g.phase = Phase::Held;
        assert_eq!(hit(C, C, &g), Hit::Button);
        assert_eq!(hit(centre(0).0, centre(0).1, &g), Hit::Nothing);
        // the board's lamps are no buttons on the result screen
        g.phase = Phase::Over;
        assert_eq!(hit(centre(0).0, centre(0).1, &g), Hit::Nothing);
    }

    #[test]
    fn the_middle_clears_the_lamps() {
        // the middle disc, Go on and the run number stay off the backplates
        let lamp_inner = OFFSET * 1414 / 1000 - PLATE_R;
        assert!(MIDDLE_R <= lamp_inner, "{MIDDLE_R} vs {lamp_inner}");
        let corner = ((GO_W / 2) * (GO_W / 2) + (GO_H / 2) * (GO_H / 2)) as f32;
        assert!(corner.sqrt() < MIDDLE_R as f32);
        assert!(font::width("Your turn") < 2 * 50);
        assert!(font::width("Too slow") < 2 * 50);
    }

    #[test]
    fn a_lit_lamp_shows_its_color_and_a_dark_one_does_not() {
        let mut g = game(Phase::Show { i: 0, on: true });
        for l in 0..LAMPS {
            g.lit = Some(l);
            let px = render(&g);
            let (cx, cy) = centre(l);
            let at = |x: i32, y: i32| px[(y * SIZE + x) as usize];
            assert_eq!(at(cx, cy + 40), LIT[l as usize].rgb565());
            let other = (l + 1) % LAMPS;
            let (ox, oy) = centre(other);
            assert_eq!(at(ox, oy + 40), DARK[other as usize].rgb565());
        }
    }

    #[test]
    fn the_board_update_draws_the_same_as_a_full_frame() {
        let mut g = game(Phase::Show { i: 0, on: true });
        g.len = 7;
        g.lit = Some(2);
        let full = render(&g);
        let mut px = render(&game(Phase::Input { i: 0 }));
        let mut fb = Fb::new(&mut px);
        board(&mut fb, &g);
        assert!(px == full);
    }
}
