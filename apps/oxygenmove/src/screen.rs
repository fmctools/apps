//! LVGL screens for oxygenmove (`MainView` + `SettingsView`).

use crate::bitmaps::{PC_OFF, PC_ON, STATUS_ERR, STATUS_OK, STATUS_PAUSE};
use crate::model::{OxygenModel, MAX_SENSITIVITY, MIN_SENSITIVITY};
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock::{self, BLACK, CIRCLE, PRESSED, SCREEN, WHITE};

pub const F24: u8 = 1;
pub const F18: u8 = 2;
pub const CLICKED: i16 = 7;
pub const VALUE_CHANGED: i16 = 28;

const GROUP: usize = 780;

/// Exact blue sampled from Group 67.png (`RGB(66, 145, 246)`).
pub const ICON_BLUE: i32 = 0x449E;
const SURFACE: i32 = 0x18E3;
const SURFACE_PRESSED: i32 = 0x2966;
const ACCENT_GREEN: i32 = 0x2E6E;
const AMBER: i32 = 0xFD20;
const MUTED: i32 = 0x8C92;

pub type Flush<'a> = dyn FnMut(&mut Batch) -> Result<(), LvError> + 'a;

fn room(b: &mut Batch, flush: &mut Flush) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF { flush(b) } else { Ok(()) }
}

fn styles(b: &mut Batch, obj: Obj, list: &[(Prop, i32)]) -> Result<(), LvError> {
    for &(p, v) in list {
        b.style(obj, p, 0, v)?;
    }
    Ok(())
}

fn no_interact(b: &mut Batch, obj: Obj) -> Result<(), LvError> {
    b.flags(obj, &[], &[Flag::Clickable, Flag::Scrollable])
}

fn clickable(b: &mut Batch, obj: Obj) -> Result<(), LvError> {
    b.flags(obj, &[], &[Flag::Scrollable])?;
    b.events(obj, &[Ev::Clicked])
}

fn make_label(b: &mut Batch, parent: Obj, font: u8, color: i32, text: &str) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    styles(b, l, &[(Prop::TextFont, font as i32), (Prop::TextColor, color)])?;
    b.text(l, text)?;
    no_interact(b, l)?;
    Ok(l)
}

fn fixed_root(b: &mut Batch) -> Result<Obj, LvError> {
    let p = b.create(Class::Obj, ROOT)?;
    b.size(p, SCREEN, SCREEN)?;
    styles(b, p, &[(Prop::BgColor, BLACK), (Prop::BgOpa, 255), (Prop::BorderWidth, 0), (Prop::Radius, 0)])?;
    styles(b, p, &[(Prop::PadTop, 0), (Prop::PadBottom, 0), (Prop::PadLeft, 0), (Prop::PadRight, 0)])?;
    no_interact(b, p)?;
    Ok(p)
}

fn pill_btn(
    b: &mut Batch,
    parent: Obj,
    w: i32,
    h: i32,
    label: &str,
    bg: i32,
    pressed: i32,
    fg: i32,
    font: u8,
    radius: i32,
) -> Result<(Obj, Obj), LvError> {
    let btn = b.create(Class::Btn, parent)?;
    b.size(btn, w, h)?;
    styles(b, btn, &[(Prop::Radius, radius), (Prop::BgColor, bg), (Prop::BgOpa, 255), (Prop::BorderWidth, 0)])?;
    b.style(btn, Prop::BgColor, PRESSED, pressed)?;
    b.style(btn, Prop::BgOpa, PRESSED, 255)?;
    clickable(b, btn)?;
    let lbl = make_label(b, btn, font, fg, label)?;
    b.align(lbl, Align::Center, 0, 0)?;
    Ok((btn, lbl))
}

#[derive(Clone, Copy, Debug)]
pub struct MainView {
    pub root: Obj,
    pub status_img: Obj,
    pub pc_img: Obj,
    pub left_btn: Obj,
    pub middle_btn: Obj,
    pub right_btn: Obj,
    pub pause_btn: Obj,
    pub pause_lbl: Obj,
    pub settings_btn: Obj,
}

