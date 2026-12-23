//! What the screens draw, through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Two screens:
//!
//! - the menu app ([`menu`]): the title, a status line, the nine instruments in a list the crown scrolls (name and
//!   price, the change under the price; the pinned one on the stock row grey), the stock round scroll bar and a
//!   Refresh pill;
//! - the page next to the watch face ([`page`]): the pinned instrument's price big in dot-matrix figures (the
//!   watch's own style for big numbers), four others under it, the status line.
//!
//! Text is Inter (`cmf_wp2_ui::font`, the system font's family) in the stock colours (`cmf_wp2_app::stock`); up and
//! down in the status green and red the app guide names. Each screen is drawn whole: it changes on a reply, a crown
//! detent or a tap, never per frame.

use crate::format::{self, Line};
use crate::model::{INSTRUMENTS, Model, N, STALE_MIN, Status};
use cmf_wp2_app::stock;
use cmf_wp2_ui::color::{BLACK as BLACK_RGB, Rgb, rgb565};
use cmf_wp2_ui::draw::{rrect, scroll_bar};
use cmf_wp2_ui::font::{self, HEIGHT, width};
use cmf_wp2_ui::geom::chord;
use cmf_wp2_ui::{C, SIZE, Surface};

pub const BLACK: u16 = stock::BLACK as u16;
pub const WHITE: u16 = stock::WHITE as u16;
pub const GREY: u16 = stock::GREY as u16;
pub const ACCENT: u16 = stock::ACCENT as u16;
pub const ROW_BG: u16 = stock::ROW_BG as u16;
/// Up and down: the status green and red of the app guide (herdr-agents).
pub const UP: u16 = rgb565(60, 220, 110);
pub const DOWN: u16 = rgb565(255, 80, 40);

/// The change's arrow: a triangle `6 · ARROW_U` px square, `ARROW_GAP` px before the change.
const ARROW_U: i32 = 2;
const ARROW_GAP: i32 = 5;
/// Between two texts on one line.
const GAP: i32 = 12;

// the menu: clear of the loader's status bar (the time, centred at y 4)
const TITLE_Y: i32 = 38;
const STATUS_Y: i32 = 66;
pub const LIST_TOP: i32 = 94;
pub const ROW_H: i32 = 60;
pub const ROWS: usize = 5;
const ROW_MARGIN: i32 = 10;
const PAD: i32 = 22;
pub const PILL_Y: i32 = 400;
const PILL_W: i32 = 160;
const PILL_H: i32 = 36;

// the page
const NAME_Y: i32 = 52;
/// The pinned price: dot-matrix figures, the largest pitch from [`PITCHES`] that fits.
pub const PRICE_Y: i32 = 84;
const PITCHES: [i32; 5] = [6, 5, 4, 3, 2];
const CHANGE_Y: i32 = 146;
pub const OTHERS_Y: i32 = 190;
pub const OTHER_H: i32 = 40;
pub const OTHERS: usize = 4;
const OTHER_MARGIN: i32 = 8;
const PAGE_STATUS_Y: i32 = 370;
/// The instruments under the pinned one, in this order: indices and coins mixed.
const PAGE_ORDER: [usize; N] = [0, 6, 1, 7, 2, 3, 4, 5, 8];

/// What the menu shows besides the data.
pub struct Ui {
    pub scroll: usize,
}

impl Ui {
    pub const fn new() -> Ui {
        Ui { scroll: 0 }
    }

    /// One crown detent; `true` if the list moved.
    pub fn crown(&mut self, delta: i16) -> bool {
        let s = (self.scroll as i32 + delta.signum() as i32).clamp(0, (N - ROWS) as i32) as usize;
        let moved = s != self.scroll;
        self.scroll = s;
        moved
    }
}

/// What a tap hit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Nothing,
    /// Pin this instrument.
    Pin(usize),
    Refresh,
}

/// The status line and its colour: the phone's answer if something is wrong, else when the quotes are from.
pub fn status(m: &Model, wall: i32) -> (Line, u16) {
    let newest = m.newest();
    let with_time = |s: &str| {
        let mut l = Line::of(s);
        if let Some(at) = newest {
            l.push(" ");
            l.push(format::hhmm(at, m.hours()).as_str());
        }
        l
    };
    if m.status.contains(&Status::Ask) {
        (Line::of("Allow on phone"), ACCENT)
    } else if m.status.contains(&Status::Denied) {
        (Line::of("Off in Companion"), ACCENT)
    } else if m.silent() {
        (with_time("No phone"), GREY)
    } else if m.running() {
        (Line::of("Updating..."), GREY)
    } else if m.status.contains(&Status::Failed) {
        (with_time("Can't load"), GREY)
    } else {
        match newest {
            None => (Line::of("No prices yet"), GREY),
            Some(at) if wall - at > STALE_MIN => (with_time("Stale"), ACCENT),
            Some(_) => (with_time("Updated"), GREY),
        }
    }
}

