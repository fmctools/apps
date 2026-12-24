//! The screens, in the stock look (`cmf_wp2_app::stock`):
//! - the rooms: "Scenes", then each room of the Home with how many of its lights and switches are on;
//! - a room: a row card per control, its state under its name, a switch on the right for lights, switches,
//!   outlets, fans and blinds;
//! - the scenes: a row per scene;
//! - a level: a light's brightness, a fan's speed, a blind's position or a thermostat's target, big, set with the
//!   crown or the slider, and On/Off under it;
//! - the confirm before a lock, a garage door, a door, a window or a scene that touches one.
//!
//! Each screen is one root under `ROOT`, built hidden over as many batches as it needs and shown in the last one;
//! leaving it deletes the root and everything in it. A notice about the last change sits over the screen, at the
//! bottom, in a toast of its own.

use crate::model::{self, CONTROLS_MAX, Model, ROOMS_MAX, SCENES_MAX, Status, Target};
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock::{self, ACCENT, BLACK, CIRCLE, GREY, LETTER_BG, ROW_BG, ROW_PRESSED, SCREEN, WHITE};
use companion_rpc::{HomeControl, home};

/// Font slots: the system font is 0.
pub const F24: u8 = 1;
pub const F48: u8 = 2;
/// Needs attention: iOS red, #FF3B30.
pub const RED: i32 = 0xF9C6;

const ROW_1: i32 = 72;
const ROW_2: i32 = 100;
const TEXT_X: i16 = 64;
const MSG_W: i32 = 340;
const SWITCH_W: i32 = 64;
const SWITCH_H: i32 = 36;
const KNOB: i32 = 28;
const SLIDER_W: i32 = 300;

// bytes one row can take: flush first when fewer are left
const GROUP: usize = 700;

pub type Flush<'a> = dyn FnMut(&mut Batch) -> Result<(), LvError> + 'a;

fn room(b: &mut Batch, flush: &mut Flush) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF { flush(b) } else { Ok(()) }
}

/// The fonts, in a batch of their own.
pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24, StockFont::F24M)?;
    b.font(F48, StockFont::F48M)
}

/// Black behind everything, the system font and white text: first, once.
pub fn theme(b: &mut Batch) -> Result<(), LvError> {
    stock::theme(b)?;
    b.style(ROOT, Prop::BgColor, 0, BLACK)
}

fn root(b: &mut Batch, scroll: bool) -> Result<Obj, LvError> {
    let r = b.create(Class::Obj, ROOT)?;
    b.size(r, SCREEN, SCREEN)?;
    for p in [Prop::PadTop, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa, Prop::Radius] {
        b.style(r, p, 0, 0)?;
    }
    b.style(r, Prop::TextAlign, 0, 2)?; // LV_TEXT_ALIGN_CENTER, inherited by every label
    b.flags(r, &[Flag::Hidden], &[Flag::Scrollable])?;
    if !scroll {
        b.knob(r)?; // not scrollable: the crown sends CROWN events
    }
    Ok(r)
}

fn label(b: &mut Batch, parent: Obj, text: &str, w: i32, x: i16, y: i32) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.size(l, w, CONTENT)?;
    b.text(l, text)?;
    b.align(l, Align::TopMid, x, y as i16)?;
    Ok(l)
}

fn small(b: &mut Batch, l: Obj, color: i32) -> Result<(), LvError> {
    b.style(l, Prop::TextFont, 0, F24 as i32)?;
    b.style(l, Prop::TextColor, 0, color)
}

fn title(b: &mut Batch, r: Obj, text: &str) -> Result<Obj, LvError> {
    let t = label(b, r, text, stock::ROW_W - 80, 0, stock::TITLE_Y)?;
    b.long_mode(t, LongMode::Dot)?;
    b.size(t, stock::ROW_W - 80, 40)?;
    b.style(t, Prop::TextColor, 0, ACCENT)?;
    Ok(t)
}

/// The crown scrolls it; then it shows.
fn finish(b: &mut Batch, r: Obj) -> Result<(), LvError> {
    b.flags(r, &[Flag::Scrollable], &[])?;
    b.style(r, Prop::PadBottom, 0, SCREEN / 2)?; // the last row can scroll up to the middle
    b.scroll_bar(r)?;
    b.knob(r)?;
    b.flags(r, &[], &[Flag::Hidden])
}

