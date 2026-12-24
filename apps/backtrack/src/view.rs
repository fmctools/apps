//! The screens, drawn through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Black background, Inter
//! 20 px (`cmf_wp2_ui::font`) for text, dot-matrix figures for the big numbers, the stock colours: white values,
//! grey captions, the accent for warnings and the destructive button.
//!
//! ```text
//! Trail                           Back                            Clear?
//!  y  52 GPS status                y  52 "To start" | "Retrace"     y 150 "Clear the trail?"
//!  y  78 satellites                y  78 state line                 y 186 what it deletes
//!  y 104 walked (dots)             y 122..290 arrow, or the         y 250 Cancel | Clear pills
//!  y 186 "km walked"                       compass point (dots)
//!  y 230 / 254 points | to start   y 318 distance (dots) + unit
//!  y 296 Back pill                 y 384 Start | Retrace switch
//!  y 362 Clear | units pills
//! ```
//!
//! Only what changed is redrawn (a full-screen clear shows on the panel as a flicker): every text sits in a
//! [`Cell`] that clears its own old box, and the arrow repaints its square in place without clearing.

use crate::fmt::{self, Txt};
use crate::trail::{Gps, Mode};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::draw::{disc, ring, rrect};
use cmf_wp2_ui::motion::{cos, sin};
use cmf_wp2_ui::text::dots;
use cmf_wp2_ui::{font, Surface, C, ONE};

pub const BG: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
pub const GREY: u16 = 0x8C92;
pub const ACCENT: u16 = 0xFA23;
pub const ROW_BG: u16 = 0x2966;

const STATUS_Y: i32 = 52;
const SUB_Y: i32 = 78;
const BIG_Y: i32 = 104;
const BIG_PITCH: i32 = 9;
const BIG_DOT: i32 = 7;
const BIG_UNIT_Y: i32 = 186;
const CAPTION_Y: i32 = 230;
const VALUE_Y: i32 = 254;
const LEFT_CX: i32 = 150;
const RIGHT_CX: i32 = 316;

const ARROW_CY: i32 = 206;
const ARROW_R: i32 = 84;
const DIST_Y: i32 = 318;
const DIST_PITCH: i32 = 6;
const DIST_DOT: i32 = 5;

const CONFIRM_TITLE_Y: i32 = 150;
const CONFIRM_TEXT_Y: i32 = 186;

/// Boxes `(x, y, w, h)` of the touch targets.
type Box4 = (i32, i32, i32, i32);
const BACK_PILL: Box4 = (113, 296, 240, 56);
const CLEAR_PILL: Box4 = (95, 362, 130, 52);
const UNITS_PILL: Box4 = (241, 362, 130, 52);
const SWITCH: Box4 = (123, 384, 220, 44);
const CANCEL_PILL: Box4 = (64, 250, 160, 56);
const CONFIRM_PILL: Box4 = (242, 250, 160, 56);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Trail,
    Back,
    Clear,
    /// The first fix is far from the kept trail: a new walk, or add to the old one?
    NewWalk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Show(Screen),
    Units,
    Mode(Mode),
    Clear,
    /// The answer to [`Screen::NewWalk`]: `true` clears the old trail first.
    NewWalk(bool),
}

/// The point the arrow points at, seen from here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub dist_m: u32,
    /// Bearing from here, turns (0 = north).
    pub bearing: u16,
    /// Its index in the trail, and the trail's length.
    pub idx: usize,
    pub len: usize,
}

/// Everything a screen shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// `gps(true)` worked: without it only the "GPS unavailable" screen.
    pub available: bool,
    pub gps: Gps,
    pub points: usize,
    pub walked_m: u32,
    /// From here to the start, while the position is known.
    pub to_start_m: Option<u32>,
    pub target: Option<Target>,
    /// Direction of travel, turns; `None` standing still.
    pub course: Option<u16>,
    pub mode: Mode,
    pub home: bool,
    pub imperial: bool,
}

/// A text that clears its old box before drawing a different one.
#[derive(Default)]
struct Cell {
    shown: Option<(Txt, u16, i32)>,
    /// What the last draw covered.
    b: Option<Box4>,
}

#[derive(Clone, Copy)]
enum Style {
    Inter,
    Dots(i32, i32),
}

