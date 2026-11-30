//! The screens, drawn through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Black background, the
//! loader's system font, the stock colours (`cmf_wp2_app::stock`): white values, grey captions, the accent for
//! warnings and the destructive button.
//!
//! Layout on the round 466×466 panel (visible half-width at row `y` is `isqrt(233² - (y - 233)²)`):
//!
//! ```text
//! Speed (menu)                      Details                        Reset?
//!  y  56 GPS status       (16 px)    y  52 "Trip" title (accent)    y 130 "Reset trip?" (24 px)
//!  y  78 satellites       (16 px)    y  92..288 six rows,           y 180 / 200 what it clears
//!  y 108 speed digits     (88 px)          label left, value right  y 250 Cancel | Reset pills
//!  y 204 km/h                        y 318 Units | Reset pills
//!  y 232 divider                     y 412 page dots
//!  y 248 / 268 trip | moving (24 px)
//!  y 306 / 326 avg | max   (24 px)
//!  y 412 page dots
//! ```
//!
//! The page next to the watch face is the speed screen without the avg/max row and the dots, [`PAGE_DY`] lower.

use crate::fmt::{self, Text};
use crate::trip::{Status, Totals, Trip};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::text::{big, chars};
use cmf_wp2_ui::widget::{page_dots, Button};
use cmf_wp2_ui::{Surface, SIZE};

pub const BG: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
pub const GREY: u16 = 0x8C92;
pub const ACCENT: u16 = 0xFA23;
pub const ROW_BG: u16 = 0x2966;

const STATUS_Y: i32 = 56;
const SATS_Y: i32 = 78;
const SPEED_Y: i32 = 108;
const SPEED_SCALE: i32 = 11;
const UNIT_Y: i32 = 204;
const RULE_Y: i32 = 232;
const ROW1_CAPTION_Y: i32 = 248;
const ROW1_Y: i32 = 268;
const ROW2_CAPTION_Y: i32 = 306;
const ROW2_Y: i32 = 326;
const VALUE_SCALE: i32 = 3;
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

const UNITS_KM: &str = "Units km";
const UNITS_MI: &str = "Units mi";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Centre,
    Right,
}

/// A piece of text at a fixed spot that repaints only when it changes, clearing just what it drew before.
pub struct Cell<const N: usize> {
    x: i32,
    y: i32,
    scale: i32,
    align: Align,
    fg: u16,
    text: Text<N>,
    drawn: Option<(i32, i32)>,
    dirty: bool,
}

impl<const N: usize> Cell<N> {
    pub const fn new(x: i32, y: i32, scale: i32, align: Align, fg: u16) -> Self {
        Cell { x, y, scale, align, fg, text: Text::new(), drawn: None, dirty: true }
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
        let w = chars(text) as i32 * 8 * self.scale;
        let x = match self.align {
            Align::Centre => self.x - w / 2,
            Align::Right => self.x - w,
        };
        (x, w)
    }

