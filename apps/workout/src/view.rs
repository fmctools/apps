//! The screens, drawn through `cmf_wp2_ui::Surface` so host tests see the watch's pixels. Black background, Inter
//! (`cmf_wp2_ui::font`) for words, dot-matrix figures for the numbers read at a glance (heart rate, time, distance,
//! pace), the stock grey and accent. The zone colour is the one extra colour: it tints the heart rate, the zone name
//! and a ring round the edge, so the zone reads from the corner of an eye.
//!
//! Layout on the round 466×466 panel; the loader's status bar keeps the top 30 px.
//!
//! ```text
//! Setup                    Running                       Paused              Summary
//!  y  52 "Workout"          y  50 elapsed (dots 4)        y  56 "Paused"      y  52 "Workout done"
//!  y 100.. four rows        y 100 heart rate (dots 11)    y  96 time (dots 6) y  92.. rows, label | value
//!        Run outside        y 196 zone name               y 230 Resume        y 252 "Time in zones"
//!        Indoor             y 252 captions                y 310 End           y 276 zone bar
//!        Age, max           y 280 distance | pace                             y 300 / 322 zone, minutes
//!        Units                    (indoor: avg | max)                         y 372 Done
//!                           y 344 GPS status
//! ```

use crate::fmt::{self, Text};
use crate::workout::{max_hr, zone, Settings, Workout, ZONES};
use cmf_wp2_ui::color::{rgb565, Rgb};
use cmf_wp2_ui::draw::{arc, rrect};
use cmf_wp2_ui::font;
use cmf_wp2_ui::text::dots;
use cmf_wp2_ui::{Surface, C, SIZE};

pub const BG: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
/// `stock::GREY`, `stock::ACCENT`, `stock::ROW_BG`.
pub const GREY: u16 = 0x8C92;
pub const ACCENT: u16 = 0xFA23;
pub const ROW_BG: u16 = 0x2966;

/// Colour of zone 0 (under zone 1) to 5: grey, then cool to hot.
pub const ZONE_COLOURS: [u16; ZONES + 1] = [
    GREY,
    rgb565(150, 170, 200),
    rgb565(70, 150, 255),
    rgb565(70, 220, 110),
    rgb565(255, 160, 40),
    rgb565(255, 70, 50),
];
const ZONE_NAMES: [&str; ZONES + 1] = ["Under zone 1", "Zone 1", "Zone 2", "Zone 3", "Zone 4", "Zone 5"];

/// The zone ring along the edge, open at the top where the loader's status bar sits (`RING_GAP` turns, 65536 = 1).
const RING_IN: i32 = 221;
const RING_OUT: i32 = 230;
const RING_GAP: u32 = 10_000;
const RING_START: u16 = (49_152 + RING_GAP / 2) as u16;

/// What the running screen says about the GPS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gps {
    /// Indoor workout: no GPS.
    Off,
    /// The loader has no GPS for apps.
    Unavailable,
    Waiting,
    Fix,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    /// `focus` 0 Run outside, 1 Indoor, 2 Age, 3 Units, or [`NO_FOCUS`]; `editing`: the crown turns the age.
    Setup { focus: u8, editing: bool },
    /// The watch has no heart rate for apps.
    NoHeart,
    Running,
    /// `end`: End is selected, else Resume.
    Paused { end: bool },
    Summary,
}

pub const SETUP_ROWS: u8 = 4;
/// Setup as it opens: no row selected until the crown turns, so a crown press there leaves instead of starting a run.
pub const NO_FOCUS: u8 = u8::MAX;

/// What a crown press does on setup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SetupPress {
    Leave,
    Row(u8),
}

pub fn setup_press(focus: u8) -> SetupPress {
    if focus < SETUP_ROWS { SetupPress::Row(focus) } else { SetupPress::Leave }
}

/// The row a crown turn selects on setup. The first turn, either way, selects the top row.
pub fn setup_turn(focus: u8, delta: i32) -> u8 {
    if focus >= SETUP_ROWS {
        return 0;
    }
    (focus as i32 + delta).clamp(0, SETUP_ROWS as i32 - 1) as u8
}

