//! What the screens draw, through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Three screens:
//!
//! - the menu app's list ([`menu`]): the title, a status line, the headlines in a list the crown scrolls (each
//!   wrapped to up to 3 lines, a grey line of points, comments and age under it), the stock round scroll bar and a
//!   Refresh pill;
//! - a story ([`detail`]), opened by a tap: its whole title and its numbers; the crown steps to the next one;
//! - the page next to the watch face ([`page`]): "Top on HN" and three headlines of two lines each, a tap shows the
//!   next three.
//!
//! Text is Inter (`cmf_wp2_ui::font`, the system font's family) in the stock colours (`cmf_wp2_app::stock`), all of it
//! below the loader's status bar (the time, about 72 px wide, centred at y 4) and inside the round panel. Each screen
//! is drawn whole: it changes on a reply, a crown detent, a tap or the clock, never per frame.

use crate::format::{self, Line};
use crate::model::{Clock, Model, STALE_MIN, Status};
use crate::parse::{N, Story};
use cmf_wp2_app::stock;
use cmf_wp2_ui::color::{BLACK as BLACK_RGB, Rgb};
use cmf_wp2_ui::draw::{rrect, scroll_bar};
use cmf_wp2_ui::font::{self, HEIGHT, width};
use cmf_wp2_ui::geom::chord;
use cmf_wp2_ui::{C, SIZE, Surface};

pub const BLACK: u16 = stock::BLACK as u16;
pub const WHITE: u16 = stock::WHITE as u16;
pub const GREY: u16 = stock::GREY as u16;
pub const ACCENT: u16 = stock::ACCENT as u16;
pub const ROW_BG: u16 = stock::ROW_BG as u16;

/// Between two lines of a title.
pub const LINE_H: i32 = 25;
/// The meta line under a title, and the room it takes.
const META_GAP: i32 = 2;
pub const META_H: i32 = 26;

// the menu: clear of the loader's status bar
const TITLE_Y: i32 = 38;
const STATUS_Y: i32 = 66;
pub const LIST_TOP: i32 = 98;
pub const LIST_BOTTOM: i32 = 392;
/// Between two stories of the list, a thin rule in the middle.
pub const ITEM_GAP: i32 = 14;
const LIST_MARGIN: i32 = 28;
pub const MENU_LINES: usize = 3;
pub const PILL_Y: i32 = 400;
const PILL_W: i32 = 160;
const PILL_H: i32 = 36;

// a story
const DETAIL_HEAD_Y: i32 = 38;
const DETAIL_TOP: i32 = 72;
const DETAIL_BOTTOM: i32 = 392;
const DETAIL_LINE_H: i32 = 27;
pub const DETAIL_LINES: usize = 6;
const DETAIL_MARGIN: i32 = 22;
const DETAIL_NUM_H: i32 = 28;

// the page
const PAGE_TITLE_Y: i32 = 44;
pub const PAGE_TOP: i32 = 82;
const PAGE_BOTTOM: i32 = 350;
pub const PAGE_PER: usize = 3;
const PAGE_LINES: usize = 2;
const PAGE_MARGIN: i32 = 20;
const PAGE_GAP: i32 = 14;
const PAGE_STATUS_Y: i32 = 362;
const DOTS_Y: i32 = 398;

/// What the menu app shows besides the data.
pub struct Ui {
    /// The first story of the list.
    pub scroll: usize,
    /// The story open, if one is.
    pub detail: Option<usize>,
    /// The page's three stories: `group · PAGE_PER` on.
    pub group: usize,
}

impl Ui {
    pub const fn new() -> Ui {
        Ui { scroll: 0, detail: None, group: 0 }
    }

    /// One crown detent: the list scrolls by a story, a story open steps to the next; `true` if anything moved.
    pub fn crown(&mut self, m: &Model, delta: i16) -> bool {
        let step = delta.signum() as i32;
        if let Some(i) = self.detail {
            let j = (i as i32 + step).clamp(0, m.count.max(1) as i32 - 1) as usize;
            self.detail = Some(j);
            return j != i;
        }
        let s = (self.scroll as i32 + step).clamp(0, max_scroll(m) as i32) as usize;
        let moved = s != self.scroll;
        self.scroll = s;
        moved
    }

