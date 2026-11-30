//! What the screens draw, through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Two screens:
//!
//! - the menu app ([`menu`]): the title, a status line, the nine instruments in a list the crown scrolls (name, price,
//!   change; the pinned one on the stock row grey) and a Refresh pill;
//! - the page next to the watch face ([`page`]): the pinned instrument big, four others under it, the status line.
//!
//! Stock colours (`cmf_wp2_app::stock`) and the system font; up and down in the status green and red the app guide
//! names. Each screen is drawn whole: it changes on a reply, a crown detent or a tap, never per frame.

use crate::format::{self, Line};
use crate::model::{INSTRUMENTS, Model, N, STALE_MIN, Status};
use cmf_wp2_app::stock;
use cmf_wp2_ui::color::{BLACK as BLACK_RGB, Rgb, rgb565};
use cmf_wp2_ui::draw::rrect;
use cmf_wp2_ui::geom::chord;
use cmf_wp2_ui::text::{big, big_width, centre, fitted, width};
use cmf_wp2_ui::{C, CHAR, SIZE, Surface};

pub const BLACK: u16 = stock::BLACK as u16;
pub const WHITE: u16 = stock::WHITE as u16;
pub const GREY: u16 = stock::GREY as u16;
pub const ACCENT: u16 = stock::ACCENT as u16;
pub const ROW_BG: u16 = stock::ROW_BG as u16;
/// Inactive parts: the scroll track.
pub const DIM: u16 = stock::LETTER_BG as u16;
/// Up and down: the status green and red of the app guide (herdr-agents).
pub const UP: u16 = rgb565(60, 220, 110);
pub const DOWN: u16 = rgb565(255, 80, 40);

// the menu
const TITLE_Y: i32 = 30;
const STATUS_Y: i32 = 62;
pub const LIST_TOP: i32 = 92;
pub const ROW_H: i32 = 60;
pub const ROWS: usize = 5;
const ROW_MARGIN: i32 = 10;
const PAD: i32 = 14;
pub const PILL_Y: i32 = 400;
const PILL_W: i32 = 160;
const PILL_H: i32 = 36;
const TRACK_X: i32 = 446;
const TRACK_Y: i32 = 196;
const TRACK_H: i32 = 74;

// the page
const NAME_Y: i32 = 62;
const PRICE_Y: i32 = 94;
const CHANGE_Y: i32 = 146;
pub const OTHERS_Y: i32 = 196;
pub const OTHER_H: i32 = 40;
pub const OTHERS: usize = 4;
const OTHER_MARGIN: i32 = 8;
const PAGE_STATUS_Y: i32 = 376;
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
            l.push(format::hhmm(at).as_str());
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

/// The change of `i`, right-aligned to end at `right`, with its arrow if `with_arrow`; its left x.
fn change_at(s: &mut impl Surface, m: &Model, i: usize, right: i32, y: i32, with_arrow: bool) -> i32 {
    let ch = m.change_text(i);
    let change = m.quotes[i].and_then(|q| q.change);
    let c = colour(change);
    let x = right - width(ch.as_str());
    s.text(x, y, ch.as_str(), c);
    match change {
        Some(v) if with_arrow && v != 0 => {
            arrow(s, x - 16, y + 2, 2, v > 0, c);
            x - 16
        }
        _ => x,
    }
}

fn clear(s: &mut impl Surface) {
    s.rect(0, 0, SIZE, SIZE, BLACK);
}

