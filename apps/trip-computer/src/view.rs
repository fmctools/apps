//! The screens, drawn through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Black background, the
//! system font's family (`cmf_wp2_ui::font`, Inter 20 px) for all text, the speed in dot-matrix figures (the watch's
//! own style for big numbers), the stock colours (`cmf_wp2_app::stock`): white values, grey captions, the accent for
//! warnings and the destructive button.
//!
//! Layout on the round 466×466 panel (visible half-width at row `y` is `isqrt(233² - (y - 233)²)`). Text `y` is the
//! top of its caps (`font`: where the old 16 px cell started); the loader's status bar keeps the top 30 px.
//!
//! ```text
//! Speed (menu)                      Details                        Reset?
//!  y  56 GPS status                  y  52 "Trip" title (accent)    y 134 "Reset trip?"
//!  y  80 satellites                  y  92..272 six rows,           y 180 / 204 what it clears
//!  y 108 speed dots  (11 px pitch)         label left, value right  y 250 Cancel | Reset pills
//!  y 200 km/h                        y 318 Units | Reset pills
//!  y 232 divider                     y 412 page dots
//!  y 248 / 272 trip | moving
//!  y 306 / 330 avg | max
//!  y 412 page dots
//! ```
//!
//! The page next to the watch face is the speed screen without the avg/max row and the dots, [`PAGE_DY`] lower.

use crate::fmt::{self, Text};
use crate::trip::{Status, Totals, Trip};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::font;
use cmf_wp2_ui::text::dots_opaque;
use cmf_wp2_ui::widget::{page_dots, Button};
use cmf_wp2_ui::{Surface, SIZE};

pub const BG: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
pub const GREY: u16 = 0x8C92;
pub const ACCENT: u16 = 0xFA23;
pub const ROW_BG: u16 = 0x2966;

/// Caps of [`font`] text start `CAP_TOP` below its `y` and are `CAP` tall.
const CAP_TOP: i32 = 2;
const CAP: i32 = 14;

const STATUS_Y: i32 = 56;
const SATS_Y: i32 = 80;
const SPEED_Y: i32 = 108;
/// The speed's dot matrix: one font pixel = a `SPEED_DOT` px square every `SPEED_PITCH` px (88 px per char, as the
/// old 11× digits, so "1000" still fits; the gaps make the dot look).
pub const SPEED_PITCH: i32 = 11;
pub const SPEED_DOT: i32 = 8;
const UNIT_Y: i32 = 200;
const RULE_Y: i32 = 232;
const ROW1_CAPTION_Y: i32 = 248;
const ROW1_Y: i32 = 272;
const ROW2_CAPTION_Y: i32 = 306;
const ROW2_Y: i32 = 330;
const LEFT_CX: i32 = 140;
const RIGHT_CX: i32 = 326;
const DOTS_Y: i32 = 412;
/// The page has no second row and no dots: its block moves down to sit in the middle.
const PAGE_DY: i32 = 36;

const TITLE_Y: i32 = 52;
const ROWS_Y: i32 = 92;
const ROW_PITCH: i32 = 36;
const LABEL_X: i32 = 64;
const VALUE_RIGHT: i32 = 402;
/// Taps above this on the details screen go back to the speed screen.
const BACK_ZONE_Y: i32 = 84;

const PILL_W: i32 = 160;
const PILL_H: i32 = 56;
const PILL_LEFT_X: i32 = 64;
const PILL_RIGHT_X: i32 = 242;
const SETTINGS_Y: i32 = 318;
const CONFIRM_Y: i32 = 250;
const CONFIRM_TITLE_Y: i32 = 134;
const CONFIRM_TEXT_Y: i32 = 180;
/// Line pitch of [`font`] text in a paragraph.
const LINE: i32 = 24;

const UNITS_KM: &str = "Units km";
const UNITS_MI: &str = "Units mi";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Centre,
    Right,
}

/// How a [`Cell`] draws its text.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    /// [`font`]: Inter 20 px.
    Inter,
    /// Dot matrix ([`dots_opaque`]): `pitch` px per font pixel, `dot` px squares.
    Dots { pitch: i32, dot: i32 },
}

