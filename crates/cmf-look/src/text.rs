//! Text for canvas apps in the system font's family and at its sizes, with soft edges: what a label in the kit's fonts
//! is on an LVGL screen. `y` is the top of the line, as a label's. The pixels (inter.rs) are baked by `bake`, next to
//! this crate; an app carries only the faces it draws (26 KiB for `F32`, 15 KiB for `F24`).

pub use crate::inter::{F24, F32};
use cmf_wp2_ui::Surface;

pub struct Letter {
    pub at: u16,
    pub w: u8,
    pub h: u8,
    pub x: i8,
    pub y: i8,
    pub adv: u8,
}

/// Inter Medium at one size.
pub struct Face {
    /// The line's height.
    pub height: i32,
    pub codes: &'static [u16],
    pub letters: &'static [Letter],
    /// How much ink, 0..=3, 2 bits a pixel from the low end, a letter's rows without a gap, each letter from a whole
    /// byte.
    pub px: &'static [u8],
}

impl Face {
    fn letter(&self, c: char) -> &'static Letter {
        let find = |c: char| self.codes.binary_search(&u16::try_from(c as u32).unwrap_or(0)).ok();
        &self.letters[find(c).or_else(|| find('?')).unwrap_or(0)]
    }

    pub fn width(&self, s: &str) -> i32 {
        s.chars().map(|c| i32::from(self.letter(c).adv)).sum()
    }

    /// Draws `s` from `x` in `ink` on a ground of `on`; returns the x after it.
    pub fn draw(&self, sf: &mut impl Surface, mut x: i32, y: i32, s: &str, ink: i32, on: i32) -> i32 {
        for c in s.chars() {
            let l = self.letter(c);
            let w = i32::from(l.w);
            for row in 0..i32::from(l.h) {
                let ink_at = |i: i32| {
                    let n = (row * w + i) as usize;
                    self.px[usize::from(l.at) + n / 4] >> (2 * (n % 4)) & 3
                };
                let mut from = 0;
                while from < w {
                    let v = ink_at(from);
                    let to = (from + 1..w).find(|&i| ink_at(i) != v).unwrap_or(w);
                    if v > 0 {
                        let color = crate::glyph::mix(on as u16, ink as u16, [0, 5, 11, 16][usize::from(v)]);
                        sf.rect(x + i32::from(l.x) + from, y + i32::from(l.y) + row, to - from, 1, color);
                    }
                    from = to;
                }
            }
            x += i32::from(l.adv);
        }
        x
    }

    /// The longest start of `s` at most `w` px wide.
    fn clip<'a>(&self, s: &'a str, w: i32) -> &'a str {
        let mut at = 0;
        for (i, c) in s.char_indices() {
            at += i32::from(self.letter(c).adv);
            if at > w {
                return &s[..i];
            }
        }
        s
    }

    /// One line centred on `cx`, at most `w` px wide: what doesn't fit ends in dots.
    pub fn centre(&self, sf: &mut impl Surface, cx: i32, y: i32, w: i32, s: &str, ink: i32, on: i32) {
        if self.width(s) <= w {
            self.draw(sf, cx - self.width(s) / 2, y, s, ink, on);
            return;
        }
        let dots = "\u{2026}";
        let cut = self.clip(s, w - self.width(dots)).trim_end();
        let end = self.draw(sf, cx - (self.width(cut) + self.width(dots)) / 2, y, cut, ink, on);
        self.draw(sf, end, y, dots, ink, on);
    }

    /// `s` in lines of at most `w` px, broken at spaces; a word longer than a line is broken anywhere.
    pub fn lines<'a>(&'a self, s: &'a str, w: i32) -> impl Iterator<Item = &'a str> {
        let mut rest = s.trim();
        core::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let fits = self.clip(rest, w);
            let end = if fits.len() == rest.len() || rest[fits.len()..].starts_with(' ') {
                fits.len()
            } else {
                // at least one letter a line, or it would never end
                fits.rfind(' ').unwrap_or(fits.len()).max(rest.chars().next().map_or(0, char::len_utf8))
            };
            let line = &rest[..end];
            rest = rest[end..].trim_start();
            Some(line.trim_end())
        })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[test]
    fn wraps_at_spaces_and_inside_long_words() {
        let f = &F32;
        assert_eq!(f.lines("Add them on your phone", 200).collect::<Vec<_>>(), ["Add them on", "your phone"]);
        assert_eq!(f.lines("", 200).count(), 0);
        let long = "WWWWWWWWWWWWWWWWWWWW";
        assert!(f.lines(long, 100).all(|l| !l.is_empty() && f.width(l) <= 100));
        assert_eq!(f.lines(long, 100).map(str::len).sum::<usize>(), long.len());
        assert_eq!(f.lines(long, 1).count(), long.len());
    }

    #[test]
    fn every_letter_has_its_pixels() {
        for f in [&F32, &F24] {
            assert_eq!(f.codes.len(), f.letters.len());
            assert!(f.codes.is_sorted());
            for l in f.letters {
                assert!(usize::from(l.at) + (usize::from(l.w) * usize::from(l.h)).div_ceil(4) <= f.px.len());
            }
            assert_eq!(f.width("\u{1F600}"), f.width("?"));
        }
    }
}
