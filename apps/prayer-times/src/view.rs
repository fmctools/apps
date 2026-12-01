//! The screens, through `cmf_wp2_ui::Surface` so host tests see the watch's pixels.
//!
//! A screen is a short list of [`Part`]s (texts, dot-matrix figures, pills, the scroll bar) that a builder fills from
//! the model. [`View::show`] compares it with what is on the panel and repaints only the parts that changed (and
//! what they overlap): once a minute that is the countdown, painted dot over dot without a clear, so the page next
//! to the face does not blink. A new screen is drawn whole.
//!
//! Look: black, the system font's family (`cmf_wp2_ui::font`, Inter 20 px) for all text, the countdown in the
//! watch's dot-matrix figures, the stock colours (`cmf_wp2_app::stock`): white text, grey for what has passed or
//! explains, the accent for the next prayer, the stock row grey under it. Nothing in the top 30 px (the loader's
//! status bar) and everything inside the round panel (tests).
//!
//! ```text
//! Main (menu)                         Page (next to the face)            Settings
//!  y  44 "Asr in" (accent)             y  48 "Asr in" (accent)            y  44 "Settings" (tap: back)
//!  y  70 countdown dots, pitch 8       y  76 countdown dots, pitch 9      y  96..376 five rows of 56,
//!  y 150..354 six rows of 34:          y 160 "at 15:26"                        label left, value right,
//!         name left, time right        y 200..320 the day's remaining          "-" value "+" to step
//!         (next on a pill)                    times, rows of 40           right edge: the scroll bar
//!  y 370 Hijri date, y 398 date        y 344 Hijri date, y 372 date
//! ```

use crate::model::{self, Location, Plan, Settings, HIGH_LAT_NAMES, HIJRI_MAX, METHOD_NAMES, NAMES, TUNE_MAX};
use crate::text::{countdown, hhmm, Text};
use cmf_wp2_app::stock;
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::draw::{rrect, scroll_bar};
use cmf_wp2_ui::font::{self, HEIGHT};
use cmf_wp2_ui::text::dots_opaque;
use cmf_wp2_ui::{Surface, C, SIZE};

pub const BG: u16 = stock::BLACK as u16;
pub const WHITE: u16 = stock::WHITE as u16;
pub const GREY: u16 = stock::GREY as u16;
pub const ACCENT: u16 = stock::ACCENT as u16;
pub const ROW_BG: u16 = stock::ROW_BG as u16;

pub type Str = Text<24>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Centre,
    Right,
}

/// One thing on a screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    None,
    /// Inter text from, around or up to `x`; `y` is where its caps start (minus 2).
    Text { x: i16, y: i16, align: Align, c: u16, s: Str },
    /// Dot-matrix figures centred on `cx`: each font pixel a dot every `pitch` px.
    Dots { cx: i16, y: i16, pitch: u8, c: u16, s: Text<8> },
    /// The stock row pill.
    Pill { x: i16, y: i16, w: i16, h: i16, c: u16 },
    /// The stock round scroll bar.
    Bar { at: u8, max: u8, view: u8 },
}

type Box4 = (i32, i32, i32, i32);

fn dot_size(pitch: i32) -> i32 {
    pitch - pitch / 3
}

/// Left x of dot-matrix `s` centred on `cx` (whole columns, so the same length always lands on the same grid).
fn dots_x(cx: i32, s: &str, pitch: i32) -> i32 {
    let cols = 8 * s.chars().count() as i32;
    cx - (cols - 1) / 2 * pitch
}

impl Part {
    fn text(x: i32, y: i32, align: Align, c: u16, s: &str) -> Part {
        Part::Text { x: x as i16, y: y as i16, align, c, s: Str::from(s) }
    }

    fn centre(y: i32, c: u16, s: &str) -> Part {
        Part::text(C, y, Align::Centre, c, s)
    }

    fn left_x(x: i32, align: Align, s: &str) -> i32 {
        match align {
            Align::Left => x,
            Align::Centre => x - font::width(s) / 2,
            Align::Right => x - font::width(s),
        }
    }

