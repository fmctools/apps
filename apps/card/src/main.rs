//! card: a watch face (`app_features!(FACE)`): the date and the time on a card, a slot in it and two under it. Hold a finger
//! on the face to edit it: a tap on a slot shows the next thing it can hold, a tap on the card the next colour, a tap
//! outside ends it. The always-on frame is the time and the date in grey.
//!
//! The layout and the colours are those of figOS's Card face (Copyright 2026 The figOS Authors, Apache License 2.0,
//! LICENSE-figOS.txt), drawn anew here.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code, unused_imports))]

mod typeface;

use cmf_wp2_app::{Api, BUTTON, Battery, Event, HEART, PAUSE, RESUME, Steps, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP, Time};
use cmf_wp2_ui::motion::{cos, ease_out, sin};
use cmf_wp2_ui::{C, ONE, Rgb, SIZE};
use face_kit::{AOD, Along, FACE, Placed, ROLL_MS, Row, paint, place, roll, rolled};
use typeface::{DIGITS, LABELS};

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(run);
// nothing to set it as on the Watch 3 Pro
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(FACE, cmf_wp2_app::MODEL_WP2);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();

/// Host tests only.
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

struct Palette {
    name: &'static str,
    accent: Rgb,
    chip: Rgb,
    on_chip: Rgb,
    track: Rgb,
    disc: Rgb,
    ink: Rgb,
    dim: Rgb,
}

const fn hex(c: u32) -> Rgb {
    Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

const fn palette(name: &'static str, c: [u32; 7]) -> Palette {
    let [accent, chip, on_chip, track, disc, ink, dim] = c;
    Palette { name, accent: hex(accent), chip: hex(chip), on_chip: hex(on_chip), track: hex(track), disc: hex(disc), ink: hex(ink), dim: hex(dim) }
}

static PALETTES: [Palette; 4] = [
    palette("LAVENDER", [0xd0bcff, 0x3c3747, 0xeee4fb, 0x3b3840, 0x211f24, 0xf8f2fa, 0xafa9b4]),
    palette("SKY", [0x90cdff, 0x2e3b46, 0xdceaf9, 0x343a40, 0x1c2024, 0xf1f4f9, 0xa6acb3]),
    palette("AMBER", [0xf2be61, 0x443721, 0xfbe5c6, 0x40382c, 0x241f17, 0xfdf2e5, 0xb6a999]),
    palette("CORAL", [0xffb4a6, 0x4c332f, 0xffe2dd, 0x443633, 0x271d1c, 0xfff0ee, 0xbca7a3]),
];
const ERROR: Rgb = hex(0xffb4ab);
const BLACK: Rgb = Rgb(0, 0, 0);
const GREY: Rgb = Rgb(150, 150, 150);

/// What a slot can hold, in the order a tap goes through them. The numbers are stored: add at the end.
const NAMES: [&str; 7] = ["EMPTY", "BATTERY", "SECONDS", "DAY", "WEEK", "HEART RATE", "STEPS"];
const EMPTY: u8 = 0;
const BATTERY: u8 = 1;
const SECONDS: u8 = 2;
const DAY: u8 = 3;
const WEEK: u8 = 4;
const PULSE: u8 = 5;
const STEPS: u8 = 6;

/// The slots: the chip in the card, the circles left and right under it.
const SLOTS: [(i32, i32); 3] = [(C, 262), (140, 362), (326, 362)];
/// Half the size of a circle.
const HALF: i32 = 42;
/// The rows of the time, of the chip, of the circles with their outlines.
const TIME: (i32, i32) = (138, 236);
const CHIP: (i32, i32) = (236, 290);
const CIRCLES: (i32, i32) = (312, 412);
const ALL: (i32, i32) = (0, SIZE);

const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const HOLD_MS: u32 = 500;
const EDIT_MS: u32 = 10_000;
const WAKE_MS: u32 = 600;

/// What the user chose, as stored.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Choice {
    slots: [u8; 3],
    palette: u8,
}

impl Choice {
    const DEFAULT: Choice = Choice { slots: [BATTERY, DAY, SECONDS], palette: 0 };

    fn load(api: &Api) -> Choice {
        let mut b = [0; 4];
        if api.load(&mut b) == 4 { Choice::from(b) } else { Choice::DEFAULT }
    }