#[derive(Clone, Copy, Debug)]
pub struct SettingsView {
    pub root: Obj,
    pub sens_lbl: Obj,
    pub sens_slider: Obj,
    pub sens_minus: Obj,
    pub sens_plus: Obj,
    pub mid_btn: Obj,
    pub mid_lbl: Obj,
    pub hint_btn: Obj,
    pub hint_lbl: Obj,
    pub gest_btn: Obj,
    pub gest_lbl: Obj,
    pub swap_btn: Obj,
    pub swap_lbl: Obj,
    pub inv_x_btn: Obj,
    pub inv_x_lbl: Obj,
    pub inv_y_btn: Obj,
    pub inv_y_lbl: Obj,
    pub pause_toggle_btn: Obj,
    pub pause_toggle_lbl: Obj,
    pub back_btn: Obj,
}

pub fn init_fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24, StockFont::F24M)?;
    b.font(F18, StockFont::F18M)?;
    Ok(())
}

pub fn format_sens(val: u8, buf: &mut [u8; 24]) -> usize {
    let prefix = b"Sensitivity: ";
    buf[..prefix.len()].copy_from_slice(prefix);
    let mut pos = prefix.len();
    let v = val as usize;
    if v >= 100 {
        buf[pos] = b'1';
        buf[pos + 1] = b'0';
        buf[pos + 2] = b'0';
        pos += 3;
    } else if v >= 10 {
        buf[pos] = b'0' + (v / 10) as u8;
        buf[pos + 1] = b'0' + (v % 10) as u8;
        pos += 2;
    } else {
        buf[pos] = b'0' + v as u8;
        pos += 1;
    }
    pos
}

fn status_bitmap(model: &OxygenModel) -> &'static cmf_wp2_app::Bitmap {
    if !model.gyro_ok {
        &STATUS_ERR
    } else if model.paused {
        &STATUS_PAUSE
    } else {
        &STATUS_OK
    }
}

pub fn build_main_view(b: &mut Batch, flush: &mut Flush, model: &OxygenModel) -> Result<MainView, LvError> {
    room(b, flush)?;
    let root = fixed_root(b)?;

    let title = make_label(b, root, stock::FONT, ICON_BLUE, "oxygenmove")?;
    b.align(title, Align::TopMid, 0, 20)?;

    // Status icons row: [check/minus/X] [PC icon]
    let status_img = b.image(root)?;
    let sb = status_bitmap(model);
    b.set_image(status_img, sb.px, sb.w, sb.h)?;
    b.align(status_img, Align::TopMid, -18, 60)?;
    no_interact(b, status_img)?;

    let pc_img = b.image(root)?;
    let pb = if model.host_linked { &PC_ON } else { &PC_OFF };
    b.set_image(pc_img, pb.px, pb.w, pb.h)?;
    b.align(pc_img, Align::TopMid, 18, 60)?;
    no_interact(b, pc_img)?;

    // Mouse-style L | (M) | R buttons
    room(b, flush)?;
    let (left_btn, middle_btn, right_btn) = if model.show_middle {
        let (lb, _) = pill_btn(b, root, 136, 174, "L", SURFACE, ICON_BLUE, WHITE, stock::FONT, 48)?;
        b.align(lb, Align::Center, -112, -16)?;
        let (mb, _) = pill_btn(b, root, 58, 174, "M", SURFACE, ICON_BLUE, WHITE, stock::FONT, 28)?;
        b.align(mb, Align::Center, 0, -16)?;
        let (rb, _) = pill_btn(b, root, 136, 174, "R", SURFACE, ICON_BLUE, WHITE, stock::FONT, 48)?;
        b.align(rb, Align::Center, 112, -16)?;
        (lb, mb, rb)
    } else {
        let (lb, _) = pill_btn(b, root, 168, 174, "L", SURFACE, ICON_BLUE, WHITE, stock::FONT, 52)?;
        b.align(lb, Align::Center, -92, -16)?;
        let (rb, _) = pill_btn(b, root, 168, 174, "R", SURFACE, ICON_BLUE, WHITE, stock::FONT, 52)?;
        b.align(rb, Align::Center, 92, -16)?;
        (lb, ROOT, rb)
    };

    if model.show_crown_hint {
        let hint = make_label(b, root, F18, MUTED, "Turn your crown to scroll")?;
        b.align(hint, Align::Center, 0, 92)?;
    }

    room(b, flush)?;
    let (pause_btn, pause_lbl) = pill_btn(
        b,
        root,
        152,
        38,
        if model.paused { "resume" } else { "pause" },
        if model.paused { ACCENT_GREEN } else { AMBER },
        SURFACE_PRESSED,
        BLACK,
        F24,
        19,
    )?;
    b.align(pause_btn, Align::Center, 0, 128)?;
    if !model.show_pause {
        b.flags(pause_btn, &[Flag::Hidden], &[])?;
    }

    let settings_y = if model.show_pause { 172 } else { 154 };
    let (settings_btn, _) = pill_btn(
        b,
        root,
        164,
        42,
        "settings",
        SURFACE,
        ICON_BLUE,
        WHITE,
        F24,
        21,
    )?;
    b.align(settings_btn, Align::Center, 0, settings_y)?;

    Ok(MainView {
        root,
        status_img,
        pc_img,
        left_btn,
        middle_btn,
        right_btn,
        pause_btn,
        pause_lbl,
        settings_btn,
    })
}