    pub fn draw(&mut self, s: &mut impl Surface) -> bool {
        if !self.dirty {
            return false;
        }
        self.dirty = false;
        if let Some((x, w)) = self.drawn.take() {
            s.rect(x, self.y, w, 8 * self.scale, BG);
        }
        let text = self.text.as_str();
        let (x, w) = self.place(text);
        if self.scale == 2 {
            s.text(x, self.y, text, self.fg);
        } else {
            big(s, x, self.y, text, self.scale, self.fg);
        }
        self.drawn = (w > 0).then_some((x, w));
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
    units: Button,
    reset: Button,
    cancel: Button,
    confirm: Button,
}

const ROW_LABELS: [&str; 6] = ["Altitude", "Ascent", "Elapsed", "Moving", "Average", "Max"];

impl View {
    pub fn new(page: bool) -> Self {
        let pill = |x, y, label, c: u16| Button::new(x, y, PILL_W, PILL_H, label, Rgb::from565(c), Rgb::from565(BG));
        let row = |i: i32| Cell::new(VALUE_RIGHT, ROWS_Y + i * ROW_PITCH, 2, Align::Right, WHITE);
        let dy = if page { PAGE_DY } else { 0 };
        View {
            screen: Screen::Speed,
            page,
            full: true,
            imperial: None,
            status: Cell::new(SIZE / 2, STATUS_Y + dy, 2, Align::Centre, WHITE),
            sats: Cell::new(SIZE / 2, SATS_Y + dy, 2, Align::Centre, GREY),
            speed: Cell::new(SIZE / 2, SPEED_Y + dy, SPEED_SCALE, Align::Centre, WHITE),
            unit: Cell::new(SIZE / 2, UNIT_Y + dy, 2, Align::Centre, GREY),
            values: [
                Cell::new(LEFT_CX, ROW1_Y + dy, VALUE_SCALE, Align::Centre, WHITE),
                Cell::new(RIGHT_CX, ROW1_Y + dy, VALUE_SCALE, Align::Centre, WHITE),
                Cell::new(LEFT_CX, ROW2_Y, VALUE_SCALE, Align::Centre, WHITE),
                Cell::new(RIGHT_CX, ROW2_Y, VALUE_SCALE, Align::Centre, WHITE),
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
        [&self.units, &self.reset, &self.cancel, &self.confirm].iter().filter_map(|b| b.wait(now)).min()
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
            self.units.label = if f.imperial { UNITS_MI } else { UNITS_KM };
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
            let w = chars("Trip") as i32 * 16;
            s.text(SIZE / 2 - w / 2, TITLE_Y, "Trip", ACCENT);
            for (i, l) in ROW_LABELS.iter().enumerate() {
                s.text(LABEL_X, ROWS_Y + i as i32 * ROW_PITCH, l, GREY);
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
            let q = "Reset trip?";
            big(s, SIZE / 2 - chars(q) as i32 * 12, 130, q, 3, WHITE);
            for (y, l) in [(180, "Distance, times and"), (200, "speeds go back to 0")] {
                s.text(SIZE / 2 - chars(l) as i32 * 8, y, l, GREY);
            }
        }
        let mut drew = self.cancel.draw(s, now);
        drew |= self.confirm.draw(s, now);
        drew
    }
}

fn caption(s: &mut impl Surface, cx: i32, y: i32, text: &str) {
    s.text(cx - chars(text) as i32 * 8, y, text, GREY);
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
        for imperial in [false, true] {
            for f in [busy(), waiting(), Frame { gps: Gps::Unavailable, ..waiting() }, Frame { gps: Gps::On(Status::Lost(2)), ..busy() }] {
                let f = Frame { imperial, ..f };
                for (page, screen) in [(false, Screen::Speed), (false, Screen::Details), (false, Screen::Confirm), (true, Screen::Speed)] {
                    let mut v = View::new(page);
                    v.go(screen);
                    assert_inside(&render(&mut v, &f), &format!("{screen:?} page={page} {f:?}"));
                }
            }
        }
    }

    #[test]
    fn widest_values_fit_their_columns() {
        // the widest text each cell can get stays left/right of the other column
        let v = View::new(false);
        let (lx, lw) = v.values[0].place("99999");
        let (rx, _) = v.values[1].place("999:59:59");
        assert!(lx + lw < rx, "trip {lx}+{lw} vs moving {rx}");
        let (sx, sw) = v.speed.place("1000");
        assert!(sx >= 20 && sx + sw <= SIZE - 20);
        for (i, r) in v.rows.iter().enumerate() {
            let (x, _) = r.place("999:59:59 xx");
            assert!(x > LABEL_X + chars(ROW_LABELS[i]) as i32 * 16, "row {i}");
        }
    }

    #[test]
    fn partial_redraw_matches_a_full_one() {
        let mut v = View::new(false);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        v.draw(&mut fb, &waiting(), 0);
        let before = fb.rects;
        assert!(v.draw(&mut fb, &busy(), 0));
        assert!(!v.draw(&mut fb, &busy(), 0), "nothing changed: nothing drawn");
        let partial = fb.rects - before;
        drop(fb);
        let mut w = View::new(false);
        let fresh = render(&mut w, &busy());
        assert_eq!(px, fresh);
        assert!(partial > 0);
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
