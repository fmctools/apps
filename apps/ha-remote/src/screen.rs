use crate::proto::{Button, ICON_CEILING_LIGHT, ICON_FAN, ICON_LIGHT_BULB, MAX_BUTTONS, Model, NAME_MAX};
use cmf_wp2_app::lv::{Align, BUF, Batch, Class, CONTENT, Ev, Flag, LongMode, LvError, Obj, Prop, ROOT};
use cmf_wp2_app::stock;

const ROW_BYTES: usize = 1200;
const UPDATE_BYTES: usize = 400;
const ROW_H: i32 = 104;
/// A dimmer's card: the row, and the brightness slider under it.
const DIM_H: i32 = 156;
/// How far the top line of a dimmer's card sits above the card's middle.
const DIM_TOP: i16 = -26;
const BAR_W: i32 = stock::ROW_W - 2 * stock::PAD_R;
const BAR_H: i32 = 14;
const ROW_GAP: i32 = 8;
/// The icon circle: the accent while the entity is on, grey while it's off.
const ICON_SLOT: i32 = 72;
const ICON_X: i16 = 16;
const NAME_X: i16 = 104;
const NAME_W: i32 = stock::ROW_W - NAME_X as i32 - 104;
const SWITCH_W: i32 = 64;
const SWITCH_H: i32 = 36;
const KNOB: i32 = 28;
const PCT_W: i32 = 84;
/// The dimmer page's capsule: like the firmware's volume slider, no knob nub.
const TRACK_W: i32 = 168;
/// Tall like the firmware volume capsule; no text on the page, so it sits centered.
const TRACK_H: i32 = 300;

/// Which surface is showing: the Apps row / face page list, or a device's slider page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode { Menu, Page }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum View { List, Slider }

pub(crate) struct Screen {
    pub(crate) mode: Mode,
    pub(crate) view: View,
    page: Obj,
    /// The face's accent where the watch knows it, else the stock one.
    accent: i32,
    // list surface (ROOT handles while the slider page is showing)
    phone_detail: Obj,
    headers: [Obj; MAX_BUTTONS],
    names: [Obj; MAX_BUTTONS],
    pills: [Obj; MAX_BUTTONS],
    knobs: [Obj; MAX_BUTTONS],
    details: [Obj; MAX_BUTTONS],
    inactive: [Obj; MAX_BUTTONS],
    icons: [Obj; MAX_BUTTONS],
    icon_kinds: [u8; MAX_BUTTONS],
    /// A dimmer's left-right brightness slider, in its card.
    bars: [Obj; MAX_BUTTONS],
    /// The card slider being dragged and its value, sent on release.
    drag: Option<(usize, u8)>,
    pub(crate) rows: [Obj; MAX_BUTTONS],
    // slider surface
    slider: Obj,
    /// Local touch preview; the phone receives it only after release.
    slider_preview: Option<u8>,
    /// The slot whose slider page is open (0xFF on the list).
    pub(crate) slider_slot: u8,
}

/// A row shows when its slot is enabled; the page next to the face also requires a favorite.
fn visible(m: &Model, i: usize, mode: Mode) -> bool {
    m.buttons.get(i).is_some_and(|b| b.enabled)
        && (mode == Mode::Menu || m.is_favorite(i))
}

fn header_for<'a>(m: &'a Model, i: usize, mode: Mode) -> &'a str {
    if !visible(m, i, mode) { return ""; }
    let section = m.buttons[i].section_label();
    if section.is_empty() { return ""; }
    match (0..i).rev().find(|&j| visible(m, j, mode)) {
        Some(prev) if m.buttons[prev].section_label() == section => "",
        _ => section,
    }
}

/// "65%" / "100%" for a dimmer row or the slider page.
pub(crate) fn pct_text<'a>(value: u8, buf: &'a mut [u8; 5]) -> &'a str {
    let v = value.min(100);
    let n = if v >= 100 {
        buf[..3].copy_from_slice(b"100");
        3
    } else if v >= 10 {
        buf[0] = b'0' + v / 10;
        buf[1] = b'0' + v % 10;
        2
    } else {
        buf[0] = b'0' + v;
        1
    };
    buf[n] = b'%';
    core::str::from_utf8(&buf[..n + 1]).unwrap_or("")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Glyph {
    Bulb,
    CeilingLight,
    Fan,
    /// Anything else Home Assistant switches: a power symbol.
    Power,
}

const LIGHT_WORDS: &[&str] = &["light", "lamp", "bulb", "chandelier", "sconce", "lantern"];

