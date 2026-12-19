//! The checklist: one row per thing with a box to tick, then "All set".

use crate::model::Model;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, geom, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

const ROW_H: i32 = 58;
const BOX: i32 = 40;
const GAP: i32 = 18;
const MARGIN: i32 = 14;
/// The widest the box and label block gets before labels are cut.
const BLOCK_MAX: i32 = 300;

/// Top of the first row for `n` rows, centred on the screen.
fn top(n: usize) -> i32 {
    C - n as i32 * ROW_H / 2
}

/// The row under a tap at `y`.
pub fn hit(n: usize, y: i32) -> Option<usize> {
    let t = top(n);
    (y >= t && y < t + n as i32 * ROW_H).then(|| ((y - t) / ROW_H) as usize)
}

/// A tick in a 40-px box at (x, y), `k` times as big.
fn check(s: &mut impl Surface, x: i32, y: i32, k: i32, c: Rgb, bg: Rgb) {
    draw::line(s, x + 10 * k, y + 21 * k, x + 17 * k, y + 29 * k, 5 * k, c, bg);
    draw::line(s, x + 17 * k, y + 29 * k, x + 31 * k, y + 12 * k, 5 * k, c, bg);
}

/// Left edge of the boxes: the block of boxes and labels is centred on the widest label.
fn left(m: &Model) -> i32 {
    let widest = (0..m.items.len()).map(|i| font::width(m.items.get(i))).max().unwrap_or(0);
    C - (BOX + GAP + widest).min(BLOCK_MAX) / 2
}

pub fn frame(s: &mut impl Surface, m: &Model) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    if m.all_set() {
        draw::disc(s, C, 150, 50, ORANGE, BLACK);
        check(s, C - 41, 113, 2, BLACK, ORANGE);
        text::dots_centre(s, C, 232, "All set", 6, 5, ORANGE.rgb565());
        return;
    }
    let n = m.items.len();
    let t = top(n);
    let box_x = left(m);
    let label_x = box_x + BOX + GAP;
    for i in 0..n {
        let y = t + i as i32 * ROW_H;
        let by = y + (ROW_H - BOX) / 2;
        let on = m.is_ticked(i);
        draw::rrect(s, box_x, by, BOX, BOX, 9, if on { ORANGE } else { CHIP }, BLACK);
        if on {
            check(s, box_x, by, 1, BLACK, ORANGE);
        }
        let (_, x1) = geom::chord(y, y + ROW_H, MARGIN);
        let label = m.items.get(i);
        let colour = if on { DIM } else { WHITE };
        font::fitted(s, label_x, y + (ROW_H - font::HEIGHT) / 2, label, x1 - label_x, colour.rgb565());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone::{ITEM_MAX, Items, MAX_ITEMS};
    use cmf_wp2_ui::Fb;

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
    fn rows_are_hit_where_they_are_drawn() {
        for n in 1..=MAX_ITEMS {
            let t = top(n);
            assert_eq!(hit(n, t - 1), None);
            assert_eq!(hit(n, t), Some(0));
            assert_eq!(hit(n, t + ROW_H * n as i32 - 1), Some(n - 1));
            assert_eq!(hit(n, t + ROW_H * n as i32), None);
        }
    }

    #[test]
    fn every_state_stays_on_the_round_screen() {
        let long = "W".repeat(ITEM_MAX);
        let list: Vec<&str> = (0..MAX_ITEMS).map(|_| long.as_str()).collect();
        let mut m = Model::new();
        stays_on_screen(&m);
        m.set_items(Items::of(&list));
        stays_on_screen(&m);
        for i in 0..MAX_ITEMS - 1 {
            m.tap(Some(i), 0);
        }
        stays_on_screen(&m);
        m.tap(Some(MAX_ITEMS - 1), 0);
        assert!(m.all_set());
        stays_on_screen(&m);
    }
}
