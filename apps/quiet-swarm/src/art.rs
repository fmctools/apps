//! The almond branch: bark and blossom as a table of small rects, worked out when the app is built. It enters from
//! the lower left rim and ends past the middle; two twigs go up from it. The table is also what repairs the picture
//! where a bee has flown across it.

use cmf_wp2_ui::color::rgb565;
use cmf_wp2_ui::{C, Surface};

const BARK: u16 = rgb565(104, 68, 42);
const BARK_LIT: u16 = rgb565(146, 102, 66);
const PETAL: u16 = rgb565(252, 232, 234);
const PETAL_PINK: u16 = rgb565(244, 182, 198);
const HEART: u16 = rgb565(196, 72, 112);
const BUD: u16 = rgb565(226, 120, 152);

#[derive(Clone, Copy)]
pub struct Piece {
    pub x: i16,
    pub y: i16,
    pub w: u8,
    pub h: u8,
    pub c: u16,
}

const MAX: usize = 320;

pub struct Art {
    pieces: [Piece; MAX],
    n: usize,
}

const fn on_screen(x: i32, y: i32) -> bool {
    let (dx, dy) = (2 * x + 1 - 2 * C, 2 * y + 1 - 2 * C);
    dx * dx + dy * dy <= 4 * C * C
}

impl Art {
    const fn put(mut self, x: i32, y: i32, w: i32, h: i32, c: u16) -> Art {
        // a piece that would poke over the rim is left out
        if w > 0 && h > 0 && on_screen(x, y) && on_screen(x + w - 1, y) && on_screen(x, y + h - 1) && on_screen(x + w - 1, y + h - 1) {
            assert!(self.n < MAX);
            self.pieces[self.n] = Piece { x: x as i16, y: y as i16, w: w as u8, h: h as u8, c };
            self.n += 1;
        }
        self
    }

    /// A limb that runs mostly sideways, in columns 4 px wide: lit bark on top, darker below.
    const fn limb(mut self, from: (i32, i32), to: (i32, i32), thick: (i32, i32)) -> Art {
        let mut x = from.0;
        while x < to.0 {
            let y = from.1 + (to.1 - from.1) * (x - from.0) / (to.0 - from.0);
            let t = thick.0 + (thick.1 - thick.0) * (x - from.0) / (to.0 - from.0);
            let lit = (t + 2) / 3;
            self = self.put(x, y - t / 2, 4, lit, BARK_LIT);
            self = self.put(x, y - t / 2 + lit, 4, t - lit, BARK);
            x += 4;
        }
        self
    }

    /// A twig that runs mostly upward, in rows 3 px high.
    const fn twig(mut self, from: (i32, i32), to: (i32, i32), thick: (i32, i32)) -> Art {
        let mut y = from.1;
        while y > to.1 {
            let x = from.0 + (to.0 - from.0) * (from.1 - y) / (from.1 - to.1);
            let t = thick.0 + (thick.1 - thick.0) * (from.1 - y) / (from.1 - to.1);
            self = self.put(x - t / 2, y - 3, t, 3, BARK);
            y -= 3;
        }
        self
    }

    /// Five petals around a rose middle, 16 px across.
    const fn blossom(self, x: i32, y: i32, c: u16) -> Art {
        let (x, y) = (x - 8, y - 8);
        self.put(x + 5, y, 6, 6, c)
            .put(x, y + 4, 6, 6, c)
            .put(x + 10, y + 4, 6, 6, c)
            .put(x + 2, y + 10, 6, 6, c)
            .put(x + 8, y + 10, 6, 6, c)
            .put(x + 6, y + 6, 4, 4, HEART)
    }

    const fn bud(self, x: i32, y: i32) -> Art {
        self.put(x - 2, y - 3, 5, 5, BUD).put(x - 1, y + 2, 3, 2, BARK)
    }
}

const fn build() -> Art {
    let art = Art { pieces: [Piece { x: 0, y: 0, w: 0, h: 0, c: 0 }; MAX], n: 0 };
    art.limb((14, 324), (110, 297), (13, 10))
        .limb((110, 297), (200, 274), (10, 7))
        .limb((200, 274), (264, 267), (7, 5))
        .limb((264, 267), (322, 250), (5, 3))
        .twig((142, 286), (176, 232), (6, 3))
        .twig((232, 268), (270, 224), (5, 2))
        .blossom(178, 224, PETAL)
        .blossom(160, 252, PETAL_PINK)
        .blossom(272, 216, PETAL_PINK)
        .blossom(252, 240, PETAL)
        .blossom(328, 246, PETAL)
        .blossom(296, 248, PETAL_PINK)
        .blossom(206, 262, PETAL)
        .blossom(118, 284, PETAL_PINK)
        .blossom(84, 296, PETAL)
        .bud(140, 276)
        .bud(190, 240)
        .bud(228, 258)
        .bud(310, 240)
        .bud(56, 304)
}

static ART: Art = build();

pub fn pieces() -> &'static [Piece] {
    &ART.pieces[..ART.n]
}

pub fn draw(s: &mut impl Surface) {
    for p in pieces() {
        s.rect(i32::from(p.x), i32::from(p.y), i32::from(p.w), i32::from(p.h), p.c);
    }
}

/// Puts back what belongs in `[x0, y0, x1, y1)`: black, and the parts of the branch inside it.
pub fn restore(s: &mut impl Surface, [x0, y0, x1, y1]: [i32; 4]) {
    s.rect(x0, y0, x1 - x0, y1 - y0, 0);
    for p in pieces() {
        let (px, py) = (i32::from(p.x), i32::from(p.y));
        let (ax, ay) = (px.max(x0), py.max(y0));
        let (bx, by) = ((px + i32::from(p.w)).min(x1), (py + i32::from(p.h)).min(y1));
        if ax < bx && ay < by {
            s.rect(ax, ay, bx - ax, by - ay, p.c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, SIZE, geom};

    #[test]
    fn the_branch_is_on_the_round_screen_and_comes_in_from_the_left_rim() {
        assert!(pieces().len() > 100 && pieces().len() < MAX);
        let left = pieces().iter().map(|p| i32::from(p.x)).min().unwrap();
        assert!(left < 30, "{left}");
        for p in pieces() {
            let (x, y) = (i32::from(p.x), i32::from(p.y));
            assert!(geom::inside(x, y) && geom::inside(x + i32::from(p.w) - 1, y + i32::from(p.h) - 1));
            assert!((200..340).contains(&y), "{y}");
        }
    }

    #[test]
    fn restoring_a_box_gives_back_exactly_what_was_there() {
        let mut clean = vec![0u16; (SIZE * SIZE) as usize];
        draw(&mut Fb::new(&mut clean));
        for b in [[150, 240, 190, 270], [0, 280, 60, 340], [240, 200, 300, 300], [300, 60, 340, 100]] {
            let mut px = clean.clone();
            let mut fb = Fb::new(&mut px);
            fb.rect(b[0] - 5, b[1] - 5, b[2] - b[0] + 3, b[3] - b[1] + 3, 0x1234);
            restore(&mut fb, [b[0] - 5, b[1] - 5, b[2], b[3]]);
            assert!(px == clean, "{b:?}");
        }
    }
}
