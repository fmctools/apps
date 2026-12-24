// The one shared drawing core every game uses: colours, 1-bit sprites, round dots, dot-matrix numbers, a tiny RNG
// and the `Game` trait the hub drives. No game draws with anything else.

use crate::sprites::Sprite;
use cmf_wp2_ui::color::{Rgb, rgb565};
use cmf_wp2_ui::text::{dots, dots_centre, dots_opaque};
use cmf_wp2_ui::Surface;

pub const SIZE: i32 = 466;
pub const C: i32 = SIZE / 2;

pub const BG: u16 = rgb565(27, 27, 29);
pub const WHITE: u16 = rgb565(240, 239, 245);
/// The Nothing accent.
pub const RED: u16 = rgb565(225, 32, 37);
pub const GREY: u16 = rgb565(150, 150, 158);
pub const MID: u16 = rgb565(96, 96, 104);
pub const LINE: u16 = rgb565(71, 71, 73);
pub const DIM: u16 = rgb565(45, 46, 53);
pub const BGC: Rgb = Rgb(27, 27, 29);
pub const REDC: Rgb = Rgb(225, 32, 37);
pub const WHITEC: Rgb = Rgb(240, 239, 245);

/// Event bits a game returns.
pub const EV_TICK: u8 = 1; // light haptic click
pub const EV_DONE: u8 = 2; // long buzz: run over
pub const EV_DOUBLE: u8 = 4; // double click: good news
pub const EV_DIRTY: u8 = 8; // draw again
pub const EV_SAVE: u8 = 16; // write the scores, no haptic

pub trait Game {
    fn new(seed: u32, best: u32) -> Self;
    /// ms between ticks while `running`.
    fn period(&self) -> u32;
    fn running(&self) -> bool;
    fn tick(&mut self) -> u8;
    fn touch(&mut self, x: i32, y: i32, down: bool) -> u8;
    fn crown(&mut self, d: i32) -> u8;
    fn draw<S: Surface>(&mut self, s: &mut S, full: bool);
    fn score(&self) -> u32;
}

/// xorshift32.
pub struct Rng(pub u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(if seed == 0 { 0x9E37_79B9 } else { seed })
    }
    pub fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// 0..n (n > 0).
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next() >> 8) % n.max(1)
    }
}

pub fn clear<S: Surface>(s: &mut S) {
    s.rect(0, 0, SIZE, SIZE, BG);
}

/// A dot: a square with its corners nicked, centred on (cx, cy).
pub fn dot<S: Surface>(s: &mut S, cx: i32, cy: i32, d: i32, c: u16) {
    let (x, y) = (cx - d / 2, cy - d / 2);
    if d < 4 {
        s.rect(x, y, d, d, c);
    } else {
        s.rect(x + 1, y, d - 2, d, c);
        s.rect(x, y + 1, d, d - 2, c);
    }
}

/// A 1-bit sprite at `k` screen px per sprite px, runs merged into as few rects as possible. Clipping is the surface's.
pub fn bmp<S: Surface>(s: &mut S, sp: &Sprite, x: i32, y: i32, k: i32, c: u16) {
    let nb = ((sp.w + 7) / 8) as usize;
    let h = sp.h as usize;
    let mut r = 0;
    while r < h {
        let row = &sp.rows[r * nb..(r + 1) * nb];
        let mut n = 1;
        while r + n < h && &sp.rows[(r + n) * nb..(r + n + 1) * nb] == row {
            n += 1;
        }
        let bit = |i: i32| row[(i >> 3) as usize] & (0x80 >> (i & 7)) != 0;
        let mut cx = 0;
        while cx < sp.w {
            if bit(cx) {
                let st = cx;
                while cx < sp.w && bit(cx) {
                    cx += 1;
                }
                s.rect(x + st * k, y + r as i32 * k, (cx - st) * k, n as i32 * k, c);
            } else {
                cx += 1;
            }
        }
        r += n;
    }
}

/// Dot-matrix text centred on `cx`.
pub fn txt<S: Surface>(s: &mut S, cx: i32, y: i32, t: &str, pitch: i32, d: i32, c: u16) {
    dots_centre(s, cx, y, t, pitch, d, c);
}

pub fn txt_at<S: Surface>(s: &mut S, x: i32, y: i32, t: &str, pitch: i32, d: i32, c: u16) {
    dots(s, x, y, t, pitch, d, c);
}

/// `prefix` then `n` zero-padded to `w` digits, in `buf`.
pub fn label<'a>(buf: &'a mut [u8; 24], prefix: &str, n: u32, w: usize) -> &'a str {
    let p = prefix.as_bytes();
    let pl = p.len().min(8);
    buf[..pl].copy_from_slice(&p[..pl]);
    let mut n = n;
    for i in (0..w).rev() {
        buf[pl + i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    core::str::from_utf8(&buf[..pl + w]).unwrap_or("")
}

/// A number that replaces the one drawn before it without a clear.
pub fn num_opaque<S: Surface>(s: &mut S, cx: i32, y: i32, prefix: &str, n: u32, w: usize, pitch: i32, d: i32, c: u16) {
    let mut buf = [0u8; 24];
    let t = label(&mut buf, prefix, n.min(10u32.pow(w as u32) - 1), w);
    let width = t.len() as i32 * 4 * pitch;
    dots_opaque(s, cx - width, y, t, pitch, d, c, BG);
}

/// Dot-matrix text centred on `cx` with a tighter per-character advance of `adv` px (the SDK cell is 8 columns wide).
pub fn txt_adv<S: Surface>(s: &mut S, cx: i32, y: i32, t: &str, pitch: i32, d: i32, adv: i32, c: u16) {
    let n = t.chars().count() as i32;
    let x0 = cx - n * adv / 2;
    for (i, (b, ch)) in t.char_indices().enumerate() {
        dots(s, x0 + i as i32 * adv, y, &t[b..b + ch.len_utf8()], pitch, d, c);
    }
}