/// A tappable row card at `y`.
fn row(b: &mut Batch, r: Obj, h: i32, y: i32, hold: bool) -> Result<Obj, LvError> {
    let c = stock::card(b, r, h)?;
    b.align(c, Align::TopMid, 0, y as i16)?;
    if hold {
        b.events(c, &[Ev::Clicked, Ev::LongPressed])?;
    } else {
        b.events(c, &[Ev::Clicked])?;
    }
    b.style(c, Prop::BgColor, stock::PRESSED, ROW_PRESSED)?;
    Ok(c)
}

/// One line ending in "...".
fn row_text(b: &mut Batch, c: Obj, text: &str, w: i32) -> Result<Obj, LvError> {
    let t = b.create(Class::Label, c)?;
    b.size(t, w, 40)?;
    b.long_mode(t, LongMode::Dot)?;
    b.style(t, Prop::TextAlign, 0, 1)?; // LV_TEXT_ALIGN_LEFT: the root centres
    b.text(t, text)?;
    Ok(t)
}

/// A round dot in a row card, left: lit (accent) or not.
fn dot(b: &mut Batch, card: Obj, color: i32) -> Result<Obj, LvError> {
    let d = b.create(Class::Obj, card)?;
    b.flags(d, &[], &[Flag::Clickable, Flag::Scrollable])?; // a press goes to the card
    b.size(d, 18, 18)?;
    b.style(d, Prop::Radius, 0, CIRCLE)?;
    b.style(d, Prop::BorderWidth, 0, 0)?;
    b.style(d, Prop::BgColor, 0, color)?;
    b.style(d, Prop::BgOpa, 0, 255)?;
    b.align(d, Align::LeftMid, 30, 0)?;
    Ok(d)
}

fn message(b: &mut Batch, r: Obj, text: &str, y: i32) -> Result<Obj, LvError> {
    let l = label(b, r, text, MSG_W, 0, y)?;
    b.long_mode(l, LongMode::Wrap)?;
    b.style(l, Prop::TextColor, 0, GREY)?;
    Ok(l)
}

/// Under the list: the values are from earlier.
fn note_line(b: &mut Batch, r: Obj, m: &Model, y: i32) -> Result<(), LvError> {
    if let Some(t) = model::live_note(m) {
        let l = label(b, r, t, MSG_W, 0, y + 8)?;
        small(b, l, GREY)?;
        b.long_mode(l, LongMode::Wrap)?;
    }
    Ok(())
}

/// Over the list: what keeps it from being fresh, where it can't be missed. Where the rows start.
fn alert(b: &mut Batch, r: Obj, m: &Model, y: i32) -> Result<i32, LvError> {
    let Some(t) = model::note(m) else { return Ok(y) };
    let l = label(b, r, t, MSG_W, 0, y)?;
    small(b, l, WHITE)?;
    b.long_mode(l, LongMode::Wrap)?;
    Ok(y + 76)
}

// ---------------------------------------------------------------------------------------------------------------
// the rooms

#[derive(Clone, Copy, Debug)]
pub struct RoomsView {
    pub root: Obj,
    /// "Scenes", `ROOT` when there are none.
    pub scenes: Obj,
    /// The rooms in `Model::rooms` order.
    pub rows: [Obj; ROOMS_MAX],
    pub n: usize,
}