/// Every input of a screen besides the model's quotes: the status line and which quotes are stale. When it changes
/// with the clock the screen is drawn again.
pub fn clock_key(m: &Model, wall: i32) -> (Line, u16) {
    let mut stale = 0u16;
    for (i, q) in m.quotes.iter().enumerate() {
        if q.is_some_and(|q| wall - q.at > STALE_MIN) {
            stale |= 1 << i;
        }
    }
    (status(m, wall).0, stale)
}

/// The phone needs the user before there is anything to show: the lines that say what to do.
fn help(m: &Model) -> Option<&'static [&'static str]> {
    if m.any() {
        return None;
    }
    if m.status.contains(&Status::Ask) {
        Some(&["On your phone, open", "FMC Companion", "> Apps > Markets", "and allow it"])
    } else if m.status.contains(&Status::Denied) {
        Some(&["Turned off on phone.", "Turn it on in", "FMC Companion", "> Apps > Markets"])
    } else {
        None
    }
}

fn colour(change: Option<i32>) -> u16 {
    match change {
        Some(c) if c > 0 => UP,
        Some(c) if c < 0 => DOWN,
        _ => GREY,
    }
}

/// A triangle `6 · u` px square at (x, y), pointing up or down.
fn arrow(s: &mut impl Surface, x: i32, y: i32, u: i32, up: bool, c: u16) {
    for k in 0..6 {
        let w = (k + 1) * u;
        let row = if up { k } else { 5 - k };
        s.rect(x + (6 * u - w) / 2, y + row * u, w, u, c);
    }
}

/// The room the change of `i` takes: its text, and the arrow before it if `with_arrow`.
fn change_width(m: &Model, i: usize, with_arrow: bool) -> i32 {
    let ch = m.change_text(i);
    let arrowed = with_arrow && m.quotes[i].and_then(|q| q.change).is_some_and(|v| v != 0);
    width(ch.as_str()) + if arrowed { 6 * ARROW_U + ARROW_GAP } else { 0 }
}

/// The change of `i`, right-aligned to end at `right`, with its arrow if `with_arrow`; its left x.
fn change_at(s: &mut impl Surface, m: &Model, i: usize, right: i32, y: i32, with_arrow: bool) -> i32 {
    let ch = m.change_text(i);
    let change = m.quotes[i].and_then(|q| q.change);
    let c = colour(change);
    let x = right - width(ch.as_str());
    font::draw(s, x, y, ch.as_str(), c);
    match change {
        Some(v) if with_arrow && v != 0 => {
            let ax = x - ARROW_GAP - 6 * ARROW_U;
            arrow(s, ax, y + 2, ARROW_U, v > 0, c);
            ax
        }
        _ => x,
    }
}

fn clear(s: &mut impl Surface) {
    s.rect(0, 0, SIZE, SIZE, BLACK);
}

/// A centred line, cut at the circle.
fn line(s: &mut impl Surface, y: i32, t: &str, c: u16) {
    let (x0, x1) = chord(y - 4, y + HEIGHT, 8);
    if width(t) <= x1 - x0 {
        font::centre(s, C, y, t, c);
    } else {
        font::fitted(s, x0, y, t, x1 - x0, c);
    }
}

fn lines(s: &mut impl Surface, top: i32, ls: &[&str]) {
    for (k, t) in ls.iter().enumerate() {
        line(s, top + k as i32 * 30, t, WHITE);
    }
}

/// The row band of visible row `r` of the menu: (y, x0, x1). Every row is as wide as the narrowest, so the names,
/// prices and changes line up in columns.
pub fn menu_row(r: usize) -> (i32, i32, i32) {
    let y = LIST_TOP + r as i32 * ROW_H;
    let (x0, x1) = chord(LIST_TOP, LIST_TOP + ROWS as i32 * ROW_H, ROW_MARGIN);
    (y, x0, x1)
}

/// The text box of a menu row: (left, right) inside the row's pill.
pub fn menu_text(r: usize) -> (i32, i32) {
    let (_, x0, x1) = menu_row(r);
    (x0 + PAD, x1 - PAD)
}

