//! The room with whoever is here, and the empty one.

use crate::cafe::{Cafe, Guest, LAMP_FULL};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, font};

const DIM: Rgb = Rgb(140, 142, 140);
const WOOD: Rgb = Rgb(139, 90, 60);
const CUSHION: Rgb = Rgb(217, 79, 79);
const HEART: Rgb = Rgb(243, 166, 180);

const PET_X: i32 = 105;
const PET_Y: i32 = 108;
const DOT: i32 = 16;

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

// the lower the lamp, the darker and warmer everything gets: blue goes first, then green, like a room at night
fn lit(c: Rgb, lamp: u8) -> u16 {
    let lamp = i32::from(lamp);
    let light = 31 + lamp * 23;
    let dim = |v: u8, share: i32| ((i32::from(v) * light * share + 5_000) / 10_000).min(255) as u8;
    Rgb(dim(c.0, 100), dim(c.1, 79 + lamp * 7), dim(c.2, 40 + lamp * 20)).rgb565()
}

fn picture(s: &mut impl Surface, guest: &Guest, first: usize, lamp: u8) {
    for (y, row) in guest.rows[first..first + 16].iter().enumerate() {
        let dot = |x: i32| (row >> (60 - 4 * x)) as usize & 15;
        let mut from = 0;
        for x in 1..=16 {
            if x == 16 || dot(x) != dot(from) {
                if let Some(c) = dot(from).checked_sub(1).and_then(|n| guest.colors.get(n)) {
                    s.rect(PET_X + from * DOT, PET_Y + y as i32 * DOT, (x - from) * DOT, DOT, lit(*c, lamp));
                }
                from = x;
            }
        }
    }
}

fn heart(s: &mut impl Surface, n: i32, lamp: u8) {
    let x = 103 + n * 22;
    let c = lit(HEART, lamp);
    s.rect(x, 84, 6, 6, c);
    s.rect(x + 12, 84, 6, 6, c);
    s.rect(x, 90, 18, 4, c);
    s.rect(x + 6, 94, 6, 6, c);
}

pub fn draw(s: &mut impl Surface, cafe: &Cafe) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let Some(guest) = &cafe.guest else {
        text(s, 190, 2, 400, WHITE, "Nobody here yet");
        text(s, 250, 1, 400, DIM, "Open Slumber Cafe on your iPhone,");
        text(s, 280, 1, 400, DIM, "pick someone and tap");
        text(s, 310, 1, 400, WHITE, "Take them with you");
        return;
    };
    let lamp = cafe.lamp.min(LAMP_FULL);
    // the lamp itself glows as long as it is on
    let shade = if lamp > 0 { Rgb(255, 190 + lamp * 8, 70 + lamp * 12) } else { Rgb(84, 64, 48) }.rgb565();
    s.rect(380, 214, 32, 10, shade);
    s.rect(374, 224, 44, 22, shade);
    s.rect(393, 246, 6, 108, lit(WOOD, lamp));
    s.rect(380, 354, 32, 10, lit(WOOD, lamp));
    s.rect(89, 364, 288, 12, lit(CUSHION, lamp));
    picture(s, guest, if cafe.asleep { 32 } else if cafe.shut { 16 } else { 0 }, lamp);
    if !cafe.asleep {
        for n in 0..i32::from(cafe.pets) {
            heart(s, n, lamp);
        }
    }
    text(s, 380, 2, 250, if lamp > 1 { WHITE } else { DIM }, guest.name());
    if cafe.asleep {
        let n = cafe.tucked();
        let mut line = Line::new();
        line.text("Tucked in ").number(n.into()).text(if n == 1 { " time" } else { " times" });
        text(s, 424, 1, 220, DIM, line.as_str());
    }
}

struct Line {
    buf: [u8; 24],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Line { buf: [0; 24], len: 0 }
    }

    fn text(&mut self, t: &str) -> &mut Self {
        for &b in t.as_bytes() {
            if let Some(to) = self.buf.get_mut(self.len) {
                *to = b;
                self.len += 1;
            }
        }
        self
    }

    fn number(&mut self, n: u32) -> &mut Self {
        if n > 9 {
            self.number(n / 10);
        }
        let digit = [b'0' + (n % 10) as u8];
        self.text(core::str::from_utf8(&digit).unwrap_or(""))
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cafe::{PETS, tests::visit};
    use cmf_wp2_ui::{Fb, geom};

    fn on_screen(what: &str, cafe: &Cafe) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        draw(&mut fb, cafe);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || (geom::inside(x, y) && y > 32), "{what} at {x},{y}");
            }
        }
    }

    #[test]
    fn everything_stays_on_the_round_screen() {
        on_screen("nobody", &Cafe::new());
        for name in ["Biscuit", "Wwwwwwwwwwwwwwwwwwwwwwww"] {
            let mut cafe = Cafe::new();
            visit(&mut cafe, 30, u16::MAX - 1, name);
            for _ in 0..=PETS {
                on_screen(name, &cafe);
                cafe.pet();
            }
        }
    }
}