impl Cell {
    /// Shows `t` centred on `cx` (empty `t` clears). `true` if it drew.
    fn set(&mut self, s: &mut impl Surface, cx: i32, y: i32, t: Txt, c: u16, style: Style) -> bool {
        if self.shown == Some((t, c, cx)) {
            return false;
        }
        if let Some((x, y, w, h)) = self.b.take() {
            s.rect(x, y, w, h, BG);
        }
        self.shown = Some((t, c, cx));
        let text = t.as_str();
        if text.is_empty() {
            return true;
        }
        match style {
            Style::Inter => {
                let w = font::width(text);
                font::centre(s, cx, y, text, c);
                // Inter reaches a few px above its y and 21 px below (descenders)
                self.b = Some((cx - w / 2 - 2, y - 4, w + 4, font_h()));
            }
            Style::Dots(pitch, dot) => {
                let w = text.chars().count() as i32 * 8 * pitch;
                dots(s, cx - w / 2, y, text, pitch, dot, c);
                self.b = Some((cx - w / 2, y, w, 8 * pitch));
            }
        }
        true
    }

    /// Clears what it shows, so a neighbour can be drawn over the old box first.
    fn clear(&mut self, s: &mut impl Surface) {
        if let Some((x, y, w, h)) = self.b.take() {
            s.rect(x, y, w, h, BG);
        }
        self.shown = None;
    }

    fn reset(&mut self) {
        self.shown = None;
        self.b = None;
    }
}

const fn font_h() -> i32 {
    21 + 6
}

/// The look of the arrow square.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Aim {
    Empty,
    /// Angle on screen, 1/512 turns (0.7°).
    Arrow(u16),
    /// No course: the compass point of the target, in dots.
    Compass(&'static str),
    /// At the start: a dot in a ring, nothing to point at.
    Here,
}

pub struct View {
    pub screen: Screen,
    full: bool,
    status: Cell,
    sub: Cell,
    big: Cell,
    big_unit: Cell,
    left: Cell,
    right: Cell,
    dist: Cell,
    dist_unit: Cell,
    aim: Option<Aim>,
    units: Option<bool>,
    mode: Option<Mode>,
}

impl View {
    pub fn new() -> Self {
        View {
            screen: Screen::Trail,
            full: true,
            status: Cell::default(),
            sub: Cell::default(),
            big: Cell::default(),
            big_unit: Cell::default(),
            left: Cell::default(),
            right: Cell::default(),
            dist: Cell::default(),
            dist_unit: Cell::default(),
            aim: None,
            units: None,
            mode: None,
        }
    }

    pub fn go(&mut self, s: Screen) {
        if s != self.screen {
            self.screen = s;
            self.invalidate();
        }
    }

    /// Everything is drawn again at the next [`View::draw`] (a new screen, `RESUME`).
    pub fn invalidate(&mut self) {
        self.full = true;
    }

    pub fn crown(&self) -> Action {
        match self.screen {
            Screen::Trail => Action::Show(Screen::Back),
            Screen::Back => Action::Show(Screen::Trail),
            Screen::Clear | Screen::NewWalk => Action::None,
        }
    }

    pub fn tap(&self, x: i32, y: i32, f: &Frame) -> Action {
        if !f.available {
            return Action::None;
        }
        let hit = |b: Box4| x >= b.0 - 8 && x < b.0 + b.2 + 8 && y >= b.1 - 8 && y < b.1 + b.3 + 8;
        match self.screen {
            Screen::Trail if hit(BACK_PILL) => Action::Show(Screen::Back),
            Screen::Trail if hit(CLEAR_PILL) => Action::Show(Screen::Clear),
            Screen::Trail if hit(UNITS_PILL) => Action::Units,
            Screen::Back if hit(SWITCH) => {
                let m = if x < SWITCH.0 + SWITCH.2 / 2 { Mode::Start } else { Mode::Retrace };
                if m == f.mode { Action::None } else { Action::Mode(m) }
            }
            Screen::Clear if hit(CANCEL_PILL) => Action::Show(Screen::Trail),
            Screen::Clear if hit(CONFIRM_PILL) => Action::Clear,
            Screen::NewWalk if hit(CANCEL_PILL) => Action::NewWalk(false),
            Screen::NewWalk if hit(CONFIRM_PILL) => Action::NewWalk(true),
            _ => Action::None,
        }
    }