    /// Where it paints: (x0, y0, x1, y1), half-open.
    pub fn bounds(&self) -> Option<Box4> {
        match *self {
            Part::None => None,
            Part::Text { x, y, align, s, .. } => {
                let x0 = Part::left_x(x as i32, align, s.as_str());
                let y = y as i32;
                Some((x0 - 1, y - 4, x0 + font::width(s.as_str()) + 2, y + HEIGHT + 2))
            }
            Part::Dots { cx, y, pitch, s, .. } => {
                let p = pitch as i32;
                let x0 = dots_x(cx as i32, s.as_str(), p);
                Some((x0, y as i32, x0 + 8 * p * s.chars_len() as i32, y as i32 + 8 * p))
            }
            Part::Pill { x, y, w, h, .. } => Some((x as i32, y as i32, (x + w) as i32, (y + h) as i32)),
            Part::Bar { max, .. } if max == 0 => None,
            Part::Bar { .. } => Some((C + 196, C - 98, C + 230, C + 99)),
        }
    }

    /// Paints every pixel of its box (a redraw of an unchanged part over it needs no clear).
    fn opaque(&self) -> bool {
        matches!(self, Part::Dots { .. } | Part::Pill { .. } | Part::Bar { .. })
    }

    fn draw(&self, sf: &mut impl Surface) {
        match *self {
            Part::None => {}
            Part::Text { x, y, align, c, s } => {
                font::draw(sf, Part::left_x(x as i32, align, s.as_str()), y as i32, s.as_str(), c);
            }
            Part::Dots { cx, y, pitch, c, s } => {
                let p = pitch as i32;
                figures(sf, dots_x(cx as i32, s.as_str(), p), y as i32, s.as_str(), p, c);
            }
            Part::Pill { x, y, w, h, c } => {
                rrect(sf, x as i32, y as i32, w as i32, h as i32, h as i32 / 2, Rgb::from565(c), Rgb::from565(BG));
            }
            Part::Bar { at, max, view } => scroll_bar(sf, at as i32, max as i32, view as i32, Rgb::from565(BG)),
        }
    }
}

/// The loader font's zero is slashed: in dots it reads as an 8 ("7:20" as "7:28"). This one is not.
const ZERO: [u8; 8] = [0x3E, 0x63, 0x63, 0x63, 0x63, 0x63, 0x3E, 0x00];

/// Dot-matrix `text` from `x`, off dots painted [`BG`] (so new figures replace old ones without a clear).
fn figures(sf: &mut impl Surface, x: i32, y: i32, text: &str, p: i32, c: u16) {
    let mut b = [0u8; 4];
    for (i, ch) in text.chars().enumerate() {
        let gx = x + i as i32 * 8 * p;
        if ch == '0' {
            for (row, bits) in ZERO.iter().enumerate() {
                for col in 0..8 {
                    let on = bits >> col & 1 != 0;
                    sf.rect(gx + col * p, y + row as i32 * p, dot_size(p), dot_size(p), if on { c } else { BG });
                }
            }
        } else {
            dots_opaque(sf, gx, y, ch.encode_utf8(&mut b), p, dot_size(p), c, BG);
        }
    }
}

trait CharsLen {
    fn chars_len(&self) -> usize;
}

impl<const N: usize> CharsLen for Text<N> {
    fn chars_len(&self) -> usize {
        self.as_str().chars().count()
    }
}

fn meet(a: Box4, b: Box4) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Which screen a part list is: parts are compared by position only within the same screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    FirstRun,
    Locating,
    Failed,
    NoGps,
    NoZone,
    Polar,
    Main,
    Settings,
    Page,
    PageEmpty,
}

pub const MAX: usize = 40;

#[derive(Clone, Copy)]
pub struct Parts {
    pub screen: Screen,
    pub n: usize,
    pub p: [Part; MAX],
}

impl Parts {
    pub const fn new() -> Parts {
        Parts { screen: Screen::FirstRun, n: 0, p: [Part::None; MAX] }
    }