    fn from(b: [u8; 4]) -> Choice {
        let ok = b[..3].iter().all(|&s| usize::from(s) < NAMES.len()) && usize::from(b[3]) < PALETTES.len();
        if ok { Choice { slots: [b[0], b[1], b[2]], palette: b[3] } } else { Choice::DEFAULT }
    }

    fn save(&self, api: &Api) {
        let [a, b, c] = self.slots;
        api.save(&[a, b, c, self.palette]);
    }

    fn holds(&self, what: u8) -> bool {
        self.slots.contains(&what)
    }

    /// The tap at (x, y) while editing: what it changed by name, `None` outside.
    fn tap(&mut self, x: i32, y: i32) -> Option<&'static str> {
        let near = |(cx, cy): (i32, i32), w: i32, h: i32| (x - cx).abs() <= w && (y - cy).abs() <= h;
        let hit = if near(SLOTS[0], 110, 26) { Some(0) } else { (1..3).find(|&i| near(SLOTS[i], 62, 54)) };
        if let Some(i) = hit {
            self.slots[i] = (self.slots[i] + 1) % NAMES.len() as u8;
            return Some(NAMES[usize::from(self.slots[i])]);
        }
        near((C, 162), 158, 74).then(|| {
            self.palette = (self.palette + 1) % PALETTES.len() as u8;
            PALETTES[usize::from(self.palette)].name
        })
    }
}

/// A short text without an allocator.
#[derive(Clone, Copy, Default)]
struct Text {
    b: [u8; 4],
    n: usize,
}

impl Text {
    fn push(&mut self, c: u8) {
        if self.n < self.b.len() {
            self.b[self.n] = c;
            self.n += 1;
        }
    }

    fn number(n: u32, unit: &str) -> Text {
        let (mut t, mut d) = (Text::default(), 1000);
        while d > 0 {
            if n >= d || d == 1 {
                t.push(b'0' + (n / d % 10) as u8);
            }
            d /= 10;
        }
        unit.bytes().for_each(|c| t.push(c));
        t
    }

    fn str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
}

/// What a slot shows: its value, how full its ring is (`None`: no ring, a disc), its label (none: an icon).
struct Data {
    text: Text,
    ring: Option<i32>,
    label: &'static str,
    error: bool,
}

/// The days from 1 January to this one, 0 on 1 January.
fn day_of_year(t: &Time) -> i32 {
    let y = i32::from(t.year);
    let leap = i32::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
    let m = usize::from(t.month.clamp(1, 12)) - 1;
    [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][m] + if m > 1 { leap } else { 0 } + i32::from(t.day) - 1
}

