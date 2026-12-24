// Host-only: render each screen with the SDK's `Fb` (same clipping and font as the loader) and write PPMs when
// SHOTS_DIR is set. Also checks that nothing is drawn outside the round panel's circle.

use crate::app::{App, ROW0_FOR_TESTS};
use crate::gfx::*;
use cmf_wp2_ui::Fb;

fn snap(a: &mut App, px: &mut Vec<u16>, name: &str) {
    {
        let mut fb = Fb::new(px);
        a.draw(&mut fb);
    }
    // a few lit pixels outside the circle are expected for the bezel corners; flag real overflow
    let mut outside = 0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x - C, y - C);
            if dx * dx + dy * dy > 233 * 233 && px[(y * SIZE + x) as usize] != BG {
                outside += 1;
            }
        }
    }
    if let Ok(dir) = std::env::var("SHOTS_DIR") {
        let mut out = format!("P6\n{SIZE} {SIZE}\n255\n").into_bytes();
        for p in px.iter() {
            out.push(((p >> 11) as u8 & 31) << 3);
            out.push(((p >> 5) as u8 & 63) << 2);
            out.push((*p as u8 & 31) << 3);
        }
        std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
    }
    assert!(outside < 400, "{name}: {outside} lit px outside the circle");
}

#[test]
fn screenshots() {
    let mut a = App::new(&[]);
    a.seed = 12345;
    let mut px = vec![0u16; (SIZE * SIZE) as usize];
    snap(&mut a, &mut px, "hub");
    {
        let mut a = App::new(&[]);
        for _ in 0..crate::app::NG - 1 {
            a.crown(1);
        }
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        snap(&mut a, &mut px, "hub_scrolled");
    }
    for i in 0..crate::app::NG as i32 {
        let mut a = App::new(&[]);
        a.seed = 777 + i as u32;
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        a.top = if i >= 6 { 3 } else { 0 };
        a.touch(233, ROW0_FOR_TESTS + 52 * (i - a.top as i32) + 20, true);
        snap(&mut a, &mut px, &format!("g{i}_ready"));
        match i {
            0 => {
                a.touch(233, 233, true);
                for _ in 0..30 {
                    a.tick();
                }
                snap(&mut a, &mut px, "g0_play");
                for _ in 0..3000 {
                    if a.tick().save {
                        break;
                    }
                }
                snap(&mut a, &mut px, "g0_over");
            }
            1 => {
                a.touch(233, 233, true);
                for _ in 0..4 {
                    a.tick();
                }
                a.touch(400, 233, true);
                for _ in 0..3 {
                    a.tick();
                }
                snap(&mut a, &mut px, "g1_play");
            }
            2 => {
                a.touch(233, 233, true);
                for _ in 0..12 {
                    a.tick();
                }
                snap(&mut a, &mut px, "g2_spin");
            }
            3 => {
                a.touch(233, 233, true);
                for _ in 0..12 {
                    a.tick();
                }
                snap(&mut a, &mut px, "g3_rolled");
            }
            4 => {
                for (x0, y0, x1, y1) in [(300, 233, 150, 233), (233, 300, 233, 150), (150, 233, 300, 233)] {
                    a.touch(x0, y0, true);
                    a.touch(x1, y1, false);
                }
                snap(&mut a, &mut px, "g4_play");
            }
            5 => {
                a.touch(233 - 84, 233 - 90, true);
                a.touch(233, 233 + 84 - 6, true);
                snap(&mut a, &mut px, "g5_play");
            }
            6 => {
                a.touch(233, 233, true);
                for k in 0..60 {
                    if k % 9 == 0 {
                        a.touch(233, 233, true);
                    }
                    a.tick();
                }
                snap(&mut a, &mut px, "g6_play");
            }
            7 => {
                let sq = |f: i32, r: i32| (73 + f * 40 + 20, 73 + r * 40 + 20);
                for (from, to) in [((4, 6), (4, 4)), ((4, 1), (4, 3)), ((6, 7), (5, 5)), ((1, 0), (2, 2))] {
                    let (x, y) = sq(from.0, from.1);
                    a.touch(x, y, true);
                    let (x, y) = sq(to.0, to.1);
                    a.touch(x, y, true);
                }
                let (x, y) = sq(3, 7);
                a.touch(x, y, true);
                snap(&mut a, &mut px, "g7_play");
            }
            _ => {
                if let Some(crate::app::Cur::Sudoku(g)) = &mut a.cur {
                    for i in 0..36 {
                        if !g.given[i] && i % 3 != 0 {
                            g.cells[i] = g.sol[i];
                        }
                    }
                    g.sel = 14;
                }
                snap(&mut a, &mut px, "g8_play");
            }
        }
    }
}

fn refshot<G: Game>(g: &mut G, name: &str) {
    let mut px = vec![0u16; (SIZE * SIZE) as usize];
    {
        let mut fb = Fb::new(&mut px);
        g.draw(&mut fb, true);
    }
    if let Ok(dir) = std::env::var("SHOTS_DIR") {
        let mut out = format!("P6\n{SIZE} {SIZE}\n255\n").into_bytes();
        for p in px.iter() {
            out.push(((p >> 11) as u8 & 31) << 3);
            out.push(((p >> 5) as u8 & 63) << 2);
            out.push((*p as u8 & 31) << 3);
        }
        std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
    }
}

/// The exact states of the user's reference screenshots, for the pixel diff (tools/diff_refs.py).
#[test]
fn reference_states() {
    use crate::{bottle, dice, g2048, snake, ttt};
    let mut sn = snake::Snake::new(1, 0);
    sn.set_ref(&[(5, 7), (6, 7), (7, 7), (8, 7), (9, 7), (10, 7), (11, 7), (11, 6), (11, 5), (11, 4), (12, 4)], (3, 3));
    refshot(&mut sn, "ref_snake");
    let mut g = g2048::G2048::new(1, 0);
    g.set_ref([1, 2, 4, 3, 3, 4, 1, 4, 0, 3, 4, 2, 0, 0, 1, 2], 224, 224);
    refshot(&mut g, "ref_2048");
    let mut b = bottle::Bottle::new(1, 0);
    b.set_ref(6554, bottle::St::Spin, false);
    refshot(&mut b, "ref_bottle_spin");
    b.set_ref(1274, bottle::St::Done, false);
    refshot(&mut b, "ref_truth");
    b.set_ref(44050, bottle::St::Done, false);
    refshot(&mut b, "ref_truth2");
    b.set_ref(23440, bottle::St::Done, true);
    refshot(&mut b, "ref_dare");
    let mut d = dice::Dice::new(1, 0);
    d.set_ref([5, 4], [0, 1640]);
    refshot(&mut d, "ref_dice54");
    d.set_ref([5, 1], [-500, 1640]);
    refshot(&mut d, "ref_dice51");
    let mut t = ttt::Ttt::new(1, 0);
    refshot(&mut t, "ref_ttt_empty");
    t.set_ref([1, 0, 2, 1, 2, 2, 1, 0, 1]);
    refshot(&mut t, "ref_ttt_win");
}