    pub fn start(&mut self, screen: Screen) {
        self.screen = screen;
        self.n = 0;
    }

    fn add(&mut self, p: Part) {
        if self.n < MAX {
            self.p[self.n] = p;
            self.n += 1;
        }
    }

    fn get(&self, i: usize) -> Part {
        if i < self.n { self.p[i] } else { Part::None }
    }
}

/// What is on the panel.
pub struct View {
    shown: Parts,
    valid: bool,
}

impl View {
    pub const fn new() -> View {
        View { shown: Parts::new(), valid: false }
    }

    /// Draw everything again on the next [`show`](Self::show) (after `RESUME`).
    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    /// Paints `new` over what is shown; `true` if anything was drawn (then `api.show()`).
    pub fn show(&mut self, s: &mut impl Surface, new: &Parts) -> bool {
        if !self.valid || new.screen != self.shown.screen {
            s.rect(0, 0, SIZE, SIZE, BG);
            for p in &new.p[..new.n] {
                p.draw(s);
            }
            self.shown = *new;
            self.valid = true;
            return true;
        }
        let n = self.shown.n.max(new.n);
        let mut changed = [false; MAX];
        let mut erased: [Option<Box4>; MAX] = [None; MAX];
        for i in 0..n {
            let (old, cur) = (self.shown.get(i), new.get(i));
            if old == cur {
                continue;
            }
            changed[i] = true;
            // figures of the same length on the same spot paint over the old ones, off dots included
            let overpaint = matches!((old, cur), (Part::Dots { cx: a, y: b, pitch: p, s: s1, .. }, Part::Dots { cx: a2, y: b2, pitch: p2, s: s2, .. })
                if a == a2 && b == b2 && p == p2 && s1.chars_len() == s2.chars_len());
            if !overpaint {
                if let Some(b) = old.bounds() {
                    s.rect(b.0, b.1, b.2 - b.0, b.3 - b.1, BG);
                    erased[i] = Some(b);
                }
            }
        }
        if !changed.iter().any(|&c| c) {
            return false;
        }
        let mut dirty = [false; MAX];
        for i in 0..new.n {
            let Some(b) = new.p[i].bounds() else { continue };
            dirty[i] = changed[i]
                || erased.iter().flatten().any(|&e| meet(e, b))
                || (0..i).any(|j| dirty[j] && new.p[j].opaque() && new.p[j].bounds().is_some_and(|o| meet(o, b)));
            if dirty[i] {
                new.p[i].draw(s);
            }
        }
        self.shown = *new;
        true
    }
}

// ---- geometry ----

/// A centred pill button: (x, y, w, h).
pub const PILL_W: i32 = 160;
pub const PILL_H: i32 = 56;
pub const ONE_PILL: Box4 = (C - PILL_W / 2, 290, C + PILL_W / 2, 290 + PILL_H);
pub const LEFT_PILL: Box4 = (64, 290, 64 + PILL_W, 290 + PILL_H);
pub const RIGHT_PILL: Box4 = (242, 290, 242 + PILL_W, 290 + PILL_H);

fn pill(p: &mut Parts, b: Box4, c: u16, label: &str) {
    p.add(Part::Pill { x: b.0 as i16, y: b.1 as i16, w: (b.2 - b.0) as i16, h: (b.3 - b.1) as i16, c });
    // caps 14 px tall, 2 px below `y`
    p.add(Part::centre((b.1 + b.3) / 2 - 9, WHITE, label));
}

fn within(b: Box4, x: i32, y: i32) -> bool {
    (b.0..b.2).contains(&x) && (b.1..b.3).contains(&y)
}

fn lines(p: &mut Parts, y: i32, c: u16, ls: &[&str]) {
    for (k, l) in ls.iter().enumerate() {
        p.add(Part::centre(y + 28 * k as i32, c, l));
    }
}