fn word_matches(word: &str, needles: &[&str]) -> bool {
    let bare = word.strip_suffix('s').or_else(|| word.strip_suffix('S')).unwrap_or(word);
    needles.iter().any(|n| word.eq_ignore_ascii_case(n) || bare.eq_ignore_ascii_case(n))
}

fn words_of(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
}

fn glyph_kind(name: &str) -> Glyph {
    if words_of(name).any(|w| word_matches(w, LIGHT_WORDS)) {
        Glyph::Bulb
    } else if words_of(name).any(|w| word_matches(w, &["fan"])) {
        Glyph::Fan
    } else {
        Glyph::Power
    }
}

fn glyph_for(button: &Button) -> Glyph {
    match button.icon {
        ICON_LIGHT_BULB => Glyph::Bulb,
        ICON_CEILING_LIGHT => Glyph::CeilingLight,
        ICON_FAN => Glyph::Fan,
        _ => glyph_kind(button.label()),
    }
}

fn write_label<'a>(m: &'a Model, i: usize, buf: &'a mut [u8; NAME_MAX + 2]) -> &'a str {
    let label = match m.buttons.get(i) { Some(b) => b.label(), None => return "Control" };
    // a command in flight shows as "Busy" under the title (the watch font has no ellipsis)
    let prefix: &[u8] = if m.error.is_some() {
        b"! "
    } else {
        b""
    };
    let copy = prefix.len().min(buf.len());
    buf[..copy].copy_from_slice(&prefix[..copy]);
    let n = (prefix.len() + label.len()).min(buf.len());
    buf[prefix.len().min(n)..n].copy_from_slice(&label.as_bytes()[..n - prefix.len().min(n)]);
    core::str::from_utf8(&buf[..n]).unwrap_or(label)
}