    /// Draws what changed; `true` if anything was drawn (then `show`).
    pub fn draw(&mut self, s: &mut impl Surface, f: &Frame) -> bool {
        let full = core::mem::take(&mut self.full);
        if full {
            s.rect(0, 0, cmf_wp2_ui::SIZE, cmf_wp2_ui::SIZE, BG);
            for c in [&mut self.status, &mut self.sub, &mut self.big, &mut self.big_unit, &mut self.left, &mut self.right, &mut self.dist, &mut self.dist_unit] {
                c.reset();
            }
            self.aim = None;
            self.units = None;
            self.mode = None;
        }
        if !f.available {
            if full {
                font::centre(s, C, 210, "GPS unavailable", WHITE);
                return true;
            }
            return false;
        }
        match self.screen {
            Screen::Trail => self.draw_trail(s, f, full),
            Screen::Back => self.draw_back(s, f),
            Screen::Clear => {
                if full {
                    font::centre(s, C, CONFIRM_TITLE_Y, "Clear the trail?", WHITE);
                    font::centre(s, C, CONFIRM_TEXT_Y, "Every point is deleted", GREY);
                    pill(s, CANCEL_PILL, "Cancel", ROW_BG, WHITE);
                    pill(s, CONFIRM_PILL, "Clear", ACCENT, WHITE);
                }
                full
            }
            Screen::NewWalk => {
                if full {
                    font::centre(s, C, CONFIRM_TITLE_Y, "New walk?", WHITE);
                    font::centre(s, C, CONFIRM_TEXT_Y, "You are far from the trail", GREY);
                    pill(s, CANCEL_PILL, "Add to it", ROW_BG, WHITE);
                    pill(s, CONFIRM_PILL, "New walk", ACCENT, WHITE);
                }
                full
            }
        }
    }

    fn draw_trail(&mut self, s: &mut impl Surface, f: &Frame, full: bool) -> bool {
        let mut drew = full;
        let (status, colour) = match f.gps {
            Gps::Searching(_) => ("Waiting for GPS", WHITE),
            Gps::Lost => ("GPS signal lost", ACCENT),
            Gps::Good(_) => ("Recording", WHITE),
        };
        drew |= self.status.set(s, C, STATUS_Y, Txt::of(status), colour, Style::Inter);
        let sats = match f.gps {
            Gps::Searching(n) | Gps::Good(n) => *Txt::default().num(n as u32).push(if n == 1 { " satellite" } else { " satellites" }),
            Gps::Lost => Txt::default(),
        };
        drew |= self.sub.set(s, C, SUB_Y, sats, GREY, Style::Inter);
        let (n, unit) = fmt::distance(f.walked_m, f.imperial);
        drew |= self.big.set(s, C, BIG_Y, n, WHITE, Style::Dots(BIG_PITCH, BIG_DOT));
        drew |= self.big_unit.set(s, C, BIG_UNIT_Y, *Txt::of(unit).push(" walked"), GREY, Style::Inter);
        if full {
            font::centre(s, LEFT_CX, CAPTION_Y, "Points", GREY);
            font::centre(s, RIGHT_CX, CAPTION_Y, "To start", GREY);
            pill(s, BACK_PILL, "Back", WHITE, BG);
            pill(s, CLEAR_PILL, "Clear", ACCENT, WHITE);
        }
        drew |= self.left.set(s, LEFT_CX, VALUE_Y, *Txt::default().num(f.points as u32), WHITE, Style::Inter);
        let to_start = match f.to_start_m {
            Some(m) => {
                let (n, u) = fmt::distance(m, f.imperial);
                *Txt::default().push(n.as_str()).push(" ").push(u)
            }
            None => Txt::of("--"),
        };
        drew |= self.right.set(s, RIGHT_CX, VALUE_Y, to_start, WHITE, Style::Inter);
        if self.units != Some(f.imperial) {
            self.units = Some(f.imperial);
            pill(s, UNITS_PILL, if f.imperial { "Miles" } else { "Km" }, ROW_BG, WHITE);
            drew = true;
        }
        drew
    }

