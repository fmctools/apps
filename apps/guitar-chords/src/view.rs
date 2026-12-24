//! The chart: name, strings, frets, fingers.

use crate::chords::{CHORDS, Chord, FRETS, MUTED, STRINGS};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const WIRE: Rgb = Rgb(90, 90, 90);

const NAME_Y: i32 = 46;
/// Dots of the name: 8 per character.
const PITCH: i32 = 7;
const DOT: i32 = 6;
const MARK_Y: i32 = 133;
const NUT_Y: i32 = 154;
const FRET_H: i32 = 58;
const STRING_W: i32 = 38;
const FINGER_R: i32 = 16;
const COUNT_Y: i32 = 404;

fn string_x(s: usize) -> i32 {
    C + (2 * s as i32 - (STRINGS as i32 - 1)) * STRING_W / 2
}

fn fret_y(fret: u8) -> i32 {
    NUT_Y + FRET_H * i32::from(fret) - FRET_H / 2
}

pub fn frame(s: &mut impl Surface, pick: usize) {
    let chord = &CHORDS[pick];
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    text::dots_centre(s, C, NAME_Y, chord.name, PITCH, DOT, WHITE.rgb565());
    board(s);
    marks(s, chord);
    fingers(s, chord);
    let mut label = [0u8; 5];
    font::centre(s, C, COUNT_Y, count(pick, &mut label), DIM.rgb565());
}

fn board(s: &mut impl Surface) {
    let (left, right) = (string_x(0), string_x(STRINGS - 1));
    let height = FRET_H * i32::from(FRETS);
    for fret in 1..=i32::from(FRETS) {
        s.rect(left, NUT_Y + fret * FRET_H, right - left + 2, 2, WIRE.rgb565());
    }
    for string in 0..STRINGS {
        s.rect(string_x(string), NUT_Y, 2, height, WIRE.rgb565());
    }
    s.rect(left - 2, NUT_Y - 4, right - left + 6, 6, WHITE.rgb565());
}

// above the nut: a ring for an open string, a cross for one that is not played
fn marks(s: &mut impl Surface, chord: &Chord) {
    for (string, &fret) in chord.frets.iter().enumerate() {
        let x = string_x(string) + 1;
        if fret == 0 {
            draw::ring(s, x, MARK_Y, 6, 8, WHITE, BLACK);
        } else if fret == MUTED {
            draw::line(s, x - 6, MARK_Y - 6, x + 6, MARK_Y + 6, 3, DIM, BLACK);
            draw::line(s, x - 6, MARK_Y + 6, x + 6, MARK_Y - 6, 3, DIM, BLACK);
        }
    }
}

fn fingers(s: &mut impl Surface, chord: &Chord) {
    let barre = chord.barre();
    if let Some((fret, first, last)) = barre {
        let x = string_x(first) + 1 - FINGER_R;
        let w = string_x(last) - string_x(first) + 2 * FINGER_R;
        draw::rrect(s, x, fret_y(fret) - FINGER_R, w, 2 * FINGER_R, FINGER_R, ORANGE, BLACK);
        number(s, (string_x(first) + string_x(last)) / 2 + 1, fret_y(fret), 1);
    }
    for (string, (&fret, &finger)) in chord.frets.iter().zip(&chord.fingers).enumerate() {
        if finger == 0 || (finger == 1 && barre.is_some()) {
            continue;
        }
        let x = string_x(string) + 1;
        draw::disc(s, x, fret_y(fret), FINGER_R, ORANGE, BLACK);
        number(s, x, fret_y(fret), finger);
    }
}

fn number(s: &mut impl Surface, x: i32, y: i32, finger: u8) {
    let digit = [b'0' + finger];
    font::centre(s, x, y - font::HEIGHT / 2, core::str::from_utf8(&digit).unwrap_or(""), BLACK.rgb565());
}

// "7/20"
fn count(pick: usize, out: &mut [u8; 5]) -> &str {
    let mut n = 0;
    let mut put = |b: u8| {
        out[n] = b;
        n += 1;
    };
    for (i, value) in [pick + 1, CHORDS.len()].into_iter().enumerate() {
        if i > 0 {
            put(b'/');
        }
        if value > 9 {
            put(b'0' + (value / 10) as u8);
        }
        put(b'0' + (value % 10) as u8);
    }
    core::str::from_utf8(&out[..n]).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, geom};

    #[test]
    fn counts() {
        assert_eq!(count(0, &mut [0; 5]), "1/20");
        assert_eq!(count(19, &mut [0; 5]), "20/20");
    }

    #[test]
    fn every_chord_stays_on_the_round_screen() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        for pick in 0..CHORDS.len() {
            let mut fb = Fb::new(&mut px);
            frame(&mut fb, pick);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{} at {x},{y}", CHORDS[pick].name);
                    assert!(fb.at(x, y) == 0 || y > 32, "{}: under the status bar", CHORDS[pick].name);
                }
            }
        }
    }
}
