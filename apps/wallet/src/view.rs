//! A card: its title on top and its code on white, as bright as the panel draws. After the cards, the sync page.

use crate::card::{CARDS, Problem};
use crate::layout::{self, Place};
use crate::phone::State;
use crate::symbol::{Kind, Symbol};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

const DIM: Rgb = Rgb(140, 142, 140);
const WARN: Rgb = Rgb(255, 150, 110);
const DOT_OFF: Rgb = Rgb(190, 190, 190);
const BUTTON: Rgb = Rgb(48, 48, 50);
const TITLE_Y: i32 = 34;
const DOTS_Y: i32 = 84;
pub const BUTTON_BOX: (i32, i32, i32, i32) = (C - 110, 200, 220, 72);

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

/// Centred text, twice its size when that fits `most` px, else once, cut with an ellipsis.
fn text(s: &mut impl Surface, y: i32, most: i32, c: Rgb, t: &str) {
    sized(s, y, most, c, t, 2);
}

/// Centred text at most `k_max` times its size.
fn sized(s: &mut impl Surface, y: i32, most: i32, c: Rgb, t: &str, k_max: i32) {
    let k = if k_max >= 2 && font::width(t) * 2 <= most { 2 } else { 1 };
    let w = font::width(t).min(most / k) * k;
    font::fitted(&mut Scaled { s, x: C - w / 2, y, k }, 0, 0, t, most / k, c.rgb565());
}

fn dots(s: &mut impl Surface, at: usize, n: usize, bg: Rgb) {
    if n < 2 {
        return;
    }
    let step = 18;
    let x0 = C - step * (n as i32 - 1) / 2;
    for i in 0..n {
        let on = if bg == WHITE { BLACK } else { WHITE };
        let off = if bg == WHITE { DOT_OFF } else { Rgb(70, 70, 72) };
        draw::disc(s, x0 + step * i as i32, DOTS_Y, 5, if i == at { on } else { off }, bg);
    }
}

/// Card `at` of `pages` (the sync page included), its code already encoded into `sym` at `place`.
pub fn card(s: &mut impl Surface, title: &str, at: usize, pages: usize, code: Option<(&Symbol, Place)>) {
    s.rect(0, 0, SIZE, SIZE, WHITE.rgb565());
    text(s, TITLE_Y, 250, BLACK, title);
    dots(s, at, pages, WHITE);
    match code {
        Some((sym, p)) => modules(s, sym, p),
        None => text(s, 220, 340, BLACK, "Can't show this code"),
    }
}

fn modules(s: &mut impl Surface, sym: &Symbol, p: Place) {
    let black = BLACK.rgb565();
    for y in 0..sym.h {
        let mut from = 0;
        for x in 1..=sym.w {
            if x == sym.w || sym.get(x, y) != sym.get(from, y) {
                if sym.get(from, y) {
                    s.rect(p.x + from as i32 * p.m, p.y + y as i32 * p.row, (x - from) as i32 * p.m, p.row, black);
                }
                from = x;
            }
        }
    }
}

/// Where the code of `sym` goes.
pub fn place(sym: &Symbol) -> Option<Place> {
    match sym.kind {
        Kind::Code128 => layout::bars(sym.w),
        _ => layout::grid(sym.kind, sym.w, sym.h),
    }
}

/// The last page: Sync, how many cards the watch holds, what the last sync did and the first value it couldn't read.
pub fn sync(s: &mut impl Surface, cards: usize, pages: usize, state: State, problems: &[Option<Problem>; CARDS]) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    text(s, TITLE_Y, 250, WHITE, "Wallet");
    dots(s, pages - 1, pages, BLACK);
    let (x, y, w, h) = BUTTON_BOX;
    let busy = state == State::Busy;
    draw::rrect(s, x, y, w, h, h / 2, BUTTON, BLACK);
    font::centre(&mut Scaled { s, x: C, y: y + 14, k: 2 }, 0, 0, if busy { "Syncing" } else { "Sync" }, WHITE.rgb565());
    let mut line = Line::new();
    let status = match state {
        State::Done if cards == 0 => "No cards on the phone",
        State::Idle | State::Busy | State::Done => {
            line.number(cards as u32);
            line.text(if cards == 1 { " card" } else { " cards" });
            if state == State::Done {
                line.text(" synced");
            }
            line.as_str()
        }
        State::NoPhone => "Phone not found",
        State::Failed => "Sync failed",
    };
    text(s, 288, 360, DIM, status);
    if state != State::Done {
        return;
    }
    let mut bad = problems.iter().enumerate().filter_map(|(i, p)| p.map(|p| (i, p)));
    let Some((place, why)) = bad.next() else { return };
    let mut line = Line::new();
    line.text("Card ");
    line.number(place as u32 + 1);
    line.text(": ");
    line.text(why.text());
    sized(s, 344, 360, WARN, line.as_str(), 1);
    let more = bad.count();
    if more > 0 {
        let mut line = Line::new();
        line.text("and ");
        line.number(more as u32);
        line.text(" more");
        sized(s, 372, 300, WARN, line.as_str(), 1);
    }
}

struct Line {
    buf: [u8; 28],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Line { buf: [0; 28], len: 0 }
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

    fn on_screen(what: &str, paint: impl Fn(&mut Fb)) -> Vec<u16> {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        paint(&mut fb);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let c = fb.at(x, y);
                if c != 0 && c != WHITE.rgb565() {
                    assert!(geom::inside(x, y), "{what} at {x},{y}");
                }
            }
        }
        px
    }

    #[test]
    fn titles_and_codes_stay_on_the_round_screen() {
        let (mut sym, mut scratch) = (Symbol::new(), Symbol::new());
        assert!(qr::encode(b"0123456789", &mut sym, &mut scratch));
        let p = place(&sym).unwrap();
        for title in ["", "Gym", "Wwwwwwwwwwwwwwwwwwwwwwww"] {
            on_screen(title, |s| card(s, title, 0, 3, Some((&sym, p))));
        }
        assert!(code128::encode(b"29999012345678", &mut sym));
        let p = place(&sym).unwrap();
        on_screen("bars", |s| card(s, "Library", 1, 3, Some((&sym, p))));
        let (cols, _) = layout::pdf417(160).unwrap();
        assert!(pdf417::encode(&[b'M'; 160], cols, &mut sym));
        let p = place(&sym).unwrap();
        on_screen("pdf", |s| card(s, "Flight", 2, 3, Some((&sym, p))));
        on_screen("none", |s| card(s, "Odd", 0, 1, None));
        let mut problems = [None; CARDS];
        for st in [State::Idle, State::Busy, State::NoPhone, State::Failed, State::Done] {
            on_screen("sync", |s| sync(s, 7, 8, st, &problems));
        }
        problems[0] = Some(Problem::Draw);
        problems[6] = Some(Problem::Type);
        problems[7] = Some(Problem::Long);
        on_screen("problems", |s| sync(s, 0, 1, State::Done, &problems));
    }
}