/// A box `(x, y, w, h)`.
type Box4 = (i32, i32, i32, i32);

/// Forwards to a surface and keeps the bounding box of what was drawn (proportional glyphs reach a little above
/// their `y` and below the line box: clearing exactly this leaves nothing behind).
struct Bounds<'a, S: Surface> {
    s: &'a mut S,
    /// Corners `(x0, y0, x1, y1)`, not a [`Box4`].
    b: Option<(i32, i32, i32, i32)>,
}

impl<S: Surface> Surface for Bounds<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        if w > 0 && h > 0 {
            self.s.rect(x, y, w, h, c);
            let (x0, y0, x1, y1) = self.b.unwrap_or((x, y, x + w, y + h));
            self.b = Some((x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h)));
        }
    }

    fn text(&mut self, x: i32, y: i32, s: &str, c: u16) {
        self.s.text(x, y, s, c);
    }
}

/// [`font::draw`]; returns the box it painted.
fn inter(s: &mut impl Surface, x: i32, y: i32, text: &str, c: u16) -> Option<Box4> {
    let mut b = Bounds { s, b: None };
    font::draw(&mut b, x, y, text, c);
    b.b.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
}

/// Columns of the dot-matrix point: two lit, one gap. A full 8-column cell made "29.9" read as "29 . 9".
const POINT_COLS: i32 = 3;

/// Width of `text` in dot-matrix columns: 8 per figure, [`POINT_COLS`] for a decimal point.
fn dot_cols(text: &str) -> i32 {
    text.chars().map(|c| if c == '.' { POINT_COLS } else { 8 }).sum()
}

/// `text` in opaque dot-matrix figures from `x` (off dots painted [`BG`], so new figures replace old ones without a
/// clear). The point is drawn here, two dots square on the font's rows 5 and 6, in a narrow cell of its own.
fn dot_figures(s: &mut impl Surface, x: i32, y: i32, text: &str, pitch: i32, dot: i32, fg: u16) {
    let mut x = x;
    let mut b = [0u8; 4];
    for ch in text.chars() {
        if ch == '.' {
            for col in 0..POINT_COLS {
                for row in 0..8 {
                    let on = col < 2 && (5..=6).contains(&row);
                    s.rect(x + col * pitch, y + row * pitch, dot, dot, if on { fg } else { BG });
                }
            }
            x += POINT_COLS * pitch;
        } else {
            dots_opaque(s, x, y, ch.encode_utf8(&mut b), pitch, dot, fg, BG);
            x += 8 * pitch;
        }
    }
}

/// A piece of text at a fixed spot that repaints only when it changes, clearing just what it drew before.
pub struct Cell<const N: usize> {
    x: i32,
    y: i32,
    style: Style,
    align: Align,
    fg: u16,
    text: Text<N>,
    drawn: Option<Box4>,
    dirty: bool,
}

impl<const N: usize> Cell<N> {
    pub const fn new(x: i32, y: i32, style: Style, align: Align, fg: u16) -> Self {
        Cell { x, y, style, align, fg, text: Text::new(), drawn: None, dirty: true }
    }

    pub fn set(&mut self, s: &str, fg: u16) {
        let t = Text::from(s);
        if t != self.text || fg != self.fg {
            self.text = t;
            self.fg = fg;
            self.dirty = true;
        }
    }

    /// The screen under it was cleared: draw again, nothing to erase.
    pub fn invalidate(&mut self) {
        self.drawn = None;
        self.dirty = true;
    }