/// The summary's distance: "No GPS fix" for an outdoor run that never had one, so a zero is never shown as measured.
pub fn summary_distance(w: &Workout, miles: bool) -> Text<16> {
    if !w.track.had_fix() {
        return fmt::of("No GPS fix");
    }
    let mut d: Text<16> = fmt::of(fmt::distance(w.track.distance_mm, miles).as_str());
    d.push(" ").push(fmt::unit(miles));
    d
}
const ROW_X: i32 = 70;
const ROW_W: i32 = SIZE - 2 * ROW_X;
const ROW_Y: i32 = 96;
const ROW_H: i32 = 56;
const ROW_STEP: i32 = 64;
const PILL_X: i32 = 93;
const PILL_W: i32 = SIZE - 2 * PILL_X;
const PILL_H: i32 = 64;
const RESUME_Y: i32 = 222;
const END_Y: i32 = 302;
const DONE_X: i32 = 153;
const DONE_W: i32 = 160;
const DONE_Y: i32 = 368;
const DONE_H: i32 = 56;

/// What a tap on the screen means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Row(u8),
    Resume,
    End,
    Done,
}

pub fn hit(screen: Screen, x: i32, y: i32) -> Option<Hit> {
    let inside = |bx: i32, by: i32, w: i32, h: i32| x >= bx - 8 && x < bx + w + 8 && y >= by - 4 && y < by + h + 4;
    match screen {
        Screen::Setup { .. } => (0..SETUP_ROWS).find(|&r| inside(ROW_X, row_y(r), ROW_W, ROW_H)).map(Hit::Row),
        Screen::Paused { .. } if inside(PILL_X, RESUME_Y, PILL_W, PILL_H) => Some(Hit::Resume),
        Screen::Paused { .. } if inside(PILL_X, END_Y, PILL_W, PILL_H) => Some(Hit::End),
        Screen::Summary | Screen::NoHeart if inside(DONE_X, DONE_Y, DONE_W, DONE_H) => Some(Hit::Done),
        _ => None,
    }
}

fn row_y(r: u8) -> i32 {
    ROW_Y + r as i32 * ROW_STEP
}

/// Text height for the clear box of an Inter line.
const LINE_H: i32 = font::HEIGHT + 2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    Inter,
    Dots(i32),
}

/// One piece of text that changes in place: redrawn only when its text or colour changed.
#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    last: Option<(Text<16>, u16)>,
    bbox: (i32, i32, i32, i32),
}

impl Slot {
    fn draw(&mut self, s: &mut impl Surface, cx: i32, y: i32, style: Style, text: &str, c: u16) -> bool {
        let key = (fmt::of::<16>(text), c);
        if self.last == Some(key) {
            return false;
        }
        let (ox, oy, ow, oh) = self.bbox;
        s.rect(ox, oy, ow, oh, BG);
        let (w, h) = match style {
            Style::Inter => (font::width(text), LINE_H),
            Style::Dots(p) => (text.len() as i32 * 8 * p, 8 * p),
        };
        let x = cx - w / 2;
        match style {
            Style::Inter => {
                font::draw(s, x, y, text, c);
            }
            Style::Dots(p) => dots(s, x, y, text, p, p - p / 4, c),
        }
        self.bbox = (x, y, w, h);
        self.last = Some(key);
        true
    }
}

/// Everything a screen shows.
pub struct Frame<'a> {
    pub settings: Settings,
    pub workout: Option<&'a Workout>,
    pub gps: Gps,
    pub now: u32,
}

#[derive(Default)]
pub struct View {
    drawn: Option<(Screen, Settings)>,
    ring: Option<u16>,
    time: Slot,
    hr: Slot,
    zone: Slot,
    left: Slot,
    right: Slot,
    gps: Slot,
}

const LEFT_CX: i32 = 140;
const RIGHT_CX: i32 = 326;

impl View {
    pub fn invalidate(&mut self) {
        *self = View::default();
    }