    fn draw_back(&mut self, s: &mut impl Surface, f: &Frame) -> bool {
        let mut drew = false;
        let title = if f.mode == Mode::Start { "To start" } else { "Retrace" };
        drew |= self.status.set(s, C, STATUS_Y, Txt::of(title), WHITE, Style::Inter);
        let here = matches!(f.gps, Gps::Good(_));
        let (line, colour) = match (f.target, f.gps) {
            (None, _) => (Txt::of("No trail yet"), GREY),
            (_, Gps::Searching(_)) => (Txt::of("Waiting for GPS"), GREY),
            (_, Gps::Lost) => (Txt::of("GPS signal lost"), ACCENT),
            _ if f.home => (Txt::of("At the start"), ACCENT),
            _ if f.course.is_none() => (Txt::of("Walk to aim"), GREY),
            (Some(t), _) if f.mode == Mode::Retrace => (*Txt::default().push("Point ").num(t.idx as u32 + 1).push(" of ").num(t.len as u32), GREY),
            _ => (Txt::default(), GREY),
        };
        drew |= self.sub.set(s, C, SUB_Y, line, colour, Style::Inter);
        let aim = match (f.target, here, f.course) {
            (Some(t), true, _) if f.home && t.idx == 0 && t.dist_m <= crate::trail::ARRIVE_M => Aim::Here,
            (Some(t), true, Some(c)) => Aim::Arrow(t.bearing.wrapping_sub(c) >> 7),
            (Some(t), true, None) => Aim::Compass(crate::geo::cardinal(t.bearing)),
            _ => Aim::Empty,
        };
        if self.aim != Some(aim) {
            let was = self.aim.replace(aim);
            let (x, y, side) = (C - ARROW_R - 2, ARROW_CY - ARROW_R - 2, 2 * ARROW_R + 5);
            match aim {
                Aim::Arrow(a) => arrow(s, C, ARROW_CY, ARROW_R, a << 7, Rgb::from565(WHITE), Rgb::from565(BG)),
                Aim::Compass(p) => {
                    if was.is_some() {
                        s.rect(x, y, side, side, BG);
                    }
                    let w = p.len() as i32 * 8 * BIG_PITCH;
                    dots(s, C - w / 2, ARROW_CY - 4 * BIG_PITCH, p, BIG_PITCH, BIG_DOT, GREY);
                }
                Aim::Here => {
                    if was.is_some() {
                        s.rect(x, y, side, side, BG);
                    }
                    let (fg, bg) = (Rgb::from565(WHITE), Rgb::from565(BG));
                    ring(s, C, ARROW_CY, 52, 60, fg, bg);
                    disc(s, C, ARROW_CY, 22, fg, bg);
                }
                Aim::Empty => {
                    if was.is_some() {
                        s.rect(x, y, side, side, BG);
                    }
                }
            }
            drew = true;
        }
        let (n, u) = match (f.target, here) {
            (Some(t), true) => fmt::distance(t.dist_m, f.imperial),
            _ => (Txt::default(), ""),
        };
        // the number centred, the unit right after it
        let nw = n.as_str().len() as i32 * 8 * DIST_PITCH;
        let uw = font::width(u);
        let cx = C - (uw + 10) / 2;
        let (ux, uy) = (cx + nw / 2 + 10 + uw / 2, DIST_Y + 8 * DIST_PITCH - 20);
        if self.dist.shown != Some((n, WHITE, cx)) || self.dist_unit.shown != Some((Txt::of(u), GREY, ux)) {
            // the number and its unit move together: clear both before drawing either
            self.dist.clear(s);
            self.dist_unit.clear(s);
        }
        drew |= self.dist.set(s, cx, DIST_Y, n, WHITE, Style::Dots(DIST_PITCH, DIST_DOT));
        drew |= self.dist_unit.set(s, ux, uy, Txt::of(u), GREY, Style::Inter);
        if self.mode != Some(f.mode) {
            self.mode = Some(f.mode);
            switch(s, f.mode);
            drew = true;
        }
        drew
    }
}

impl Default for View {
    fn default() -> Self {
        Self::new()
    }
}

fn pill(s: &mut impl Surface, (x, y, w, h): Box4, label: &str, bg: u16, fg: u16) {
    rrect(s, x, y, w, h, h / 2, Rgb::from565(bg), Rgb::from565(BG));
    font::centre(s, x + w / 2, y + (h - 20) / 2, label, fg);
}

