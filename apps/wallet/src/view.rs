//! The pages: a card with its title on top and its code on white, as bright as the panel draws, or a black page that
//! says why there is none. They scroll up and down with the stock pager's dots; the text, the empty state and the dots
//! are the native kit's (`cmf_look::canvas`). The app is a canvas one because no stock widget draws a code: a QR code
//! as an image takes more than the app's 128 KiB.

use crate::card::Problem;
use crate::layout::{self, Place};
use crate::phone::State;
use crate::symbol::{Kind, Symbol};
use cmf_look::text::F32;
use cmf_look::{BLACK, Glyph, WHITE, canvas};
use cmf_wp2_ui::{C, SIZE, Surface};

const TITLE_Y: i32 = 48;
/// The round screen's width at the title's top, less a margin.
const TITLE_W: i32 = 270;
/// The stock pager's grey dots, and what they are on white.
const DOT_ON_BLACK: i32 = cmf_wp2_app::stock::LETTER_BG;
const DOT_ON_WHITE: i32 = 0xBDF7;

pub enum Page<'a> {
    /// Its code already encoded, at its place; `None` can't be drawn on this screen.
    Card(&'a str, Option<(&'a Symbol, Place)>),
    /// The first place whose value isn't a card, why, and how many more there are.
    Problem(usize, Problem, usize),
    /// No cards: what the last sync did.
    Empty(State),
}

/// Draws `dy` px lower, cut to the screen: a page on its way in or out.
struct Shifted<'a, S> {
    s: &'a mut S,
    dy: i32,
}

impl<S: Surface> Surface for Shifted<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        let (from, to) = ((y + self.dy).max(0), (y + self.dy + h).min(SIZE));
        if from < to {
            self.s.rect(x, from, w, to - from, c);
        }
    }

    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}

/// Page `p`, `dy` px below its place.
pub fn page(s: &mut impl Surface, p: &Page, dy: i32) {
    let s = &mut Shifted { s, dy };
    match *p {
        Page::Card(title, code) => card(s, title, code),
        Page::Problem(place, why, more) => {
            clear(s, BLACK);
            let mut line = Line::new();
            line.text("Card ");
            line.number(place as u32 + 1);
            line.text(": ");
            line.text(why.text());
            let mut note = Line::new();
            if more > 0 {
                note.text("And ");
                note.number(more as u32);
                note.text(" more. ");
            }
            note.text(if more > 0 { "Fix them in FMC Companion" } else { "Fix it in FMC Companion" });
            canvas::empty(s, Glyph::Alert, line.as_str(), note.as_str());
        }
        Page::Empty(state) => {
            clear(s, BLACK);
            match state {
                State::Idle | State::Busy => {
                    let _ = canvas::lines(s, &F32, C - F32.height / 2, "Getting your cards", 400, F32.height, WHITE);
                }
                State::Done => canvas::empty(s, Glyph::Plus, "No cards yet", "Add them in FMC Companion"),
                State::NoPhone => canvas::empty(s, Glyph::Alert, "Phone not found", "Open FMC Companion on your phone"),
                State::Failed => canvas::empty(s, Glyph::Alert, "Sync failed", "Wallet will try again"),
            }
        }
    }
}

fn clear(s: &mut impl Surface, c: i32) {
    s.rect(0, 0, SIZE, SIZE, c as u16);
}

fn card(s: &mut impl Surface, title: &str, code: Option<(&Symbol, Place)>) {
    let Some((sym, p)) = code else {
        clear(s, WHITE);
        F32.centre(s, C, TITLE_Y, TITLE_W, title, BLACK, WHITE);
        F32.centre(s, C, C - F32.height / 2, 400, "Can't show this code", BLACK, WHITE);
        return;
    };
    // white around the code, then the code with its own white: a page on the move never shows a blank code
    let (w, h) = (sym.w as i32 * p.m, sym.h as i32 * p.row);
    let white = WHITE as u16;
    s.rect(0, 0, SIZE, p.y, white);
    s.rect(0, p.y, p.x, h, white);
    s.rect(p.x + w, p.y, SIZE - p.x - w, h, white);
    s.rect(0, p.y + h, SIZE, SIZE - p.y - h, white);
    F32.centre(s, C, TITLE_Y, TITLE_W, title, BLACK, WHITE);
    for y in 0..sym.h {
        let mut from = 0;
        for x in 1..=sym.w {
            if x == sym.w || sym.get(x, y) != sym.get(from, y) {
                let c = if sym.get(from, y) { BLACK } else { WHITE } as u16;
                s.rect(p.x + from as i32 * p.m, p.y + y as i32 * p.row, (x - from) as i32 * p.m, p.row, c);
                from = x;
            }
        }
    }
}