    /// After the stories changed: nothing out of range.
    pub fn fit(&mut self, m: &Model) {
        self.scroll = self.scroll.min(max_scroll(m));
        if self.detail.is_some_and(|i| i >= m.count) {
            self.detail = None;
        }
        if self.group >= groups(m) {
            self.group = 0;
        }
    }
}

/// What a tap hit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Nothing,
    /// Open this story.
    Open(usize),
    /// Close the story.
    Back,
    Refresh,
    /// The page's next three.
    Next,
}

/// The status line and its colour: the phone's answer if something is wrong, else when the headlines are from.
pub fn status(m: &Model, wall: i32) -> (Line, u16) {
    let with_time = |s: &str| {
        let mut l = Line::of(s);
        if let Some(at) = m.fetched {
            l.push(" ");
            l.push(format::hhmm(at, m.hours()).as_str());
        }
        l
    };
    let stale = m.fetched.is_some_and(|at| wall - at > STALE_MIN);
    match m.status {
        Status::Ask => (Line::of("Allow on phone"), ACCENT),
        Status::Denied => (Line::of("Off in Companion"), ACCENT),
        _ if m.busy() => (Line::of("Updating..."), GREY),
        // old headlines on screen matter more than why the phone didn't answer
        _ if stale => (with_time("Stale"), ACCENT),
        _ if m.silent() => (with_time("No phone"), GREY),
        Status::Failed => (with_time("Can't load"), GREY),
        _ if m.fetched.is_none() => (Line::of("No news yet"), GREY),
        _ => (with_time("Updated"), GREY),
    }
}

/// Everything the clock changes on a screen: the status line and every story's age. When it changes the screen is
/// drawn again.
pub fn clock_key(m: &Model, clock: Clock) -> (Line, [u32; N]) {
    let mut ages = [0; N];
    for (a, s) in ages.iter_mut().zip(m.stories()) {
        *a = format::age_key(clock.age(s.time));
    }
    (status(m, clock.wall).0, ages)
}

/// The phone needs the user before there is anything to show: the lines that say what to do.
fn help(m: &Model) -> Option<&'static [&'static str]> {
    if m.count > 0 {
        return None;
    }
    match m.status {
        Status::Ask => Some(&["On your phone, open", "FMC Companion", "> Apps > Tech News", "and allow it"]),
        Status::Denied => Some(&["Turned off on phone.", "Turn it on in", "FMC Companion", "> Apps > Tech News"]),
        _ => None,
    }
}

/// Nothing yet and nothing wrong: where the headlines come from.
const EMPTY: &[&str] = &["Headlines come from", "your phone through", "FMC Companion"];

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

fn lines(s: &mut impl Surface, top: i32, ls: &[&str], c: u16) {
    for (k, t) in ls.iter().enumerate() {
        line(s, top + k as i32 * 30, t, c);
    }
}