/// A centred line, cut at the circle.
fn line(s: &mut impl Surface, y: i32, t: &str, c: u16) {
    let (x0, x1) = chord(y, y + CHAR, 6);
    let cells = ((x1 - x0) / CHAR) as usize;
    let shown = cmf_wp2_ui::text::clip(t, cells).0;
    if shown.len() == t.len() {
        centre(s, C, y, t, c);
    } else {
        fitted(s, x0, y, t, cells, c);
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

/// One instrument in a menu row.
fn menu_item(s: &mut impl Surface, m: &Model, i: usize, r: usize, wall: i32) {
    let (y, x0, x1) = menu_row(r);
    if i == m.pinned {
        rrect(s, x0, y + 3, x1 - x0, ROW_H - 6, (ROW_H - 6) / 2, Rgb::from565(ROW_BG), BLACK_RGB);
    }
    let (l, rt) = (x0 + PAD + 8, x1 - PAD - 8);
    // line 1: the name, and the time of an old quote
    let mut name_cells = ((rt - l) / CHAR) as usize;
    if let Some(q) = m.quotes[i].filter(|q| wall - q.at > STALE_MIN) {
        let t = format::hhmm(q.at);
        s.text(rt - width(t.as_str()), y + 8, t.as_str(), DIM);
        name_cells = name_cells.saturating_sub(t.len() + 1);
    }
    fitted(s, l, y + 8, INSTRUMENTS[i].name, name_cells, GREY);
    // line 2: the price, the change and its arrow
    let price = m.price_text(i);
    let ch = m.change_text(i);
    let need = width(price.as_str()) + CHAR + width(ch.as_str());
    let with_arrow = need + 16 <= rt - l;
    let cx = change_at(s, m, i, rt, y + 34, with_arrow);
    let cells = ((cx - CHAR / 2 - l).max(0) / CHAR) as usize;
    fitted(s, l, y + 34, price.as_str(), cells, WHITE);
}

/// The menu screen.
pub fn menu(s: &mut impl Surface, m: &Model, ui: &Ui, wall: i32) {
    clear(s);
    centre(s, C, TITLE_Y, "Markets", ACCENT);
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
        // the scroll bar
        let thumb = TRACK_H * ROWS as i32 / N as i32;
        let at = TRACK_Y + (TRACK_H - thumb) * ui.scroll as i32 / (N - ROWS) as i32;
        s.rect(TRACK_X, TRACK_Y, 4, TRACK_H, DIM);
        s.rect(TRACK_X, at, 4, thumb, GREY);
    }
    let x = C - PILL_W / 2;
    rrect(s, x, PILL_Y, PILL_W, PILL_H, PILL_H / 2, Rgb::from565(ROW_BG), BLACK_RGB);
    let (t, c) = if m.busy() { ("Updating", GREY) } else { ("Refresh", WHITE) };
    centre(s, C, PILL_Y + (PILL_H - CHAR) / 2, t, c);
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

/// The largest scale (5 down to 2) at which `t` fits the circle from `y`.
fn fit_scale(t: &str, y: i32) -> i32 {
    for k in [5, 4, 3] {
        let (x0, x1) = chord(y, y + 8 * k, 10);
        if big_width(t, k) <= x1 - x0 {
            return k;
        }
    }
    2
}

/// The page next to the watch face.
pub fn page(s: &mut impl Surface, m: &Model, wall: i32) {
    clear(s);
    let p = m.pinned;
    line(s, NAME_Y, INSTRUMENTS[p].name, ACCENT);
    let price = m.price_text(p);
    let k = fit_scale(price.as_str(), PRICE_Y);
    let (x0, x1) = chord(PRICE_Y, PRICE_Y + 8 * k, 10);
    let shown = cmf_wp2_ui::text::clip(price.as_str(), ((x1 - x0) / (8 * k)) as usize).0;
    big(s, C - big_width(shown, k) / 2, PRICE_Y, shown, k, WHITE);
    let change = m.quotes[p].and_then(|q| q.change);
    if let Some(v) = change {
        let ch = format::change(v);
        let c = colour(change);
        let w = big_width(ch.as_str(), 3);
        let with = if v != 0 { 18 + 10 } else { 0 };
        let x = C - (w + with) / 2;
        if v != 0 {
            arrow(s, x, CHANGE_Y + 3, 3, v > 0, c);
        }
        big(s, x + with, CHANGE_Y, ch.as_str(), 3, c);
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

/// One of the others on the page: name, price if it fits, change.
fn page_item(s: &mut impl Surface, m: &Model, i: usize, r: usize) {
    let y = OTHERS_Y + r as i32 * OTHER_H;
    // as wide as the narrowest row, so the columns line up
    let (x0, x1) = chord(OTHERS_Y, OTHERS_Y + OTHERS as i32 * OTHER_H, OTHER_MARGIN);
    let ty = y + (OTHER_H - CHAR) / 2;
    let cells = ((x1 - x0) / CHAR) as usize;
    let (price, ch) = (m.price_text(i), m.change_text(i));
    let ins = &INSTRUMENTS[i];
    let n = |name: &str, with_price: bool| {
        name.len() + 1 + ch.len() + if with_price { 1 + price.len() } else { 0 }
    };
    let (name, with_price) = if n(ins.name, true) <= cells {
        (ins.name, true)
    } else if n(ins.short, true) <= cells {
        (ins.short, true)
    } else {
        (ins.name, false)
    };
    let cx = change_at(s, m, i, x1, ty, false);
    let mut right = cx - CHAR;
    if with_price || m.quotes[i].is_none() {
        let px = right - width(price.as_str());
        s.text(px, ty, price.as_str(), GREY);
        right = px - CHAR;
    }
    fitted(s, x0, ty, name, ((right - x0).max(0) / CHAR) as usize, WHITE);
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
