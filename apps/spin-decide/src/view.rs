//! Fast watch-friendly renderer for Spin & Decide (466x466 round display).
//! Uses single-pass scanline run-merging for rotating wheels to minimize SPI rect calls.

use crate::logic::{
    ACT_H, ACT_W, ACT_X, ACT_Y, BALL8_ANSWERS, C, Game, Mode, NAV_H, NAV_W, NAV_Y, NEXT_X, OPT_H,
    OPT_W, OPT_X, OPT_Y, PREV_X, SIZE, WHEEL_SECTORS,
};
use cmf_wp2_ui::draw::{Run, arc, disc, ring, rrect};
use cmf_wp2_ui::motion::{cos, isqrt, sin};
use cmf_wp2_ui::text::{big, big_width, int};
use cmf_wp2_ui::{ONE, Rgb, Surface};

const BG: Rgb = Rgb(12, 16, 26);
const PILL_BG: Rgb = Rgb(22, 32, 48);
const PILL_BORDER: Rgb = Rgb(86, 132, 178);
const WHITE: Rgb = Rgb(245, 250, 255);
const DIM_TEXT: Rgb = Rgb(142, 168, 198);

const GOLD: Rgb = Rgb(248, 196, 62);
const GOLD_RIM: Rgb = Rgb(178, 128, 28);
const SILVER: Rgb = Rgb(176, 198, 224);
const SILVER_RIM: Rgb = Rgb(108, 130, 158);
const YES_COL: Rgb = Rgb(44, 206, 122);
const NO_COL: Rgb = Rgb(236, 78, 86);
const TRUTH_COL: Rgb = Rgb(62, 178, 255);
const DARE_COL: Rgb = Rgb(244, 108, 72);
const DICE_BG: Rgb = Rgb(240, 245, 252);
const DICE_SHADOW: Rgb = Rgb(22, 28, 42);
const PIP_DARK: Rgb = Rgb(24, 34, 52);
const PIP_RED: Rgb = Rgb(226, 64, 72);
const BALL_BLACK: Rgb = Rgb(18, 22, 32);
const BALL_BLUE: Rgb = Rgb(28, 76, 168);
const CYL_BG: Rgb = Rgb(26, 36, 52);

fn mode_accent(mode: Mode) -> Rgb {
    match mode {
        Mode::Coin => GOLD,
        Mode::YesNo => YES_COL,
        Mode::TruthDare => TRUTH_COL,
        Mode::Dice1 | Mode::Dice2 => Rgb(94, 186, 255),
        Mode::Roulette => NO_COL,
        Mode::Ball8 => Rgb(110, 156, 255),
        Mode::Rng => Rgb(184, 124, 255),
    }
}