    /// Draws what changed since the last call; `true` when anything was drawn (then `show()`).
    pub fn draw(&mut self, s: &mut impl Surface, screen: Screen, f: &Frame) -> bool {
        // a new screen, or the age or unit changed on setup: drawn from scratch
        let key = (screen, f.settings);
        if self.drawn == Some(key) && screen != Screen::Running {
            return false;
        }
        let first = self.drawn != Some(key);
        if first {
            *self = View::default();
            s.rect(0, 0, SIZE, SIZE, BG);
            self.drawn = Some(key);
        }
        match screen {
            Screen::Setup { focus, editing } => setup(s, f.settings, focus, editing),
            Screen::NoHeart => no_heart(s),
            Screen::Running => return self.running(s, f) || first,
            Screen::Paused { end } => paused(s, f, end),
            Screen::Summary => summary(s, f),
        }
        true
    }

    fn running(&mut self, s: &mut impl Surface, f: &Frame) -> bool {
        let Some(w) = f.workout else { return false };
        let mut any = false;
        let bpm = w.bpm(f.now);
        // the zone of the reading on screen, not the gated one: the number and its colour always agree
        let z = bpm.map(|b| zone(b, w.max_hr));
        let zc = z.map_or(GREY, |z| ZONE_COLOURS[z as usize]);
        let ring_c = w.gate.shown().map_or(ROW_BG, |z| ZONE_COLOURS[z as usize]);
        if self.ring != Some(ring_c) {
            arc(s, C, C, RING_IN, RING_OUT, RING_START, 65_536 - RING_GAP, Rgb::from565(ring_c), None, Rgb::from565(BG));
            self.ring = Some(ring_c);
            any = true;
        }
        any |= self.time.draw(s, C, 50, Style::Dots(4), fmt::clock(w.active_ms).as_str(), WHITE);
        any |= self.hr.draw(s, C, 100, Style::Dots(11), fmt::bpm(bpm).as_str(), zc);
        let name = match z {
            Some(z) => ZONE_NAMES[z as usize],
            None => "No reading",
        };
        any |= self.zone.draw(s, C, 196, Style::Inter, name, zc);
        if f.gps == Gps::Off {
            if self.drawn_captions() {
                caption(s, LEFT_CX, 252, "Avg bpm");
                caption(s, RIGHT_CX, 252, "Max bpm");
            }
            let avg = fmt::bpm(w.avg_hr());
            let max = fmt::bpm((w.hr_max > 0).then_some(w.hr_max));
            any |= self.left.draw(s, LEFT_CX, 280, Style::Dots(4), avg.as_str(), WHITE);
            any |= self.right.draw(s, RIGHT_CX, 280, Style::Dots(4), max.as_str(), WHITE);
        } else {
            let miles = f.settings.miles;
            if self.drawn_captions() {
                let mut d: Text<16> = fmt::of("Distance ");
                d.push(fmt::unit(miles));
                let mut p: Text<16> = fmt::of("Pace /");
                p.push(fmt::unit(miles));
                caption(s, LEFT_CX, 252, d.as_str());
                caption(s, RIGHT_CX, 252, p.as_str());
            }
            let dist = fmt::distance(w.track.distance_mm, miles);
            let pace = fmt::pace(if f.gps == Gps::Fix { w.track.pace_s_km() } else { None }, miles);
            any |= self.left.draw(s, LEFT_CX, 280, Style::Dots(4), dist.as_str(), WHITE);
            any |= self.right.draw(s, RIGHT_CX, 280, Style::Dots(4), pace.as_str(), WHITE);
            let (msg, c) = match f.gps {
                Gps::Unavailable => ("No GPS on this watch", ACCENT),
                Gps::Waiting => ("Waiting for GPS", ACCENT),
                _ => ("GPS", GREY),
            };
            any |= self.gps.draw(s, C, 344, Style::Inter, msg, c);
        }
        any
    }

    /// The captions under the line are static: drawn once per screen (the first time the left value is drawn).
    fn drawn_captions(&self) -> bool {
        self.left.last.is_none()
    }
}

fn caption(s: &mut impl Surface, cx: i32, y: i32, text: &str) {
    font::centre(s, cx, y, text, GREY);
}

fn title(s: &mut impl Surface, y: i32, text: &str) {
    font::centre(s, C, y, text, ACCENT);
}

