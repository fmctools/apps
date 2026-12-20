//! The message as big as it fits, in the middle of the screen, and where in the list it is.

use crate::big;
use crate::line::Line;
use crate::model::{MESSAGES, Model};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font, geom};

const DIM: Rgb = Rgb(132, 130, 132);

/// The biggest the text gets: three times the system font.
const SCALE_MAX: i32 = 3;
/// Room kept between a line and the round edge.
const MARGIN: i32 = 18;
/// The block of lines sits this far above the centre, to leave the count its room.
const LIFT: i32 = 14;
const COUNT_Y: i32 = 392;

/// Half the screen: a tap on the left goes back, on the right forward.
pub fn hit(x: i32) -> i32 {
    if x < C { -1 } else { 1 }
}

fn pitch(k: i32) -> i32 {
    k * (font::HEIGHT + 4)
}

/// Top of the first line for `n` lines at size `k`.
fn top(n: usize, k: i32) -> i32 {
    C - LIFT - (n as i32 * pitch(k) - 4 * k) / 2
}

/// The biggest size at which every line fits across the round screen where it is drawn.
pub fn scale(lines: &[&str]) -> i32 {
    (1..=SCALE_MAX)
        .rev()
        .find(|&k| {
            let t = top(lines.len(), k);
            lines.iter().enumerate().all(|(i, l)| {
                let y = t + i as i32 * pitch(k);
                let (x0, x1) = geom::chord(y, y + font::HEIGHT * k, MARGIN);
                big::width(l, k) <= x1 - x0
            })
        })
        .unwrap_or(1)
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let lines = m.lines();
    let k = scale(lines);
    let t = top(lines.len(), k);
    for (i, l) in lines.iter().enumerate() {
        big::centre(s, C, t + i as i32 * pitch(k), l, k, WHITE.rgb565());
    }
    let mut count = Line::<16>::new();
    count.num(m.pick as u32 + 1).push(" of ").num(MESSAGES.len() as u32);
    font::centre(s, C, COUNT_Y, count.as_str(), DIM.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    #[test]
    fn every_message_stays_on_the_round_screen_and_clear_of_the_status_bar() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut m = Model::new();
        for _ in 0..MESSAGES.len() {
            let mut fb = Fb::new(&mut px);
            frame(&mut fb, &m);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let lit = fb.at(x, y) != 0;
                    assert!(!lit || geom::inside(x, y), "{:?} outside at {x},{y}", m.lines());
                    assert!(!lit || y > 32, "{:?} under the status bar at {x},{y}", m.lines());
                    // the message keeps clear of the count under it
                    assert!(!lit || y < COUNT_Y - 8 || y >= COUNT_Y, "{:?} runs into the count at {x},{y}", m.lines());
                }
            }
            m.step(1);
        }
    }

    #[test]
    fn every_message_is_shown_at_three_times_the_font() {
        for lines in MESSAGES {
            assert_eq!(scale(lines), SCALE_MAX, "{lines:?}");
        }
    }

    #[test]
    fn halves_go_back_and_forward() {
        assert_eq!(hit(0), -1);
        assert_eq!(hit(C), 1);
    }
}