fn centre_big(s: &mut impl Surface, cx: i32, y: i32, text: &str, scale: i32, c: Rgb) {
    big(s, cx - big_width(text, scale) / 2, y, text, scale, c.rgb565());
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seen {
    mode: Mode,
    rolling: bool,
    has_result: bool,
    coin_angle: u16,
    wheel_angle: u16,
    dice_shown: [u8; 2],
    bounce: i32,
    wobble: i32,
    bullets: u8,
    chamber: usize,
    rng_max_idx: usize,
    rng_shown: u16,
    ball8_shake: i32,
}

fn snapshot(g: &Game) -> Seen {
    Seen {
        mode: g.mode,
        rolling: g.rolling,
        has_result: g.has_result,
        coin_angle: g.coin_angle,
        wheel_angle: g.wheel_angle,
        dice_shown: g.dice_shown,
        bounce: g.bounce_offset_px(),
        wobble: g.dice_wobble_x(),
        bullets: g.bullets,
        chamber: g.roulette_chamber,
        rng_max_idx: g.rng_max_idx,
        rng_shown: g.rng_shown,
        ball8_shake: g.ball8_shake_x(),
    }
}

fn draw_nav(s: &mut impl Surface, g: &Game) {
    let accent = mode_accent(g.mode);
    for (x, sym) in [(PREV_X, "<"), (NEXT_X, ">")] {
        rrect(s, x, NAV_Y, NAV_W, NAV_H, 12, PILL_BORDER, BG);
        rrect(s, x + 2, NAV_Y + 2, NAV_W - 4, NAV_H - 4, 10, PILL_BG, PILL_BORDER);
        centre_big(s, x + NAV_W / 2, NAV_Y + 8, sym, 2, WHITE);
    }
    let mx = PREV_X + NAV_W + 6;
    let mw = NEXT_X - 6 - mx;
    rrect(s, mx, NAV_Y, mw, NAV_H, 12, accent, BG);
    rrect(s, mx + 2, NAV_Y + 2, mw - 4, NAV_H - 4, 10, PILL_BG, accent);
    centre_big(s, C, NAV_Y + 8, g.mode.title(), 2, WHITE);
}

fn draw_option_pill(s: &mut impl Surface, g: &Game) {
    if !g.mode.has_option() {
        return;
    }
    s.rect(OPT_X - 6, OPT_Y - 2, OPT_W + 12, OPT_H + 4, BG.rgb565());
    let accent = mode_accent(g.mode);
    let fill = PILL_BG.mix(accent, ONE * 14 / 100);
    let mut buf = [0u8; 20];
    let mut db = [0u8; 11];
    let label = match g.mode {
        Mode::Roulette => {
            buf[..9].copy_from_slice(b"BULLETS: ");
            let d = int(g.bullets as i32, &mut db).as_bytes();
            let n = d.len().min(3);
            buf[9..9 + n].copy_from_slice(&d[..n]);
            core::str::from_utf8(&buf[..9 + n]).unwrap_or("BULLETS: 1")
        }
        Mode::Rng => {
            buf[..5].copy_from_slice(b"1 .. ");
            let d = int(g.rng_max() as i32, &mut db).as_bytes();
            let n = d.len().min(5);
            buf[5..5 + n].copy_from_slice(&d[..n]);
            core::str::from_utf8(&buf[..5 + n]).unwrap_or("1 .. 100")
        }
        _ => return,
    };
    rrect(s, OPT_X, OPT_Y, OPT_W, OPT_H, 16, accent, BG);
    rrect(s, OPT_X + 2, OPT_Y + 2, OPT_W - 4, OPT_H - 4, 14, fill, accent);
    centre_big(s, C, OPT_Y + (OPT_H - 16) / 2, label, 2, WHITE);
}

fn draw_action_btn(s: &mut impl Surface, g: &Game) {
    if g.mode.has_option() {
        return;
    }
    let accent = mode_accent(g.mode);
    let fill = if g.rolling {
        PILL_BG
    } else {
        PILL_BG.mix(accent, ONE * 28 / 100)
    };
    let rim = if g.rolling { PILL_BORDER } else { accent };
    rrect(s, ACT_X, ACT_Y, ACT_W, ACT_H, 18, rim, BG);
    rrect(s, ACT_X + 2, ACT_Y + 2, ACT_W - 4, ACT_H - 4, 16, fill, rim);
    let label = if g.rolling { "..." } else { g.mode.action_label() };
    centre_big(s, C, ACT_Y + 14, label, 2, if g.rolling { DIM_TEXT } else { WHITE });
}

fn draw_coin_arena(s: &mut impl Surface, g: &Game, redraw_text: bool) {
    s.rect(C - 82, 86, 164, 214, BG.rgb565());
    let bounce = g.bounce_offset_px();
    let cy = 198 - bounce;
    let (h_q8, front) = g.coin_height_ratio_q8();
    let rx: i32 = 70;
    let ry: i32 = (rx * h_q8 / 256).max(8);

    let shadow_w = (rx - bounce / 2).max(30);
    s.rect(C - shadow_w, 284, shadow_w * 2, 8, DICE_SHADOW.rgb565());

    let (face, rim) = if front { (GOLD, GOLD_RIM) } else { (SILVER, SILVER_RIM) };
    let inner = face.mix(WHITE, ONE / 4);
    let thick = ((256 - h_q8) * 10 / 256).max(3);
    let face565 = face.rgb565();
    let inner565 = inner.rgb565();
    let rim565 = rim.rgb565();

    // Single-pass ellipse + rim (~160 rects total instead of 1200+ from 3 stacked rrects).
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let irx = rx - 8;
    let iry = (ry - 8).max(1);
    let irx2 = irx * irx;
    let iry2 = iry * iry;

    for dy in -ry..=(ry + thick) {
        let mut run = Run::new(s, cy + dy, false);
        let in_front = dy >= -ry && dy <= ry;
        let in_rim = dy >= -ry + thick && dy <= ry + thick;
        let front_dx = if in_front {
            isqrt((rx2 as i64 * (ry2 - dy * dy) as i64 / ry2 as i64).max(0) as i32)
        } else {
            -1
        };
        let rdy = dy - thick;
        let rim_dx = if in_rim {
            isqrt((rx2 as i64 * (ry2 - rdy * rdy) as i64 / ry2 as i64).max(0) as i32)
        } else {
            -1
        };
        let inner_dx = if ry > 24 && dy.abs() <= iry {
            isqrt((irx2 as i64 * (iry2 - dy * dy) as i64 / iry2 as i64).max(0) as i32)
        } else {
            -1
        };

        let span = front_dx.max(rim_dx);
        if span <= 0 {
            continue;
        }
        for dx in -span..=span {
            let c = if in_front && dx.abs() <= front_dx {
                if inner_dx > 0 && dx.abs() <= inner_dx {
                    inner565
                } else {
                    face565
                }
            } else if in_rim && dx.abs() <= rim_dx {
                rim565
            } else {
                continue;
            };
            run.put(C + dx, 1, c);
        }
    }

    if ry >= 30 {
        let sym = if front { "H" } else { "T" };
        let sc = if ry >= 52 { 4 } else { 2 };
        centre_big(s, C, cy - sc * 4, sym, sc, BG);
    }

    if redraw_text {
        s.rect(92, 304, SIZE - 184, 34, BG.rgb565());
        if g.has_result && !g.rolling {
            let txt = if g.coin_heads { "HEADS!" } else { "TAILS!" };
            let col = if g.coin_heads { GOLD } else { SILVER };
            centre_big(s, C, 306, txt, 3, col);
        } else if !g.rolling {
            centre_big(s, C, 312, "TAP TO FLIP", 2, DIM_TEXT);
        }
    }
}

fn wheel_pointer_pos(wy: i32, a: u16) -> (i32, i32) {
    const ORBIT_R: i32 = 103;
    let px = C + ((cos(a) * ORBIT_R) >> 14);
    let py = wy + ((sin(a) * ORBIT_R) >> 14);
    (px, py)
}

fn draw_wheel_arena(
    s: &mut impl Surface,
    g: &Game,
    truth_dare: bool,
    full_bg: bool,
    redraw_text: bool,
    prev_angle: Option<u16>,
) {
    let wy = 190;
    let (col_a, col_b, ch_a, ch_b, res_a, res_b) = if truth_dare {
        (TRUTH_COL, DARE_COL, "T", "D", "TRUTH!", "DARE!")
    } else {
        (YES_COL, NO_COL, "Y", "N", "YES!", "NO!")
    };

    if full_bg {
        s.rect(92, 82, SIZE - 184, 256, BG.rgb565());
        for i in 0..WHEEL_SECTORS {
            let a0 = (i as u32 * 65_536 / WHEEL_SECTORS as u32) as u16;
            let a1 = ((i + 1) as u32 * 65_536 / WHEEL_SECTORS as u32) as u16;
            let sweep = a1.wrapping_sub(a0) as u32;
            let col = if (i & 1) == 0 { col_a } else { col_b };
            arc(s, C, wy, 26, 86, a0, sweep, col, None, BG);
        }
        ring(s, C, wy, 84, 88, WHITE.mix(PILL_BORDER, ONE / 2), BG);
        disc(s, C, wy, 26, PILL_BG, BG);
        ring(s, C, wy, 23, 26, WHITE, PILL_BG);
    } else if let Some(old_a) = prev_angle.filter(|&a| a != g.wheel_angle) {
        let (ox, oy) = wheel_pointer_pos(wy, old_a);
        s.rect(ox - 10, oy - 10, 20, 20, BG.rgb565());
    }

    // Orbiting gold pointer outside the wheel (~25 rects/frame!).
    let (px, py) = wheel_pointer_pos(wy, g.wheel_angle);
    disc(s, px, py, 9, GOLD, BG);
    disc(s, px, py, 4, WHITE, GOLD);

    let primary = if g.has_result && !g.rolling {
        g.wheel_primary
    } else {
        Game::wheel_is_primary(g.wheel_angle)
    };
    let (sym, col) = if primary { (ch_a, col_a) } else { (ch_b, col_b) };
    s.rect(C - 10, wy - 10, 20, 20, PILL_BG.rgb565());
    centre_big(s, C, wy - 8, sym, 2, col);

    if redraw_text {
        s.rect(92, 304, SIZE - 184, 26, BG.rgb565());
        if g.has_result && !g.rolling {
            let txt = if g.wheel_primary { res_a } else { res_b };
            centre_big(s, C, 306, txt, 3, col);
        } else if !g.rolling {
            centre_big(s, C, 308, "TAP TO SPIN", 2, DIM_TEXT);
        }
    }
}

fn draw_single_die(s: &mut impl Surface, cx: i32, cy: i32, size: i32, value: u8) {
    let half = size / 2;
    let x = cx - half;
    let y = cy - half;
    rrect(s, x, y, size, size, 16, DICE_BG, BG);
    s.rect(x + 12, y + size, size - 24, 3, PILL_BORDER.rgb565());

    let off = size * 27 / 100;
    let pr = (size / 11).max(5);
    let pip_col = if value == 1 { PIP_RED } else { PIP_DARK };
    let coords: &[(i32, i32)] = match value {
        1 => &[(0, 0)],
        2 => &[(-1, -1), (1, 1)],
        3 => &[(-1, -1), (0, 0), (1, 1)],
        4 => &[(-1, -1), (1, -1), (-1, 1), (1, 1)],
        5 => &[(-1, -1), (1, -1), (0, 0), (-1, 1), (1, 1)],
        _ => &[(-1, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (1, 1)],
    };
    let c565 = pip_col.rgb565();
    for &(px, py) in coords {
        let ix = cx + px * off;
        let iy = cy + py * off;
        s.rect(ix - pr + 1, iy - pr, pr * 2 - 2, pr * 2, c565);
        s.rect(ix - pr, iy - pr + 1, pr * 2, pr * 2 - 2, c565);
    }
}

fn draw_dice_arena(s: &mut impl Surface, g: &Game, two: bool, redraw_text: bool) {
    let bounce = g.bounce_offset_px();
    let wob = g.dice_wobble_x();
    if !two {
        s.rect(C - 74, 104, 148, 184, BG.rgb565());
        let size = 108;
        let cx = C + wob;
        let cy = 198 - bounce;
        let sw = (size / 2 - bounce / 3).max(28);
        s.rect(cx - sw, 268, sw * 2, 8, DICE_SHADOW.rgb565());
        draw_single_die(s, cx, cy, size, g.dice_shown[0]);

        if redraw_text {
            s.rect(92, 304, SIZE - 184, 34, BG.rgb565());
            if g.has_result && !g.rolling {
                let mut db = [0u8; 11];
                let mut out = [0u8; 16];
                out[..5].copy_from_slice(b"ROLL ");
                let d = int(g.dice[0] as i32, &mut db).as_bytes();
                let n = d.len().min(4);
                out[5..5 + n].copy_from_slice(&d[..n]);
                let txt = core::str::from_utf8(&out[..5 + n]).unwrap_or("");
                centre_big(s, C, 306, txt, 3, WHITE);
            } else if !g.rolling {
                centre_big(s, C, 312, "TAP TO ROLL", 2, DIM_TEXT);
            }
        }
    } else {
        s.rect(C - 128, 104, 256, 178, BG.rgb565());
        let size = 90;
        let x1 = C - 60 + wob;
        let x2 = C + 60 - wob / 2;
        let cy1 = 196 - bounce;
        let cy2 = 196 - (bounce * 3 / 4);
        let sw = (size / 2 - bounce / 3).max(24);
        s.rect(x1 - sw, 260, sw * 2, 6, DICE_SHADOW.rgb565());
        s.rect(x2 - sw, 260, sw * 2, 6, DICE_SHADOW.rgb565());
        draw_single_die(s, x1, cy1, size, g.dice_shown[0]);
        draw_single_die(s, x2, cy2, size, g.dice_shown[1]);

        if redraw_text {
            s.rect(92, 304, SIZE - 184, 34, BG.rgb565());
            if g.has_result && !g.rolling {
                let sum = g.dice[0] as i32 + g.dice[1] as i32;
                let mut db = [0u8; 11];
                let mut out = [0u8; 16];
                out[..4].copy_from_slice(b"SUM ");
                let d = int(sum, &mut db).as_bytes();
                let n = d.len().min(4);
                out[4..4 + n].copy_from_slice(&d[..n]);
                let txt = core::str::from_utf8(&out[..4 + n]).unwrap_or("");
                centre_big(s, C, 306, txt, 3, GOLD);
            } else if !g.rolling {
                centre_big(s, C, 312, "TAP TO ROLL", 2, DIM_TEXT);
            }
        }
    }
}

fn chamber_pos(i: usize, cy: i32, radius: i32) -> (i32, i32) {
    let a = 49_152u16.wrapping_add(((i as u32 * 65_536) / 6) as u16);
    let x = C + ((cos(a) * radius) >> 14);
    let y = cy + ((sin(a) * radius) >> 14);
    (x, y)
}

fn draw_flat_ring_disc(
    s: &mut impl Surface,
    cx: i32,
    cy: i32,
    r_out: i32,
    r_in: i32,
    rim: Rgb,
    fill: Rgb,
) {
    let rim565 = rim.rgb565();
    let fill565 = fill.rgb565();
    for dy in -r_out..=r_out {
        let odx = isqrt(r_out * r_out - dy * dy);
        if dy.abs() < r_in {
            let idx = isqrt(r_in * r_in - dy * dy);
            if odx > idx {
                s.rect(cx - odx, cy + dy, odx - idx, 1, rim565);
                s.rect(cx + idx, cy + dy, odx - idx, 1, rim565);
            }
            if idx > 0 {
                s.rect(cx - idx, cy + dy, idx * 2, 1, fill565);
            }
        } else if odx > 0 {
            s.rect(cx - odx, cy + dy, odx * 2, 1, rim565);
        }
    }
}

fn draw_chamber(s: &mut impl Surface, px: i32, py: i32, rim: Rgb, fill: Rgb) {
    draw_flat_ring_disc(s, px, py, 20, 16, rim, fill);
}

fn draw_roulette_arena(
    s: &mut impl Surface,
    g: &Game,
    full_bg: bool,
    redraw_text: bool,
    prev_chamber: Option<usize>,
) {
    let cy = 194;
    if full_bg {
        s.rect(92, 82, SIZE - 184, 248, BG.rgb565());
        disc(s, C, cy, 88, CYL_BG, BG);
        ring(s, C, cy, 85, 89, PILL_BORDER, BG);
        disc(s, C, cy, 14, PILL_BG, CYL_BG);
    }

    // During spin, only the previous and current active chambers change (~210 rects total).
    let draw_all = full_bg || redraw_text;
    for i in 0..6 {
        if !draw_all && i != g.roulette_chamber && Some(i) != prev_chamber {
            continue;
        }
        let (px, py) = chamber_pos(i, cy, 52);
        let active = i == g.roulette_chamber;
        let loaded = i < g.bullets as usize;
        let reveal_loaded = g.has_result && !g.rolling && loaded;
        let rim = if active && g.has_result && g.roulette_bang {
            NO_COL
        } else if active {
            GOLD
        } else if reveal_loaded {
            NO_COL.mix(PILL_BORDER, ONE / 2)
        } else {
            PILL_BORDER
        };
        let fill = if active && g.has_result && g.roulette_bang {
            NO_COL
        } else if reveal_loaded {
            GOLD_RIM
        } else if active {
            PILL_BG.mix(GOLD, ONE * 25 / 100)
        } else {
            BG
        };
        draw_chamber(s, px, py, rim, fill);
    }

    if redraw_text {
        s.rect(92, 288, SIZE - 184, 30, BG.rgb565());
        if g.has_result && !g.rolling {
            let (txt, col) = if g.roulette_bang { ("BANG!", NO_COL) } else { ("SAFE!", YES_COL) };
            centre_big(s, C, 290, txt, 3, col);
        } else if !g.rolling {
            centre_big(s, C, 294, "TAP TO PULL", 2, DIM_TEXT);
        }
    }
}

fn draw_ball8_arena(s: &mut impl Surface, g: &Game, full_bg: bool, redraw_text: bool) {
    let cy = 198;
    if full_bg {
        s.rect(C - 110, 96, 220, 204, BG.rgb565());
        disc(s, C, cy, 94, BALL_BLACK, BG);
        ring(s, C, cy, 91, 95, PILL_BORDER.mix(BG, ONE / 2), BG);
    } else {
        s.rect(C - 60, cy - 50, 120, 100, BALL_BLACK.rgb565());
    }
    let cx = C + g.ball8_shake_x();
    draw_flat_ring_disc(s, cx, cy, 48, 44, PILL_BG, BALL_BLUE.mix(BALL_BLACK, ONE / 3));

    if g.has_result && !g.rolling {
        let (l1, l2, pos) = BALL8_ANSWERS[g.ball8_idx];
        let col = if pos { YES_COL } else { WHITE };
        centre_big(s, cx, cy - 18, l1, 2, col);
        centre_big(s, cx, cy + 4, l2, 2, col);
    } else if g.rolling {
        centre_big(s, cx, cy - 10, "...", 3, WHITE);
    } else {
        centre_big(s, cx, cy - 16, "8", 4, WHITE);
    }

    if redraw_text {
        s.rect(92, 302, SIZE - 184, 28, BG.rgb565());
        if !g.rolling && !g.has_result {
            centre_big(s, C, 308, "TAP TO SHAKE", 2, DIM_TEXT);
        }
    }
}

fn draw_rng_arena(s: &mut impl Surface, g: &Game, full_bg: bool, redraw_text: bool) {
    let bx = C - 104;
    let by = 128;
    let bw = 208;
    let bh = 128;
    if full_bg {
        s.rect(92, 82, SIZE - 184, 248, BG.rgb565());
        rrect(s, bx, by, bw, bh, 22, mode_accent(Mode::Rng), BG);
        rrect(s, bx + 3, by + 3, bw - 6, bh - 6, 19, PILL_BG, mode_accent(Mode::Rng));
    } else {
        s.rect(bx + 12, by + 28, bw - 24, 68, PILL_BG.rgb565());
    }

    let mut db = [0u8; 11];
    let val = if g.rolling { g.rng_shown } else { g.rng_val };
    let txt = int(val as i32, &mut db);
    let col = if g.has_result && !g.rolling { GOLD } else { WHITE };
    centre_big(s, C, by + 44, txt, 5, col);

    if redraw_text {
        s.rect(92, 282, SIZE - 184, 34, BG.rgb565());
        if g.has_result && !g.rolling {
            centre_big(s, C, 286, "RESULT!", 2, mode_accent(Mode::Rng));
        } else if !g.rolling {
            centre_big(s, C, 286, "TAP TO ROLL", 2, DIM_TEXT);
        }
    }
}

fn draw_arena(s: &mut impl Surface, g: &Game, full_bg: bool, redraw_text: bool, prev: Option<&Seen>) {
    match g.mode {
        Mode::Coin => draw_coin_arena(s, g, redraw_text),
        Mode::YesNo => draw_wheel_arena(s, g, false, full_bg, redraw_text, prev.map(|p| p.wheel_angle)),
        Mode::TruthDare => draw_wheel_arena(s, g, true, full_bg, redraw_text, prev.map(|p| p.wheel_angle)),
        Mode::Dice1 => draw_dice_arena(s, g, false, redraw_text),
        Mode::Dice2 => draw_dice_arena(s, g, true, redraw_text),
        Mode::Roulette => draw_roulette_arena(s, g, full_bg, redraw_text, prev.map(|p| p.chamber)),
        Mode::Ball8 => draw_ball8_arena(s, g, full_bg, redraw_text),
        Mode::Rng => draw_rng_arena(s, g, full_bg, redraw_text),
    }
}

pub fn frame(s: &mut impl Surface, g: &Game, prev: Option<Seen>) -> (Seen, bool) {
    let cur = snapshot(g);
    let Some(old) = prev else {
        s.rect(0, 0, SIZE, SIZE, BG.rgb565());
        ring(s, C, C, 218, 226, mode_accent(g.mode).mix(PILL_BG, ONE / 2), BG);
        draw_nav(s, g);
        draw_arena(s, g, true, true, None);
        draw_option_pill(s, g);
        draw_action_btn(s, g);
        return (cur, true);
    };

    if old == cur {
        return (cur, false);
    }

    if old.mode != cur.mode {
        s.rect(92, 82, SIZE - 184, 290, BG.rgb565());
        s.rect(120, 372, SIZE - 240, 46, BG.rgb565());
        ring(s, C, C, 218, 226, mode_accent(g.mode).mix(PILL_BG, ONE / 2), BG);
        draw_nav(s, g);
        draw_arena(s, g, true, true, None);
        draw_option_pill(s, g);
        draw_action_btn(s, g);
        return (cur, true);
    }

    if old.bullets != cur.bullets || old.rng_max_idx != cur.rng_max_idx {
        draw_option_pill(s, g);
    }

    let state_changed = old.rolling != cur.rolling
        || old.has_result != cur.has_result
        || old.bullets != cur.bullets
        || old.rng_max_idx != cur.rng_max_idx;
    if old.rolling != cur.rolling {
        draw_action_btn(s, g);
    }
    draw_arena(s, g, false, state_changed, Some(&old));
    (cur, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Count, Fb};

    #[test]
    fn partial_frames_match_full_render() {
        let mut g = Game::new(9);
        let mut px_part = vec![0u16; (SIZE * SIZE) as usize];
        let mut px_full = vec![0u16; (SIZE * SIZE) as usize];

        let (mut seen, _) = frame(&mut Fb::new(&mut px_part), &g, None);
        frame(&mut Fb::new(&mut px_full), &g, None);
        assert_eq!(px_part, px_full);

        let check = |g: &Game, seen: &mut Seen, part: &mut [u16], full: &mut [u16]| {
            let (next, _) = frame(&mut Fb::new(part), g, Some(*seen));
            *seen = next;
            frame(&mut Fb::new(full), g, None);
            if let Some(i) = part.iter().zip(full.iter()).position(|(a, b)| a != b) {
                panic!(
                    "drifted in {:?} at ({}, {}): part={:#06x} full={:#06x}",
                    g.mode,
                    i as i32 % SIZE,
                    i as i32 / SIZE,
                    part[i],
                    full[i]
                );
            }
        };

        for _ in 0..8 {
            g.launch();
            for _ in 0..6 {
                g.tick(180);
                check(&g, &mut seen, &mut px_part, &mut px_full);
            }
            while g.rolling {
                g.tick(80);
            }
            check(&g, &mut seen, &mut px_part, &mut px_full);
            g.crown(1);
            check(&g, &mut seen, &mut px_part, &mut px_full);
        }
    }

    #[test]
    fn all_modes_frames_stay_lightweight_for_watch_spi() {
        let mut g = Game::new(15);
        let mut dummy = vec![0u16; (SIZE * SIZE) as usize];
        let (mut seen, _) = frame(&mut Fb::new(&mut dummy), &g, None);

        for _ in 0..8 {
            g.launch();
            let mut fc0 = Count::default();
            let (ns0, _) = frame(&mut fc0, &g, Some(seen));
            seen = ns0;
            for _ in 0..15 {
                g.tick(45);
                let mut fc = Count::default();
                let (ns, drew) = frame(&mut fc, &g, Some(seen));
                seen = ns;
                if drew && g.rolling {
                    assert!(
                        fc.rects < 520,
                        "{:?} frame too heavy for watch SPI: {} rects",
                        g.mode,
                        fc.rects
                    );
                }
            }
            while g.rolling {
                g.tick(45);
            }
            let (ns, _) = frame(&mut Fb::new(&mut dummy), &g, Some(seen));
            seen = ns;
            g.crown(1);
            let (ns, _) = frame(&mut Fb::new(&mut dummy), &g, Some(seen));
            seen = ns;
        }
    }
}