fn pill(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, label: &str, fill: u16, fg: u16) {
    rrect(s, x, y, w, h, h / 2, Rgb::from565(fill), Rgb::from565(BG));
    font::centre(s, x + w / 2, y + (h - 16) / 2 - 2, label, fg);
}

fn setup(s: &mut impl Surface, st: Settings, focus: u8, editing: bool) {
    title(s, 52, "Workout");
    for r in 0..SETUP_ROWS {
        let y = row_y(r);
        let selected = r == focus;
        if selected {
            rrect(s, ROW_X, y, ROW_W, ROW_H, 16, Rgb::from565(if editing { ACCENT } else { ROW_BG }), Rgb::from565(BG));
        }
        let ty = y + (ROW_H - 16) / 2 - 2;
        match r {
            0 => font::centre(s, C, ty, "Run outside", WHITE),
            1 => font::centre(s, C, ty, "Indoor", WHITE),
            2 => {
                let mut l: Text<16> = fmt::of("Age ");
                l.num(st.age as u32);
                let mut v: Text<16> = fmt::of("Max ");
                v.num(max_hr(st.age));
                font::draw(s, ROW_X + 24, ty, l.as_str(), WHITE);
                font::draw(s, ROW_X + ROW_W - 24 - font::width(v.as_str()), ty, v.as_str(), if editing { WHITE } else { GREY });
            }
            _ => {
                let v = if st.miles { "Miles" } else { "Kilometers" };
                font::draw(s, ROW_X + 24, ty, "Units", WHITE);
                font::draw(s, ROW_X + ROW_W - 24 - font::width(v), ty, v, GREY);
            }
        }
    }
}

fn no_heart(s: &mut impl Surface) {
    title(s, 52, "Workout");
    font::centre(s, C, 180, "Heart rate is not", WHITE);
    font::centre(s, C, 208, "available on this watch.", WHITE);
    pill(s, DONE_X, DONE_Y, DONE_W, DONE_H, "Close", ROW_BG, WHITE);
}

fn paused(s: &mut impl Surface, f: &Frame, end: bool) {
    title(s, 56, "Paused");
    if let Some(w) = f.workout {
        let t = fmt::clock(w.active_ms);
        let wdt = t.as_str().len() as i32 * 48;
        dots(s, C - wdt / 2, 96, t.as_str(), 6, 5, WHITE);
        if w.outdoor {
            let mut d = fmt::distance(w.track.distance_mm, f.settings.miles);
            d.push(" ").push(fmt::unit(f.settings.miles));
            font::centre(s, C, 160, d.as_str(), GREY);
        }
    }
    let (r, e) = if end { (ROW_BG, ACCENT) } else { (ACCENT, ROW_BG) };
    pill(s, PILL_X, RESUME_Y, PILL_W, PILL_H, "Resume", r, WHITE);
    pill(s, PILL_X, END_Y, PILL_W, PILL_H, "End", e, WHITE);
}

fn summary(s: &mut impl Surface, f: &Frame) {
    title(s, 52, "Workout done");
    let Some(w) = f.workout else { return };
    let miles = f.settings.miles;
    let mut rows: [(&str, Text<16>); 5] = Default::default();
    let mut n = 0;
    let mut put = |label: &'static str, v: Text<16>| {
        rows[n] = (label, v);
        n += 1;
    };
    put("Time", fmt::of(fmt::clock(w.active_ms).as_str()));
    if w.outdoor {
        put("Distance", summary_distance(w, miles));
        let mut p: Text<16> = fmt::of(fmt::pace(w.avg_pace_s_km(), miles).as_str());
        p.push(" /").push(fmt::unit(miles));
        put("Avg pace", p);
    }
    put("Avg heart rate", fmt::of(fmt::bpm(w.avg_hr()).as_str()));
    put("Max heart rate", fmt::of(fmt::bpm((w.hr_max > 0).then_some(w.hr_max)).as_str()));
    let top = if n == 5 { 88 } else { 108 };
    for (i, (label, v)) in rows[..n].iter().enumerate() {
        let y = top + i as i32 * 30;
        font::draw(s, 96, y, label, GREY);
        font::draw(s, SIZE - 96 - font::width(v.as_str()), y, v.as_str(), WHITE);
    }
    caption(s, C, 248, "Time in zones");
    zone_bar(s, w);
    pill(s, DONE_X, DONE_Y, DONE_W, DONE_H, "Done", ROW_BG, WHITE);
}

