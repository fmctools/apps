//! The screen: a row per package with its price and size digits, then which one is cheaper and by how much. The
//! orange bar marks the digit the crown turns.

use crate::buy::{Buy, Field, PRICE_PLACES, SIZE_PLACES, Verdict, digit};
use crate::line::Line;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);

const HEAD_Y: i32 = 92;
const ROW_Y: [i32; 2] = [128, 218];
const PITCH: i32 = 4;
const NAME_X: i32 = 52;
const PRICE_X: [i32; 4] = [104, 148, 196, 240];
const POINT_X: i32 = 172;
const SIZE_X: [i32; 3] = [312, 356, 400];
const VERDICT_Y: i32 = 290;
const VERDICT_PITCH: i32 = 6;
const LINE_Y: i32 = 366;
const BAR_W: i32 = 32;
const BAR_H: i32 = 5;

fn dots(s: &mut impl Surface, cx: i32, y: i32, t: &str, pitch: i32, c: Rgb) {
    text::dots_centre(s, cx, y, t, pitch, pitch - 1, c.rgb565());
}

fn wheel(s: &mut impl Surface, m: &Buy, n: u32, x: i32, y: i32, at: Field) {
    let d = [b'0' + digit(n, at.place) as u8];
    dots(s, x, y, core::str::from_utf8(&d).unwrap_or("0"), PITCH, WHITE);
    if m.field == at {
        s.rect(x - BAR_W / 2, y + 8 * PITCH + 4, BAR_W, BAR_H, ORANGE.rgb565());
    }
}

pub fn frame(s: &mut impl Surface, m: &Buy) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    font::centre(s, POINT_X, HEAD_Y, "Price", DIM.rgb565());
    font::centre(s, SIZE_X[1], HEAD_Y, "Size", DIM.rgb565());
    for side in 0..2 {
        let y = ROW_Y[side];
        dots(s, NAME_X, y, ["A", "B"][side], PITCH, DIM);
        for (i, &place) in PRICE_PLACES.iter().enumerate() {
            wheel(s, m, m.price[side], PRICE_X[i], y, Field { side, place, in_size: false });
        }
        dots(s, POINT_X, y, ".", PITCH, WHITE);
        for (i, &place) in SIZE_PLACES.iter().enumerate() {
            wheel(s, m, m.size[side], SIZE_X[i], y, Field { side, place, in_size: true });
        }
    }
    let mut says = Line::<24>::new();
    let big = match m.verdict() {
        Verdict::Open => return,
        Verdict::Same => {
            says.push("Both cost the same");
            "Same"
        }
        Verdict::Cheaper(side, less) => {
            if less < 1 {
                says.push("Less than 1% cheaper");
            } else {
                says.num(less as u32).push("% cheaper");
            }
            ["A", "B"][side]
        }
    };
    dots(s, C, VERDICT_Y, big, VERDICT_PITCH, ORANGE);
    font::centre(s, C, LINE_Y, says.as_str(), WHITE.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, geom};

    fn stays_on_screen(m: &Buy) {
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
    fn every_state_stays_on_the_round_screen() {
        let mut m = Buy::new();
        stays_on_screen(&m);
        for (p, sz) in [([9_999, 9_999], [999, 999]), ([1, 9_999], [999, 1]), ([8_888, 1], [888, 1]), ([995, 1_000], [1, 1])] {
            m.price = p;
            m.size = sz;
            for side in 0..2 {
                for (place, in_size) in [(1_000, false), (1, false), (100, true), (1, true)] {
                    m.field = Field { side, place, in_size };
                    stays_on_screen(&m);
                }
            }
        }
    }

    #[test]
    fn the_rows_sit_in_the_zones_that_pick_them() {
        // row A's zone ends at y 202, row B's at 290
        assert!(ROW_Y[0] + 8 * PITCH + 4 + BAR_H < 202);
        assert!(ROW_Y[1] >= 202 && ROW_Y[1] + 8 * PITCH + 4 + BAR_H < 290);
    }
}