/// The ISO week: the one of its Thursday.
fn week(t: &Time) -> u32 {
    let thursday = day_of_year(t) + 3 - (i32::from(t.weekday) + 6) % 7;
    let y = i32::from(t.year);
    let days = |y: i32| 365 + i32::from(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
    let day = if thursday < 0 { thursday + days(y - 1) } else if thursday >= days(y) { thursday - days(y) } else { thursday };
    (day / 7 + 1) as u32
}

/// One moment of the face.
#[derive(Clone, Copy)]
struct Scene {
    t: Time,
    bat: Option<Battery>,
    bpm: u32,
    /// `None`: not asked, or a loader without them
    steps: Option<Steps>,
    choice: Choice,
    /// the time that rolls out, hour and minute, and how far ([`roll`])
    old: [u8; 2],
    roll: i32,
    /// how much of the rings is there, of [`ONE`]
    fill: i32,
    /// the line under the slots while the user edits
    edit: Option<&'static str>,
    ambient: bool,
}

fn width(text: &str, cap: i32) -> i32 {
    text.bytes().filter_map(|c| LABELS.glyphs.iter().find(|g| g.code == c)).map(|g| i32::from(g.adv)).sum::<i32>() * cap / LABELS.cap
}

/// A line of text centred on (x, y).
#[derive(Clone, Copy, Default)]
struct Line([Placed; 12], usize);

fn line(text: &str, cap: i32, x: i32, y: i32) -> Line {
    let mut l = Line::default();
    l.1 = place(&LABELS, &[text], cap, 0, Along::Middle(x, y), &mut l.0).len();
    l
}

fn write(r: &mut Row, l: &Line, c: Rgb) {
    r.letters(&LABELS, &l.0[..l.1], 0, ALL, c, ONE);
}

fn pill(r: &mut Row, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
    r.stroke(16 * (x - (w - h) / 2), 16 * y, 16 * (x + (w - h) / 2), 16 * y, 16 * h, c, ONE);
}

/// A lying battery or a heart, about 18 px, its middle at (x, y).
fn icon(r: &mut Row, what: u8, x: i32, y: i32, c: Rgb) {
    let (x, y) = (16 * x, 16 * y);
    if what == BATTERY {
        r.stroke(x - 70, y, x + 50, y, 170, c, ONE);
        r.stroke(x + 150, y - 24, x + 150, y + 24, 40, c, ONE);
    } else {
        for s in [-1, 1] {
            r.stroke(x + s * 66, y - 48, x, y + 72, 126, c, ONE);
        }
    }
}

/// The ring of a circle: 300°, open below, `k` of [`ONE`] of it.
fn ring(r: &mut Row, x: i32, y: i32, k: i32, c: Rgb) {
    const FROM: u16 = 21845; // 120°
    let (x, y, rad) = (16 * x, 16 * y, 16 * (HALF - 6));
    let sweep = (54613 * k.clamp(0, ONE) / ONE) as u16;
    // an arc is at most half a turn; the second laps over the first, their ends are soft
    let lap = 400.min(sweep / 2);
    r.arc(x, y, rad, 128, FROM, sweep / 2, c, ONE);
    r.arc(x, y, rad, 128, FROM.wrapping_add(sweep / 2 - lap), sweep - sweep / 2 + lap, c, ONE);
    for a in [FROM, FROM.wrapping_add(sweep)] {
        r.disc(x + (rad * cos(a) >> 14), y + (rad * sin(a) >> 14), 64, c, ONE);
    }
}

impl Scene {
    fn data(&self, what: u8) -> Data {
        let part = |n: u32, of: u32| Some((n * ONE as u32 / of) as i32);
        match what {
            BATTERY => {
                let Some(b) = self.bat else { return Data { text: Text::default(), ring: Some(0), label: "", error: false } };
                let n = u32::from(b.percent.min(100));
                Data { text: Text::number(n, "%"), ring: part(n, 100), label: "", error: n <= 15 && !b.charging }
            }
            SECONDS => Data { text: Text::number(self.t.second.into(), ""), ring: part(self.t.second.into(), 60), label: "SEC", error: false },
            DAY => {
                let n = (u32::from(self.t.hour) * 60 + u32::from(self.t.minute)) * 100 / 1440;
                Data { text: Text::number(n, "%"), ring: part(n, 100), label: "DAY", error: false }
            }
            WEEK => Data { text: Text::number(week(&self.t), ""), ring: None, label: "WEEK", error: false },
            STEPS => {
                let Some(s) = self.steps else { return Data { text: Text::default(), ring: Some(0), label: "STEPS", error: false } };
                let text = if s.today < 10_000 { Text::number(s.today, "") } else { Text::number(s.today / 1000, "K") };
                Data { text, ring: part(s.today.min(s.goal), s.goal.max(1)), label: "STEPS", error: false }
            }
            // 0: no reading yet, or off the wrist
            _ => Data { text: if self.bpm > 0 { Text::number(self.bpm, "") } else { Text::default() }, ring: None, label: "", error: false },
        }
    }

    /// The rows `rows` of the face. The caller shows them.
    fn paint(&self, api: &Api, rows: (i32, i32)) {
        let (t, p) = (&self.t, &PALETTES[usize::from(self.choice.palette)]);
        let edit = self.edit.is_some();
        // the date: the day and its number in a chip, 10 px apart
        let day = DAYS[usize::from(t.weekday % 7)];
        let number = Text::number(t.day.into(), "");
        let (dw, nw) = (width(day, 18), width(number.str(), 18) + 16);
        let left = C - (dw + 10 + nw) / 2;
        let chip = left + dw + 10 + nw / 2;
        let (day, number) = (line(day, 18, left + dw / 2, 120), line(number.str(), 18, chip, 120));
        let time = |r: &mut Row, c: Rgb| {
            rolled(r, &DIGITS, self.old[0], t.hour, self.roll, C - 137, 223, 63, 31, c);
            rolled(r, &DIGITS, self.old[1], t.minute, self.roll, C + 11, 223, 63, 31, c);
            for y in [174, 212] {
                r.disc(16 * C, 16 * y, 104, c, ONE);
            }
        };
        if self.ambient {
            return paint(api, rows.0, rows.1, BLACK, |r| {
                time(r, GREY);
                write(r, &day, Rgb(110, 110, 110));
                write(r, &number, Rgb(110, 110, 110));
            });
        }

        // the chip: an icon or a label, then the value
        let what = self.choice.slots[0];
        let d = self.data(what);
        let value = if d.text.n > 0 || what == EMPTY { d.text.str() } else { "%" };
        let none = what != EMPTY && d.text.n == 0;
        let (iw, vw) = (if d.label.is_empty() { 26 } else { width(d.label, 17) + 8 }, if none { 26 } else { width(value, 17) });
        let (_, cy) = SLOTS[0];
        let cw = if what == EMPTY { 72 } else { iw + vw + 32 };
        let x0 = C - (iw + vw) / 2;
        let (head, body) = (line(d.label, 17, x0 + (iw - 8) / 2, cy), line(value, 17, x0 + iw + vw / 2, cy));

        // the circles; one alone stands in the middle
        let both = edit || (self.choice.slots[1] != EMPTY && self.choice.slots[2] != EMPTY);
        let circles = [1, 2].map(|i| {
            let (what, (x, y)) = (self.choice.slots[i], SLOTS[i]);
            let (x, d) = (if both { x } else { C }, self.data(what));
            let (vy, ly) = if d.ring.is_some() { (y - 1, y + HALF - 13) } else { (y + 11, y - 14) };
            let cap = if d.text.n > 3 { 14 } else if d.ring.is_some() { 16 } else { 20 };
            (what, x, y, line(d.text.str(), cap, x, vy), line(d.label, if d.ring.is_none() { 11 } else if d.label.len() > 3 { 8 } else { 9 }, x, if d.label.len() > 4 { ly + 8 } else { ly }), d)
        });
        let hint = line(self.edit.unwrap_or(""), 15, C, 432);

        paint(api, rows.0, rows.1, BLACK, |r| {
            let accent = |e: bool| if e { ERROR } else { p.accent };
            for y in [148, 228] {
                pill(r, C, y, 316, 120, p.disc);
            }
            r.bar(75, 148, 317, 80, p.disc, ONE);
            write(r, &day, p.ink);
            // a chip with 10 px corners: two lying strokes and what is between them
            for y in [112, 128] {
                pill(r, chip, y, nw, 20, p.chip);
            }
            r.bar(chip - nw / 2, 112, nw / 2 * 2 + 1, 16, p.chip, ONE);
            write(r, &number, p.on_chip);
            time(r, p.ink);

            if edit {
                pill(r, C, cy, cw + 6, 50, p.accent);
                pill(r, C, cy, cw + 2, 46, p.disc);
            }
            if what != EMPTY {
                pill(r, C, cy, cw, 44, p.chip);
                if d.label.is_empty() { icon(r, what, x0 + 9, cy, accent(d.error)) } else { write(r, &head, p.accent) }
                if none { dashes(r, x0 + iw + vw / 2, cy, p.dim) } else { write(r, &body, p.on_chip) }
            }
            for (what, x, y, value, label, d) in &circles {
                let (what, x, y) = (*what, *x, *y);
                if edit {
                    r.arc(16 * x, 16 * y, 16 * (HALF + 4), 32, 0, 32767, p.accent, ONE);
                    r.arc(16 * x, 16 * y, 16 * (HALF + 4), 32, 32767, 32767, p.accent, ONE);
                }
                if what == EMPTY {
                    continue;
                }
                match d.ring {
                    Some(k) => {
                        ring(r, x, y, ONE, p.track);
                        ring(r, x, y, k * self.fill / ONE, accent(d.error));
                    }
                    None => r.disc(16 * x, 16 * y, 16 * HALF, p.disc, ONE),
                }
                if d.label.is_empty() {
                    icon(r, what, x, if d.ring.is_some() { y + HALF - 13 } else { y - 16 }, accent(d.error));
                }
                if d.text.n == 0 { dashes(r, x, if d.ring.is_some() { y } else { y + 11 }, p.dim) } else { write(r, value, p.ink) }
                write(r, label, if d.ring.is_some() { p.dim } else { p.accent });
            }
            write(r, &hint, p.dim);
        });
    }
}

/// "--": no value.
fn dashes(r: &mut Row, x: i32, y: i32, c: Rgb) {
    for s in [-7, 7] {
        pill(r, x + s, y, 10, 3, c);
    }
}

/// Plays `f` over `total` ms in the rows `rows`, its end included. Stops at any event; returns it.
fn play(api: &Api, total: u32, rows: (i32, i32), f: impl Fn(u32) -> Scene) -> Option<Event> {
    let start = api.now();
    let mut e = None;
    while e.is_none() {
        let ms = api.now().wrapping_sub(start);
        if ms >= total {
            break;
        }
        f(ms).paint(api, rows);
        api.show();
        e = api.event(5);
    }
    f(total).paint(api, rows);
    api.show();
    e
}

/// What changed since the last frame.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Draw {
    Nothing,
    /// the slots that show something live
    Slots,
    Face,
    /// the screen came on
    Wake,
}

