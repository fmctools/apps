//! The member card, and the screen before there is one.

use crate::card::Card;
use crate::qr::{self, SIDE};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

const DIM: Rgb = Rgb(140, 142, 140);
/// For the ring only; letters stay white.
const SAGE: Rgb = Rgb(125, 152, 142);

const MODULE: i32 = 8;
const PAPER: i32 = (SIDE as i32 + 4) * MODULE;
const PAPER_X: i32 = (SIZE - PAPER) / 2;
const PAPER_Y: i32 = 237 - PAPER / 2;

/// Draws text `k` times its size.
struct Scaled<'a, S> {
    s: &'a mut S,
    x: i32,
    y: i32,
    k: i32,
}

impl<S: Surface> Surface for Scaled<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        self.s.rect(self.x + x * self.k, self.y + y * self.k, w * self.k, h * self.k, c);
    }

    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}

/// Centered text, cut with an ellipsis at `most` px.
fn text(s: &mut impl Surface, y: i32, k: i32, most: i32, c: Rgb, t: &str) {
    let (_, cut) = font::clip(t, most / k);
    let w = if cut { most } else { font::width(t) * k };
    font::fitted(&mut Scaled { s, x: C - w / 2, y, k }, 0, 0, t, most / k, c.rgb565());
}

pub fn nobody(s: &mut impl Surface) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    text(s, 150, 3, 380, WHITE, "Moody Teas");
    text(s, 250, 2, 420, DIM, "Sign in on your phone");
}

pub fn card(s: &mut impl Surface, card: &Card) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    draw::ring(s, C, C, C - 8, C, SAGE, BLACK);
    let name = card.name.as_str();
    text(s, 62, 2, 300, WHITE, if name.is_empty() { "Moody Teas" } else { name });
    let Some(grid) = qr::encode(&card.code) else { return };
    s.rect(PAPER_X, PAPER_Y, PAPER, PAPER, WHITE.rgb565());
    for (y, row) in grid.iter().enumerate() {
        let mut from = 0;
        for x in 1..=SIDE {
            if x == SIDE || row >> x & 1 != row >> from & 1 {
                if row >> from & 1 == 1 {
                    let (px, py) = (PAPER_X + (from as i32 + 2) * MODULE, PAPER_Y + (y as i32 + 2) * MODULE);
                    s.rect(px, py, (x - from) as i32 * MODULE, MODULE, BLACK.rgb565());
                }
                from = x;
            }
        }
    }
    let mut line = Line::new();
    if let Some(n) = card.leaves {
        text(s, 362, 2, 300, WHITE, leaves(n, &mut line));
    }
}

fn leaves(n: u32, line: &mut Line) -> &str {
    line.number(n);
    line.text(if n == 1 { " leaf" } else { " leaves" });
    line.as_str()
}

struct Line {
    buf: [u8; 20],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Line { buf: [0; 20], len: 0 }
    }

    fn text(&mut self, t: &str) {
        for &b in t.as_bytes() {
            if let Some(to) = self.buf.get_mut(self.len) {
                *to = b;
                self.len += 1;
            }
        }
    }

    fn number(&mut self, n: u32) {
        if n > 9 {
            self.number(n / 10);
        }
        let digit = [b'0' + (n % 10) as u8];
        self.text(core::str::from_utf8(&digit).unwrap_or(""));
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{MOST, Name, tests::TEST};
    use cmf_wp2_ui::{Fb, geom};

    fn on_screen(what: &str, paint: impl Fn(&mut Fb)) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        paint(&mut fb);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let ring = (x - C).pow(2) + (y - C).pow(2) >= (C - 10).pow(2);
                assert!(fb.at(x, y) == 0 || ring || (geom::inside(x, y) && y > 32), "{what} at {x},{y}");
            }
        }
    }

    #[test]
    fn everything_stays_on_the_round_screen() {
        on_screen("nobody", |s| nobody(s));
        for name in ["", "Jordan", "Wwwwwwwwwwwwwwwwwwwwwwww"] {
            let c = Card { code: *TEST, leaves: Some(MOST), name: Name::new(name.as_bytes()).unwrap() };
            on_screen(name, |s| card(s, &c));
        }
    }
}