// main
const CAPTION_Y: i32 = 44;
const DOTS_Y: i32 = 70;
const ROWS_Y: i32 = 150;
const ROW_H: i32 = 34;
const NAME_X: i32 = 124;
const TIME_R: i32 = 342;
const ROW_X0: i32 = 98;
const ROW_X1: i32 = 368;
const HIJRI_Y: i32 = 370;
const DATE_Y: i32 = 398;
// page
const PAGE_CAPTION_Y: i32 = 48;
const PAGE_DOTS_Y: i32 = 76;
const PAGE_AT_Y: i32 = 160;
const PAGE_ROWS_Y: i32 = 200;
const PAGE_ROW_H: i32 = 36;
const PAGE_ROWS: usize = 4;
const PAGE_HIJRI_Y: i32 = 350;
const PAGE_DATE_Y: i32 = 378;

/// The countdown's pitch: as big as fits ("11:20" is a figure wider).
fn pitch(s: &str, big: i32) -> i32 {
    if s.len() > 4 { big - 1 } else { big }
}

fn caption(e: &model::Event) -> Str {
    let mut t = Str::from(NAMES[e.idx]);
    t.push(" in");
    t
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Thu 5 Mar 2026"; "Tomorrow, Fri 6 Mar" for `rel` 1, "Yesterday, Wed 4 Mar" for -1.
pub fn date_line(days: i64, rel: i8) -> Str {
    let (y, m, d) = crate::astro::civil_from_days(days);
    let mut t = Str::new();
    match rel {
        1 => {
            t.push("Tomorrow, ");
        }
        -1 => {
            t.push("Yesterday, ");
        }
        _ => {}
    }
    t.push(WEEKDAYS[(days + 4).rem_euclid(7) as usize]).push(" ").num(d, 1).push(" ").push(MONTHS[m as usize - 1]);
    if rel == 0 {
        t.push(" ").num(y as u32, 1);
    }
    t
}

/// "5 Dec 2026".
pub fn short_date(days: i64) -> Str {
    let (y, m, d) = crate::astro::civil_from_days(days);
    let mut t = Str::new();
    t.num(d, 1).push(" ").push(MONTHS[m as usize - 1]).push(" ").num(y as u32, 1);
    t
}

/// "16 Ramadan 1447".
pub fn hijri_line(s: &Settings, days: i64) -> Str {
    let (y, m, d) = model::hijri_of(s, days);
    let mut t = Str::new();
    t.num(d, 1).push(" ").push(crate::hijri::MONTHS[m as usize - 1]).push(" ").num(y as u32, 1);
    t
}

/// The menu app's main screen.
pub fn main_screen(p: &mut Parts, plan: &Plan, s: &Settings, today: i64) {
    p.start(Screen::Main);
    p.add(Part::centre(CAPTION_Y, ACCENT, caption(&plan.next).as_str()));
    let cd = countdown(plan.left);
    p.add(Part::Dots { cx: C as i16, y: DOTS_Y as i16, pitch: pitch(cd.as_str(), 8) as u8, c: WHITE, s: Text::from(cd.as_str()) });
    for i in 0..NAMES.len() {
        let y = ROWS_Y + i as i32 * ROW_H;
        let next = i == plan.next.idx;
        p.add(if next { Part::Pill { x: ROW_X0 as i16, y: y as i16, w: (ROW_X1 - ROW_X0) as i16, h: (ROW_H - 2) as i16, c: ROW_BG } } else { Part::None });
        let c = if next { WHITE } else if plan.passed[i] { GREY } else { WHITE };
        p.add(Part::text(NAME_X, y + 6, Align::Left, c, NAMES[i]));
        p.add(Part::text(TIME_R, y + 6, Align::Right, if next { ACCENT } else { c }, hhmm(plan.list[i]).as_str()));
    }
    let day = today + plan.list_day as i64;
    p.add(Part::centre(HIJRI_Y, WHITE, hijri_line(s, day).as_str()));
    p.add(Part::centre(DATE_Y, GREY, date_line(day, plan.list_day).as_str()));
}

/// The page next to the watch face: the next prayer and its countdown, the day's times still to come.
pub fn page_screen(p: &mut Parts, plan: &Plan, s: &Settings, today: i64) {
    p.start(Screen::Page);
    p.add(Part::centre(PAGE_CAPTION_Y, ACCENT, caption(&plan.next).as_str()));
    let cd = countdown(plan.left);
    p.add(Part::Dots { cx: C as i16, y: PAGE_DOTS_Y as i16, pitch: pitch(cd.as_str(), 9) as u8, c: WHITE, s: Text::from(cd.as_str()) });
    let mut at = Str::from("at ");
    at.push(hhmm(plan.next.at).as_str());
    p.add(Part::centre(PAGE_AT_Y, GREY, at.as_str()));
    let mut k = 0;
    for i in plan.next.idx + 1..NAMES.len() {
        if k == PAGE_ROWS {
            break;
        }
        let y = PAGE_ROWS_Y + k as i32 * PAGE_ROW_H;
        p.add(Part::text(NAME_X, y, Align::Left, WHITE, NAMES[i]));
        p.add(Part::text(TIME_R, y, Align::Right, WHITE, hhmm(plan.list[i]).as_str()));
        k += 1;
    }
    while k < PAGE_ROWS {
        p.add(Part::None);
        p.add(Part::None);
        k += 1;
    }
    let day = today + plan.list_day as i64;
    p.add(Part::centre(PAGE_HIJRI_Y, WHITE, hijri_line(s, day).as_str()));
    p.add(Part::centre(PAGE_DATE_Y, GREY, date_line(day, plan.list_day).as_str()));
}

/// Why the page has no times: no location, no time zone, no sunrise.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Missing {
    Location,
    Zone,
    Sun,
}