fn run(api: &'static Api) -> i32 {
    api.status_bar(false); // the face is the time
    api.touch_moves(true); // a swipe to the cards is no long press
    let mut choice = Choice::load(api);
    let (mut ambient, mut paused, mut draw, mut measuring) = (false, false, Draw::Wake, false);
    let (mut shown, mut bpm, mut steps) = (Time::default(), 0, None);
    let mut edit: Option<&'static str> = None;
    // the finger went down here and has not moved; when; when the user last touched the editor
    let (mut down, mut down_at, mut edit_at): (Option<(i32, i32)>, u32, u32) = (None, 0, 0);
    loop {
        let pulse = choice.holds(PULSE) && !ambient && !paused;
        if pulse != measuring {
            measuring = pulse;
            bpm = 0;
            api.heart_rate(pulse);
        }
        let t = api.time().unwrap_or_default();
        let mut next = None;
        if !paused {
            let minute = (shown.hour, shown.minute) != (t.hour, t.minute);
            if choice.holds(STEPS) && !ambient && (minute || draw >= Draw::Face) {
                steps = api.steps();
            }
            let s = Scene { t, bat: api.battery(), bpm, steps, choice, old: [t.hour, t.minute], roll: ONE, fill: ONE, edit, ambient };
            if draw == Draw::Wake && !ambient {
                next = play(api, WAKE_MS, ALL, |ms| Scene { fill: ease_out((ms * ONE as u32 / WAKE_MS) as i32), ..s });
            } else if draw >= Draw::Face || ambient && minute {
                s.paint(api, ALL);
                api.show();
            } else if minute {
                next = play(api, ROLL_MS, TIME, |ms| Scene { old: [shown.hour, shown.minute], roll: roll(ms), ..s });
                s.paint(api, ALL);
                api.show();
            } else if !ambient && (draw == Draw::Slots || choice.holds(SECONDS) && shown.second != t.second) {
                let live = |s: u8| s == SECONDS || s == PULSE;
                if live(choice.slots[0]) {
                    s.paint(api, CHIP);
                }
                if live(choice.slots[1]) || live(choice.slots[2]) {
                    s.paint(api, CIRCLES);
                }
                api.show();
            }
            (shown, draw) = (t, Draw::Nothing);
        }

        // until the next second or minute, the end of a long press or of the editing, whichever is first
        let now = api.time().unwrap_or_default();
        let rest = 1000 - u32::from(now.millis).min(999);
        let mut wait = if paused {
            u32::MAX
        } else if now.minute != t.minute || !ambient && choice.holds(SECONDS) && now.second != t.second {
            0
        } else if !ambient && choice.holds(SECONDS) {
            rest
        } else {
            (59 - u32::from(now.second).min(59)) * 1000 + rest
        };
        let left = |since: u32, ms: u32| ms.saturating_sub(api.now().wrapping_sub(since));
        if down.is_some() {
            wait = wait.min(left(down_at, HOLD_MS));
        }
        if edit.is_some() {
            wait = wait.min(left(edit_at, EDIT_MS));
        }
        let e = next.or_else(|| api.event(wait));
        if down.is_some() && left(down_at, HOLD_MS) == 0 && !matches!(e, Some(Event { kind: TOUCH_UP | TOUCH_MOVE, .. })) {
            (down, edit, edit_at, draw) = (None, Some("TAP A SLOT"), api.now(), Draw::Face);
            api.vibrate(400, 180);
            api.event(25);
            api.vibrate(0, 180);
        }
        let mut done = edit.is_some() && left(edit_at, EDIT_MS) == 0;
        if let Some(e) = e {
            let (x, y) = (i32::from(e.x), i32::from(e.y));
            match e.kind {
                BUTTON if edit.is_none() => return 0, // from the Apps menu; as the face the button stays with the watch
                BUTTON => done = true,
                TOUCH_DOWN if edit.is_some() => match choice.tap(x, y) {
                    Some(name) => (edit, edit_at, draw) = (Some(name), api.now(), Draw::Face),
                    None => done = true,
                },
                TOUCH_DOWN => (down, down_at) = (Some((x, y)), api.now()),
                TOUCH_MOVE if down.is_some_and(|(x0, y0)| (x - x0).abs() + (y - y0).abs() > 24) => down = None,
                TOUCH_UP => down = None,
                HEART if measuring => {
                    let now = e.delta.max(0) as u32;
                    if now != bpm && draw == Draw::Nothing {
                        draw = Draw::Slots;
                    }
                    bpm = now;
                }
                AOD => {
                    (ambient, draw, down) = (e.delta != 0, if e.delta != 0 { Draw::Face } else { Draw::Wake }, None);
                    done = edit.is_some();
                }
                PAUSE => (paused, down, done) = (true, None, edit.is_some()),
                RESUME => (paused, draw) = (false, Draw::Wake),
                _ => {}
            }
        }
        if done && edit.take().is_some() {
            choice.save(api);
            if draw != Draw::Wake {
                draw = Draw::Face;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_weeks() {
        let w = |year, month, day, weekday| week(&Time { year, month, day, weekday, ..Time::default() });
        assert_eq!((w(2026, 1, 1, 4), w(2026, 6, 9, 2), w(2026, 12, 31, 4)), (1, 24, 53));
        assert_eq!((w(2027, 1, 1, 5), w(2027, 1, 4, 1)), (53, 1));
        assert_eq!((w(2024, 12, 30, 1), w(2024, 3, 1, 5), w(2023, 1, 1, 0)), (1, 9, 52));
    }

    #[test]
    fn a_tap_goes_round_its_slot_only() {
        let mut c = Choice::DEFAULT;
        for _ in 0..NAMES.len() {
            assert!(c.tap(326, 362).is_some());
        }
        assert_eq!(c, Choice::DEFAULT);
        assert_eq!(c.tap(140, 362), Some("WEEK"));
        assert_eq!(c.tap(233, 262), Some("SECONDS"));
        assert_eq!(c.tap(233, 180), Some("SKY"));
        assert_eq!(c, Choice { slots: [SECONDS, WEEK, SECONDS], palette: 1 });
        assert_eq!((c.tap(233, 40), c.tap(233, 440)), (None, None));
    }

    #[test]
    fn a_stored_choice_from_elsewhere_is_no_index_out_of_range() {
        assert_eq!(Choice::from([1, 2, 7, 0]), Choice::DEFAULT);
        assert_eq!(Choice::from([1, 2, 3, 4]), Choice::DEFAULT);
        assert_eq!(Choice::from([0, 5, 4, 3]), Choice { slots: [0, 5, 4], palette: 3 });
    }

    #[test]
    fn numbers() {
        let t = |n, u| Text::number(n, u).str().to_string();
        assert_eq!((t(0, "%"), t(7, ""), t(40, ""), t(100, "%"), t(105, ""), t(9876, "")), ("0%".into(), "7".into(), "40".into(), "100%".into(), "105".into(), "9876".into()));
    }
}