fn glyph_piece(
    b: &mut Batch,
    parent: Obj,
    w: i32,
    h: i32,
    x: i16,
    y: i16,
    radius: i32,
    color: i32,
) -> Result<Obj, LvError> {
    let piece = b.create(Class::Obj, parent)?;
    b.size(piece, w, h)?;
    b.align(piece, Align::Center, x, y)?;
    b.style(piece, Prop::Radius, 0, radius)?;
    b.style(piece, Prop::BgColor, 0, color)?;
    b.style(piece, Prop::BgOpa, 0, 255)?;
    b.style(piece, Prop::BorderWidth, 0, 0)?;
    b.flags(piece, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(piece)
}

fn glyph_arc(b: &mut Batch, parent: Obj, side: i32, start: u16, end: u16, rotation: u16, width: i32, color: i32) -> Result<Obj, LvError> {
    let arc = b.create(Class::Arc, parent)?;
    b.size(arc, side, side)?;
    b.align(arc, Align::Center, 0, 0)?;
    b.angles(arc, start, end, rotation)?;
    b.value(arc, 0, false)?;
    b.style(arc, Prop::ArcWidth, 0, width)?;
    b.style(arc, Prop::ArcRounded, 0, 1)?;
    b.style(arc, Prop::ArcColor, 0, color)?;
    b.style(arc, Prop::ArcOpa, 0, 255)?;
    b.style(arc, Prop::ArcOpa, stock::INDICATOR, 0)?;
    b.style(arc, Prop::BgOpa, stock::KNOB, 0)?;
    b.flags(arc, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(arc)
}

/// `fg` draws, `cut` is the circle's own colour (the holes in the bulb and the lamp).
fn draw_glyph(b: &mut Batch, slot: Obj, kind: Glyph, fg: i32, cut: i32) -> Result<(), LvError> {
    match kind {
        Glyph::Bulb => {
            glyph_piece(b, slot, 34, 34, 0, -6, stock::CIRCLE, fg)?;
            glyph_piece(b, slot, 22, 22, 0, -6, stock::CIRCLE, cut)?;
            glyph_piece(b, slot, 18, 6, 0, 14, 3, fg)?;
            glyph_piece(b, slot, 12, 4, 0, 21, 2, fg)?;
        }
        Glyph::CeilingLight => {
            glyph_piece(b, slot, 4, 10, 0, -17, 2, fg)?;
            glyph_piece(b, slot, 36, 16, 0, -4, 10, fg)?;
            glyph_piece(b, slot, 26, 8, 0, -4, 6, cut)?;
            glyph_piece(b, slot, 16, 4, 0, 14, 2, fg)?;
        }
        Glyph::Fan => {
            glyph_piece(b, slot, 14, 14, 0, 0, stock::CIRCLE, fg)?;
            for rotation in [0, 120, 240] {
                glyph_arc(b, slot, 44, 15, 80, rotation, 10, fg)?;
            }
        }
        Glyph::Power => {
            // a ring open at the top, and the bar through the gap
            glyph_arc(b, slot, 38, 300, 240, 0, 5, fg)?;
            glyph_piece(b, slot, 5, 20, 0, -11, 2, fg)?;
        }
    }
    Ok(())
}

/// The icon circle for a row: filled with the accent while `lit`.
fn draw_icon(b: &mut Batch, row: Obj, kind: Glyph, lit: bool, available: bool, accent: i32, y: i16) -> Result<Obj, LvError> {
    let fill = if lit && available { accent } else { stock::LETTER_BG };
    let slot = b.create(Class::Obj, row)?;
    b.size(slot, ICON_SLOT, ICON_SLOT)?;
    b.align(slot, Align::LeftMid, ICON_X, y)?;
    b.style(slot, Prop::Radius, 0, stock::CIRCLE)?;
    b.style(slot, Prop::BgColor, 0, fill)?;
    b.style(slot, Prop::BgOpa, 0, 255)?;
    b.style(slot, Prop::BorderWidth, 0, 0)?;
    b.flags(slot, &[], &[Flag::Clickable, Flag::Scrollable])?;
    draw_glyph(b, slot, kind, if available { stock::WHITE } else { stock::GREY }, fill)?;
    Ok(slot)
}

/// What the icon looks like and where it sits, to redraw it only when that changes.
fn icon_key(button: &Button) -> u8 {
    glyph_for(button) as u8 | (button.on as u8) << 4 | (button.available as u8) << 5 | (slider_shown(button) as u8) << 6
}

/// A dimmer that is there gets the brightness slider in its card.
fn slider_shown(button: &Button) -> bool {
    button.is_dimmer() && button.available
}

fn top_y(button: &Button) -> i16 {
    if slider_shown(button) { DIM_TOP } else { 0 }
}

impl Screen {
    fn empty(mode: Mode, view: View, page: Obj, accent: i32) -> Self {
        Self {
            mode,
            view,
            page,
            accent,
            phone_detail: ROOT,
            headers: [ROOT; MAX_BUTTONS],
            names: [ROOT; MAX_BUTTONS],
            pills: [ROOT; MAX_BUTTONS],
            knobs: [ROOT; MAX_BUTTONS],
            details: [ROOT; MAX_BUTTONS],
            inactive: [ROOT; MAX_BUTTONS],
            icons: [ROOT; MAX_BUTTONS],
            icon_kinds: [0; MAX_BUTTONS],
            bars: [ROOT; MAX_BUTTONS],
            drag: None,
            rows: [ROOT; MAX_BUTTONS],
            slider: ROOT,
            slider_preview: None,
            slider_slot: 0xFF,
        }
    }

    /// The control list, as the Apps row or the page next to the face: the stock title, the phone's status under
    /// it, then a card per control under its area's header.
    pub(crate) fn build(
        b: &mut Batch,
        m: &Model,
        mode: Mode,
        accent: i32,
        flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<Self, LvError> {
        stock::theme(b)?;
        let (page, _bar) = stock::page(b)?;
        let mut s = Self::empty(mode, View::List, page, accent);
        b.style(page, Prop::PadRow, 0, ROW_GAP)?;
        // centred: the same margin both sides, as the stock focus page sets it
        b.style(page, Prop::PadLeft, 0, (stock::SCREEN - stock::ROW_W) / 2)?;
        b.style(page, Prop::PadRight, 0, (stock::SCREEN - stock::ROW_W) / 2)?;
        let title = stock::title(b, page, "Home Assistant")?;
        b.style(title, Prop::TextColor, 0, accent)?;
        s.phone_detail = b.create(Class::Label, page)?;
        b.size(s.phone_detail, stock::ROW_W, CONTENT)?;
        b.style(s.phone_detail, Prop::TextAlign, 0, 2)?;
        b.style(s.phone_detail, Prop::TextColor, 0, stock::GREY)?;
        b.text(s.phone_detail, Self::phone_status(m))?;

        for i in 0..MAX_BUTTONS {
            Self::room(b, flush, ROW_BYTES)?;
            let header = b.create(Class::Label, page)?;
            let text = header_for(m, i, mode);
            b.size(header, stock::ROW_W, CONTENT)?;
            b.style(header, Prop::TextAlign, 0, 1)?;
            b.style(header, Prop::PadLeft, 0, 28)?;
            b.style(header, Prop::PadTop, 0, 12)?;
            b.style(header, Prop::TextColor, 0, stock::GREY)?;
            b.text(header, text)?;
            if text.is_empty() { b.flags(header, &[Flag::Hidden], &[])?; }
            s.headers[i] = header;

            let row = Self::row_base(b, page)?;
            s.rows[i] = row;
            if !visible(m, i, mode) { b.flags(row, &[Flag::Hidden], &[])?; }
            let button = &m.buttons[i];
            s.icons[i] = draw_icon(b, row, glyph_for(button), button.on, button.available, accent, top_y(button))?;
            s.icon_kinds[i] = icon_key(button);
            let name_label = b.create(Class::Label, row)?;
            b.size(name_label, NAME_W, CONTENT)?;
            b.long_mode(name_label, LongMode::Dot)?;
            b.text(name_label, if button.enabled { button.label() } else { "Not configured" })?;
            s.names[i] = name_label;

            let pill = b.create(Class::Obj, row)?;
            b.size(pill, SWITCH_W, SWITCH_H)?;
            b.align(pill, Align::RightMid, -stock::PAD_R as i16, 0)?;
            b.style(pill, Prop::Radius, 0, stock::CIRCLE)?;
            b.style(pill, Prop::BorderWidth, 0, 0)?;
            b.style(pill, Prop::BgColor, 0, stock::LETTER_BG)?;
            b.style(pill, Prop::BgOpa, 0, 255)?;
            b.flags(pill, &[], &[Flag::Clickable, Flag::Scrollable])?;
            let knob = b.create(Class::Obj, pill)?;
            b.size(knob, KNOB, KNOB)?;
            b.style(knob, Prop::Radius, 0, stock::CIRCLE)?;
            b.style(knob, Prop::BgColor, 0, stock::WHITE)?;
            b.style(knob, Prop::BgOpa, 0, 255)?;
            b.style(knob, Prop::BorderWidth, 0, 0)?;
            b.flags(knob, &[], &[Flag::Clickable, Flag::Scrollable])?;
            b.align(knob, Align::LeftMid, 4, 0)?;
            s.pills[i] = pill;
            s.knobs[i] = knob;

            // A dimmer's row shows its brightness; a switch row shows the pill.
            let pct = b.create(Class::Label, row)?;
            b.size(pct, PCT_W, CONTENT)?;
            b.style(pct, Prop::TextAlign, 0, 2)?;
            b.style(pct, Prop::TextColor, 0, stock::GREY)?;
            s.details[i] = pct;
            let inactive = b.create(Class::Label, row)?;
            b.text(inactive, "Inactive")?;
            b.size(inactive, 120, CONTENT)?;
            b.style(inactive, Prop::TextColor, 0, stock::GREY)?;
            b.style(inactive, Prop::TextAlign, 0, 2)?;
            s.inactive[i] = inactive;
            let bar = b.create(Class::Slider, row)?;
            b.size(bar, BAR_W, BAR_H)?;
            b.range(bar, 0, 100)?;
            b.value(bar, button.value.min(100) as i32, false)?;
            stock::slider(b, bar)?;
            b.style(bar, Prop::BgColor, stock::INDICATOR, accent)?;
            b.events(bar, &[Ev::Pressed, Ev::ValueChanged, Ev::Released])?;
            s.bars[i] = bar;
            Self::row_state_layout(b, row, name_label, pill, pct, inactive, bar, button)?;
        }
        Ok(s)
    }

    /// A device's brightness page: the stock-looking thick vertical slider, a big percent
    /// number, and the crown (the page is non-scrollable, so knob() routes CROWN to us).
    pub(crate) fn build_slider(
        b: &mut Batch,
        m: &Model,
        mode: Mode,
        accent: i32,
        flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
        slot: usize,
    ) -> Result<Self, LvError> {
        if slot >= MAX_BUTTONS || !m.buttons[slot].is_dimmer() { return Err(LvError::Code(-22)); }
        stock::theme(b)?;
        Self::room(b, flush, ROW_BYTES)?;
        let page = b.create(Class::Obj, ROOT)?;
        b.size(page, stock::SCREEN, stock::SCREEN)?;
        for p in [
            Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight,
            Prop::BorderWidth, Prop::Radius, Prop::BgOpa,
        ] {
            b.style(page, p, 0, 0)?;
        }
        b.flags(page, &[], &[Flag::Scrollable])?;
        b.knob(page)?;

        let mut s = Self::empty(mode, View::Slider, page, accent);
        s.slider_slot = slot as u8;
        s.slider = b.create(Class::Slider, page)?;
        b.size(s.slider, TRACK_W, TRACK_H)?;
        b.align(s.slider, Align::Center, 0, 0)?;
        b.range(s.slider, 0, 100)?;
        b.value(s.slider, m.buttons[slot].value.min(100) as i32, false)?;
        // Use LVGL's own clipped indicator so the fill follows the capsule exactly at every value.
        b.style(s.slider, Prop::BgColor, 0, stock::LETTER_BG)?;
        b.style(s.slider, Prop::BgOpa, 0, 255)?;
        b.style(s.slider, Prop::Radius, 0, stock::CIRCLE)?;
        b.style(s.slider, Prop::BgColor, stock::INDICATOR, accent)?;
        b.style(s.slider, Prop::BgOpa, stock::INDICATOR, 255)?;
        b.style(s.slider, Prop::Radius, stock::INDICATOR, stock::CIRCLE)?;
        b.style(s.slider, Prop::BgOpa, stock::KNOB, 0)?;
        b.style(s.slider, Prop::BorderWidth, stock::KNOB, 0)?;
        b.events(s.slider, &[Ev::ValueChanged, Ev::Released])?;

        // Plus (top) and minus (bottom), both inset within the capsule ends.
        Self::plus_minus(b, s.slider, 0, -((TRACK_H / 2 - 48) as i16), true, stock::GREY)?;
        Self::plus_minus(b, s.slider, 0, (TRACK_H / 2 - 48) as i16, false, stock::BLACK)?;
        Ok(s)
    }

    /// Plus/Minus icon: a circle (26x26) with a plus (vertical+horizontal) or minus (horizontal only) cross.
    /// Plus (is_plus=true): grey on dark track. Minus (is_plus=false): black on white fill.
    fn plus_minus(
        b: &mut Batch,
        parent: Obj,
        x: i16,
        y: i16,
        is_plus: bool,
        colour: i32,
    ) -> Result<(), LvError> {
        // Circle background
        glyph_piece(b, parent, 26, 26, x, y, stock::CIRCLE, colour)?;
        // Horizontal bar (both plus and minus)
        let mark = if colour == stock::GREY { stock::BLACK } else { stock::WHITE };
        glyph_piece(b, parent, 18, 4, x, y, 2, mark)?;
        // Vertical bar (plus only)
        if is_plus {
            glyph_piece(b, parent, 4, 18, x, y, 2, mark)?;
        }
        Ok(())
    }

    /// Deletes the current screen (its page, with every object and its scroll bar), like
    /// ui-gallery's screen switch; the next build starts from a clean handle table.
    pub(crate) fn leave(&mut self, b: &mut Batch) -> Result<(), LvError> {
        if self.page != ROOT { b.del(self.page)?; }
        Ok(())
    }

    /// A stock card: tap toggles, long press opens a dimmer's slider page.
    fn row_base(b: &mut Batch, parent: Obj) -> Result<Obj, LvError> {
        let row = stock::card(b, parent, ROW_H)?;
        for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight] {
            b.style(row, p, 0, 0)?;
        }
        b.style(row, Prop::BgColor, stock::PRESSED, stock::ROW_PRESSED)?;
        b.events(row, &[Ev::Pressed, Ev::Clicked, Ev::LongPressed])?;
        Ok(row)
    }

    /// The card's height and what shows for the row's kind and availability: a dimmer's card is taller, with
    /// its top line raised and the slider under it.
    fn row_state_layout(
        b: &mut Batch,
        row: Obj,
        name: Obj,
        pill: Obj,
        pct: Obj,
        inactive: Obj,
        bar: Obj,
        button: &Button,
    ) -> Result<(), LvError> {
        let (dimmer, available) = (button.is_dimmer(), button.available);
        let y = top_y(button);
        b.size(row, stock::ROW_W, if slider_shown(button) { DIM_H } else { ROW_H })?;
        b.align(name, Align::LeftMid, NAME_X, y)?;
        b.align(pct, Align::RightMid, -stock::PAD_R as i16, y)?;
        b.align(inactive, Align::RightMid, -stock::PAD_R as i16, y)?;
        b.align(bar, Align::BottomMid, 0, -26)?;
        if slider_shown(button) { b.flags(bar, &[], &[Flag::Hidden])?; } else { b.flags(bar, &[Flag::Hidden], &[])?; }
        b.style(name, Prop::TextColor, 0, if available { stock::WHITE } else { stock::GREY })?;
        if !available {
            b.flags(pct, &[Flag::Hidden], &[])?;
            b.flags(inactive, &[], &[Flag::Hidden])?;
            b.flags(pill, &[Flag::Hidden], &[])?;
        } else if dimmer {
            b.flags(pill, &[Flag::Hidden], &[])?;
            b.flags(inactive, &[Flag::Hidden], &[])?;
            b.flags(pct, &[], &[Flag::Hidden])?;
        } else {
            b.flags(pct, &[Flag::Hidden], &[])?;
            b.flags(inactive, &[Flag::Hidden], &[])?;
            b.flags(pill, &[], &[Flag::Hidden])?;
        }
        Ok(())
    }

    fn room(
        b: &mut Batch,
        flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
        need: usize,
    ) -> Result<(), LvError> {
        if b.bytes().len() + need > BUF { flush(b)?; }
        Ok(())
    }

    fn phone_status(m: &Model) -> &'static str {
        if let Some(note) = m.note {
            note
        } else if !m.connected {
            "Offline"
        } else if m.error == Some(2) {
            "Timeout"
        } else if m.error.is_some() {
            "Failed"
        } else if m.pending.is_some() {
            "Busy"
        } else {
            "Online"
        }
    }

    pub(crate) fn row_slot(&self, handle: u16) -> Option<usize> {
        if self.view != View::List { return None; }
        self.rows.iter().position(|r| r.0 == handle && handle != ROOT.0)
    }

    /// True when [handle] is the slider page's slider.
    pub(crate) fn is_slider(&self, handle: u16) -> bool {
        self.view == View::Slider && self.slider.0 == handle
    }

    /// Whether card [slot] shows a brightness slider now.
    pub(crate) fn has_bar(&self, m: &Model, slot: usize) -> bool {
        m.buttons.get(slot).is_some_and(slider_shown)
    }

    /// The card whose brightness slider is [handle].
    pub(crate) fn bar_slot(&self, handle: u16) -> Option<usize> {
        if self.view != View::List { return None; }
        self.bars.iter().position(|r| r.0 == handle && handle != ROOT.0)
    }

    /// A finger moved a card's slider: shown at once, sent on release.
    pub(crate) fn drag_bar(&mut self, slot: usize, value: u8) {
        self.drag = Some((slot, value.min(100)));
    }

    /// The finger lifted: the value to send, once.
    pub(crate) fn release_bar(&mut self, slot: usize) -> Option<u8> {
        self.drag.take().filter(|&(s, _)| s == slot).map(|(_, v)| v)
    }

    /// The slider page's value while the finger or the crown is moving it.
    pub(crate) fn slider_value(&self) -> Option<u8> {
        self.slider_preview
    }

    pub(crate) fn preview_slider(&mut self, value: u8) {
        self.slider_preview = Some(value.min(100));
    }

    pub(crate) fn finish_slider(&mut self) -> Option<u8> {
        self.slider_preview.take()
    }

    pub(crate) fn update(
        &mut self,
        b: &mut Batch,
        m: &Model,
        flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<(), LvError> {
        match self.view {
            View::Slider => {
                let i = self.slider_slot as usize;
                if i >= MAX_BUTTONS { return Ok(()); }
                let value = self.slider_preview.unwrap_or(m.buttons[i].value).min(100);
                b.value(self.slider, value as i32, false)?;
                Ok(())
            }
            View::List => {
                b.text(self.phone_detail, Self::phone_status(m))?;
                for i in 0..MAX_BUTTONS {
                    Self::room(b, flush, UPDATE_BYTES)?;
                    let text = header_for(m, i, self.mode);
                    b.text(self.headers[i], text)?;
                    if text.is_empty() { b.flags(self.headers[i], &[Flag::Hidden], &[])?; }
                    else { b.flags(self.headers[i], &[], &[Flag::Hidden])?; }
                    let button = &m.buttons[i];
                    if visible(m, i, self.mode) { b.flags(self.rows[i], &[], &[Flag::Hidden])?; }
                    else { b.flags(self.rows[i], &[Flag::Hidden], &[])?; }
                    let key = icon_key(button);
                    if key != self.icon_kinds[i] {
                        Self::room(b, flush, ROW_BYTES / 2)?;
                        b.del(self.icons[i])?;
                        self.icons[i] = draw_icon(b, self.rows[i], glyph_for(button), button.on, button.available, self.accent, top_y(button))?;
                        self.icon_kinds[i] = key;
                    }
                    let mut buf = [0u8; NAME_MAX + 2];
                    b.text(self.names[i], write_label(m, i, &mut buf))?;
                    let dimmer = button.is_dimmer();
                    if dimmer && button.available {
                        let mut pbuf = [0u8; 5];
                        // while a finger is on the slider, its value; else the light's
                        let dragged = self.drag.filter(|&(slot, _)| slot == i).map(|(_, v)| v);
                        let value = dragged.unwrap_or(if button.on { button.value } else { 0 });
                        let lit = value > 0;
                        b.text(self.details[i], if lit { pct_text(value, &mut pbuf) } else { "Off" })?;
                        b.style(self.details[i], Prop::TextColor, 0, if lit { stock::WHITE } else { stock::GREY })?;
                        if dragged.is_none() { b.value(self.bars[i], value as i32, false)?; }
                    }
                    if !dimmer && button.available {
                        b.style(self.pills[i], Prop::BgColor, 0, if button.on { self.accent } else { stock::LETTER_BG })?;
                        b.align(
                            self.knobs[i],
                            if button.on { Align::RightMid } else { Align::LeftMid },
                            if button.on { -4 } else { 4 },
                            0,
                        )?;
                    }
                    Self::row_state_layout(
                        b,
                        self.rows[i],
                        self.names[i],
                        self.pills[i],
                        self.details[i],
                        self.inactive[i],
                        self.bars[i],
                        button,
                    )?;
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{Effect, KIND_DIMMER, NO_FAVORITE};
    use wp2_core::lvcmd::{self, Table};

    const FONTS: u8 = 1 << stock::FONT;

    fn open_fonts(b: &mut Batch) {
        stock::font(b).unwrap();
    }

    fn validate_and_apply(b: &mut Batch, table: &mut Table) -> Result<(), LvError> {
        assert_eq!(lvcmd::validate(b.bytes(), table, FONTS), Ok(()));
        for record in lvcmd::records(b.bytes()) {
            lvcmd::apply(table, &record.unwrap());
        }
        b.clear();
        Ok(())
    }

    fn menu_model() -> Model {
        let mut m = Model::new();
        let mut v = vec![b'H', b'1', b'V', 5];
        for (name, kind, en) in [("Strip", KIND_DIMMER, 1u8), ("Porch", 0, 1), ("Bed", KIND_DIMMER, 1), ("TV", 0, 1), ("Heater", 0, 0)] {
            v.extend([en, kind, name.len() as u8]);
            v.extend_from_slice(name.as_bytes());
        }
        assert_eq!(m.apply(&v), Effect::Linked);
        let mut u = vec![b'H', b'1', b'U', 3];
        for (name, kind, en) in [("Lamp", KIND_DIMMER, 1u8), ("Fan", 0, 1), ("Desk", 0, 1)] {
            u.extend([en, kind, name.len() as u8]);
            u.extend_from_slice(name.as_bytes());
        }
        u.extend([0, 5, 7, 9, 0xFF]);
        assert_eq!(m.apply(&u), Effect::Configured);
        m
    }

    #[test]
    fn menu_build_updates_and_lifecycle_validate() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
        open_fonts(&mut b);
        assert_eq!(lvcmd::validate(b.bytes(), &Table::new(), FONTS), Ok(()));
        b.clear();

        let mut model = menu_model();
        let mut table = Table::new();
        let mut screen = Screen::build(&mut b, &model, Mode::Menu, stock::ACCENT, &mut |batch| {
            validate_and_apply(batch, &mut table)
        })
        .unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();

        assert!(table.has(wp2_core::lvcmd::Class::ScrollBar));
        for i in 0..MAX_BUTTONS {
            assert_eq!(table.class(screen.rows[i].0), Some(wp2_core::lvcmd::Class::Obj));
            assert_eq!(table.class(screen.details[i].0), Some(wp2_core::lvcmd::Class::Label));
            assert_eq!(table.class(screen.pills[i].0), Some(wp2_core::lvcmd::Class::Obj));
            assert_eq!(table.class(screen.inactive[i].0), Some(wp2_core::lvcmd::Class::Label));
        }
        // state, failure, disconnect and the inactive state all redraw cleanly
        assert_eq!(model.apply(b"H1S\x00\x01\x19\x00\x01"), Effect::Changed);
        screen.update(&mut b, &model, &mut |batch| validate_and_apply(batch, &mut table)).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        model.apply(b"H1S\x02\x00\x00\x01\x01");
        screen.update(&mut b, &model, &mut |batch| validate_and_apply(batch, &mut table)).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        model.mark_disconnected();
        screen.update(&mut b, &model, &mut |batch| validate_and_apply(batch, &mut table)).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        model.apply(b"H1S\x00\x00\x00\x00\x00");
        screen.update(&mut b, &model, &mut |batch| validate_and_apply(batch, &mut table)).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        // a rename swaps the glyph, and on/off recolours the icon circle
        model.apply(b"H1C\x01\x01\x04Desk");
        screen.update(&mut b, &model, &mut |batch| validate_and_apply(batch, &mut table)).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();

        // switch to a dimmer's slider page and back: delete + rebuild, ui-gallery style
        screen.leave(&mut b).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        let mut slider = Screen::build_slider(&mut b, &model, Mode::Menu, stock::ACCENT, &mut |batch| {
            validate_and_apply(batch, &mut table)
        }, 0)
        .unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        assert!(slider.is_slider(slider.slider.0));
        model.buttons[0].value = 65;
        slider.update(&mut b, &model, &mut |batch| validate_and_apply(batch, &mut table)).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        slider.leave(&mut b).unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        let back = Screen::build(&mut b, &model, Mode::Menu, stock::ACCENT, &mut |batch| {
            validate_and_apply(batch, &mut table)
        })
        .unwrap();
        validate_and_apply(&mut b, &mut table).unwrap();
        assert_eq!(back.view, View::List);
    }

    #[test]
    fn page_shows_only_favorites_and_headers_follow_visible_rows() {
        let mut m = menu_model();
        m.apply(b"H1J\x05\x04East\x04East\x04West\x00\x00");
        m.apply(b"H1K\x05\x04East\x00\x04West\x00\x00");
        assert!(visible(&m, 0, Mode::Page));
        assert!(!visible(&m, 1, Mode::Page));
        assert!(!visible(&m, 3, Mode::Page));
        assert!(visible(&m, 5, Mode::Page));
        assert!(visible(&m, 7, Mode::Page));
        assert_eq!(header_for(&m, 0, Mode::Page), "East");
        assert_eq!(header_for(&m, 7, Mode::Page), "West");
        assert!(visible(&m, 1, Mode::Menu));
        assert_eq!(header_for(&m, 1, Mode::Menu), "");
        assert_eq!(header_for(&m, 5, Mode::Menu), "East");
        assert_eq!(header_for(&m, 7, Mode::Menu), "West");
    }

    #[test]
    fn rows_map_back_to_slots_and_pct_formats() {
        let m = menu_model();
        let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
        let mut flush = |batch: &mut Batch| {
            batch.clear();
            Ok(())
        };
        let s = Screen::build(&mut b, &m, Mode::Menu, stock::ACCENT, &mut flush).unwrap();
        assert_eq!(s.row_slot(s.rows[3].0), Some(3));
        assert_eq!(s.row_slot(ROOT.0), None);
        assert!(!s.is_slider(s.rows[3].0));
        let mut buf = [0u8; 5];
        assert_eq!(pct_text(0, &mut buf), "0%");
        assert_eq!(pct_text(7, &mut buf), "7%");
        assert_eq!(pct_text(65, &mut buf), "65%");
        assert_eq!(pct_text(100, &mut buf), "100%");
        let _ = m.primary();
        assert_eq!(m.favorites.iter().filter(|&&f| f != NO_FAVORITE).count(), 4);
    }

    #[test]
    fn section_headers_show_only_at_group_starts() {
        let mut m = Model::new();
        m.apply(b"H1C\x03\x01\x02A1\x01\x02A2\x01\x02B1");
        m.apply(b"H1G\x05\x04East\x04East\x04West\x00\x00\xFF");
        assert_eq!(header_for(&m, 0, Mode::Menu), "East");
        assert_eq!(header_for(&m, 1, Mode::Menu), "");
        assert_eq!(header_for(&m, 2, Mode::Menu), "West");
    }

    #[test]
    fn control_names_pick_their_icon() {
        assert!(word_matches("LIGHTS", LIGHT_WORDS));
        assert!(word_matches("Lamps", LIGHT_WORDS));
        assert_eq!(glyph_kind("Living Room Light"), Glyph::Bulb);
        assert_eq!(glyph_kind("Fan with Light"), Glyph::Bulb);
        assert_eq!(glyph_kind("Ceiling Fan"), Glyph::Fan);
        assert_eq!(glyph_kind("Main Switch"), Glyph::Power);
        assert_eq!(glyph_kind("Hallway"), Glyph::Power);
    }
}