    /// Left x and width of `text` as this cell lays it out.
    fn place(&self, text: &str) -> (i32, i32) {
        let (w, ink) = match self.style {
            Style::Inter => (font::width(text), font::width(text)),
            // the 8×8 glyphs leave their right column (or two) empty: centre the ink, not the cells
            Style::Dots { pitch, .. } => {
                // centred in whole columns: the dots stay on one grid whatever the text, so new figures paint
                // exactly over old ones (a point is 3 columns, a figure 8: half a width is not a column)
                let cols = dot_cols(text);
                let ink = (cols - 1).max(0);
                let x = match self.align {
                    Align::Centre => self.x - ink / 2 * pitch,
                    Align::Right => self.x - ink * pitch,
                };
                return (x, cols * pitch);
            }
        };
        let x = match self.align {
            Align::Centre => self.x - ink / 2,
            Align::Right => self.x - ink,
        };
        (x, w)
    }

    pub fn draw(&mut self, s: &mut impl Surface) -> bool {
        if !self.dirty {
            return false;
        }
        self.dirty = false;
        let old = self.drawn.take();
        let text = self.text.as_str();
        let (x, w) = self.place(text);
        match self.style {
            Style::Inter => {
                if let Some((ox, oy, ow, oh)) = old {
                    s.rect(ox, oy, ow, oh, BG);
                }
                self.drawn = inter(s, x, self.y, text, self.fg);
            }
            Style::Dots { pitch, dot } => {
                // the new figures paint their off dots too, so they replace the old ones without a clear (no
                // flicker); only the old cells left or right of the new text are cleared
                let h = 8 * pitch;
                if let Some((ox, oy, ow, _)) = old {
                    s.rect(ox, oy, ow.min(x - ox), h, BG);
                    let r = (x + w).max(ox);
                    s.rect(r, oy, ox + ow - r, h, BG);
                }
                dot_figures(s, x, self.y, text, pitch, dot, self.fg);
                self.drawn = (w > 0).then_some((x, self.y, w, h));
            }
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Speed,
    Details,
    Confirm,
}

/// What the user asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    None,
    Show(Screen),
    ToggleUnits,
    Reset,
}

/// The GPS as the app sees it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gps {
    /// `gps(true)` failed: a loader older than 2026-11-19.
    Unavailable,
    On(Status),
}

/// Everything a screen shows, taken from the trip once per loop turn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Frame {
    pub gps: Gps,
    pub speed: Option<u32>,
    pub totals: Totals,
    pub alt_dm: Option<i32>,
    pub imperial: bool,
}

impl Frame {
    pub fn of(trip: &Trip, gps_ok: bool, now: u32) -> Self {
        Frame {
            gps: if gps_ok { Gps::On(trip.status(now)) } else { Gps::Unavailable },
            speed: trip.speed(now),
            totals: trip.totals,
            alt_dm: trip.alt_dm,
            imperial: trip.imperial,
        }
    }
}

/// The two status lines: text and colour.
pub fn status_lines(gps: Gps) -> ((Text<20>, u16), (Text<20>, u16)) {
    let sats = |n: u8| {
        let mut t = Text::<20>::new();
        t.num(n as u64).push(if n == 1 { " satellite" } else { " satellites" });
        t
    };
    match gps {
        Gps::Unavailable => ((Text::from("GPS unavailable"), ACCENT), (Text::from("Update App Loader"), GREY)),
        Gps::On(Status::Searching(n)) => ((Text::from("Waiting for GPS"), WHITE), (sats(n), GREY)),
        Gps::On(Status::Lost(n)) => ((Text::from("GPS signal lost"), ACCENT), (sats(n), GREY)),
        Gps::On(Status::Fix(n)) => {
            let mut t = Text::from("GPS ");
            t.push(sats(n).as_str());
            ((t, GREY), (Text::new(), GREY))
        }
    }
}

pub struct View {
    pub screen: Screen,
    page: bool,
    full: bool,
    imperial: Option<bool>,
    status: Cell<20>,
    sats: Cell<20>,
    speed: Cell<8>,
    unit: Cell<8>,
    values: [Cell<10>; 4],
    rows: [Cell<12>; 6],
    units: Pill,
    reset: Pill,
    cancel: Pill,
    confirm: Pill,
}

/// A stock pill button ([`Button`]: shape, pressed look, hit box) with its caption in [`font`].
struct Pill {
    b: Button,
    label: &'static str,
}