/// One instrument in a menu row: the name and the price on line 1, the time of an old quote and the change under
/// the price on line 2. Prices and changes are right-aligned.
fn menu_item(s: &mut impl Surface, m: &Model, i: usize, r: usize, wall: i32) {
    let (y, x0, x1) = menu_row(r);
    if i == m.pinned {
        rrect(s, x0, y + 3, x1 - x0, ROW_H - 6, (ROW_H - 6) / 2, Rgb::from565(ROW_BG), BLACK_RGB);
    }
    let (l, rt) = menu_text(r);
    let (y1, y2) = (y + 8, y + 32);
    // line 1: the price, right; the name in what is left
    let price = m.price_text(i);
    let pw = width(price.as_str());
    if pw > rt - l {
        font::fitted(s, l, y1, price.as_str(), rt - l, WHITE);
    } else {
        font::draw(s, rt - pw, y1, price.as_str(), WHITE);
        font::fitted(s, l, y1, INSTRUMENTS[i].name, rt - pw - GAP - l, WHITE);
    }
    // line 2: the change and its arrow, right; the time of an old quote, left
    let with_arrow = change_width(m, i, true) <= rt - l;
    let cx = change_at(s, m, i, rt, y2, with_arrow);
    if let Some(q) = m.quotes[i].filter(|q| wall - q.at > STALE_MIN) {
        font::fitted(s, l, y2, format::hhmm(q.at, m.hours()).as_str(), cx - GAP - l, GREY);
    }
}

/// The menu screen.
pub fn menu(s: &mut impl Surface, m: &Model, ui: &Ui, wall: i32) {
    clear(s);
    font::centre(s, C, TITLE_Y, "Markets", ACCENT);
    let (st, c) = status(m, wall);
    line(s, STATUS_Y, st.as_str(), c);
    if let Some(h) = help(m) {
        lines(s, LIST_TOP + 60, h);
    } else {
        for r in 0..ROWS {
            let i = ui.scroll + r;
            if i < N {
                menu_item(s, m, i, r, wall);
            }
        }
        scroll_bar(s, ui.scroll as i32, (N - ROWS) as i32, ROWS as i32, BLACK_RGB);
    }
    let x = C - PILL_W / 2;
    rrect(s, x, PILL_Y, PILL_W, PILL_H, PILL_H / 2, Rgb::from565(ROW_BG), BLACK_RGB);
    let (t, c) = if m.busy() { ("Updating", GREY) } else { ("Refresh", WHITE) };
    font::centre(s, C, PILL_Y + (PILL_H - HEIGHT) / 2 + 1, t, c);
}

/// What a tap at (x, y) on the menu hit.
pub fn menu_hit(m: &Model, ui: &Ui, _x: i32, y: i32) -> Hit {
    if y >= PILL_Y - 4 {
        return Hit::Refresh;
    }
    if help(m).is_some() || y < LIST_TOP || y >= LIST_TOP + ROWS as i32 * ROW_H {
        return Hit::Nothing;
    }
    let i = ui.scroll + ((y - LIST_TOP) / ROW_H) as usize;
    if i < N { Hit::Pin(i) } else { Hit::Nothing }
}

/// The instruments under the pinned one on the page.
pub fn others(m: &Model) -> [usize; OTHERS] {
    let mut out = [0; OTHERS];
    let mut it = PAGE_ORDER.iter().copied().filter(|&i| i != m.pinned);
    for o in out.iter_mut() {
        *o = it.next().unwrap_or(0);
    }
    out
}

/// Dot-matrix figures, set tighter than [`cmf_wp2_ui::text::dots`]: a digit takes its 8 columns (7 lit, 1 gap), a
/// comma or a point only its lit columns and a gap, so "7,344.73" doesn't fall apart. The x offset of the glyph's
/// cell from the pen and the advance, in pitches.
fn dot_cell(ch: char) -> (i32, i32) {
    match ch {
        ',' => (-1, 4),
        '.' => (-2, 3),
        _ => (0, 8),
    }
}

/// Width of `t` in dot-matrix figures at `pitch`, without the gap after the last one.
pub fn dot_width(t: &str, pitch: i32) -> i32 {
    let n: i32 = t.chars().map(|ch| dot_cell(ch).1).sum();
    (n - 1).max(0) * pitch
}