pub fn page_empty(p: &mut Parts, why: Missing) {
    p.start(Screen::PageEmpty);
    p.add(Part::centre(150, ACCENT, "Prayer Times"));
    let ls: &[&str] = match why {
        Missing::Location => &["Open it from Apps", "to set your location"],
        Missing::Zone => &["Set the time zone", "from your phone"],
        Missing::Sun => &["No sunrise or sunset", "here today"],
    };
    lines(p, 200, WHITE, ls);
}

pub fn first_run(p: &mut Parts) {
    p.start(Screen::FirstRun);
    p.add(Part::centre(70, ACCENT, "Prayer Times"));
    lines(p, 124, WHITE, &["Find your location once", "with the watch's GPS."]);
    lines(p, 190, GREY, &["It stays on the watch.", "Best outdoors."]);
    pill(p, ONE_PILL, ACCENT, "Locate");
}

pub fn locating(p: &mut Parts, sats: u8) {
    p.start(Screen::Locating);
    p.add(Part::centre(120, WHITE, "Finding location\u{2026}"));
    let mut t = Str::new();
    t.num(sats as u32, 1).push(if sats == 1 { " satellite" } else { " satellites" });
    p.add(Part::centre(160, GREY, t.as_str()));
    p.add(Part::centre(200, GREY, "Outdoors, open sky"));
    pill(p, ONE_PILL, ROW_BG, "Cancel");
}

pub fn failed(p: &mut Parts) {
    p.start(Screen::Failed);
    p.add(Part::centre(120, WHITE, "No GPS fix"));
    lines(p, 164, GREY, &["Go outdoors, away from", "buildings, and try again"]);
    pill(p, LEFT_PILL, ROW_BG, "Back");
    pill(p, RIGHT_PILL, ACCENT, "Retry");
}

pub fn no_gps(p: &mut Parts) {
    p.start(Screen::NoGps);
    p.add(Part::centre(120, ACCENT, "GPS unavailable"));
    lines(p, 164, GREY, &["Needs the App Loader", "of 2026-11-19 or later"]);
    pill(p, ONE_PILL, ROW_BG, "Back");
}

pub fn no_zone(p: &mut Parts) {
    p.start(Screen::NoZone);
    p.add(Part::centre(120, ACCENT, "Prayer Times"));
    lines(p, 170, WHITE, &["Set the time zone", "from your phone"]);
    lines(p, 250, GREY, &["Sync the watch with", "the Nothing X app"]);
}