impl Pill {
    fn new(x: i32, y: i32, label: &'static str, c: u16) -> Self {
        // Button's own caption would be the cell font: it gets none, the label is drawn over it
        Pill { b: Button::new(x, y, PILL_W, PILL_H, "", Rgb::from565(c), Rgb::from565(BG)), label }
    }

    fn tap(&mut self, x: i32, y: i32, now: u32) -> bool {
        self.b.tap(x, y, now)
    }

    fn wait(&self, now: u32) -> Option<u32> {
        self.b.wait(now)
    }

    fn invalidate(&mut self) {
        self.b.invalidate();
    }

    fn set_label(&mut self, label: &'static str) {
        if label != self.label {
            self.label = label;
            self.b.invalidate();
        }
    }

    fn draw(&mut self, s: &mut impl Surface, now: u32) -> bool {
        if !self.b.draw(s, now) {
            return false;
        }
        font::centre(s, self.b.x + self.b.w / 2, self.b.y + (self.b.h - CAP) / 2 - CAP_TOP, self.label, self.b.fg);
        true
    }
}

const ROW_LABELS: [&str; 6] = ["Altitude", "Ascent", "Elapsed", "Moving", "Average", "Max"];

impl View {
    pub fn new(page: bool) -> Self {
        let pill = Pill::new;
        let row = |i: i32| Cell::new(VALUE_RIGHT, ROWS_Y + i * ROW_PITCH, Style::Inter, Align::Right, WHITE);
        let speed = Style::Dots { pitch: SPEED_PITCH, dot: SPEED_DOT };
        let dy = if page { PAGE_DY } else { 0 };
        View {
            screen: Screen::Speed,
            page,
            full: true,
            imperial: None,
            status: Cell::new(SIZE / 2, STATUS_Y + dy, Style::Inter, Align::Centre, WHITE),
            sats: Cell::new(SIZE / 2, SATS_Y + dy, Style::Inter, Align::Centre, GREY),
            speed: Cell::new(SIZE / 2, SPEED_Y + dy, speed, Align::Centre, WHITE),
            unit: Cell::new(SIZE / 2, UNIT_Y + dy, Style::Inter, Align::Centre, GREY),
            values: [
                Cell::new(LEFT_CX, ROW1_Y + dy, Style::Inter, Align::Centre, WHITE),
                Cell::new(RIGHT_CX, ROW1_Y + dy, Style::Inter, Align::Centre, WHITE),
                Cell::new(LEFT_CX, ROW2_Y, Style::Inter, Align::Centre, WHITE),
                Cell::new(RIGHT_CX, ROW2_Y, Style::Inter, Align::Centre, WHITE),
            ],
            rows: [row(0), row(1), row(2), row(3), row(4), row(5)],
            units: pill(PILL_LEFT_X, SETTINGS_Y, UNITS_KM, ROW_BG),
            reset: pill(PILL_RIGHT_X, SETTINGS_Y, "Reset", ACCENT),
            cancel: pill(PILL_LEFT_X, CONFIRM_Y, "Cancel", ROW_BG),
            confirm: pill(PILL_RIGHT_X, CONFIRM_Y, "Reset", ACCENT),
        }
    }

    pub fn go(&mut self, screen: Screen) {
        if screen != self.screen {
            self.screen = screen;
            self.full = true;
        }
    }

    /// Everything again (after `RESUME`: the loader repaints its copy, but the app may have changed meanwhile).
    pub fn invalidate(&mut self) {
        self.full = true;
    }

    /// ms until a pressed button must be drawn released again.
    pub fn wait(&self, now: u32) -> Option<u32> {
        [&self.units, &self.reset, &self.cancel, &self.confirm].iter().filter_map(|p| p.wait(now)).min()
    }