/// `t` in dot-matrix figures from `x`.
fn dot_text(s: &mut impl Surface, x: i32, y: i32, t: &str, pitch: i32, dot: i32, c: u16) {
    let mut x = x;
    let mut b = [0u8; 4];
    for ch in t.chars() {
        let (off, adv) = dot_cell(ch);
        cmf_wp2_ui::text::dots(s, x + off * pitch, y, ch.encode_utf8(&mut b), pitch, dot, c);
        x += adv * pitch;
    }
}

/// The dot of a pitch: about two thirds of it, a clear gap between dots as on the stock charging screen's clock.
pub fn dot_size(pitch: i32) -> i32 {
    ((2 * pitch + 2) / 3).min(pitch - 1).max(1)
}

/// The largest pitch at which `t` fits the circle from `y`, and how much of `t` shows at it (cut only below the
/// smallest pitch).
pub fn fit_pitch(t: &str, y: i32) -> (i32, &str) {
    let room = |p: i32| {
        let (x0, x1) = chord(y, y + 8 * p, 10);
        x1 - x0
    };
    for p in PITCHES {
        if dot_width(t, p) <= room(p) {
            return (p, t);
        }
    }
    let p = PITCHES[PITCHES.len() - 1];
    let mut end = t.len();
    while end > 0 && (!t.is_char_boundary(end) || dot_width(&t[..end], p) > room(p)) {
        end -= 1;
    }
    (p, &t[..end])
}

/// The page next to the watch face.
pub fn page(s: &mut impl Surface, m: &Model, wall: i32) {
    clear(s);
    let p = m.pinned;
    line(s, NAME_Y, INSTRUMENTS[p].name, ACCENT);
    let price = m.price_text(p);
    let (pitch, shown) = fit_pitch(price.as_str(), PRICE_Y);
    // the figures are 7 rows high: centred in the band of the largest pitch
    let y = PRICE_Y + (PITCHES[0] - pitch) * 7 / 2;
    dot_text(s, C - dot_width(shown, pitch) / 2, y, shown, pitch, dot_size(pitch), WHITE);
    if m.quotes[p].and_then(|q| q.change).is_some() {
        let right = C + change_width(m, p, true) / 2;
        change_at(s, m, p, right, CHANGE_Y, true);
    }
    if let Some(h) = help(m) {
        lines(s, OTHERS_Y + 10, h);
    } else {
        for (r, &i) in others(m).iter().enumerate() {
            page_item(s, m, i, r);
        }
    }
    let (st, c) = status(m, wall);
    line(s, PAGE_STATUS_Y, st.as_str(), c);
}

/// The text box of the others on the page: as wide as the narrowest row, so the columns line up.
pub fn page_text() -> (i32, i32) {
    chord(OTHERS_Y, OTHERS_Y + OTHERS as i32 * OTHER_H, OTHER_MARGIN)
}

/// The room the change column keeps: prices end at one x, changes at another.
fn change_column() -> i32 {
    width("+0.00%")
}

/// One of the others on the page: name, price if it fits (right-aligned), change (right-aligned).
fn page_item(s: &mut impl Surface, m: &Model, i: usize, r: usize) {
    let y = OTHERS_Y + r as i32 * OTHER_H;
    let (x0, x1) = page_text();
    let ty = y + (OTHER_H - HEIGHT) / 2 + 1;
    let (price, ch) = (m.price_text(i), m.change_text(i));
    let ins = &INSTRUMENTS[i];
    let cw = width(ch.as_str()).max(change_column());
    let pw = width(price.as_str());
    let fits = |name: &str| width(name) + GAP + pw + GAP + cw <= x1 - x0;
    let (name, with_price) = if fits(ins.name) {
        (ins.name, true)
    } else if fits(ins.short) {
        (ins.short, true)
    } else {
        (ins.name, m.quotes[i].is_none())
    };
    change_at(s, m, i, x1, ty, false);
    let mut right = x1 - cw - GAP;
    if with_price {
        let px = right - pw;
        font::draw(s, px, ty, price.as_str(), GREY);
        right = px - GAP;
    }
    font::fitted(s, x0, ty, name, right - x0, WHITE);
}

/// What a tap at (x, y) on the page hit: one of the others pins it, anything else refreshes.
pub fn page_hit(m: &Model, _x: i32, y: i32) -> Hit {
    let r = (y - OTHERS_Y).div_euclid(OTHER_H);
    if help(m).is_none() && (0..OTHERS as i32).contains(&r) {
        return Hit::Pin(others(m)[r as usize]);
    }
    Hit::Refresh
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
