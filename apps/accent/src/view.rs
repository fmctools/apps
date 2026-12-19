//! One screen: the title in the color under the crown, a big swatch of it, its name, and a dot per choice.

use crate::model::{Model, name, note};
use cmf_wp2_app::accent::{COLORS, CUSTOM, STOCK};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

const DIM: Rgb = Rgb(142, 145, 150);

const TITLE_Y: i32 = 52;
const SWATCH_Y: i32 = 200;
const SWATCH_R: i32 = 92;
const NAME_Y: i32 = 312;
const NOTE_Y: i32 = 346;
const DOTS_Y: i32 = 400;
const DOT_R: i32 = 9;
const PITCH: i32 = 30;

fn dot_color(m: &Model, i: u8) -> Rgb {
    match i {
        0 if m.now.face_rgb != 0 => Rgb::from565(m.now.face_rgb),
        0 => Rgb::from565(STOCK),
        CUSTOM => Rgb::from565(m.now.custom.unwrap_or(STOCK)),
        c => Rgb::from565(COLORS[usize::from(c) - 1].1),
    }
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let c = m.preview();
    font::centre(s, C, TITLE_Y, "Accent", c);
    let rgb = Rgb::from565(c);
    // the saved choice wears a white ring
    if m.current() {
        draw::disc(s, C, SWATCH_Y, SWATCH_R + 10, WHITE, BLACK);
        draw::disc(s, C, SWATCH_Y, SWATCH_R + 5, BLACK, WHITE);
    }
    draw::disc(s, C, SWATCH_Y, SWATCH_R, rgb, BLACK);
    if m.at == 0 {
        // Follow face: a ring inside the swatch, the face's own color around a black middle
        draw::disc(s, C, SWATCH_Y, SWATCH_R - 22, BLACK, rgb);
    }
    match m.hex() {
        // "Custom #RRGGBB"
        Some(h) => {
            let mut line = [0u8; 14];
            line[..7].copy_from_slice(b"Custom ");
            line[7..].copy_from_slice(&h);
            font::centre(s, C, NAME_Y, core::str::from_utf8(&line).unwrap_or("Custom"), WHITE.rgb565());
        }
        None => font::centre(s, C, NAME_Y, name(m.at), WHITE.rgb565()),
    }
    font::centre(s, C, NOTE_Y, note(m), DIM.rgb565());
    let stops = m.stops();
    let left = C - PITCH * (stops as i32 - 1) / 2;
    for stop in 0..stops {
        let i = Model::choice(stop);
        let x = left + PITCH * stop as i32;
        if i == m.at {
            draw::disc(s, x, DOTS_Y, DOT_R + 4, WHITE, BLACK);
            draw::disc(s, x, DOTS_Y, DOT_R + 1, BLACK, WHITE);
        }
        if i == 0 {
            draw::ring(s, x, DOTS_Y, DOT_R - 4, DOT_R, dot_color(m, 0), BLACK);
        } else {
            draw::disc(s, x, DOTS_Y, DOT_R, dot_color(m, i), BLACK);
        }
    }
}

/// An older loader: no setting to show.
pub fn older(s: &mut impl Surface) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    font::centre(s, C, TITLE_Y, "Accent", STOCK);
    font::centre(s, C, 200, "This App Loader has", WHITE.rgb565());
    font::centre(s, C, 232, "no accent setting.", WHITE.rgb565());
    font::centre(s, C, 290, "Update it in FMC Companion", DIM.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_app::accent::{Setting, Source};
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(draw: impl Fn(&mut Fb)) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        draw(&mut fb);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 30, "under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn every_choice_fits() {
        let now = Setting {
            choice: 3,
            source: Source::User,
            rgb: 0,
            count: 8,
            model: 0,
            face_color: 0,
            face_rgb: 0,
            custom: Some(0xFFFF),
        };
        let mut m = Model::new(now);
        for _ in 0..m.stops() {
            m.turn(1);
            stays_on_screen(|fb| frame(fb, &m));
        }
        stays_on_screen(|fb| older(fb));
    }

    #[test]
    fn the_title_takes_the_color() {
        let now = Setting::default();
        let mut m = Model::new(now);
        m.at = 5;
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, &m);
        let teal = COLORS[4].1;
        assert!((TITLE_Y..TITLE_Y + font::HEIGHT).any(|y| (C - 50..C + 50).any(|x| fb.at(x, y) == teal)));
        assert_eq!(fb.at(C, SWATCH_Y), teal);
    }
}