/// The Start | Retrace switch: the chosen half filled white.
fn switch(s: &mut impl Surface, mode: Mode) {
    let (x, y, w, h) = SWITCH;
    rrect(s, x, y, w, h, h / 2, Rgb::from565(ROW_BG), Rgb::from565(BG));
    let half = w / 2;
    let on_left = mode == Mode::Start;
    let ox = if on_left { x } else { x + half };
    rrect(s, ox + 3, y + 3, half - 6, h - 6, (h - 6) / 2, Rgb::from565(WHITE), Rgb::from565(ROW_BG));
    let ty = y + (h - 20) / 2;
    font::centre(s, x + half / 2, ty, "Start", if on_left { BG } else { WHITE });
    font::centre(s, x + half + half / 2, ty, "Retrace", if on_left { WHITE } else { BG });
}

/// One straight edge of a convex outline: inside where `nx·(x - px) + ny·(y - py) > 0` (n a Q14 unit normal).
#[derive(Clone, Copy)]
struct Edge {
    px: i32,
    py: i32,
    nx: i32,
    ny: i32,
}

/// The three inward edges of a triangle, points in 1/256 px.
fn triangle(p: [(i32, i32); 3]) -> [Edge; 3] {
    let mut out = [Edge { px: 0, py: 0, nx: 0, ny: 0 }; 3];
    for i in 0..3 {
        let (a, b, r) = (p[i], p[(i + 1) % 3], p[(i + 2) % 3]);
        let (dx, dy) = ((b.0 - a.0) as i64, (b.1 - a.1) as i64);
        let len = ((dx * dx + dy * dy) as u64).isqrt().max(1) as i64;
        let (mut nx, mut ny) = (-(dy << 14) / len, (dx << 14) / len);
        if nx * ((r.0 - a.0) as i64) + ny * ((r.1 - a.1) as i64) < 0 {
            nx = -nx;
            ny = -ny;
        }
        out[i] = Edge { px: a.0, py: a.1, nx: nx as i32, ny: ny as i32 };
    }
    out
}

/// Pixel coverage 0..=256 of a triangle at the pixel centre (x, y) in 1/256 px.
fn cover(t: &[Edge; 3], x: i32, y: i32) -> i32 {
    let mut d = i32::MAX;
    for e in t {
        let v = ((e.nx as i64 * (x - e.px) as i64 + e.ny as i64 * (y - e.py) as i64) >> 14) as i32;
        d = d.min(v);
    }
    (d + 128).clamp(0, 256)
}