pub fn rooms_view(b: &mut Batch, flush: &mut Flush, m: &Model) -> Result<RoomsView, LvError> {
    room(b, flush)?;
    let r = root(b, true)?;
    title(b, r, "Home")?;
    let mut v = RoomsView { root: r, scenes: ROOT, rows: [ROOT; ROOMS_MAX], n: 0 };
    let mut y = stock::TOP;
    if m.rooms_n == 0 && m.scenes_n == 0 {
        message(b, r, model::empty_text(m), y + 40)?;
        return finish(b, r).map(|_| v);
    }
    y = alert(b, r, m, y)?;
    if m.scenes_n > 0 {
        let c = row(b, r, ROW_1, y, false)?;
        dot(b, c, ACCENT)?;
        let t = row_text(b, c, "Scenes", stock::ROW_W - TEXT_X as i32 - 110)?;
        b.align(t, Align::LeftMid, TEXT_X, 0)?;
        v.scenes = c;
        y += ROW_1 + stock::ROW_GAP;
    }
    for i in 0..m.rooms_n {
        room(b, flush)?;
        let rm = &m.rooms[i];
        let c = row(b, r, ROW_1, y, false)?;
        v.rows[i] = c;
        dot(b, c, if rm.on > 0 { ACCENT } else { LETTER_BG })?;
        let name = model::room_name(m, i);
        let t = row_text(b, c, name.as_str(), stock::ROW_W - TEXT_X as i32 - 110)?;
        if rm.name.is_empty() {
            b.style(t, Prop::TextColor, 0, GREY)?;
        }
        b.align(t, Align::LeftMid, TEXT_X, 0)?;
        if rm.on > 0 {
            let mut n = model::Line::new();
            let _ = core::fmt::Write::write_fmt(&mut n, format_args!("{} on", rm.on));
            let d = b.create(Class::Label, c)?;
            small(b, d, GREY)?;
            b.text(d, n.as_str())?;
            b.align(d, Align::RightMid, -36, 0)?;
        }
        y += ROW_1 + stock::ROW_GAP;
    }
    v.n = m.rooms_n;
    note_line(b, r, m, y)?;
    finish(b, r)?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------------------------
// a room

#[derive(Clone, Copy, Debug)]
pub struct RoomView {
    pub root: Obj,
    pub rows: [Obj; CONTROLS_MAX],
    dots: [Obj; CONTROLS_MAX],
    details: [Obj; CONTROLS_MAX],
    pills: [Obj; CONTROLS_MAX],
    knobs: [Obj; CONTROLS_MAX],
    /// The control of each row, to tell a change of values from a change of rows.
    pub ids: [u16; CONTROLS_MAX],
    kinds: [u8; CONTROLS_MAX],
    pub n: usize,
    /// What the screen showed: rebuilt when these change.
    shape: (bool, Status, u32),
}

/// The switch on a row: lights, switches, outlets, fans, blinds. Secure ones are changed through the confirm.
fn has_pill(c: &HomeControl) -> bool {
    c.has(HomeControl::SWITCHABLE) && !c.has(HomeControl::SECURE)
}

fn detail_color(c: &HomeControl) -> i32 {
    if c.has(HomeControl::ATTENTION) || (c.kind == home::LOCK && c.state == 2) {
        RED
    } else if c.has(HomeControl::UNREACHABLE) {
        GREY
    } else if model::active(c) {
        WHITE
    } else {
        GREY
    }
}

/// What the room's screen is built around besides its values: rebuilt when it changes.
fn shape(m: &Model) -> (bool, Status, u32) {
    let mut h: u32 = 0x811C_9DC5;
    let title = m.rooms[..m.rooms_n].iter().find(|r| Some(r.room) == m.open).map_or("", |r| r.name.as_str());
    let text = [model::note(m).unwrap_or(""), model::live_note(m).unwrap_or(""), title];
    for c in text.iter().flat_map(|t| t.bytes()).chain(m.controls[..m.controls_n].iter().flat_map(|c| c.name.as_str().bytes().chain([0]))) {
        h = (h ^ c as u32).wrapping_mul(0x0100_0193);
    }
    (m.controls_fetched, m.status, h)
}

pub fn room_view(b: &mut Batch, flush: &mut Flush, m: &Model, name: &str) -> Result<RoomView, LvError> {
    room(b, flush)?;
    let r = root(b, true)?;
    title(b, r, name)?;
    let mut v = RoomView {
        root: r,
        rows: [ROOT; CONTROLS_MAX],
        dots: [ROOT; CONTROLS_MAX],
        details: [ROOT; CONTROLS_MAX],
        pills: [ROOT; CONTROLS_MAX],
        knobs: [ROOT; CONTROLS_MAX],
        ids: [0; CONTROLS_MAX],
        kinds: [0; CONTROLS_MAX],
        n: 0,
        shape: shape(m),
    };
    let mut y = stock::TOP;
    if m.controls_n == 0 {
        let text = if m.controls_fetched && m.status == Status::Ok {
            "Nothing to show in this room"
        } else if m.status == Status::Ok && !m.silent() {
            "Asking your phone..."
        } else {
            model::empty_text(m)
        };
        message(b, r, text, y + 40)?;
        return finish(b, r).map(|_| v);
    }
    y = alert(b, r, m, y)?;
    for i in 0..m.controls_n {
        room(b, flush)?;
        let c = &m.controls[i];
        let card = row(b, r, ROW_2, y, true)?;
        v.rows[i] = card;
        v.ids[i] = c.id;
        v.kinds[i] = c.kind;
        v.dots[i] = dot(b, card, LETTER_BG)?;
        let pill = has_pill(c);
        let name = model::control_name(m, i);
        let t = row_text(b, card, name.as_str(), stock::ROW_W - TEXT_X as i32 - if pill { 120 } else { 44 })?;
        if c.name.is_empty() {
            b.style(t, Prop::TextColor, 0, GREY)?;
        }
        b.align(t, Align::TopLeft, TEXT_X, 12)?;
        let d = b.create(Class::Label, card)?;
        b.size(d, stock::ROW_W - TEXT_X as i32 - if pill { 120 } else { 44 }, 32)?;
        b.long_mode(d, LongMode::Dot)?;
        b.style(d, Prop::TextAlign, 0, 1)?;
        small(b, d, GREY)?;
        b.align(d, Align::TopLeft, TEXT_X, 56)?;
        v.details[i] = d;
        if pill {
            let p = b.create(Class::Obj, card)?;
            b.size(p, SWITCH_W, SWITCH_H)?;
            b.align(p, Align::RightMid, -stock::PAD_R as i16, 0)?;
            b.style(p, Prop::Radius, 0, CIRCLE)?;
            b.style(p, Prop::BorderWidth, 0, 0)?;
            b.style(p, Prop::BgOpa, 0, 255)?;
            b.flags(p, &[], &[Flag::Clickable, Flag::Scrollable])?;
            let k = b.create(Class::Obj, p)?;
            b.size(k, KNOB, KNOB)?;
            b.style(k, Prop::Radius, 0, CIRCLE)?;
            b.style(k, Prop::BgColor, 0, WHITE)?;
            b.style(k, Prop::BgOpa, 0, 255)?;
            b.style(k, Prop::BorderWidth, 0, 0)?;
            b.flags(k, &[], &[Flag::Clickable, Flag::Scrollable])?;
            v.pills[i] = p;
            v.knobs[i] = k;
        }
        values(b, &v, m, i)?;
        y += ROW_2 + stock::ROW_GAP;
    }
    v.n = m.controls_n;
    note_line(b, r, m, y)?;
    finish(b, r)?;
    Ok(v)
}

/// Row `i`'s values: the dot, the line under the name, the switch.
fn values(b: &mut Batch, v: &RoomView, m: &Model, i: usize) -> Result<(), LvError> {
    let c = &m.controls[i];
    let mut d = model::Line::new();
    if m.writing() == Some(c.id) {
        d = model::Line::new();
        let _ = core::fmt::Write::write_str(&mut d, "Sending...");
    } else {
        model::detail(m, c, &mut d);
    }
    let lit = model::active(c) && !c.has(HomeControl::UNREACHABLE);
    b.style(v.dots[i], Prop::BgColor, 0, if lit { ACCENT } else { LETTER_BG })?;
    b.text(v.details[i], d.as_str())?;
    b.style(v.details[i], Prop::TextColor, 0, detail_color(c))?;
    if v.pills[i] != ROOT {
        let on = c.on() && !c.has(HomeControl::UNREACHABLE);
        b.style(v.pills[i], Prop::BgColor, 0, if on { ACCENT } else { LETTER_BG })?;
        b.align(v.knobs[i], if on { Align::RightMid } else { Align::LeftMid }, if on { -4 } else { 4 }, 0)?;
    }
    Ok(())
}

/// The room's new values in place (the scroll stays where it is); `false` when its rows changed and the screen
/// needs building again.
pub fn room_update(b: &mut Batch, flush: &mut Flush, v: &RoomView, m: &Model) -> Result<bool, LvError> {
    if v.n != m.controls_n || v.shape != shape(m) {
        return Ok(false);
    }
    for i in 0..v.n {
        let c = &m.controls[i];
        if v.ids[i] != c.id || v.kinds[i] != c.kind || (v.pills[i] != ROOT) != has_pill(c) {
            return Ok(false);
        }
    }
    for i in 0..v.n {
        room(b, flush)?;
        values(b, v, m, i)?;
    }
    Ok(true)
}

// ---------------------------------------------------------------------------------------------------------------
// the scenes

#[derive(Clone, Copy, Debug)]
pub struct ScenesView {
    pub root: Obj,
    pub rows: [Obj; SCENES_MAX],
    pub n: usize,
}

pub fn scenes_view(b: &mut Batch, flush: &mut Flush, m: &Model) -> Result<ScenesView, LvError> {
    room(b, flush)?;
    let r = root(b, true)?;
    title(b, r, "Scenes")?;
    let mut v = ScenesView { root: r, rows: [ROOT; SCENES_MAX], n: 0 };
    let mut y = stock::TOP;
    if m.scenes_n == 0 {
        message(b, r, if m.status == Status::Ok { "No scenes in Home" } else { model::empty_text(m) }, y + 40)?;
        return finish(b, r).map(|_| v);
    }
    y = alert(b, r, m, y)?;
    for i in 0..m.scenes_n {
        room(b, flush)?;
        let s = &m.scenes[i];
        let h = if s.secure() { ROW_2 } else { ROW_1 };
        let c = row(b, r, h, y, false)?;
        v.rows[i] = c;
        dot(b, c, ACCENT)?;
        let name = model::scene_name(m, i);
        let t = row_text(b, c, name.as_str(), stock::ROW_W - TEXT_X as i32 - 44)?;
        if s.name.is_empty() {
            b.style(t, Prop::TextColor, 0, GREY)?;
        }
        if s.secure() {
            b.align(t, Align::TopLeft, TEXT_X, 12)?;
            let d = b.create(Class::Label, c)?;
            small(b, d, GREY)?;
            b.text(d, "Locks or opens something")?;
            b.align(d, Align::TopLeft, TEXT_X, 56)?;
        } else {
            b.align(t, Align::LeftMid, TEXT_X, 0)?;
        }
        y += h + stock::ROW_GAP;
    }
    v.n = m.scenes_n;
    note_line(b, r, m, y)?;
    finish(b, r)?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------------------------
// a level

#[derive(Clone, Copy, Debug)]
pub struct LevelView {
    pub root: Obj,
    pub id: u16,
    value: Obj,
    /// The slider for a percent; `ROOT` for a thermostat.
    pub slider: Obj,
    sub: Obj,
    /// On / Off; `ROOT` when it can't be switched.
    pub power: Obj,
    power_text: Obj,
    /// A thermostat's - and +, for a finger as the crown does; `ROOT` for the rest.
    pub minus: Obj,
    pub plus: Obj,
}

fn button(b: &mut Batch, r: Obj, text: &str, bg: i32, x: i16, y: i32, w: i32) -> Result<(Obj, Obj), LvError> {
    let btn = b.create(Class::Btn, r)?;
    b.size(btn, w, 84)?;
    b.style(btn, Prop::Radius, 0, CIRCLE)?;
    b.style(btn, Prop::BorderWidth, 0, 0)?;
    b.style(btn, Prop::BgColor, 0, bg)?;
    b.style(btn, Prop::BgOpa, 0, 255)?;
    b.style(btn, Prop::BgColor, stock::PRESSED, ROW_PRESSED)?;
    b.align(btn, Align::TopMid, x, y as i16)?;
    b.events(btn, &[Ev::Clicked])?;
    let l = b.create(Class::Label, btn)?;
    b.style(l, Prop::TextColor, 0, WHITE)?;
    b.text(l, text)?;
    b.align(l, Align::Center, 0, 0)?;
    Ok((btn, l))
}

/// The level screen of control `i` at `value` (the crown's, or the control's own).
pub fn level_view(b: &mut Batch, flush: &mut Flush, m: &Model, i: usize, value: i16) -> Result<LevelView, LvError> {
    room(b, flush)?;
    let c = m.controls[i];
    let r = root(b, false)?;
    let name = model::control_name(m, i);
    title(b, r, name.as_str())?;
    let v_label = if c.kind == home::THERMOSTAT {
        // no degree sign in the fonts: a ring after the number, in a row moved right by half the ring
        let row = b.create(Class::Obj, r)?;
        b.size(row, CONTENT, CONTENT)?;
        for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa] {
            b.style(row, p, 0, 0)?;
        }
        b.flags(row, &[], &[Flag::Clickable, Flag::Scrollable])?;
        b.flex(row, Flow::Row, FlexAlign::Start, FlexAlign::Start, FlexAlign::Start)?;
        b.style(row, Prop::PadColumn, 0, 4)?;
        b.align(row, Align::TopMid, 9, 128)?;
        let l = b.create(Class::Label, row)?;
        b.style(l, Prop::TextFont, 0, F48 as i32)?;
        let ring = b.create(Class::Obj, row)?;
        b.size(ring, 14, 14)?;
        b.style(ring, Prop::Radius, 0, CIRCLE)?;
        b.style(ring, Prop::BgOpa, 0, 0)?;
        b.style(ring, Prop::BorderWidth, 0, 3)?;
        b.style(ring, Prop::BorderColor, 0, WHITE)?;
        b.style(ring, Prop::TranslateY, 0, 8)?;
        b.flags(ring, &[], &[Flag::Clickable, Flag::Scrollable])?;
        l
    } else {
        let l = label(b, r, "", 300, 0, 128)?;
        b.style(l, Prop::TextFont, 0, F48 as i32)?;
        l
    };
    let mut v = LevelView {
        root: r,
        id: c.id,
        value: v_label,
        slider: ROOT,
        sub: ROOT,
        power: ROOT,
        power_text: ROOT,
        minus: ROOT,
        plus: ROOT,
    };
    room(b, flush)?;
    if c.kind == home::THERMOSTAT {
        v.sub = label(b, r, "", MSG_W, 0, 210)?;
        small(b, v.sub, GREY)?;
        v.minus = button(b, r, "-", ROW_BG, -80, 290, 130)?.0;
        v.plus = button(b, r, "+", ROW_BG, 80, 290, 130)?.0;
    } else {
        let s = b.create(Class::Slider, r)?;
        b.size(s, SLIDER_W, 28)?;
        b.align(s, Align::TopMid, 0, 222)?;
        b.range(s, c.min as i32, c.max.max(c.min + 1) as i32)?;
        stock::slider(b, s)?;
        b.events(s, &[Ev::ValueChanged, Ev::Released])?;
        v.slider = s;
    }
    if c.has(HomeControl::SWITCHABLE) {
        let (p, t) = button(b, r, "", ROW_BG, 0, 300, 220)?;
        (v.power, v.power_text) = (p, t);
    }
    level_update(b, &v, m, value)?;
    b.flags(r, &[], &[Flag::Hidden])?;
    Ok(v)
}

/// The value shown, and On/Off and the thermostat's line from the control as the phone last said.
pub fn level_update(b: &mut Batch, v: &LevelView, m: &Model, value: i16) -> Result<(), LvError> {
    let Some(c) = m.control(v.id) else { return Ok(()) };
    let mut t = model::Line::new();
    model::level_text(m, c, value, &mut t);
    b.text(v.value, t.as_str())?;
    let lit = model::active(c);
    b.style(v.value, Prop::TextColor, 0, if lit || c.kind == home::THERMOSTAT { WHITE } else { GREY })?;
    if v.slider != ROOT {
        b.value(v.slider, value as i32, false)?;
    }
    if v.sub != ROOT {
        let mut s = model::Line::new();
        if m.writing() == Some(c.id) {
            let _ = core::fmt::Write::write_str(&mut s, "Sending...");
        } else {
            let _ = core::fmt::Write::write_str(&mut s, match c.state {
                1 => "Heating, now ",
                2 => "Cooling, now ",
                _ => "Now ",
            });
            model::temp(c.now, m.head.fahrenheit, &mut s);
        }
        b.text(v.sub, s.as_str())?;
    }
    if v.power != ROOT {
        b.text(v.power_text, if c.on() { "Turn Off" } else { "Turn On" })?;
        b.style(v.power, Prop::BgColor, 0, if c.on() { ROW_BG } else { ACCENT })?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the confirm

#[derive(Clone, Copy, Debug)]
pub struct ConfirmView {
    pub root: Obj,
    pub yes: Obj,
    pub cancel: Obj,
    pub target: Target,
}

/// "Unlock?" for control `i`, or "Run?" for scene `i`.
pub fn confirm_view(b: &mut Batch, flush: &mut Flush, m: &Model, target: Target, i: usize) -> Result<ConfirmView, LvError> {
    room(b, flush)?;
    let r = root(b, true)?;
    let (q, yes, name, sub) = match target {
        Target::Scene { .. } => ("Run?", "Run", model::scene_name(m, i), "It locks, unlocks or opens something"),
        _ => {
            let (q, a) = model::secure_action(&m.controls[i]);
            (q, a, model::control_name(m, i), "")
        }
    };
    title(b, r, q)?;
    let t = label(b, r, name.as_str(), MSG_W, 0, 120)?;
    b.long_mode(t, LongMode::Wrap)?;
    if let Target::Scene { .. } = target {
        let d = label(b, r, sub, MSG_W, 0, 220)?;
        small(b, d, GREY)?;
        b.long_mode(d, LongMode::Wrap)?;
    } else {
        let mut d = model::Line::new();
        model::detail(m, &m.controls[i], &mut d);
        let l = label(b, r, d.as_str(), MSG_W, 0, 220)?;
        small(b, l, detail_color(&m.controls[i]))?;
    }
    room(b, flush)?;
    let (cancel, _) = button(b, r, "Cancel", ROW_BG, -92, 286, 170)?;
    let (yes, _) = button(b, r, yes, ACCENT, 92, 286, 170)?;
    b.flags(r, &[], &[Flag::Hidden])?;
    Ok(ConfirmView { root: r, yes, cancel, target })
}

// ---------------------------------------------------------------------------------------------------------------
// the toast

/// The notice over the screen, at the bottom; `ROOT` when there is none. Built after the screen, so it sits on top.
pub fn toast(b: &mut Batch, m: &Model) -> Result<Obj, LvError> {
    let Some((n, _)) = m.notice else { return Ok(ROOT) };
    let t = b.create(Class::Obj, ROOT)?;
    b.size(t, 380, CONTENT)?;
    b.style(t, Prop::Radius, 0, 32)?;
    b.style(t, Prop::BorderWidth, 0, 0)?;
    b.style(t, Prop::BgColor, 0, LETTER_BG)?;
    b.style(t, Prop::BgOpa, 0, 255)?;
    for p in [Prop::PadTop, Prop::PadBottom] {
        b.style(t, p, 0, 14)?;
    }
    for p in [Prop::PadLeft, Prop::PadRight] {
        b.style(t, p, 0, 24)?;
    }
    b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;
    b.align(t, Align::BottomMid, 0, -44)?;
    let l = b.create(Class::Label, t)?;
    b.size(l, pct(100), CONTENT)?;
    b.long_mode(l, LongMode::Wrap)?;
    b.style(l, Prop::TextAlign, 0, 2)?;
    small(b, l, WHITE)?;
    b.text(l, model::notice_text(m, n).as_str())?;
    Ok(t)
}

/// Deletes a screen or a toast.
pub fn leave(b: &mut Batch, root: Obj) -> Result<(), LvError> {
    if root != ROOT { b.del(root) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::model::{BLOB_MAX, Notice};
    use companion_rpc::{HomeRoom, HomeScene, Text};
    use std::boxed::Box;
    use std::vec::Vec;
    use wp2_core::lvcmd::{self, Table};

    const FONTS: u8 = 0b111;

    fn batch() -> Batch {
        Batch::with_buf(Box::leak(Box::new([0; BUF])))
    }

    /// Runs `build` with a flush that validates each batch against the loader's table and applies it; returns
    /// the result and the batches' sizes.
    pub(crate) fn run<T>(t: &mut Table, b: &mut Batch, build: impl FnOnce(&mut Batch, &mut Flush) -> Result<T, LvError>)
        -> (T, Vec<usize>) {
        let sizes = std::cell::RefCell::new(Vec::new());
        let mut flush = |b: &mut Batch| -> Result<(), LvError> {
            assert_eq!(lvcmd::validate(b.bytes(), t, FONTS), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(t, &r.unwrap());
            }
            sizes.borrow_mut().push(b.bytes().len());
            b.clear();
            Ok(())
        };
        let out = build(b, &mut flush).unwrap();
        flush(b).unwrap();
        (out, sizes.into_inner())
    }

    const LONG: &str = "Гостиная с большим окном и";

    /// A model with every kind of control, the most rooms and scenes, half the names hidden.
    pub(crate) fn full() -> Model {
        let mut m = Model::new();
        m.status = Status::Ok;
        m.head.live = true;
        for i in 0..ROOMS_MAX {
            let name = if i % 2 == 0 { Text::new(LONG.as_bytes()) } else { Text::EMPTY };
            m.rooms[i] = HomeRoom { room: i as u16 + 1, count: 5, on: (i % 3) as u8, name };
        }
        m.rooms_n = ROOMS_MAX;
        for i in 0..SCENES_MAX {
            let name = if i % 2 == 0 { Text::new("Wake up and turn everything on in".as_bytes()) } else { Text::EMPTY };
            m.scenes[i] = HomeScene { id: 100 + i as u16, flags: if i % 4 == 0 { HomeControl::SECURE } else { 0 }, name };
        }
        m.scenes_n = SCENES_MAX;
        for i in 0..CONTROLS_MAX {
            let kind = (i % 16) as u8 + 1;
            let secure = matches!(kind, home::LOCK | home::GARAGE | home::DOOR | home::WINDOW);
            let level = matches!(kind, home::LIGHT | home::FAN | home::THERMOSTAT | home::DOOR | home::WINDOW | home::BLIND);
            let switchable = matches!(kind, home::LIGHT | home::SWITCH | home::OUTLET | home::FAN | home::LOCK | home::GARAGE
                | home::DOOR | home::WINDOW | home::BLIND);
            let flags = (i % 2) as u8 * HomeControl::ON | if secure { HomeControl::SECURE } else { 0 }
                | if level { HomeControl::LEVEL } else { 0 } | if switchable { HomeControl::SWITCHABLE } else { 0 }
                | if i == 20 { HomeControl::UNREACHABLE } else { 0 } | if i == 22 { HomeControl::ATTENTION } else { 0 };
            let (lvl, min, max, step) = if kind == home::THERMOSTAT { (215, 100, 380, 5) } else { (60, 0, 100, 1) };
            let name = if i % 2 == 0 { Text::new("Stairs motion sensor with a long".as_bytes()) } else { Text::EMPTY };
            m.controls[i] = HomeControl { id: 200 + i as u16, kind, flags, level: lvl, now: 198, min, max, step, state: 1, name };
        }
        m.controls_n = CONTROLS_MAX;
        m.controls_fetched = true;
        m
    }

    #[test]
    fn fonts_validate_on_their_own() {
        let mut b = batch();
        fonts(&mut b).unwrap();
        assert_eq!(lvcmd::validate(b.bytes(), &Table::new(), 0), Ok(()));
    }

    #[test]
    fn every_screen_validates_within_the_budgets_and_frees_everything() {
        let mut m = full();
        m.notice = Some((Notice::Failed, 0));
        let mut t = Table::new();
        let mut b = batch();
        let (rooms, sizes) = run(&mut t, &mut b, |b, f| {
            theme(b)?;
            rooms_view(b, f, &m)
        });
        std::println!("rooms: {sizes:?}");
        assert!(sizes.iter().all(|&s| s <= BUF));
        assert_eq!(rooms.n, ROOMS_MAX);
        assert_ne!(rooms.scenes, ROOT);
        let (toast1, _) = run(&mut t, &mut b, |b, _| toast(b, &m));
        assert_ne!(toast1, ROOT);
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, toast1).and_then(|_| leave(b, rooms.root)));
        let (room, sizes) = run(&mut t, &mut b, |b, f| room_view(b, f, &m, "Living Room"));
        std::println!("room: {sizes:?}");
        assert!(sizes.iter().all(|&s| s <= BUF));
        assert_eq!(room.n, CONTROLS_MAX);
        // the same rows: updated in place
        let (ok, _) = run(&mut t, &mut b, |b, f| room_update(b, f, &room, &m));
        assert!(ok);
        // names that the phone now hides: built again, not updated in place
        let name = m.controls[0].name;
        m.controls[0].name = Text::EMPTY;
        let (ok, _) = run(&mut t, &mut b, |b, f| room_update(b, f, &room, &m));
        assert!(!ok);
        m.controls[0].name = name;
        m.controls[3].kind = home::LIGHT;
        let (ok, _) = run(&mut t, &mut b, |b, f| room_update(b, f, &room, &m));
        assert!(!ok);
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, room.root));
        for i in 0..16 {
            let (lv, _) = run(&mut t, &mut b, |b, f| level_view(b, f, &m, i, m.controls[i].level));
            let (_, _) = run(&mut t, &mut b, |b, _| level_update(b, &lv, &m, 40).and_then(|_| leave(b, lv.root)));
            let (c, _) = run(&mut t, &mut b, |b, f| {
                confirm_view(b, f, &m, Target::Power { id: m.controls[i].id, on: true, secure: true }, i)
            });
            assert_ne!(c.yes, c.cancel);
            let (_, _) = run(&mut t, &mut b, |b, _| leave(b, c.root));
        }
        let (s, sizes) = run(&mut t, &mut b, |b, f| scenes_view(b, f, &m));
        std::println!("scenes: {sizes:?}");
        assert_eq!(s.n, SCENES_MAX);
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, s.root));
        let (c, _) = run(&mut t, &mut b, |b, f| confirm_view(b, f, &m, Target::Scene { id: 100, secure: true }, 0));
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, c.root));
        // everything freed: the rooms come back on the same handles
        let (again, _) = run(&mut t, &mut b, |b, f| rooms_view(b, f, &m));
        assert_eq!((again.root, again.rows), (rooms.root, rooms.rows));
        let _ = BLOB_MAX;
    }

    #[test]
    fn empty_states() {
        let mut m = Model::new();
        assert_eq!(model::empty_text(&m), "Asking your phone...");
        m.status = Status::Unavailable;
        assert_eq!(model::empty_text(&m), "Home needs an iPhone with the Home app set up");
        let mut t = Table::new();
        let mut b = batch();
        for s in [Status::Waiting, Status::Ask, Status::Denied, Status::Unavailable, Status::OpenPhone, Status::Ok] {
            m.status = s;
            let (v, _) = run(&mut t, &mut b, |b, f| rooms_view(b, f, &m));
            let (_, _) = run(&mut t, &mut b, |b, _| leave(b, v.root));
            let (v, _) = run(&mut t, &mut b, |b, f| room_view(b, f, &m, "Room 1"));
            let (_, _) = run(&mut t, &mut b, |b, _| leave(b, v.root));
        }
    }
}
