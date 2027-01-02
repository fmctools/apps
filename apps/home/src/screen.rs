//! The screens, from cmf-look's components (docs/components.md):
//! - the rooms: a list, "Scenes" first, then each room of the Home with how many of its lights and switches are on;
//! - a room: a card per control. Lights, switches, outlets, fans and blinds have a switch; the rest say their state
//!   under their name;
//! - the scenes: a card per scene;
//! - a level: a light's brightness, a fan's speed, a blind's position or a thermostat's target in the stock dot
//!   digits, set with the crown or the - and + buttons, and Turn on / Turn off over them;
//! - the stock confirm before a lock, a garage door, a door, a window or a scene that touches one;
//! - a notice about the last change, over the screen in the stock empty state, until a tap or its time is up.
//!
//! Each screen is one root under `ROOT`, built over as many batches as it needs; leaving it deletes the root and
//! everything in it.

use crate::model::{self, CONTROLS_MAX, Model, Notice, ROOMS_MAX, SCENES_MAX, Status, Target};
use cmf_look::{self as look, Align, Batch, Button, Fill, Glyph, GREY, Live, LvError, Obj, ROOT, Switch, WHITE, dots};
use cmf_wp2_app::lv::{BUF, Ev, Flag};
use companion_rpc::{HomeControl, home};

/// The level's number in dots: four characters ("21.5", "100").
pub const DIGITS_W: i32 = look::pick_w(4, dots::PITCH);
pub type Digits = dots::Pixels<{ look::pick_px(4, dots::PITCH) }>;

/// Where the level screen's lines sit: what the number is, under the caption; the thermostat's state or Turn on /
/// Turn off, between the number and the - and + pair.
const ABOUT_Y: i16 = 112;
const STATE_Y: i16 = 252;
const POWER_Y: i16 = 246;

// bytes one card can take: flush first when fewer are left
const GROUP: usize = 600;

pub type Flush<'a> = dyn FnMut(&mut Batch) -> Result<(), LvError> + 'a;

fn space(b: &mut Batch, flush: &mut Flush) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF { flush(b) } else { Ok(()) }
}

/// Over the list: what keeps it from being fresh, where it can't be missed.
fn alert(b: &mut Batch, list: Obj, m: &Model) -> Result<(), LvError> {
    if let Some(t) = model::note(m) {
        let l = look::note(b, list, t)?;
        look::ink(b, l, WHITE)?;
    }
    Ok(())
}

/// Under the list: the values are from earlier.
fn live_note(b: &mut Batch, list: Obj, m: &Model) -> Result<(), LvError> {
    if let Some(t) = model::live_note(m) {
        look::note(b, list, t)?;
    }
    Ok(())
}

