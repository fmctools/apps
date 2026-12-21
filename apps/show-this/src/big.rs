//! The system font drawn `k` times its size, for text read from arm's length.

use cmf_wp2_ui::{Surface, font};

/// Draws each rect of the font `k` times as big, from (`x`, `y`).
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

pub fn width(t: &str, k: i32) -> i32 {
    font::width(t) * k
}

/// `t` at `k` times the size from (`x`, `y`); returns the x after it.
pub fn draw(s: &mut impl Surface, x: i32, y: i32, t: &str, k: i32, c: u16) -> i32 {
    font::draw(&mut Scaled { s, x, y, k }, 0, 0, t, c);
    x + width(t, k)
}

/// `t` at `k` times the size, centred on `cx`.
pub fn centre(s: &mut impl Surface, cx: i32, y: i32, t: &str, k: i32, c: u16) {
    draw(s, cx - width(t, k) / 2, y, t, k, c);
}