const BAR_X: i32 = 83;
const BAR_W: i32 = 300;
const BAR_Y: i32 = 276;
const BAR_H: i32 = 14;

fn zone_bar(s: &mut impl Surface, w: &Workout) {
    let total: u64 = w.zone_ms.iter().map(|&m| m as u64).sum();
    s.rect(BAR_X, BAR_Y, BAR_W, BAR_H, ROW_BG);
    if total > 0 {
        let mut x = BAR_X;
        let mut acc = 0u64;
        for (z, &ms) in w.zone_ms.iter().enumerate() {
            acc += ms as u64;
            let end = BAR_X + (acc * BAR_W as u64 / total) as i32;
            s.rect(x, BAR_Y, end - x, BAR_H, ZONE_COLOURS[z]);
            x = end;
        }
    }
    for z in 1..=ZONES {
        let cx = BAR_X + 30 + (z as i32 - 1) * 60;
        let mut l: Text<4> = fmt::of("Z");
        l.num(z as u32);
        font::centre(s, cx, 300, l.as_str(), ZONE_COLOURS[z]);
        font::centre(s, cx, 324, fmt::zone_time(w.zone_ms[z]).as_str(), WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workout::{Sample, Workout};
    use cmf_wp2_ui::Fb;

    fn render(v: &mut View, screen: Screen, f: &Frame, px: &mut Vec<u16>) {
        let mut fb = Fb::new(px);
        v.draw(&mut fb, screen, f);
    }

    fn busy() -> Workout {
        let mut w = Workout::start(true, 185, 0);
        let mut now = 0;
        for i in 0..4000u32 {
            now += 1_000;
            w.clock(now);
            w.heart(true, 100 + i % 90, now);
            w.gps(Sample { lat_e7: (i * 270) as i32, lon_e7: 0, ms: now, fix: 1, sats: 9 });
        }
        w
    }

    fn screens() -> Vec<Screen> {
        let mut v = vec![Screen::NoHeart, Screen::Running, Screen::Paused { end: false }, Screen::Paused { end: true }, Screen::Summary];
        for focus in 0..SETUP_ROWS {
            v.push(Screen::Setup { focus, editing: focus == 2 });
        }
        v.push(Screen::Setup { focus: NO_FOCUS, editing: false });
        v
    }

    /// Every lit pixel is inside the visible disc.
    #[test]
    fn every_screen_stays_inside_the_circle() {
        let w = busy();
        for gps in [Gps::Off, Gps::Waiting, Gps::Fix, Gps::Unavailable] {
            for outdoor in [false, true] {
                let mut w = w.clone();
                w.outdoor = outdoor;
                let f = Frame { settings: Settings { age: 90, miles: false }, workout: Some(&w), gps, now: 4_000_000 };
                for screen in screens() {
                    let mut px = vec![0u16; (SIZE * SIZE) as usize];
                    render(&mut View::default(), screen, &f, &mut px);
                    for y in 0..SIZE {
                        for x in 0..SIZE {
                            if px[(y * SIZE + x) as usize] != 0 {
                                let (dx, dy) = (x - C, y - C);
                                assert!(dx * dx + dy * dy <= 233 * 233, "{screen:?} {gps:?} lit at {x},{y}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Nothing reaches into the status bar's 30 px.
    #[test]
    fn the_status_bar_stays_clear() {
        let w = busy();
        let f = Frame { settings: Settings::default(), workout: Some(&w), gps: Gps::Fix, now: 4_000_000 };
        for screen in screens() {
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            render(&mut View::default(), screen, &f, &mut px);
            for y in 0..30 {
                for x in 160..306 {
                    let p = px[(y * SIZE + x) as usize];
                    assert!(p == 0, "{screen:?} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn running_redraws_only_what_changed() {
        let mut w = Workout::start(true, 185, 0);
        w.heart(true, 120, 1_000);
        let f = Frame { settings: Settings::default(), workout: Some(&w), gps: Gps::Fix, now: 1_000 };
        let mut v = View::default();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        v.draw(&mut fb, Screen::Running, &f);
        let before = fb.rects;
        v.draw(&mut fb, Screen::Running, &f);
        assert_eq!(fb.rects, before, "nothing changed, nothing drawn");
        w.clock(2_000);
        let f = Frame { settings: Settings::default(), now: 2_000, workout: Some(&w), gps: Gps::Fix };
        v.draw(&mut fb, Screen::Running, &f);
        assert!(fb.rects > before);
    }

    #[test]
    fn a_partial_redraw_matches_a_full_one() {
        let mut w = Workout::start(true, 185, 0);
        w.heart(true, 99, 1_000);
        let f = Frame { settings: Settings::default(), workout: Some(&w), gps: Gps::Waiting, now: 1_000 };
        let mut v = View::default();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        render(&mut v, Screen::Running, &f, &mut px);
        let mut now = 1_000;
        for b in [150, 151, 151, 151, 170] {
            now += 1_000;
            w.clock(now);
            w.heart(true, b, now);
        }
        w.track.distance_mm = 1_234_567;
        let f = Frame { settings: Settings::default(), now, workout: Some(&w), gps: Gps::Fix };
        render(&mut v, Screen::Running, &f, &mut px);
        let mut full = vec![0u16; (SIZE * SIZE) as usize];
        render(&mut View::default(), Screen::Running, &f, &mut full);
        assert!(px == full, "partial redraw differs from a full one");
    }

    #[test]
    fn taps_land_on_their_controls() {
        assert_eq!(hit(Screen::Setup { focus: 0, editing: false }, C, row_y(1) + 20), Some(Hit::Row(1)));
        assert_eq!(hit(Screen::Paused { end: false }, C, RESUME_Y + 30), Some(Hit::Resume));
        assert_eq!(hit(Screen::Paused { end: false }, C, END_Y + 30), Some(Hit::End));
        assert_eq!(hit(Screen::Summary, C, DONE_Y + 20), Some(Hit::Done));
        assert_eq!(hit(Screen::Running, C, C), None);
        assert_eq!(hit(Screen::Summary, C, 100), None);
    }

    #[test]
    fn setup_opens_with_no_row_so_a_press_leaves() {
        assert_eq!(setup_press(NO_FOCUS), SetupPress::Leave);
        assert_eq!(setup_turn(NO_FOCUS, 1), 0);
        assert_eq!(setup_turn(NO_FOCUS, -1), 0);
        assert_eq!(setup_press(setup_turn(NO_FOCUS, 1)), SetupPress::Row(0));
        assert_eq!(setup_turn(0, 5), SETUP_ROWS - 1);
        assert_eq!(setup_turn(2, -1), 1);
        // nothing is drawn selected
        let f = Frame { settings: Settings::default(), workout: None, gps: Gps::Off, now: 0 };
        let mut none = vec![0u16; (SIZE * SIZE) as usize];
        render(&mut View::default(), Screen::Setup { focus: NO_FOCUS, editing: false }, &f, &mut none);
        for r in 0..SETUP_ROWS {
            assert_ne!(none[((row_y(r) + 4) * SIZE + ROW_X + 30) as usize], ROW_BG, "row {r} drawn selected");
        }
        let mut one = vec![0u16; (SIZE * SIZE) as usize];
        render(&mut View::default(), Screen::Setup { focus: 0, editing: false }, &f, &mut one);
        assert_eq!(one[((row_y(0) + 4) * SIZE + ROW_X + 30) as usize], ROW_BG);
    }

    #[test]
    fn the_summary_says_when_the_gps_never_had_a_fix() {
        let w = Workout::start(true, 185, 0);
        assert_eq!(summary_distance(&w, true).as_str(), "No GPS fix");
        let w = busy();
        assert!(summary_distance(&w, true).as_str().ends_with(" mi"));
    }
}