    pub fn tap(&mut self, x: i32, y: i32, now: u32) -> Action {
        if self.page {
            return Action::None; // one compact screen next to the face
        }
        match self.screen {
            Screen::Speed => Action::Show(Screen::Details),
            Screen::Details if self.units.tap(x, y, now) => Action::ToggleUnits,
            Screen::Details if self.reset.tap(x, y, now) => Action::Show(Screen::Confirm),
            Screen::Details if y < BACK_ZONE_Y || y >= DOTS_Y - 16 => Action::Show(Screen::Speed),
            Screen::Confirm if self.confirm.tap(x, y, now) => Action::Reset,
            Screen::Confirm if self.cancel.tap(x, y, now) => Action::Show(Screen::Details),
            _ => Action::None,
        }
    }

    pub fn crown(&mut self, delta: i16) -> Action {
        match self.screen {
            _ if self.page || delta == 0 => Action::None,
            Screen::Speed if delta > 0 => Action::Show(Screen::Details),
            Screen::Details if delta < 0 => Action::Show(Screen::Speed),
            Screen::Confirm => Action::Show(Screen::Details),
            _ => Action::None,
        }
    }

    fn cells_invalidate(&mut self) {
        self.status.invalidate();
        self.sats.invalidate();
        self.speed.invalidate();
        self.unit.invalidate();
        self.values.iter_mut().for_each(Cell::invalidate);
        self.rows.iter_mut().for_each(Cell::invalidate);
        for b in [&mut self.units, &mut self.reset, &mut self.cancel, &mut self.confirm] {
            b.invalidate();
        }
    }

    /// Paints what changed since the last call; `true` when something was drawn (then `show`).
    pub fn draw(&mut self, s: &mut impl Surface, f: &Frame, now: u32) -> bool {
        if self.imperial != Some(f.imperial) {
            self.imperial = Some(f.imperial);
            self.units.set_label(if f.imperial { UNITS_MI } else { UNITS_KM });
            self.full = true; // captions carry the units
        }
        let full = core::mem::take(&mut self.full);
        if full {
            s.rect(0, 0, SIZE, SIZE, BG);
            self.cells_invalidate();
        }
        let drew = match self.screen {
            Screen::Speed => self.draw_speed(s, f, full),
            Screen::Details => self.draw_details(s, f, full, now),
            Screen::Confirm => self.draw_confirm(s, full, now),
        };
        full || drew
    }

    fn draw_speed(&mut self, s: &mut impl Surface, f: &Frame, full: bool) -> bool {
        let imp = f.imperial;
        if full {
            let dy = if self.page { PAGE_DY } else { 0 };
            s.rect(70, RULE_Y + dy, SIZE - 140, 2, ROW_BG);
            let mut trip = Text::<12>::from("Trip ");
            trip.push(fmt::distance_unit(imp));
            let mut avg = Text::<12>::from("Avg ");
            avg.push(fmt::speed_unit(imp));
            let mut max = Text::<12>::from("Max ");
            max.push(fmt::speed_unit(imp));
            caption(s, LEFT_CX, ROW1_CAPTION_Y + dy, trip.as_str());
            caption(s, RIGHT_CX, ROW1_CAPTION_Y + dy, "Moving");
            if !self.page {
                caption(s, LEFT_CX, ROW2_CAPTION_Y, avg.as_str());
                caption(s, RIGHT_CX, ROW2_CAPTION_Y, max.as_str());
                page_dots(s, DOTS_Y, 2, 0, Rgb::from565(WHITE), Rgb::from565(ROW_BG));
            }
        }
        let ((st, sc), (sa, sac)) = status_lines(f.gps);
        self.status.set(st.as_str(), sc);
        self.sats.set(sa.as_str(), sac);
        match f.speed {
            Some(v) => self.speed.set(fmt::speed(v, imp).as_str(), WHITE),
            None => self.speed.set("--", GREY),
        }
        self.unit.set(fmt::speed_unit(imp), GREY);
        let t = &f.totals;
        self.values[0].set(fmt::distance(t.distance_mm, imp).as_str(), WHITE);
        self.values[1].set(fmt::duration(t.moving_ms).as_str(), WHITE);
        self.values[2].set(fmt::speed(t.avg_mm_s(), imp).as_str(), WHITE);
        self.values[3].set(fmt::speed(t.max_mm_s, imp).as_str(), WHITE);
        let shown = if self.page { 2 } else { 4 };
        let mut drew = false;
        drew |= self.status.draw(s);
        drew |= self.sats.draw(s);
        drew |= self.speed.draw(s);
        drew |= self.unit.draw(s);
        for c in &mut self.values[..shown] {
            drew |= c.draw(s);
        }
        drew
    }