/// A title in at most `max` lines of `px` (≤ 6); the last one keeps the rest, to draw with [`font::fitted`].
pub fn wrap<'a>(title: &'a str, px: i32, max: usize) -> ([&'a str; DETAIL_LINES], usize) {
    let mut out = [""; DETAIL_LINES];
    let n = font::wrap(title, px, &mut out[..max.min(DETAIL_LINES)]);
    (out, n.max(1))
}

/// The meta line that fits `px`: with the comments, or without.
fn meta_text(st: &Story, clock: Clock, px: i32) -> Line {
    let full = format::meta(st.points, st.comments, clock.age(st.time));
    if width(full.as_str()) <= px { full } else { format::meta(st.points, None, clock.age(st.time)) }
}

/// A headline from (x, y): its lines in white, then the meta in grey. Returns the y under it.
fn headline(s: &mut impl Surface, st: &Story, x: i32, y: i32, px: i32, max: usize, clock: Clock) -> i32 {
    let (ls, n) = wrap(st.title(), px, max);
    for (k, t) in ls[..n].iter().enumerate() {
        font::fitted(s, x, y + k as i32 * LINE_H, t, px, WHITE);
    }
    let my = y + n as i32 * LINE_H + META_GAP;
    font::fitted(s, x, my, meta_text(st, clock, px).as_str(), px, GREY);
    y + n as i32 * LINE_H + META_H
}

/// The height of a headline wrapped to `max` lines of `px`.
fn headline_h(st: &Story, px: i32, max: usize) -> i32 {
    wrap(st.title(), px, max).1 as i32 * LINE_H + META_H
}

/// The list's text box: (left, right), as wide as its narrowest row so every line starts at one x.
pub fn list_box() -> (i32, i32) {
    chord(LIST_TOP, LIST_BOTTOM, LIST_MARGIN)
}

fn list_px() -> i32 {
    let (x0, x1) = list_box();
    x1 - x0
}

/// The stories the list shows from `scroll`: (story, top y, height), as many as fit whole.
pub fn menu_layout(m: &Model, scroll: usize) -> ([(usize, i32, i32); N], usize) {
    let mut out = [(0, 0, 0); N];
    let (mut n, mut y) = (0, LIST_TOP);
    for i in scroll..m.count {
        let h = headline_h(&m.stories[i], list_px(), MENU_LINES);
        if y + h > LIST_BOTTOM && n > 0 {
            break;
        }
        out[n] = (i, y, h);
        n += 1;
        y += h + ITEM_GAP;
    }
    (out, n)
}

/// The last scroll that still fills the list: the stories from it to the end fit.
pub fn max_scroll(m: &Model) -> usize {
    let mut room = LIST_BOTTOM - LIST_TOP + ITEM_GAP;
    let mut s = m.count;
    while s > 0 {
        let h = headline_h(&m.stories[s - 1], list_px(), MENU_LINES) + ITEM_GAP;
        if h > room {
            break;
        }
        room -= h;
        s -= 1;
    }
    s.min(m.count.saturating_sub(1))
}

fn pill(s: &mut impl Surface, t: &str, c: u16) {
    let x = C - PILL_W / 2;
    rrect(s, x, PILL_Y, PILL_W, PILL_H, PILL_H / 2, Rgb::from565(ROW_BG), BLACK_RGB);
    font::centre(s, C, PILL_Y + (PILL_H - HEIGHT) / 2 + 1, t, c);
}

/// The menu app: the list, or the story open.
pub fn menu(s: &mut impl Surface, m: &Model, ui: &Ui, clock: Clock) {
    if let Some(i) = ui.detail.filter(|&i| i < m.count) {
        detail(s, m, i, clock);
        return;
    }
    clear(s);
    font::centre(s, C, TITLE_Y, "Tech News", ACCENT);
    let (st, c) = status(m, clock.wall);
    line(s, STATUS_Y, st.as_str(), c);
    if let Some(h) = help(m) {
        lines(s, LIST_TOP + 50, h, WHITE);
    } else if m.count == 0 {
        lines(s, LIST_TOP + 64, EMPTY, GREY);
    } else {
        let (x0, x1) = list_box();
        let (items, n) = menu_layout(m, ui.scroll);
        for (k, &(i, y, h)) in items[..n].iter().enumerate() {
            headline(s, &m.stories[i], x0, y, x1 - x0, MENU_LINES, clock);
            if k + 1 < n {
                s.rect(x0, y + h + ITEM_GAP / 2 - 1, x1 - x0, 1, ROW_BG);
            }
        }
        let max = max_scroll(m);
        scroll_bar(s, ui.scroll as i32, max as i32, n as i32, BLACK_RGB);
    }
    let (t, c) = if m.busy() { ("Updating", GREY) } else { ("Refresh", WHITE) };
    pill(s, t, c);
}

/// What a tap at (x, y) on the menu app hit.
pub fn menu_hit(m: &Model, ui: &Ui, _x: i32, y: i32) -> Hit {
    if ui.detail.is_some() {
        return Hit::Back;
    }
    if y >= PILL_Y - 4 {
        return Hit::Refresh;
    }
    if help(m).is_some() {
        return Hit::Nothing;
    }
    let (items, n) = menu_layout(m, ui.scroll);
    for &(i, top, h) in &items[..n] {
        // the gap around a story belongs to it
        if (top - ITEM_GAP / 2..top + h + ITEM_GAP / 2).contains(&y) {
            return Hit::Open(i);
        }
    }
    Hit::Nothing
}

/// The text box of a story's title: as wide as its narrowest line.
pub fn detail_box() -> (i32, i32) {
    chord(DETAIL_TOP, DETAIL_TOP + DETAIL_LINES as i32 * DETAIL_LINE_H, DETAIL_MARGIN)
}

/// One story: "3 of 8", its whole title centred, its points, comments and age, the Back pill.
pub fn detail(s: &mut impl Surface, m: &Model, i: usize, clock: Clock) {
    clear(s);
    let st = &m.stories[i];
    let mut head = Line::new();
    head.uint(i as u64 + 1, 1);
    head.push(" of ");
    head.uint(m.count as u64, 1);
    font::centre(s, C, DETAIL_HEAD_Y, head.as_str(), ACCENT);
    let (x0, x1) = detail_box();
    let (ls, n) = wrap(st.title(), x1 - x0, DETAIL_LINES);
    let nums = [
        (format::points(st.points, false), WHITE),
        (st.comments.map_or(Line::new(), format::comments), GREY),
        (format::age_long(clock.age(st.time)), GREY),
    ];
    let shown = nums.iter().filter(|(l, _)| !l.is_empty()).count() as i32;
    // the block centred between the head and the pill
    let block = n as i32 * DETAIL_LINE_H + 14 + shown * DETAIL_NUM_H;
    let mut y = ((DETAIL_TOP + DETAIL_BOTTOM) / 2 - block / 2).max(DETAIL_TOP);
    for t in &ls[..n] {
        // only the last line can be too wide (it keeps the rest): cut with "…"
        if width(t) > x1 - x0 {
            font::fitted(s, x0, y, t, x1 - x0, WHITE);
        } else {
            font::centre(s, C, y, t, WHITE);
        }
        y += DETAIL_LINE_H;
    }
    y += 14;
    for (l, c) in nums.iter().filter(|(l, _)| !l.is_empty()) {
        line(s, y, l.as_str(), *c);
        y += DETAIL_NUM_H;
    }
    pill(s, "Back", WHITE);
}

/// How many threes of stories the page has.
pub fn groups(m: &Model) -> usize {
    m.count.div_ceil(PAGE_PER).max(1)
}

/// The page's text box.
pub fn page_box() -> (i32, i32) {
    chord(PAGE_TOP, PAGE_BOTTOM, PAGE_MARGIN)
}

/// The page next to the watch face: three headlines, the status line, a dot per three.
pub fn page(s: &mut impl Surface, m: &Model, ui: &Ui, clock: Clock) {
    clear(s);
    font::centre(s, C, PAGE_TITLE_Y, "Top on HN", ACCENT);
    if let Some(h) = help(m) {
        lines(s, PAGE_TOP + 50, h, WHITE);
    } else if m.count == 0 {
        lines(s, PAGE_TOP + 64, EMPTY, GREY);
    } else {
        let (x0, x1) = page_box();
        let from = (ui.group * PAGE_PER).min(m.count);
        let shown = m.stories().iter().skip(from).take(PAGE_PER);
        // the three centred in their band
        let block: i32 = shown.clone().map(|st| headline_h(st, x1 - x0, PAGE_LINES) + PAGE_GAP).sum::<i32>() - PAGE_GAP;
        let mut y = PAGE_TOP + ((PAGE_BOTTOM - PAGE_TOP - block) / 2).max(0);
        for st in shown {
            if y + headline_h(st, x1 - x0, PAGE_LINES) > PAGE_BOTTOM {
                break;
            }
            y = headline(s, st, x0, y, x1 - x0, PAGE_LINES, clock) + PAGE_GAP;
        }
    }
    let (st, c) = status(m, clock.wall);
    line(s, PAGE_STATUS_Y, st.as_str(), c);
    let g = groups(m);
    if g > 1 && m.count > 0 {
        dots(s, g, ui.group);
    }
}

/// The stock page dots, side by side: a white pill for the current one, grey dots for the others.
fn dots(s: &mut impl Surface, n: usize, at: usize) {
    let w = (n as i32 - 1) * (stock::DOT + stock::DOT_GAP) + stock::DOT_ON;
    let mut x = C - w / 2;
    for k in 0..n {
        let (dw, c) = if k == at { (stock::DOT_ON, WHITE) } else { (stock::DOT, GREY) };
        rrect(s, x, DOTS_Y, dw, stock::DOT, stock::DOT / 2, Rgb::from565(c), BLACK_RGB);
        x += dw + stock::DOT_GAP;
    }
}

/// A tap on the page: the next three, when there are more.
pub fn page_hit(m: &Model) -> Hit {
    if groups(m) > 1 && m.count > 0 { Hit::Next } else { Hit::Nothing }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