pub fn refresh_main_status(b: &mut Batch, mv: &MainView, model: &OxygenModel) -> Result<(), LvError> {
    let sb = status_bitmap(model);
    b.set_image(mv.status_img, sb.px, sb.w, sb.h)?;
    let pb = if model.host_linked { &PC_ON } else { &PC_OFF };
    b.set_image(mv.pc_img, pb.px, pb.w, pb.h)?;
    b.text(mv.pause_lbl, if model.paused { "resume" } else { "pause" })?;
    b.style(mv.pause_btn, Prop::BgColor, 0, if model.paused { ACCENT_GREEN } else { AMBER })
}

fn toggle_row(
    b: &mut Batch,
    flush: &mut Flush,
    parent: Obj,
    label: &str,
    on: bool,
) -> Result<(Obj, Obj), LvError> {
    room(b, flush)?;
    let card = stock::card(b, parent, 66)?;
    b.size(card, 372, 66)?;
    let title = make_label(b, card, F24, WHITE, label)?;
    b.align(title, Align::LeftMid, 18, 0)?;
    let (btn, lbl) = pill_btn(
        b,
        card,
        88,
        38,
        if on { "ON" } else { "OFF" },
        if on { ICON_BLUE } else { SURFACE_PRESSED },
        SURFACE,
        WHITE,
        F24,
        19,
    )?;
    b.align(btn, Align::RightMid, -14, 0)?;
    Ok((btn, lbl))
}

pub fn set_toggle_style(b: &mut Batch, btn: Obj, lbl: Obj, on: bool) -> Result<(), LvError> {
    b.text(lbl, if on { "ON" } else { "OFF" })?;
    b.style(btn, Prop::BgColor, 0, if on { ICON_BLUE } else { SURFACE_PRESSED })
}