/// The stock pager's dots over page `at` of `n`; `white` is a card's ground.
pub fn dots(s: &mut impl Surface, at: usize, n: usize, white: bool) {
    if white {
        canvas::page_dots(s, at, n, BLACK, DOT_ON_WHITE, WHITE);
    } else {
        canvas::page_dots(s, at, n, WHITE, DOT_ON_BLACK, BLACK);
    }
}

/// Where the code of `sym` goes.
pub fn place(sym: &Symbol) -> Option<Place> {
    match sym.kind {
        Kind::Code128 => layout::bars(sym.w),
        _ => layout::grid(sym.kind, sym.w, sym.h),
    }
}

struct Line {
    buf: [u8; 48],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Line { buf: [0; 48], len: 0 }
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
        self.text(core::str::from_utf8(&[b'0' + (n % 10) as u8]).unwrap_or(""));
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{code128, pdf417, qr};
    use cmf_wp2_ui::{Fb, geom};

    fn drawn(paint: impl Fn(&mut Fb)) -> Vec<u16> {
        let mut px = vec![0x1234u16; (SIZE * SIZE) as usize];
        paint(&mut Fb::new(&mut px));
        px
    }

    /// Everything but the ground is on the round screen, and no pixel is left from before.
    fn on_screen(what: &str, p: &Page) {
        let ground = if matches!(p, Page::Card(..)) { WHITE } else { BLACK } as u16;
        let px = drawn(|s| page(s, p, 0));
        for y in 0..SIZE {
            for x in 0..SIZE {
                let c = px[(y * SIZE + x) as usize];
                assert_ne!(c, 0x1234, "{what} leaves {x},{y}");
                assert!(c == ground || geom::inside(x, y), "{what} at {x},{y}");
            }
        }
    }

    #[test]
    fn titles_and_codes_stay_on_the_round_screen() {
        let (mut sym, mut scratch) = (Symbol::new(), Symbol::new());
        assert!(qr::encode(b"0123456789", &mut sym, &mut scratch));
        let p = place(&sym).unwrap();
        for title in ["", "Gym", "Wwwwwwwwwwwwwwwwwwwwwwww"] {
            on_screen(title, &Page::Card(title, Some((&sym, p))));
        }
        assert!(code128::encode(b"29999012345678", &mut sym));
        let p = place(&sym).unwrap();
        on_screen("bars", &Page::Card("Library", Some((&sym, p))));
        let (cols, _) = layout::pdf417(160).unwrap();
        assert!(pdf417::encode(&[b'M'; 160], cols, &mut sym));
        let p = place(&sym).unwrap();
        on_screen("pdf", &Page::Card("Flight", Some((&sym, p))));
        on_screen("none", &Page::Card("Odd", None));
        for st in [State::Idle, State::Busy, State::NoPhone, State::Failed, State::Done] {
            on_screen("empty", &Page::Empty(st));
        }
        for why in [Problem::Type, Problem::Code, Problem::Long, Problem::Draw] {
            on_screen("problem", &Page::Problem(7, why, 7));
        }
    }

    #[test]
    fn two_pages_on_the_move_fill_the_screen() {
        let mut sym = Symbol::new();
        assert!(code128::encode(b"29999012345678", &mut sym));
        let p = place(&sym).unwrap();
        let card = Page::Card("Library", Some((&sym, p)));
        let still = drawn(|s| page(s, &card, 0));
        for by in [1, 100, 233, 465] {
            let px = drawn(|s| {
                page(s, &card, -by);
                page(s, &Page::Empty(State::Done), SIZE - by);
            });
            assert!(!px.contains(&0x1234), "{by}");
            let cut = (by * SIZE) as usize;
            assert_eq!(px[..px.len() - cut], still[cut..], "{by}");
        }
    }
}
