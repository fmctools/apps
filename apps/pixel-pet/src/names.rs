// Naming the cat: a wheel of names, turned with the crown or a finger. The middle one is picked.

use crate::view::{INK, PANEL, RED, RIM};
use cmf_wp2_ui::color::BLACK;
use cmf_wp2_ui::draw::rrect;
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

/// The save has the index: only ever add at the end.
pub const NAMES: [&str; 100] = [
    "Pixel", "Miso", "Mochi", "Luna", "Simba", "Biscuit", "Pepper", "Ginger", "Shadow", "Whiskers",
    "Noodle", "Tofu", "Sushi", "Peanut", "Waffles", "Pickles", "Cookie", "Muffin", "Pancake", "Dumpling",
    "Bean", "Olive", "Mango", "Peach", "Plum", "Kiwi", "Coco", "Cocoa", "Mocha", "Latte",
    "Chai", "Toffee", "Caramel", "Honey", "Maple", "Nutmeg", "Clove", "Basil", "Sage", "Poppy",
    "Daisy", "Lily", "Willow", "Ivy", "Hazel", "Clover", "Fern", "Bamboo", "Pebble", "Pearl",
    "Ruby", "Jade", "Onyx", "Amber", "Opal", "Storm", "Misty", "Snowy", "Frost", "Sunny",
    "Star", "Nova", "Comet", "Cosmo", "Orbit", "Astro", "Rocket", "Ziggy", "Gizmo", "Widget",
    "Bit", "Byte", "Glitch", "Turbo", "Dash", "Bolt", "Zorro", "Ninja", "Bandit", "Rascal",
    "Boots", "Socks", "Mittens", "Patches", "Smokey", "Ash", "Tiger", "Leo", "Oscar", "Felix",
    "Milo", "Oreo", "Chloe", "Bella", "Cleo", "Loki", "Thor", "Zeus", "Kiki", "Momo",
];

const PITCH: i32 = 62;
/// A finger that moved less is a tap.
const SLOP: i32 = 14;

pub struct Wheel {
    pub at: usize,
    /// where the finger went down, and the name in the middle then
    down: Option<(i32, i32, usize)>,
    dragged: bool,
}

fn turned(at: usize, by: i32) -> usize {
    (at as i32 + by).rem_euclid(NAMES.len() as i32) as usize
}

impl Wheel {
    pub fn new(at: usize) -> Wheel {
        Wheel { at: turned(at, 0), down: None, dragged: false }
    }

    pub fn turn(&mut self, d: i32) {
        self.at = turned(self.at, d);
    }

    pub fn down(&mut self, x: i32, y: i32) {
        (self.down, self.dragged) = (Some((x, y, self.at)), false);
    }

    pub fn drag(&mut self, x: i32, y: i32) {
        if let Some((x0, y0, at)) = self.down {
            self.dragged |= (x - x0).abs().max((y - y0).abs()) > SLOP;
            if self.dragged {
                self.at = turned(at, (y0 - y + PITCH / 2).div_euclid(PITCH));
            }
        }
    }

    /// The finger is up: true if it tapped the middle name. A tap on another one brings it there.
    pub fn up(&mut self, x: i32, y: i32) -> bool {
        self.drag(x, y);
        if self.down.take().is_none() || self.dragged {
            return false;
        }
        let row = (y - C + PITCH / 2).div_euclid(PITCH);
        if row.abs() <= 2 {
            self.turn(row);
        }
        row == 0
    }
}

/// `all`: the screen has something else on it.
pub fn draw(sf: &mut impl Surface, at: usize, all: bool) {
    if all {
        sf.rect(0, 0, SIZE, SIZE, 0);
        font::centre(sf, C, 48, "Name your cat", INK.rgb565());
        font::centre(sf, C, 398, "Tap or press to pick", RIM.rgb565());
    }
    for row in -2..=2i32 {
        let (name, y) = (NAMES[turned(at, row)], C + row * PITCH);
        let (scale, c) = [(4, INK), (3, RIM), (2, RIM)][row.unsigned_abs() as usize];
        if row == 0 {
            rrect(sf, 73, y - 29, 320, 58, 29, RED, BLACK);
            rrect(sf, 75, y - 27, 316, 54, 27, PANEL, RED);
        } else {
            sf.rect(110, y - 16, 246, 32, 0);
        }
        text::big(sf, C - text::big_width(name, scale) / 2, y - 4 * scale, name, scale, c.rgb565());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    #[test]
    fn names_fit_and_differ() {
        for (i, n) in NAMES.iter().enumerate() {
            assert!((1..=8).contains(&n.len()) && n.is_ascii(), "{n}");
            assert!(!NAMES[..i].contains(n), "{n} twice");
        }
    }

    #[test]
    fn fingers() {
        let mut w = Wheel::new(5);
        w.down(C, C);
        assert!(w.up(C + 3, C - 3), "a tap in the middle picks");
        w.down(C, C + PITCH);
        assert!(!w.up(C, C + PITCH));
        assert_eq!(w.at, 6, "one below comes to the middle");
        w.down(C, 350);
        w.drag(C, 350 - 2 * PITCH);
        assert_eq!(w.at, 8);
        w.drag(C, 350);
        assert!(!w.up(C, 350), "back where it began is still a drag");
        assert_eq!(w.at, 6);
        w.down(60, C);
        assert!(!w.up(400, C), "the swipe back picks nothing");
        assert!(!w.up(C, C), "the lift of the tap that opened it");
        w.turn(-7);
        assert_eq!(w.at, 99, "round it goes");
    }

    #[test]
    fn partial_is_full_and_inside_the_circle() {
        let (mut p, mut q) = (vec![0; (SIZE * SIZE) as usize], vec![0; (SIZE * SIZE) as usize]);
        draw(&mut Fb::new(&mut p), 0, true);
        for at in (0..NAMES.len()).chain([50, 0]) {
            draw(&mut Fb::new(&mut p), at, false);
            draw(&mut Fb::new(&mut q), at, true);
            assert!(p == q, "{at}");
            for (i, c) in p.iter().enumerate() {
                let (x, y) = (i as i32 % SIZE - C, i as i32 / SIZE - C);
                assert!(*c == 0 || x * x + y * y < 228 * 228);
            }
        }
    }
}