pub fn polar(p: &mut Parts, loc: &Location) {
    p.start(Screen::Polar);
    p.add(Part::centre(120, ACCENT, "Prayer Times"));
    lines(p, 170, WHITE, &["No sunrise or sunset", "here today"]);
    p.add(Part::centre(250, GREY, loc.text().as_str()));
}

// ---- settings ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Method,
    Asr,
    HighLat,
    Hijri,
    Tune(usize),
    Location,
    Located,
    Locate,
}

pub const ROWS: [Row; 13] = [
    Row::Method,
    Row::Asr,
    Row::HighLat,
    Row::Hijri,
    Row::Tune(0),
    Row::Tune(1),
    Row::Tune(2),
    Row::Tune(3),
    Row::Tune(4),
    Row::Tune(5),
    Row::Location,
    Row::Located,
    Row::Locate,
];
pub const VISIBLE: usize = 5;
pub const MAX_SCROLL: usize = ROWS.len() - VISIBLE;
const TITLE_Y: i32 = 44;
/// Taps above this on the settings go back.
const BACK_Y: i32 = 90;
const SET_TOP: i32 = 96;
const SET_H: i32 = 56;
const LABEL_X: i32 = 66;
const VALUE_R: i32 = 400;
/// Step rows: "-" value "+".
const MINUS_CX: i32 = 232;
const VALUE_CX: i32 = 308;
const PLUS_CX: i32 = 384;
const STEP_FROM: i32 = 200;
/// The "-" and "+" keys.
const KEY_W: i32 = 44;
const KEY_H: i32 = 36;

fn label(r: Row) -> &'static str {
    match r {
        Row::Method => "Method",
        Row::Asr => "Asr",
        Row::HighLat => "High lat.",
        Row::Hijri => "Hijri",
        Row::Tune(i) => NAMES[i],
        Row::Location => "Location",
        Row::Located => "Found",
        Row::Locate => "Locate again",
    }
}

fn step_text(v: i8, one: &str, many: &str) -> Str {
    let mut t = Str::new();
    t.signed(v as i32).push(if v.abs() == 1 { one } else { many });
    t
}

pub fn settings_screen(p: &mut Parts, s: &Settings, loc: Option<&Location>, scroll: usize) {
    p.start(Screen::Settings);
    p.add(Part::centre(TITLE_Y, WHITE, "Settings"));
    for k in 0..VISIBLE {
        let r = ROWS[(scroll + k).min(ROWS.len() - 1)];
        let y = SET_TOP + k as i32 * SET_H;
        let ty = y + (SET_H - 14) / 2 - 2;
        if r == Row::Locate {
            let b = (C - 110, y + 6, C + 110, y + SET_H - 6);
            p.add(Part::Pill { x: b.0 as i16, y: b.1 as i16, w: (b.2 - b.0) as i16, h: (b.3 - b.1) as i16, c: ROW_BG });
            p.add(Part::centre(ty, WHITE, label(r)));
            for _ in 0..5 {
                p.add(Part::None);
            }
            continue;
        }
        p.add(Part::None);
        p.add(Part::text(LABEL_X, ty, Align::Left, WHITE, label(r)));
        let value = |v: &str| Part::text(VALUE_R, ty, Align::Right, GREY, v);
        let key = |cx: i32| Part::Pill { x: (cx - KEY_W / 2) as i16, y: (y + (SET_H - KEY_H) / 2) as i16, w: KEY_W as i16, h: KEY_H as i16, c: ROW_BG };
        let step = |v: Str| {
            [
                Part::text(VALUE_CX, ty, Align::Centre, WHITE, v.as_str()),
                key(MINUS_CX),
                Part::text(MINUS_CX, ty - 1, Align::Centre, WHITE, "-"),
                key(PLUS_CX),
                Part::text(PLUS_CX, ty - 1, Align::Centre, WHITE, "+"),
            ]
        };
        let value = |v: &str| [value(v), Part::None, Part::None, Part::None, Part::None];
        let parts = match r {
            Row::Method => value(METHOD_NAMES[s.method as usize % METHOD_NAMES.len()]),
            Row::Asr => value(if s.hanafi { "Hanafi" } else { "Shafi'i" }),
            Row::HighLat => value(HIGH_LAT_NAMES[s.high_lat as usize % HIGH_LAT_NAMES.len()]),
            Row::Hijri => step(step_text(s.hijri, " day", " days")),
            Row::Tune(i) => step(step_text(s.tune[i], " min", " min")),
            Row::Location => value(loc.map_or(Str::from("Not set"), |l| l.text()).as_str()),
            Row::Located => value(loc.map_or(Str::from("-"), |l| short_date(l.set_days as i64)).as_str()),
            Row::Locate => unreachable!(),
        };
        for q in parts {
            p.add(q);
        }
    }
    p.add(Part::Bar { at: scroll as u8, max: MAX_SCROLL as u8, view: VISIBLE as u8 });
}