/// The navigation arrow: a chevron of radius `r` around (cx, cy) pointing at angle `a` (turns, 0 = up, clockwise),
/// antialiased. Paints its whole square, background included, so it replaces the last arrow without a clear.
pub fn arrow(s: &mut impl Surface, cx: i32, cy: i32, r: i32, a: u16, fg: Rgb, bg: Rgb) {
    let (c, sn) = (cos(a), sin(a));
    let (ox, oy) = (cx * 256 + 128, cy * 256 + 128);
    // local outline in r/100 units, pointing up (y down)
    let at = |lx: i32, ly: i32| {
        let (x, y) = (lx * r * 256 / 100, ly * r * 256 / 100);
        (ox + ((x * c - y * sn) >> 14), oy + ((x * sn + y * c) >> 14))
    };
    let (tip, right, left, notch) = (at(0, -100), at(60, 72), at(-60, 72), at(0, 32));
    let body = triangle([tip, right, left]);
    // the notch cut out of the base: its sides run through the wings and close well outside the body
    let far = |w: (i32, i32)| (notch.0 + (w.0 - notch.0) * 3, notch.1 + (w.1 - notch.1) * 3);
    let cut = triangle([notch, far(right), far(left)]);
    const LEVELS: i32 = 16;
    let mut shades = [0u16; LEVELS as usize + 1];
    for (k, v) in shades.iter_mut().enumerate() {
        *v = bg.mix(fg, k as i32 * ONE / LEVELS).rgb565();
    }
    let (x0, x1, y0, y1) = (cx - r - 2, cx + r + 3, cy - r - 2, cy + r + 3);
    for y in y0..y1 {
        let py = y * 256 + 128;
        let mut run: Option<(i32, u16)> = None;
        for x in x0..x1 {
            let px = x * 256 + 128;
            let k = cover(&body, px, py) * (256 - cover(&cut, px, py)) / 256;
            let colour = shades[((k * LEVELS + 128) / 256) as usize];
            match run {
                Some((_, c)) if c == colour => {}
                Some((rx, c)) => {
                    s.rect(rx, y, x - rx, 1, c);
                    run = Some((x, colour));
                }
                None => run = Some((x, colour)),
            }
        }
        if let Some((rx, c)) = run {
            s.rect(rx, y, x1 - rx, 1, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    fn fb() -> Vec<u16> {
        vec![0x1234u16; 466 * 466]
    }

    fn frame() -> Frame {
        Frame {
            available: true,
            gps: Gps::Good(9),
            points: 42,
            walked_m: 1234,
            to_start_m: Some(310),
            target: Some(Target { dist_m: 310, bearing: 0, idx: 0, len: 42 }),
            course: Some(0),
            mode: Mode::Start,
            home: false,
            imperial: false,
        }
    }

    /// Mean x, y of the lit pixels in the arrow's square.
    fn centroid(px: &[u16]) -> (i32, i32) {
        let (mut sx, mut sy, mut n) = (0i64, 0i64, 0i64);
        for y in ARROW_CY - ARROW_R - 2..ARROW_CY + ARROW_R + 3 {
            for x in C - ARROW_R - 2..C + ARROW_R + 3 {
                if px[(y * 466 + x) as usize] == WHITE {
                    sx += x as i64;
                    sy += y as i64;
                    n += 1;
                }
            }
        }
        assert!(n > 2000, "arrow too small: {n} px");
        ((sx / n) as i32, (sy / n) as i32)
    }

    #[test]
    fn arrow_points_where_the_target_is() {
        // the centroid of a chevron sits behind its centre on the pointing axis, so check the tip instead:
        // the lit pixel farthest from the centre lies in the pointing direction
        for (bearing, course, want) in [(0u16, 0u16, (0, -1)), (16384, 0, (1, 0)), (32768, 0, (0, 1)), (0, 16384, (-1, 0)), (40960, 8192, (0, 1))] {
            let mut px = fb();
            let mut v = View::new();
            v.go(Screen::Back);
            let f = Frame { target: Some(Target { dist_m: 310, bearing, idx: 0, len: 42 }), course: Some(course), ..frame() };
            assert!(v.draw(&mut Fb::new(&mut px), &f));
            // ahead of the centre is arrow, behind it (past the notch) is background
            let lit = |k: i32| {
                let (x, y) = (C + want.0 * ARROW_R * k / 100, ARROW_CY + want.1 * ARROW_R * k / 100);
                px[(y * 466 + x) as usize] == WHITE
            };
            assert!(lit(85) && lit(40) && !lit(-50), "b {bearing} c {course}: wrong way");
            let _ = centroid(&px);
        }
    }

    #[test]
    fn arrow_repaints_without_leftovers() {
        let mut a = fb();
        let mut b = fb();
        let (fg, bg) = (Rgb::from565(WHITE), Rgb::from565(BG));
        arrow(&mut Fb::new(&mut a), C, ARROW_CY, ARROW_R, 5000, fg, bg);
        arrow(&mut Fb::new(&mut a), C, ARROW_CY, ARROW_R, 30000, fg, bg);
        arrow(&mut Fb::new(&mut b), C, ARROW_CY, ARROW_R, 30000, fg, bg);
        assert!(a == b, "a second arrow over the first must equal a fresh one");
        // the notch is cut: the point on the axis just behind the notch is background
        let notch_behind = ((ARROW_CY + ARROW_R * 55 / 100) * 466 + C) as usize;
        let mut up = fb();
        arrow(&mut Fb::new(&mut up), C, ARROW_CY, ARROW_R, 0, fg, bg);
        assert_eq!(up[notch_behind], BG);
        assert_eq!(up[(ARROW_CY * 466 + C) as usize], WHITE);
    }

    #[test]
    fn no_course_shows_the_compass_point() {
        let mut px = fb();
        let mut v = View::new();
        v.go(Screen::Back);
        v.draw(&mut Fb::new(&mut px), &Frame { course: Some(0), ..frame() });
        // then standing still: the arrow's square must be cleared before the letters
        v.draw(&mut Fb::new(&mut px), &Frame { course: None, ..frame() });
        let lit = px.iter().filter(|&&c| c == WHITE).count();
        // only the white switch half, its text and the distance stay white; no arrow
        let mut fresh = fb();
        let mut w = View::new();
        w.go(Screen::Back);
        w.draw(&mut Fb::new(&mut fresh), &Frame { course: None, ..frame() });
        assert_eq!(lit, fresh.iter().filter(|&&c| c == WHITE).count());
        assert!(px == fresh);
    }

    #[test]
    fn redraw_only_on_change() {
        let mut px = fb();
        let mut v = View::new();
        let f = frame();
        assert!(v.draw(&mut Fb::new(&mut px), &f));
        assert!(!v.draw(&mut Fb::new(&mut px), &f));
        assert!(v.draw(&mut Fb::new(&mut px), &Frame { walked_m: 1300, ..f }));
        // a changed value leaves the same pixels as drawing it fresh
        let mut fresh = fb();
        View::new().draw(&mut Fb::new(&mut fresh), &Frame { walked_m: 1300, ..f });
        assert!(px == fresh);
    }

    #[test]
    fn every_screen_and_state_redraws_cleanly() {
        let states = [
            frame(),
            Frame { gps: Gps::Searching(3), to_start_m: None, ..frame() },
            Frame { gps: Gps::Lost, ..frame() },
            Frame { home: true, ..frame() },
            Frame { home: true, target: Some(Target { dist_m: 4, bearing: 100, idx: 0, len: 42 }), ..frame() },
            Frame { mode: Mode::Retrace, target: Some(Target { dist_m: 40, bearing: 9000, idx: 11, len: 42 }), ..frame() },
            Frame { target: None, points: 0, walked_m: 0, to_start_m: None, ..frame() },
            Frame { imperial: true, walked_m: 16_000, ..frame() },
            Frame { course: None, ..frame() },
        ];
        for screen in [Screen::Trail, Screen::Back, Screen::Clear, Screen::NewWalk] {
            let mut px = fb();
            let mut v = View::new();
            v.go(screen);
            for a in states {
                for b in states {
                    v.draw(&mut Fb::new(&mut px), &a);
                    v.draw(&mut Fb::new(&mut px), &b);
                    let mut fresh = fb();
                    let mut w = View::new();
                    w.go(screen);
                    w.draw(&mut Fb::new(&mut fresh), &b);
                    if let Some(i) = (0..px.len()).find(|&i| px[i] != fresh[i]) {
                        panic!("{screen:?}: {a:?} then {b:?} differs at {},{}: {:04x} vs {:04x}", i % 466, i / 466, px[i], fresh[i]);
                    }
                }
            }
        }
    }

    #[test]
    fn taps() {
        let v = View::new();
        let f = frame();
        assert_eq!(v.tap(233, 320, &f), Action::Show(Screen::Back));
        assert_eq!(v.tap(160, 388, &f), Action::Show(Screen::Clear));
        assert_eq!(v.tap(300, 388, &f), Action::Units);
        assert_eq!(v.tap(233, 150, &f), Action::None);
        let mut v = View::new();
        v.go(Screen::Back);
        assert_eq!(v.tap(300, 400, &f), Action::Mode(Mode::Retrace));
        assert_eq!(v.tap(170, 400, &f), Action::None);
        v.go(Screen::Clear);
        assert_eq!(v.tap(140, 270, &f), Action::Show(Screen::Trail));
        assert_eq!(v.tap(320, 270, &f), Action::Clear);
        v.go(Screen::NewWalk);
        assert_eq!(v.tap(140, 270, &f), Action::NewWalk(false));
        assert_eq!(v.tap(320, 270, &f), Action::NewWalk(true));
        assert_eq!(v.tap(233, 150, &f), Action::None);
        assert_eq!(v.crown(), Action::None, "the crown does not skip the question");
        assert_eq!(View::new().tap(233, 320, &Frame { available: false, ..f }), Action::None);
    }

    #[test]
    fn everything_inside_the_circle() {
        // every lit pixel of every screen lies inside the round panel with a margin
        for screen in [Screen::Trail, Screen::Back, Screen::Clear, Screen::NewWalk] {
            for f in [frame(), Frame { imperial: true, walked_m: 99_999, to_start_m: Some(99_999), ..frame() }, Frame { available: false, ..frame() }] {
                let mut px = vec![0u16; 466 * 466];
                let mut v = View::new();
                v.go(screen);
                v.draw(&mut Fb::new(&mut px), &f);
                for y in 0..466 {
                    for x in 0..466 {
                        if px[(y * 466 + x) as usize] != 0 {
                            let (dx, dy) = (x - 233, y - 233);
                            assert!(dx * dx + dy * dy <= 228 * 228, "{screen:?} lit at {x},{y}");
                        }
                    }
                }
            }
        }
    }
}