    fn draw_details(&mut self, s: &mut impl Surface, f: &Frame, full: bool, now: u32) -> bool {
        let imp = f.imperial;
        if full {
            font::centre(s, SIZE / 2, TITLE_Y, "Trip", ACCENT);
            for (i, l) in ROW_LABELS.iter().enumerate() {
                font::draw(s, LABEL_X, ROWS_Y + i as i32 * ROW_PITCH, l, GREY);
            }
            page_dots(s, DOTS_Y, 2, 1, Rgb::from565(WHITE), Rgb::from565(ROW_BG));
        }
        let t = &f.totals;
        let speed = |v: u32| {
            let mut x = Text::<12>::from(fmt::speed(v, imp).as_str());
            x.push(" ").push(fmt::speed_unit(imp));
            x
        };
        let alt = match f.alt_dm {
            Some(a) => Text::from(fmt::height(a as i64, imp).as_str()),
            None => Text::from("--"),
        };
        let values: [Text<12>; 6] = [
            alt,
            Text::from(fmt::height(t.ascent_dm as i64, imp).as_str()),
            Text::from(fmt::duration(t.elapsed_ms).as_str()),
            Text::from(fmt::duration(t.moving_ms).as_str()),
            speed(t.avg_mm_s()),
            speed(t.max_mm_s),
        ];
        let mut drew = false;
        for (c, v) in self.rows.iter_mut().zip(values.iter()) {
            c.set(v.as_str(), WHITE);
            drew |= c.draw(s);
        }
        drew |= self.units.draw(s, now);
        drew |= self.reset.draw(s, now);
        drew
    }

    fn draw_confirm(&mut self, s: &mut impl Surface, full: bool, now: u32) -> bool {
        if full {
            font::centre(s, SIZE / 2, CONFIRM_TITLE_Y, "Reset trip?", WHITE);
            for (y, l) in [(CONFIRM_TEXT_Y, "Distance, times and"), (CONFIRM_TEXT_Y + LINE, "speeds go back to 0")] {
                font::centre(s, SIZE / 2, y, l, GREY);
            }
        }
        let mut drew = self.cancel.draw(s, now);
        drew |= self.confirm.draw(s, now);
        drew
    }
}