/// What a tap on the settings does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetHit {
    Nothing,
    Back,
    /// Next value of an enumeration row.
    Cycle(Row),
    /// One step down or up.
    Step(Row, i8),
    Locate,
}

pub fn settings_hit(scroll: usize, x: i32, y: i32) -> SetHit {
    if y < BACK_Y {
        return SetHit::Back;
    }
    let k = (y - SET_TOP) / SET_H;
    if y < SET_TOP || k as usize >= VISIBLE {
        return SetHit::Nothing;
    }
    let Some(&r) = ROWS.get(scroll + k as usize) else { return SetHit::Nothing };
    match r {
        Row::Method | Row::Asr | Row::HighLat => SetHit::Cycle(r),
        Row::Hijri | Row::Tune(_) if x >= STEP_FROM => SetHit::Step(r, if x < VALUE_CX { -1 } else { 1 }),
        Row::Locate => SetHit::Locate,
        _ => SetHit::Nothing,
    }
}

/// Applies a settings tap; `true` if a setting changed.
pub fn apply(s: &mut Settings, hit: SetHit) -> bool {
    let before = *s;
    match hit {
        SetHit::Cycle(Row::Method) => s.method = (s.method + 1) % METHOD_NAMES.len() as u8,
        SetHit::Cycle(Row::Asr) => s.hanafi = !s.hanafi,
        SetHit::Cycle(Row::HighLat) => s.high_lat = (s.high_lat + 1) % HIGH_LAT_NAMES.len() as u8,
        SetHit::Step(Row::Hijri, d) => s.hijri = (s.hijri + d).clamp(-HIJRI_MAX, HIJRI_MAX),
        SetHit::Step(Row::Tune(i), d) => s.tune[i] = (s.tune[i] + d).clamp(-TUNE_MAX, TUNE_MAX),
        _ => {}
    }
    *s != before
}

/// Taps that act on the finger's lift, at the place it went down (TOUCH_UP's x/y are not reliable), and only when
/// the finger was down briefly: a swipe away from the page starts with a TOUCH_DOWN too, then comes PAUSE.
#[derive(Clone, Copy, Default, Debug)]
pub struct Tap {
    down: Option<(i32, i32, u32)>,
}

/// Longest press that still counts as a tap.
pub const TAP_MS: u32 = 600;

impl Tap {
    pub fn down(&mut self, x: i32, y: i32, now: u32) {
        self.down = Some((x, y, now));
    }

    /// The tap's place, if the finger went down here a moment ago.
    pub fn up(&mut self, now: u32) -> Option<(i32, i32)> {
        let (x, y, at) = self.down.take()?;
        (now.wrapping_sub(at) <= TAP_MS).then_some((x, y))
    }

    /// PAUSE: a swipe left the screen.
    pub fn cancel(&mut self) {
        self.down = None;
    }
}

/// The pill a tap hit on the screens with buttons.
pub fn hit(b: Box4, x: i32, y: i32) -> bool {
    within(b, x, y)
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