/// A name the phone keeps to itself ("Room 3", "Light 2") is grey.
fn name_ink(hidden: bool) -> i32 {
    if hidden { GREY } else { WHITE }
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

pub fn rooms_view(b: &mut Batch, flush: &mut Flush, m: &Model, accent: i32) -> Result<RoomsView, LvError> {
    space(b, flush)?;
    let (list, _) = look::titled_list(b, "Home", look::accent_text(accent))?;
    let mut v = RoomsView { root: list, scenes: ROOT, rows: [ROOT; ROOMS_MAX], n: 0 };
    if m.rooms_n == 0 && m.scenes_n == 0 {
        look::note(b, list, model::empty_text(m))?;
        return Ok(v);
    }
    alert(b, list, m)?;
    if m.scenes_n > 0 {
        let mut n = model::Line::new();
        let _ = core::fmt::Write::write_fmt(&mut n, format_args!("{}", m.scenes_n));
        let _ = core::fmt::Write::write_str(&mut n, if m.scenes_n == 1 { " scene" } else { " scenes" });
        v.scenes = look::value_row(b, list, "Scenes", n.as_str())?.0;
    }
    for i in 0..m.rooms_n {
        space(b, flush)?;
        let rm = &m.rooms[i];
        let name = model::room_name(m, i);
        let (card, label) = if rm.on > 0 {
            let mut n = model::Line::new();
            let _ = core::fmt::Write::write_fmt(&mut n, format_args!("{} on", rm.on));
            let (c, l, _) = look::value_row(b, list, name.as_str(), n.as_str())?;
            (c, l)
        } else {
            look::row(b, list, name.as_str())?
        };
        if rm.name.is_empty() {
            look::ink(b, label, GREY)?;
        }
        v.rows[i] = card;
    }
    v.n = m.rooms_n;
    space(b, flush)?;
    live_note(b, list, m)?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------------------------
// a room

#[derive(Clone, Copy, Debug)]
enum Part {
    /// A light, switch, outlet, fan or blind: its switch, and its name (grey while it doesn't answer).
    Switch { name: Obj, switch: Switch },
    /// The rest: its state under its name.
    Value(Obj),
}

#[derive(Clone, Copy, Debug)]
pub struct RoomView {
    pub root: Obj,
    pub rows: [Obj; CONTROLS_MAX],
    parts: [Option<Part>; CONTROLS_MAX],
    /// The control of each row, to tell a change of values from a change of rows.
    pub ids: [u16; CONTROLS_MAX],
    kinds: [u8; CONTROLS_MAX],
    pub n: usize,
    /// What the screen showed: rebuilt when these change.
    shape: (bool, Status, u32),
    accent: i32,
}

/// A switch on the row: lights, switches, outlets, fans, blinds. Secure ones are changed through the confirm.
fn has_switch(c: &HomeControl) -> bool {
    c.has(HomeControl::SWITCHABLE) && !c.has(HomeControl::SECURE)
}

fn detail_color(c: &HomeControl, accent: i32) -> i32 {
    if c.has(HomeControl::ATTENTION) || (c.kind == home::LOCK && c.state == 2) {
        look::accent_text(accent)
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

pub fn room_view(b: &mut Batch, flush: &mut Flush, m: &Model, name: &str, accent: i32) -> Result<RoomView, LvError> {
    space(b, flush)?;
    let (list, _) = look::titled_list(b, name, WHITE)?;
    let mut v = RoomView {
        root: list,
        rows: [ROOT; CONTROLS_MAX],
        parts: [None; CONTROLS_MAX],
        ids: [0; CONTROLS_MAX],
        kinds: [0; CONTROLS_MAX],
        n: 0,
        shape: shape(m),
        accent,
    };
    if m.controls_n == 0 {
        let text = if m.controls_fetched && m.status == Status::Ok {
            "Nothing to show in this room"
        } else if m.status == Status::Ok && !m.silent() {
            "Asking your phone..."
        } else {
            model::empty_text(m)
        };
        look::note(b, list, text)?;
        return Ok(v);
    }
    alert(b, list, m)?;
    for i in 0..m.controls_n {
        space(b, flush)?;
        let c = &m.controls[i];
        let name = model::control_name(m, i);
        let (card, part) = if has_switch(c) {
            let (card, label, switch) = look::switch_row(b, list, name.as_str(), c.on())?;
            (card, Part::Switch { name: label, switch })
        } else {
            let (card, label, value) = look::value_row(b, list, name.as_str(), "")?;
            look::ink(b, label, name_ink(c.name.is_empty()))?;
            (card, Part::Value(value))
        };
        if c.has(HomeControl::LEVEL) && !c.has(HomeControl::SECURE) {
            // a press and hold opens its level
            b.events(card, &[Ev::Pressed, Ev::Clicked, Ev::LongPressed])?;
        }
        v.rows[i] = card;
        v.parts[i] = Some(part);
        v.ids[i] = c.id;
        v.kinds[i] = c.kind;
        values(b, &v, m, i)?;
    }
    v.n = m.controls_n;
    space(b, flush)?;
    live_note(b, list, m)?;
    Ok(v)
}

/// Row `i`'s values: its switch, or the line under its name.
fn values(b: &mut Batch, v: &RoomView, m: &Model, i: usize) -> Result<(), LvError> {
    let c = &m.controls[i];
    let away = c.has(HomeControl::UNREACHABLE);
    match v.parts[i] {
        Some(Part::Switch { name, switch }) => {
            look::set_switch(b, switch, !away && m.power_target(c.id).unwrap_or(c.on()))?;
            look::ink(b, name, name_ink(c.name.is_empty() || away))
        }
        Some(Part::Value(value)) => {
            let mut d = model::Line::new();
            if m.writing() == Some(c.id) {
                let _ = core::fmt::Write::write_str(&mut d, "Sending...");
            } else {
                model::detail(m, c, &mut d);
            }
            b.text(value, d.as_str())?;
            look::ink(b, value, detail_color(c, v.accent))
        }
        None => Ok(()),
    }
}

/// The room's new values in place (the scroll stays where it is); `false` when its rows changed and the screen
/// needs building again.
pub fn room_update(b: &mut Batch, flush: &mut Flush, v: &RoomView, m: &Model) -> Result<bool, LvError> {
    if v.n != m.controls_n || v.shape != shape(m) {
        return Ok(false);
    }
    for i in 0..v.n {
        let c = &m.controls[i];
        if v.ids[i] != c.id || v.kinds[i] != c.kind || matches!(v.parts[i], Some(Part::Switch { .. })) != has_switch(c) {
            return Ok(false);
        }
    }
    for i in 0..v.n {
        space(b, flush)?;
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
    space(b, flush)?;
    let (list, _) = look::titled_list(b, "Scenes", WHITE)?;
    let mut v = ScenesView { root: list, rows: [ROOT; SCENES_MAX], n: 0 };
    if m.scenes_n == 0 {
        look::note(b, list, if m.status == Status::Ok { "No scenes in Home" } else { model::empty_text(m) })?;
        return Ok(v);
    }
    alert(b, list, m)?;
    for i in 0..m.scenes_n {
        space(b, flush)?;
        let s = &m.scenes[i];
        let name = model::scene_name(m, i);
        let (card, label) = if s.secure() {
            let (c, l, _) = look::value_row(b, list, name.as_str(), "Locks or opens something")?;
            (c, l)
        } else {
            look::row(b, list, name.as_str())?
        };
        look::ink(b, label, name_ink(s.name.is_empty()))?;
        v.rows[i] = card;
    }
    v.n = m.scenes_n;
    space(b, flush)?;
    live_note(b, list, m)?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------------------------
// a level

#[derive(Clone, Copy, Debug)]
pub struct LevelView {
    pub root: Obj,
    pub id: u16,
    /// Turn on / Turn off and its label; `ROOT` when it can't be switched.
    pub power: Obj,
    power_text: Obj,
    /// The thermostat's state, or "Sending..." where there is no Turn on / Turn off.
    state: Obj,
    /// A step down and up, for a finger as the crown does.
    pub minus: Button,
    pub plus: Button,
    accent: i32,
}

/// The level screen of control `i` at `value` (the crown's, or the control's own). Its number lives in `live`,
/// which the app keeps while the screen shows; `px` is the dots' pixels, one screen's at a time.
pub fn level_view(
    b: &mut Batch,
    flush: &mut Flush,
    m: &Model,
    i: usize,
    value: i16,
    accent: i32,
    px: &'static mut Digits,
) -> Result<(LevelView, Live), LvError> {
    space(b, flush)?;
    let c = m.controls[i];
    let name = model::control_name(m, i);
    let live = Live::new(b, name.as_str(), &mut px.0, DIGITS_W)?;
    let about = look::hint(b, live.layer, model::level_caption(&c))?;
    b.align(about, Align::TopMid, 0, ABOUT_Y)?;
    space(b, flush)?;
    let (power, power_text, state) = if c.has(HomeControl::SWITCHABLE) {
        let (p, t) = look::footer_button(b, live.layer, "", false)?;
        b.align(p, Align::TopMid, 0, POWER_Y)?;
        (p, t, ROOT)
    } else {
        let s = look::hint(b, live.layer, "")?;
        b.align(s, Align::TopMid, 0, STATE_Y)?;
        (ROOT, ROOT, s)
    };
    space(b, flush)?;
    let minus = look::round(b, live.layer, look::ROUND_LEFT, Fill::Grey, Glyph::Minus)?;
    let plus = look::round(b, live.layer, look::ROUND_RIGHT, Fill::Grey, Glyph::Plus)?;
    b.knob(live.layer)?; // the crown sends CROWN events: it sets the level
    let v = LevelView { root: live.layer, id: c.id, power, power_text, state, minus, plus, accent };
    let mut live = live;
    level_update(b, &v, &mut live, m, value)?;
    Ok((v, live))
}

/// The number shown, and Turn on / Turn off and the thermostat's line from the control as the phone last said.
pub fn level_update(b: &mut Batch, v: &LevelView, live: &mut Live, m: &Model, value: i16) -> Result<(), LvError> {
    let Some(c) = m.control(v.id) else { return Ok(()) };
    let mut t = model::Line::new();
    model::level_text(m, c, value, &mut t);
    let lit = model::active(c) || c.kind == home::THERMOSTAT;
    live.show(b, t.as_str(), if lit { WHITE } else { GREY })?;
    let sending = m.writing() == Some(c.id);
    if v.power != ROOT {
        let text = if sending { "Sending..." } else if c.on() { "Turn off" } else { "Turn on" };
        b.text(v.power_text, text)?;
        // off, turning it on is the screen's main action
        look::set_action(b, v.power, v.power_text, (!c.on() && !sending).then_some(v.accent))?;
    }
    if v.state != ROOT {
        let mut s = model::Line::new();
        if sending {
            let _ = core::fmt::Write::write_str(&mut s, "Sending...");
        } else if c.kind == home::THERMOSTAT {
            let _ = core::fmt::Write::write_str(&mut s, match c.state {
                1 => "Heating, now ",
                2 => "Cooling, now ",
                _ => "Now ",
            });
            model::temp(c.now, m.head.fahrenheit, &mut s);
        }
        b.text(v.state, s.as_str())?;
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

/// "Unlock Front Door?" for control `i`, or "Run Good Night?" for scene `i`, in the stock confirm.
pub fn confirm_view(b: &mut Batch, flush: &mut Flush, m: &Model, target: Target, i: usize, accent: i32)
    -> Result<ConfirmView, LvError> {
    space(b, flush)?;
    let c = look::confirm(b, model::confirm_text(m, target, i).as_str(), accent)?;
    Ok(ConfirmView { root: c.root, yes: c.yes.obj, cancel: c.no.obj, target })
}

// ---------------------------------------------------------------------------------------------------------------
// the notice

/// The notice over the screen, in the stock empty state: a check when a scene ran, else the alert. A tap on it
/// closes it. `ROOT` when there is none. Built after the screen, so it sits on top.
pub fn notice(b: &mut Batch, m: &Model) -> Result<Obj, LvError> {
    let Some((n, _)) = m.notice else { return Ok(ROOT) };
    let layer = look::layer(b)?;
    // takes every tap, so nothing under it gets one
    b.flags(layer, &[Flag::Clickable], &[])?;
    look::tappable(b, layer)?;
    let g = if matches!(n, Notice::SceneRan(_)) { Glyph::Confirm } else { Glyph::Alert };
    let (circle, _) = look::empty(b, layer, g, model::notice_text(m, n).as_str())?;
    // a tap on the circle is a tap on the notice too: it would take the press and keep it
    b.flags(circle, &[], &[Flag::Clickable])?;
    Ok(layer)
}

/// Deletes a screen or a notice.
pub fn leave(b: &mut Batch, root: Obj) -> Result<(), LvError> {
    if root != ROOT { b.del(root) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::model::BLOB_MAX;
    use companion_rpc::{HomeRoom, HomeScene, Text};
    use std::boxed::Box;
    use std::vec::Vec;
    use wp2_core::lvcmd::{self, Table};

    const FONTS: u8 = 0b1111;
    const ACCENT: i32 = look::ACCENT;

    fn batch() -> Batch {
        Batch::with_buf(Box::leak(Box::new([0; BUF])))
    }

    fn px() -> &'static mut Digits {
        Box::leak(Box::new(Digits::new()))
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
        look::font(&mut b).unwrap();
        assert_eq!(lvcmd::validate(b.bytes(), &Table::new(), 0), Ok(()));
    }

    #[test]
    fn every_screen_validates_within_the_budgets_and_frees_everything() {
        let mut m = full();
        m.notice = Some((Notice::Failed, 0));
        let mut t = Table::new();
        let mut b = batch();
        let (rooms, sizes) = run(&mut t, &mut b, |b, f| {
            look::theme(b)?;
            rooms_view(b, f, &m, ACCENT)
        });
        std::println!("rooms: {sizes:?}");
        assert!(sizes.iter().all(|&s| s <= BUF));
        assert_eq!(rooms.n, ROOMS_MAX);
        assert_ne!(rooms.scenes, ROOT);
        let (cover, _) = run(&mut t, &mut b, |b, _| notice(b, &m));
        assert_ne!(cover, ROOT);
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, cover).and_then(|_| leave(b, rooms.root)));
        let (room, sizes) = run(&mut t, &mut b, |b, f| room_view(b, f, &m, "Living Room", ACCENT));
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
            let ((lv, mut live), _) = run(&mut t, &mut b, |b, f| level_view(b, f, &m, i, m.controls[i].level, ACCENT, px()));
            let (_, _) = run(&mut t, &mut b, |b, _| level_update(b, &lv, &mut live, &m, 40).and_then(|_| leave(b, lv.root)));
            let (c, _) = run(&mut t, &mut b, |b, f| {
                confirm_view(b, f, &m, Target::Power { id: m.controls[i].id, on: true, secure: true }, i, ACCENT)
            });
            assert_ne!(c.yes, c.cancel);
            let (_, _) = run(&mut t, &mut b, |b, _| leave(b, c.root));
        }
        let (s, sizes) = run(&mut t, &mut b, |b, f| scenes_view(b, f, &m));
        std::println!("scenes: {sizes:?}");
        assert_eq!(s.n, SCENES_MAX);
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, s.root));
        let (c, _) = run(&mut t, &mut b, |b, f| confirm_view(b, f, &m, Target::Scene { id: 100, secure: true }, 0, ACCENT));
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, c.root));
        // a scene that ran: the check, a glyph of its own
        m.notice = Some((Notice::SceneRan(Some(0)), 0));
        let (cover, _) = run(&mut t, &mut b, |b, _| notice(b, &m));
        let (_, _) = run(&mut t, &mut b, |b, _| leave(b, cover));
        // everything freed: the rooms come back on the same handles
        let (again, _) = run(&mut t, &mut b, |b, f| rooms_view(b, f, &m, ACCENT));
        assert_eq!((again.root, again.rows), (rooms.root, rooms.rows));
        let _ = BLOB_MAX;
    }

    #[test]
    fn a_switch_shows_the_power_on_its_way() {
        let mut m = full();
        let i = (0..CONTROLS_MAX).find(|&i| has_switch(&m.controls[i]) && !m.controls[i].on()).unwrap();
        let id = m.controls[i].id;
        assert_eq!(m.power_target(id), None);
        assert!(m.start(Target::Power { id, on: true, secure: false }, 0));
        assert_eq!(m.power_target(id), Some(true));
        assert_eq!(m.power_target(id + 1), None);
        m.controls_n = i + 1;
        let mut t = Table::new();
        let mut b = batch();
        let (v, _) = run(&mut t, &mut b, |b, f| room_view(b, f, &m, "Room", ACCENT));
        assert!(matches!(v.parts[i], Some(Part::Switch { .. })));
    }

    #[test]
    fn confirm_questions() {
        let m = full();
        // the first lock: locked, its name kept on the phone
        let lock = (0..CONTROLS_MAX).find(|&i| m.controls[i].kind == home::LOCK).unwrap();
        assert_eq!(model::confirm_text(&m, Target::Power { id: 0, on: false, secure: true }, lock).as_str(),
            "Unlock Lock 1?");
        assert_eq!(model::confirm_text(&m, Target::Scene { id: 100, secure: true }, 1).as_str(),
            "Run Scene 2? It locks, unlocks or opens something");
        // the longest name and the scene's sentence stay under the loader's 128 B of text
        let mut long = full();
        long.scenes[0].name = Text::new("Ж".repeat(32).as_bytes());
        let q = model::confirm_text(&long, Target::Scene { id: 100, secure: true }, 0);
        assert!(q.as_str().len() <= 120 && q.as_str().ends_with("something"));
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
            let (v, _) = run(&mut t, &mut b, |b, f| rooms_view(b, f, &m, ACCENT));
            let (_, _) = run(&mut t, &mut b, |b, _| leave(b, v.root));
            let (v, _) = run(&mut t, &mut b, |b, f| room_view(b, f, &m, "Room 1", ACCENT));
            let (_, _) = run(&mut t, &mut b, |b, _| leave(b, v.root));
        }
    }
}