pub fn build_settings_view(b: &mut Batch, flush: &mut Flush, model: &OxygenModel) -> Result<SettingsView, LvError> {
    room(b, flush)?;
    let root = fixed_root(b)?;

    let title = make_label(b, root, stock::FONT, ICON_BLUE, "settings")?;
    b.align(title, Align::TopMid, 0, 24)?;

    let list = b.create(Class::Obj, root)?;
    b.size(list, 392, 268)?;
    b.align(list, Align::Center, 0, -4)?;
    styles(
        b,
        list,
        &[
            (Prop::BgColor, BLACK),
            (Prop::BgOpa, 255),
            (Prop::BorderWidth, 0),
            (Prop::Radius, 0),
            (Prop::PadTop, 4),
            (Prop::PadBottom, 4),
            (Prop::PadLeft, 10),
            (Prop::PadRight, 10),
            (Prop::PadRow, 10),
        ],
    )?;
    b.flags(list, &[Flag::Scrollable], &[Flag::Clickable])?;
    b.flex(list, Flow::Column, FlexAlign::Start, FlexAlign::Start, FlexAlign::Start)?;

    room(b, flush)?;
    let sens_card = stock::card(b, list, 114)?;
    b.size(sens_card, 372, 114)?;

    let mut sbuf = [0u8; 24];
    let slen = format_sens(model.sensitivity, &mut sbuf);
    let sens_lbl = make_label(
        b,
        sens_card,
        F24,
        WHITE,
        core::str::from_utf8(&sbuf[..slen]).unwrap_or("Sensitivity"),
    )?;
    b.align(sens_lbl, Align::TopMid, 0, 12)?;

    let (sens_minus, _) = pill_btn(b, sens_card, 44, 40, "-", SURFACE_PRESSED, ICON_BLUE, WHITE, F24, 20)?;
    b.align(sens_minus, Align::BottomLeft, 14, -14)?;

    let sens_slider = b.create(Class::Slider, sens_card)?;
    b.size(sens_slider, 224, 28)?;
    b.align(sens_slider, Align::BottomMid, 0, -20)?;
    stock::slider(b, sens_slider)?;
    b.style(sens_slider, Prop::BgColor, 0x02_0000, ICON_BLUE)?;
    b.style(sens_slider, Prop::Radius, 0x02_0000, CIRCLE)?;
    b.range(sens_slider, MIN_SENSITIVITY as i32, MAX_SENSITIVITY as i32)?;
    b.value(sens_slider, model.sensitivity as i32, false)?;
    b.events(sens_slider, &[Ev::ValueChanged])?;

    let (sens_plus, _) = pill_btn(b, sens_card, 44, 40, "+", SURFACE_PRESSED, ICON_BLUE, WHITE, F24, 20)?;
    b.align(sens_plus, Align::BottomRight, -14, -14)?;

    let (mid_btn, mid_lbl) = toggle_row(b, flush, list, "Middle Btn", model.show_middle)?;
    let (hint_btn, hint_lbl) = toggle_row(b, flush, list, "Crown Hint", model.show_crown_hint)?;
    let (gest_btn, gest_lbl) = toggle_row(b, flush, list, "Gestures", model.gestures)?;
    let (swap_btn, swap_lbl) = toggle_row(b, flush, list, "Swap X/Y", model.swap_xy)?;
    let (inv_x_btn, inv_x_lbl) = toggle_row(b, flush, list, "Invert X", model.invert_x)?;
    let (inv_y_btn, inv_y_lbl) = toggle_row(b, flush, list, "Invert Y", model.invert_y)?;
    let (pause_toggle_btn, pause_toggle_lbl) = toggle_row(b, flush, list, "Pause Btn", model.show_pause)?;

    room(b, flush)?;
    let (back_btn, _) = pill_btn(b, root, 156, 44, "done", ICON_BLUE, SURFACE_PRESSED, WHITE, F24, 22)?;
    b.align(back_btn, Align::Center, 0, 158)?;

    Ok(SettingsView {
        root,
        sens_lbl,
        sens_slider,
        sens_minus,
        sens_plus,
        mid_btn,
        mid_lbl,
        hint_btn,
        hint_lbl,
        gest_btn,
        gest_lbl,
        swap_btn,
        swap_lbl,
        inv_x_btn,
        inv_x_lbl,
        inv_y_btn,
        inv_y_lbl,
        pause_toggle_btn,
        pause_toggle_lbl,
        back_btn,
    })
}