fn caption(s: &mut impl Surface, cx: i32, y: i32, text: &str) {
    font::centre(s, cx, y, text, GREY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trip::Totals;
    use cmf_wp2_ui::geom::inside;
    use cmf_wp2_ui::Fb;
    use std::vec;
    use std::vec::Vec;

    fn busy() -> Frame {
        Frame {
            gps: Gps::On(Status::Fix(11)),
            speed: Some(27_000),
            totals: Totals {
                distance_mm: 123_456_000,
                moving_ms: 35_999_000,
                elapsed_ms: 40_000_000,
                max_mm_s: 27_500,
                ascent_dm: 12_345,
                started: true,
            },
            alt_dm: Some(-1_234),
            imperial: false,
        }
    }

    fn waiting() -> Frame {
        Frame { gps: Gps::On(Status::Searching(3)), speed: None, totals: Totals::default(), alt_dm: None, imperial: false }
    }

    /// The widest text every cell can get: "1000" km/h, "99999" km, "999:59:59", "-3000 m".
    fn widest() -> Frame {
        Frame {
            gps: Gps::On(Status::Fix(22)),
            speed: Some(u32::MAX),
            totals: Totals {
                distance_mm: 999_999_000_000, // capped at "99999"
                moving_ms: 3_599_999_000,
                elapsed_ms: 3_599_999_000,
                max_mm_s: 1_000_000,
                ascent_dm: 9_999_990,
                started: true,
            },
            alt_dm: Some(-30_000),
            imperial: false,
        }
    }

    /// Every frame the tests draw, in both units.
    fn frames() -> Vec<Frame> {
        let base = [busy(), waiting(), widest(), Frame { gps: Gps::Unavailable, ..waiting() }, Frame { gps: Gps::On(Status::Lost(2)), ..busy() }];
        [false, true].iter().flat_map(|&imperial| base.iter().map(move |f| Frame { imperial, ..*f })).collect()
    }

    const SCREENS: [(bool, Screen); 4] = [(false, Screen::Speed), (false, Screen::Details), (false, Screen::Confirm), (true, Screen::Speed)];

    fn render(v: &mut View, f: &Frame) -> Vec<u16> {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        v.draw(&mut fb, f, 0);
        px
    }

    /// Every lit pixel is on the round panel, 4 px in from its edge.
    fn assert_inside(px: &[u16], what: &str) {
        for y in 0..SIZE {
            for x in 0..SIZE {
                if px[(y * SIZE + x) as usize] != BG {
                    let (dx, dy) = (x - SIZE / 2, y - SIZE / 2);
                    assert!(inside(x, y) && dx * dx + dy * dy <= 229 * 229, "{what}: lit pixel at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn every_screen_stays_inside_the_circle() {
        for f in frames() {
            for (page, screen) in SCREENS {
                let mut v = View::new(page);
                v.go(screen);
                assert_inside(&render(&mut v, &f), &format!("{screen:?} page={page} {f:?}"));
            }
        }
    }

    /// The loader's status bar (time and GPS bars, centred at y = 4) keeps the top of the panel.
    const STATUS_BAR_H: i32 = 30;

    #[test]
    fn the_status_bar_stays_clear() {
        // the loader draws the time and the GPS bars at the top: nothing of the app's up there
        for f in frames() {
            for (page, screen) in SCREENS {
                let mut v = View::new(page);
                v.go(screen);
                let px = render(&mut v, &f);
                let top = px[..(STATUS_BAR_H * SIZE) as usize].iter().position(|&p| p != BG);
                assert_eq!(top, None, "{screen:?} page={page} {f:?}");
            }
        }
    }

    /// Counts the loader's cell-font text calls (a `Button` passes its empty caption, which draws nothing).
    struct CellText(u32);
    impl Surface for CellText {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: u16) {}
        fn text(&mut self, _: i32, _: i32, s: &str, _: u16) {
            self.0 += !s.is_empty() as u32;
        }
    }

    #[test]
    fn no_cell_font_text() {
        for f in frames() {
            for (page, screen) in SCREENS {
                let mut v = View::new(page);
                v.go(screen);
                let mut c = CellText(0);
                v.draw(&mut c, &f, 0);
                assert_eq!(c.0, 0, "{screen:?} page={page}");
            }
        }
    }

    #[test]
    fn widest_values_fit_their_columns() {
        // the widest text each cell can get stays left/right of the other column
        let v = View::new(false);
        let (lx, lw) = v.values[0].place("99999");
        let (rx, _) = v.values[1].place("999:59:59");
        assert!(lx + lw + 16 < rx, "trip {lx}+{lw} vs moving {rx}");
        assert!(font::width("Avg km/h") / 2 + font::width("Max km/h") / 2 + 16 < RIGHT_CX - LEFT_CX, "captions touch");
        let (sx, sw) = v.speed.place("1000");
        assert!(sx >= 20 && sx + sw <= SIZE - 20, "speed {sx}+{sw}");
        for (i, r) in v.rows.iter().enumerate() {
            for widest in ["999999 ft", "-3000 m", "999:59:59", "1000 km/h"] {
                let (x, _) = r.place(widest);
                assert!(x > LABEL_X + font::width(ROW_LABELS[i]) + 16, "row {i}: {widest}");
            }
        }
        // the pill captions fit their pills with room to spare
        for l in [UNITS_KM, UNITS_MI, "Reset", "Cancel"] {
            assert!(font::width(l) + 32 <= PILL_W, "{l}");
        }
    }

    #[test]
    fn speed_figures_replace_each_other_without_a_clear() {
        // a new speed of the same length paints over the old one: no rect clears the figures' box first
        let mut v = View::new(false);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        v.draw(&mut Fb::new(&mut px), &busy(), 0);
        struct Clears(u32);
        impl Surface for Clears {
            fn rect(&mut self, _: i32, _: i32, w: i32, h: i32, c: u16) {
                self.0 += (c == BG && w > SPEED_PITCH && h >= 8 * SPEED_PITCH) as u32;
            }
            fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
        }
        let mut c = Clears(0);
        assert!(v.draw(&mut c, &Frame { speed: Some(20_000), ..busy() }, 0));
        assert_eq!(c.0, 0);
    }

    #[test]
    fn partial_redraw_matches_a_full_one() {
        // longer and shorter texts both ways ("--", "97.2", "9.0", "1000"), every value and status line changing
        let slow = Frame { speed: Some(2_500), gps: Gps::On(Status::Lost(1)), ..widest() };
        let steps = [waiting(), busy(), slow, waiting(), widest(), busy()];
        for page in [false, true] {
            for (i, pair) in steps.windows(2).enumerate() {
                let mut v = View::new(page);
                let mut px = vec![0u16; (SIZE * SIZE) as usize];
                let mut fb = Fb::new(&mut px);
                v.draw(&mut fb, &pair[0], 0);
                let before = fb.rects;
                assert!(v.draw(&mut fb, &pair[1], 0));
                assert!(!v.draw(&mut fb, &pair[1], 0), "nothing changed: nothing drawn");
                let partial = fb.rects - before;
                drop(fb);
                let mut w = View::new(page);
                let fresh = render(&mut w, &pair[1]);
                assert!(px == fresh, "step {i} page={page}");
                assert!(partial > 0);
            }
        }
    }

    #[test]
    fn waiting_shows_no_speed() {
        let ((a, _), (b, _)) = status_lines(Gps::On(Status::Searching(3)));
        assert_eq!((a.as_str(), b.as_str()), ("Waiting for GPS", "3 satellites"));
        let ((a, c), _) = status_lines(Gps::On(Status::Lost(1)));
        assert_eq!((a.as_str(), c), ("GPS signal lost", ACCENT));
        let ((a, _), (b, _)) = status_lines(Gps::On(Status::Fix(9)));
        assert_eq!((a.as_str(), b.as_str()), ("GPS 9 satellites", ""));
    }

    #[test]
    fn caps_sit_where_the_layout_expects() {
        // pills centre their caption on CAP; the status bar test relies on nothing reaching far above `y`
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let b = inter(&mut Fb::new(&mut px), 100, 100, "H", WHITE);
        assert_eq!(b.map(|(_, y, _, h)| (y, h)), Some((100 + CAP_TOP, CAP)));
    }

    #[test]
    fn navigation() {
        let mut v = View::new(false);
        assert_eq!(v.crown(-1), Action::None);
        assert_eq!(v.tap(233, 233, 0), Action::Show(Screen::Details));
        v.go(Screen::Details);
        assert_eq!(v.tap(PILL_LEFT_X + 10, SETTINGS_Y + 10, 0), Action::ToggleUnits);
        assert_eq!(v.tap(PILL_RIGHT_X + 10, SETTINGS_Y + 10, 1_000), Action::Show(Screen::Confirm));
        assert_eq!(v.tap(233, 60, 2_000), Action::Show(Screen::Speed));
        assert_eq!(v.tap(233, 200, 3_000), Action::None);
        v.go(Screen::Confirm);
        assert_eq!(v.tap(PILL_LEFT_X + 10, CONFIRM_Y + 10, 4_000), Action::Show(Screen::Details));
        assert_eq!(v.tap(PILL_RIGHT_X + 10, CONFIRM_Y + 10, 5_000), Action::Reset);
        assert_eq!(v.crown(1), Action::Show(Screen::Details));
        let mut p = View::new(true);
        assert_eq!(p.tap(233, 233, 0), Action::None);
        assert_eq!(p.crown(1), Action::None);
    }
}
