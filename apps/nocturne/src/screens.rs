//! Nocturne Watch screens built on stock LVGL widgets (`cmf_wp2_app::stock`).

use crate::bitmaps;
use crate::model::*;
use cmf_wp2_app::Bitmap;
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock::{self, CIRCLE, GREY, ROW_BG, ROW_W, SCREEN, WHITE};

pub const F24: u8 = 1;
pub const F36: u8 = 2;
const GROUP: usize = 620;
pub const CLICKED: i16 = 7;

const TEXT_X: i16 = 28;
const TEXT_W: i32 = ROW_W - TEXT_X as i32 - 28;

// Controller layout offsets from screen centre (466x466 round AMOLED, Wear OS Spotify style).
// Top ~50px is left clear because the watch renders its own status clock there.
const DISC: i32 = 114;
const RING: i32 = 136;
const RING_W: i32 = 8;
const DISC_Y: i16 = 8;
// Smooth 28-ring opaque RGB565 radial gradient glow behind the play disc & progress ring.
const GLOW_RINGS: usize = 28;
const GLOW_OUTER: i32 = 232;
const GLOW_STEP: i32 = 4;
const GLOW_MAX: u32 = 175;
const DEFAULT_GLOW_COLOUR: u16 = 0x529F;
const SIDE: i32 = 72;
const SIDE_X: i16 = 134;

const BADGE_Y: i16 = -168;
const TITLE_Y: i16 = -126;
const TITLE_H: i32 = 44;
const ARTIST_Y: i16 = -84;
const ARTIST_H: i32 = 26;

// Bottom curved 3-icon arc row (Heart · Queue · Play Anywhere).
const ACT_SIZE: i32 = 64;
const ACT_SIDE_X: i16 = 102;
const ACT_SIDE_Y: i16 = 128;
const ACT_MID_Y: i16 = 162;

// Right-edge curved volume meter (315 deg top-right to 45 deg bottom-right, fills bottom-to-top).
const VOL_SIZE: i32 = 446;
const VOL_W: i32 = 7;
const VOL_SPAN_DEG: u16 = 90;
const VOL_BOTTOM_DEG: u16 = 45;

// On-watch QWERTY search keyboard geometry (fits inside 466px circular chord).
const SEARCH_BOX_Y: i16 = -100;
const SEARCH_BOX_W: i32 = 340;
const SEARCH_BOX_H: i32 = 50;
const SEARCH_BOX_R: i32 = 25;
const QUERY_HINT: &str = "Type a song";
const SEARCH_KEY_W: i32 = 42;
const SEARCH_KEY_H: i32 = 50;
const SEARCH_KEY_GAP: i16 = 4;
const KEY_Y: [i16; 4] = [4, 58, 112, 166];
const MAX_KEYS: usize = 30;

pub const KEY_DEL: u8 = 26;
pub const KEY_SPACE: u8 = 27;
pub const KEY_GO: u8 = 28;

const BACK_SIZE: i32 = 44;
const BACK_X: i16 = 70;
const BACK_Y: i16 = 58;

// Nocturne monochrome RGB565 palette (pure black, charcoal, silver, white).
const MONO_TRACK: i32 = 0x2104;
const MONO_BORDER: i32 = 0x6B4D;
const MONO_SILVER: i32 = 0xCE79;
const MONO_ACTIVE_ROW: i32 = 0x39E7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Home,
    Controller,
    Library,
    List,
    Search,
    Queue,
    Devices,
}

#[derive(Clone, Copy)]
pub struct Screen {
    pub kind: Kind,
    pub page: Obj,
    pub title: Obj,
    pub title_roll: Obj,
    pub artist: Obj,
    pub badge: Obj,
    pub glow: [Obj; GLOW_RINGS],
    pub progress: Obj,
    pub vol_track: Obj,
    pub vol_fill: Obj,
    pub prev: Obj,
    pub play: Obj,
    pub next: Obj,
    pub like_btn: Obj,
    pub like_off_icon: Obj,
    pub like_on_icon: Obj,
    pub queue_btn: Obj,
    pub devices_btn: Obj,
    pub back_btn: Obj,
    pub pause_icon: Obj,
    pub play_icon: Obj,
    pub hint: Obj,
    pub query: Obj,
    pub keys: [Obj; MAX_KEYS],
    pub key_codes: [u8; MAX_KEYS],
    pub key_count: u8,
    pub rows: [Obj; MAX_BROWSE],
    pub row_count: u8,
    pub device_rows: [Obj; MAX_DEVICES],
    pub device_count: u8,
}

const EMPTY: Screen = Screen {
    kind: Kind::Home,
    page: ROOT,
    title: ROOT,
    title_roll: ROOT,
    artist: ROOT,
    badge: ROOT,
    glow: [ROOT; GLOW_RINGS],
    progress: ROOT,
    vol_track: ROOT,
    vol_fill: ROOT,
    prev: ROOT,
    play: ROOT,
    next: ROOT,
    like_btn: ROOT,
    like_off_icon: ROOT,
    like_on_icon: ROOT,
    queue_btn: ROOT,
    devices_btn: ROOT,
    back_btn: ROOT,
    pause_icon: ROOT,
    play_icon: ROOT,
    hint: ROOT,
    query: ROOT,
    keys: [ROOT; MAX_KEYS],
    key_codes: [0; MAX_KEYS],
    key_count: 0,
    rows: [ROOT; MAX_BROWSE],
    row_count: 0,
    device_rows: [ROOT; MAX_DEVICES],
    device_count: 0,
};

impl Screen {
    pub const fn empty() -> Screen {
        EMPTY
    }
}

type Flush<'a> = &'a mut dyn FnMut(&mut Batch) -> Result<(), LvError>;

fn room(b: &mut Batch, flush: Flush) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF {
        flush(b)
    } else {
        Ok(())
    }
}

pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24, StockFont::F24M)?;
    b.font(F36, StockFont::F36M)
}

pub fn theme(b: &mut Batch) -> Result<(), LvError> {
    stock::theme(b)
}

pub fn leave(b: &mut Batch, s: &Screen) -> Result<(), LvError> {
    if s.page != ROOT {
        b.del(s.page)?;
    }
    if s.back_btn != ROOT {
        let _ = b.del(s.back_btn);
    }
    Ok(())
}

fn heading(b: &mut Batch, flush: Flush, page: Obj, text: &str, h: i32) -> Result<Obj, LvError> {
    room(b, flush)?;
    let t = b.create(Class::Label, page)?;
    b.size(t, ROW_W, h)?;
    b.long_mode(t, LongMode::Dot)?;
    b.style(t, Prop::TextAlign, 0, 2)?;
    b.style(t, Prop::TextColor, 0, WHITE)?;
    b.style(t, Prop::TextFont, 0, F36 as i32)?;
    b.text(t, text)?;
    b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(t)
}

fn icon(
    b: &mut Batch,
    flush: Flush,
    parent: Obj,
    bm: &Bitmap,
    x: i16,
    y: i16,
) -> Result<Obj, LvError> {
    room(b, flush)?;
    let img = b.image(parent)?;
    b.set_image(img, bm.px, bm.w, bm.h)?;
    b.align(img, Align::Center, x, y)?;
    b.flags(img, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(img)
}

fn back_button(b: &mut Batch, flush: Flush) -> Result<Obj, LvError> {
    room(b, flush)?;
    let btn = b.create(Class::Btn, ROOT)?;
    b.size(btn, BACK_SIZE, BACK_SIZE)?;
    b.align(btn, Align::TopLeft, BACK_X, BACK_Y)?;
    b.style(btn, Prop::Radius, 0, CIRCLE)?;
    // Keep icon button background pure black so black-backed RGB565 bitmaps blend seamlessly.
    b.style(btn, Prop::BgColor, 0, stock::BLACK)?;
    b.style(btn, Prop::BgOpa, 0, 255)?;
    b.style(btn, Prop::BgColor, stock::PRESSED, WHITE)?;
    b.style(btn, Prop::BgOpa, stock::PRESSED, 40)?;
    b.style(btn, Prop::BorderWidth, 0, 2)?;
    b.style(btn, Prop::BorderColor, 0, MONO_BORDER)?;
    b.events(btn, &[Ev::Clicked])?;
    icon(b, flush, btn, &bitmaps::ARROW_BACK, 0, 0)?;
    Ok(btn)
}

fn focus_row(
    b: &mut Batch,
    flush: Flush,
    page: Obj,
    name: &str,
    detail: &str,
) -> Result<Obj, LvError> {
    room(b, flush)?;
    let row = stock::focus_row(b, page)?;
    b.events(row, &[Ev::Clicked])?;
    let t = b.create(Class::Label, row)?;
    b.size(t, TEXT_W, if detail.is_empty() { 44 } else { 40 })?;
    b.long_mode(t, LongMode::Dot)?;
    b.text(t, name)?;
    b.align(
        t,
        Align::LeftMid,
        TEXT_X,
        if detail.is_empty() { 0 } else { -16 },
    )?;
    b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;
    if !detail.is_empty() {
        let d = b.create(Class::Label, row)?;
        b.size(d, TEXT_W, 30)?;
        b.long_mode(d, LongMode::Dot)?;
        b.style(d, Prop::TextFont, 0, F24 as i32)?;
        b.style(d, Prop::TextColor, 0, GREY)?;
        b.text(d, detail)?;
        b.align(d, Align::LeftMid, TEXT_X, 20)?;
        b.flags(d, &[], &[Flag::Clickable, Flag::Scrollable])?;
    }
    Ok(row)
}

fn hint(b: &mut Batch, flush: Flush, page: Obj, text: &str) -> Result<Obj, LvError> {
    room(b, flush)?;
    let l = b.create(Class::Label, page)?;
    b.size(l, ROW_W - 48, 96)?;
    b.long_mode(l, LongMode::Wrap)?;
    b.style(l, Prop::TextFont, 0, F24 as i32)?;
    b.style(l, Prop::TextColor, 0, GREY)?;
    b.style(l, Prop::TextAlign, 0, 2)?;
    b.text(l, text)?;
    b.align(l, Align::Center, 0, 20)?;
    b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(l)
}

pub fn notice(b: &mut Batch, flush: Flush) -> Result<Screen, LvError> {
    room(b, flush)?;
    let mut s = Screen {
        kind: Kind::Controller,
        ..EMPTY
    };
    let body = page_black(b, ROOT)?;
    s.page = body;
    s.hint = hint(
        b,
        flush,
        body,
        "Nocturne needs App Loader 2026-11-27 or newer",
    )?;
    Ok(s)
}

fn page_black(b: &mut Batch, parent: Obj) -> Result<Obj, LvError> {
    let page = b.create(Class::Obj, parent)?;
    b.size(page, SCREEN, SCREEN)?;
    for p in [
        Prop::PadTop,
        Prop::PadBottom,
        Prop::PadLeft,
        Prop::PadRight,
        Prop::BorderWidth,
        Prop::Radius,
    ] {
        b.style(page, p, 0, 0)?;
    }
    b.style(page, Prop::BgColor, 0, stock::BLACK)?;
    b.style(page, Prop::BgOpa, 0, 255)?;
    b.flags(page, &[], &[Flag::Scrollable])?;
    b.knob(page)?;
    Ok(page)
}

fn opaque(b: &mut Batch, page: Obj) -> Result<(), LvError> {
    b.style(page, Prop::BgColor, 0, stock::BLACK)?;
    b.style(page, Prop::BgOpa, 0, 255)
}

fn centred(
    b: &mut Batch,
    parent: Obj,
    y: i16,
    w: i32,
    h: i32,
    text: &str,
    colour: i32,
    font: Option<u8>,
) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.size(l, w, h)?;
    b.long_mode(l, LongMode::Dot)?;
    b.style(l, Prop::TextAlign, 0, 2)?;
    b.style(l, Prop::TextColor, 0, colour)?;
    if let Some(f) = font {
        b.style(l, Prop::TextFont, 0, f as i32)?;
    }
    b.text(l, text)?;
    b.align(l, Align::Center, 0, y)?;
    b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(l)
}

fn round_btn(
    b: &mut Batch,
    parent: Obj,
    size: i32,
    x: i16,
    y: i16,
    fill: i32,
    opa: i32,
) -> Result<Obj, LvError> {
    let btn = b.create(Class::Btn, parent)?;
    b.size(btn, size, size)?;
    b.align(btn, Align::Center, x, y)?;
    b.style(btn, Prop::Radius, 0, CIRCLE)?;
    b.style(btn, Prop::BgColor, 0, fill)?;
    b.style(btn, Prop::BgOpa, 0, opa)?;
    b.style(btn, Prop::BgColor, stock::PRESSED, WHITE)?;
    b.style(btn, Prop::BgOpa, stock::PRESSED, 40)?;
    b.style(btn, Prop::BorderWidth, 0, 0)?;
    b.events(btn, &[Ev::Clicked])?;
    Ok(btn)
}

fn glow_centre_rgb(c: u16) -> (u32, u32, u32) {
    let raw = if c != 0 { c } else { DEFAULT_GLOW_COLOUR };
    let r = (((raw >> 11) & 0x1F) as u32) * 255 / 31;
    let g = (((raw >> 5) & 0x3F) as u32) * 255 / 63;
    let b = ((raw & 0x1F) as u32) * 255 / 31;
    let top = r.max(g).max(b).max(1);
    let k = (GLOW_MAX * 256 / top).clamp(1, 768);
    ((r * k / 256).min(255), (g * k / 256).min(255), (b * k / 256).min(255))
}

fn glow_ring_565(centre: (u32, u32, u32), i: usize) -> i32 {
    let t = (i * 256 / (GLOW_RINGS - 1)) as u32;
    // Quadratic radial falloff: pure black at outer rim, smooth bloom into the progress ring.
    let k = (t * t) / 256;
    let r = (centre.0 * k / 256).min(255);
    let g = (centre.1 * k / 256).min(255);
    let b = (centre.2 * k / 256).min(255);
    (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as i32
}

fn badge_colour(q: &str) -> i32 {
    if q.starts_with("HIRES") || q.starts_with("LOSSLESS") || q.starts_with("VOL") {
        WHITE
    } else {
        MONO_SILVER
    }
}

pub fn controller(
    b: &mut Batch,
    flush: Flush,
    m: &Model,
    badge_text: &str,
) -> Result<Screen, LvError> {
    room(b, flush)?;
    let mut s = Screen {
        kind: Kind::Controller,
        ..EMPTY
    };
    let body = page_black(b, ROOT)?;
    s.page = body;
    s.badge = centred(
        b,
        body,
        BADGE_Y,
        220,
        24,
        badge_text,
        badge_colour(badge_text),
        Some(F24),
    )?;
    s.title = centred(
        b,
        body,
        TITLE_Y,
        TITLE_BOX,
        TITLE_H,
        m.now.title(),
        WHITE,
        Some(F36),
    )?;
    s.title_roll = scroller(
        b,
        body,
        TITLE_Y,
        TITLE_BOX,
        TITLE_H,
        m.now.title(),
        WHITE,
        F36,
    )?;
    s.artist = centred(
        b,
        body,
        ARTIST_Y,
        TITLE_BOX,
        ARTIST_H,
        m.now.artist(),
        GREY,
        Some(F24),
    )?;
    show_track(b, &s, m.now.title())?;

    // Smooth radial gradient glow behind the play disc & progress ring.
    let centre = glow_centre_rgb(m.now.colour);
    for i in 0..GLOW_RINGS {
        room(b, flush)?;
        let sz = GLOW_OUTER - (i as i32) * GLOW_STEP;
        let g = b.create(Class::Obj, body)?;
        b.size(g, sz, sz)?;
        b.align(g, Align::Center, 0, DISC_Y)?;
        b.style(g, Prop::Radius, 0, CIRCLE)?;
        b.style(g, Prop::BorderWidth, 0, 0)?;
        b.style(
            g,
            Prop::BgColor,
            0,
            if m.now.has { glow_ring_565(centre, i) } else { stock::BLACK },
        )?;
        b.style(g, Prop::BgOpa, 0, if m.now.has { 255 } else { 0 })?;
        b.flags(g, &[], &[Flag::Clickable, Flag::Scrollable])?;
        s.glow[i] = g;
    }

    room(b, flush)?;
    let ring = b.create(Class::Arc, body)?;
    b.size(ring, RING, RING)?;
    b.align(ring, Align::Center, 0, DISC_Y)?;
    b.angles(ring, 0, 360, 270)?;
    b.value(ring, m.now.pos.min(100) as i32, false)?;
    b.style(ring, Prop::ArcWidth, 0, RING_W)?;
    b.style(ring, Prop::ArcRounded, 0, 1)?;
    b.style(ring, Prop::ArcColor, 0, MONO_TRACK)?;
    b.style(ring, Prop::ArcOpa, 0, 255)?;
    b.style(ring, Prop::ArcColor, stock::INDICATOR, WHITE)?;
    b.style(ring, Prop::ArcOpa, stock::INDICATOR, 255)?;
    b.style(ring, Prop::BgOpa, stock::KNOB, 0)?;
    b.flags(ring, &[], &[Flag::Clickable, Flag::Scrollable])?;
    s.progress = ring;

    s.play = round_btn(b, body, DISC, 0, DISC_Y, stock::BLACK, 255)?;
    s.pause_icon = icon(b, flush, s.play, &bitmaps::PAUSE, 0, 0)?;
    s.play_icon = icon(b, flush, s.play, &bitmaps::PLAY_ARROW, 2, 0)?;

    // Borderless Prev / Next icons flanking the Play/Pause ring.
    s.prev = round_btn(b, body, SIDE, -SIDE_X, DISC_Y, stock::BLACK, 255)?;
    icon(b, flush, s.prev, &bitmaps::SKIP_PREVIOUS, 0, 0)?;
    s.next = round_btn(b, body, SIDE, SIDE_X, DISC_Y, stock::BLACK, 255)?;
    icon(b, flush, s.next, &bitmaps::SKIP_NEXT, 0, 0)?;

    // Bottom curved 3-icon row: Heart (left), Queue (center), Play Anywhere devices (right).
    // All icon buttons use pure black backgrounds so black-backed RGB565 bitmaps render cleanly.
    s.like_btn = round_btn(
        b,
        body,
        ACT_SIZE,
        -ACT_SIDE_X,
        ACT_SIDE_Y,
        stock::BLACK,
        255,
    )?;
    s.like_off_icon = icon(b, flush, s.like_btn, &bitmaps::FAVORITE_BORDER, 0, 0)?;
    s.like_on_icon = icon(b, flush, s.like_btn, &bitmaps::FAVORITE_FILLED, 0, 0)?;

    s.queue_btn = round_btn(b, body, ACT_SIZE, 0, ACT_MID_Y, stock::BLACK, 255)?;
    b.style(s.queue_btn, Prop::BorderWidth, 0, 2)?;
    b.style(s.queue_btn, Prop::BorderColor, 0, MONO_SILVER)?;
    icon(b, flush, s.queue_btn, &bitmaps::QUEUE_MUSIC, 0, 0)?;

    s.devices_btn = round_btn(b, body, ACT_SIZE, ACT_SIDE_X, ACT_SIDE_Y, stock::BLACK, 255)?;
    icon(b, flush, s.devices_btn, &bitmaps::DEVICES, 0, 0)?;

    // Right-edge curved volume rail (background track + bottom-up indicator arc).
    room(b, flush)?;
    let vt = b.create(Class::Arc, body)?;
    b.size(vt, VOL_SIZE, VOL_SIZE)?;
    b.align(vt, Align::Center, 0, 0)?;
    b.angles(vt, 0, VOL_SPAN_DEG, 315)?;
    b.value(vt, 0, false)?;
    b.style(vt, Prop::ArcWidth, 0, VOL_W)?;
    b.style(vt, Prop::ArcRounded, 0, 1)?;
    b.style(vt, Prop::ArcColor, 0, MONO_TRACK)?;
    b.style(vt, Prop::ArcOpa, 0, 220)?;
    b.style(vt, Prop::ArcOpa, stock::INDICATOR, 0)?;
    b.style(vt, Prop::BgOpa, stock::KNOB, 0)?;
    b.flags(vt, &[], &[Flag::Clickable, Flag::Scrollable])?;
    s.vol_track = vt;

    room(b, flush)?;
    let vf = b.create(Class::Arc, body)?;
    b.size(vf, VOL_SIZE, VOL_SIZE)?;
    b.align(vf, Align::Center, 0, 0)?;
    b.angles(vf, 0, VOL_SPAN_DEG, 315)?;
    b.value(vf, 0, false)?;
    b.style(vf, Prop::ArcWidth, 0, VOL_W)?;
    b.style(vf, Prop::ArcRounded, 0, 1)?;
    b.style(vf, Prop::ArcColor, 0, MONO_SILVER)?;
    b.style(vf, Prop::ArcOpa, 0, 235)?;
    b.style(vf, Prop::ArcOpa, stock::INDICATOR, 0)?;
    b.style(vf, Prop::BgOpa, stock::KNOB, 0)?;
    b.flags(vf, &[], &[Flag::Clickable, Flag::Scrollable])?;
    s.vol_fill = vf;

    show_now(b, flush, &s, m, badge_text, false)?;
    Ok(s)
}

pub fn home(b: &mut Batch, flush: Flush, m: &Model) -> Result<Screen, LvError> {
    room(b, flush)?;
    let (page, _bar) = stock::focus_page(b, 0)?;
    opaque(b, page)?;
    let mut s = Screen {
        kind: Kind::Home,
        page,
        ..EMPTY
    };
    s.title = heading(b, flush, page, "Nocturne", stock::FOCUS_ROW_H)?;
    let now_sub = if m.now.has {
        m.now.title()
    } else {
        "Now playing"
    };
    let entries = [
        ("Controller", now_sub),
        ("Library", "Picks, liked, playlists"),
        ("Search", "Find songs on phone"),
        ("Play Anywhere", "Switch phone or PC"),
    ];
    for (i, (name, detail)) in entries.iter().enumerate() {
        s.rows[i] = focus_row(b, flush, page, name, detail)?;
        s.row_count = (i + 1) as u8;
    }
    s.back_btn = back_button(b, flush)?;
    Ok(s)
}

pub fn library(b: &mut Batch, flush: Flush) -> Result<Screen, LvError> {
    room(b, flush)?;
    let (page, _bar) = stock::focus_page(b, 0)?;
    opaque(b, page)?;
    let mut s = Screen {
        kind: Kind::Library,
        page,
        ..EMPTY
    };
    s.title = heading(b, flush, page, "Library", stock::FOCUS_ROW_H)?;
    let cats = [
        ("Quick picks", "For you right now"),
        ("Listen again", "Recent history"),
        ("Liked songs", "Your favorites"),
        ("Playlists", "Saved playlists"),
        ("Offline", "Local & downloaded"),
    ];
    for (i, (name, detail)) in cats.iter().enumerate() {
        s.rows[i] = focus_row(b, flush, page, name, detail)?;
        s.row_count = (i + 1) as u8;
    }
    s.back_btn = back_button(b, flush)?;
    Ok(s)
}

pub fn list(b: &mut Batch, flush: Flush, m: &Model, loading: bool) -> Result<Screen, LvError> {
    room(b, flush)?;
    let (page, _bar) = stock::focus_page(b, 0)?;
    opaque(b, page)?;
    let mut s = Screen {
        kind: Kind::List,
        page,
        ..EMPTY
    };
    s.title = heading(b, flush, page, m.browse_title(), stock::FOCUS_ROW_H)?;
    if m.browse_count == 0 {
        let text = if loading {
            "Loading from Nocturne..."
        } else if m.alive(m.last_rx) {
            "Nothing here yet"
        } else {
            "Waiting for Nocturne"
        };
        s.hint = hint(b, flush, page, text)?;
    } else {
        for i in 0..m.browse_count as usize {
            let item = &m.browse_items[i];
            s.rows[i] = focus_row(b, flush, page, item.title(), item.artist())?;
            s.row_count = (i + 1) as u8;
        }
    }
    s.back_btn = back_button(b, flush)?;
    Ok(s)
}

fn search_key(
    b: &mut Batch,
    flush: Flush,
    parent: Obj,
    x: i16,
    y: i16,
    w: i32,
    label: &str,
    fill: i32,
    fg: i32,
) -> Result<Obj, LvError> {
    room(b, flush)?;
    let key = b.create(Class::Btn, parent)?;
    b.size(key, w, SEARCH_KEY_H)?;
    b.align(key, Align::Center, x, y)?;
    b.style(key, Prop::Radius, 0, 14)?;
    b.style(key, Prop::BgColor, 0, fill)?;
    b.style(key, Prop::BgOpa, 0, 255)?;
    b.style(key, Prop::BgColor, stock::PRESSED, WHITE)?;
    b.style(key, Prop::BgOpa, stock::PRESSED, 60)?;
    b.style(key, Prop::BorderWidth, 0, 0)?;
    b.events(key, &[Ev::Clicked])?;
    let text = b.create(Class::Label, key)?;
    b.text(text, label)?;
    b.style(text, Prop::TextFont, 0, F24 as i32)?;
    b.style(text, Prop::TextColor, 0, fg)?;
    b.align(text, Align::Center, 0, 0)?;
    b.flags(text, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(key)
}

pub fn search(b: &mut Batch, flush: Flush, query: &str) -> Result<Screen, LvError> {
    room(b, flush)?;
    let mut s = Screen {
        kind: Kind::Search,
        ..EMPTY
    };
    let body = page_black(b, ROOT)?;
    s.page = body;
    room(b, flush)?;
    let field = b.create(Class::Obj, body)?;
    b.size(field, SEARCH_BOX_W, SEARCH_BOX_H)?;
    b.align(field, Align::Center, 0, SEARCH_BOX_Y)?;
    b.style(field, Prop::Radius, 0, SEARCH_BOX_R)?;
    b.style(field, Prop::BgColor, 0, ROW_BG)?;
    b.style(field, Prop::BgOpa, 0, 255)?;
    b.style(field, Prop::BorderWidth, 0, 0)?;
    b.flags(field, &[], &[Flag::Clickable, Flag::Scrollable])?;
    s.query = centred(
        b,
        field,
        0,
        SEARCH_BOX_W - 28,
        40,
        if query.is_empty() { QUERY_HINT } else { query },
        if query.is_empty() { GREY } else { WHITE },
        Some(F24),
    )?;

    let rows = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
    for (r, letters) in rows.iter().enumerate() {
        let count = letters.len() as i32;
        for (i, ch) in letters.chars().enumerate() {
            let x = ((i as i32 * 2 - (count - 1)) * (SEARCH_KEY_W + SEARCH_KEY_GAP as i32)) / 2;
            let mut glyph = [0u8; 4];
            let label = ch.encode_utf8(&mut glyph);
            let key = search_key(
                b,
                flush,
                body,
                x as i16,
                KEY_Y[r],
                SEARCH_KEY_W,
                label,
                ROW_BG,
                WHITE,
            )?;
            s.keys[s.key_count as usize] = key;
            s.key_codes[s.key_count as usize] = ch as u8 - b'a';
            s.key_count += 1;
        }
    }
    let bottom: [(i16, i32, &str, u8, i32, i32); 3] = [
        (-90, 48, "DEL", KEY_DEL, ROW_BG, WHITE),
        (-10, 104, "space", KEY_SPACE, ROW_BG, WHITE),
        (80, 68, "Search", KEY_GO, WHITE, stock::BLACK),
    ];
    s.back_btn = back_button(b, flush)?;
    for (x, w, label, code, fill, fg) in bottom {
        let key = search_key(b, flush, body, x, KEY_Y[3], w, label, fill, fg)?;
        s.keys[s.key_count as usize] = key;
        s.key_codes[s.key_count as usize] = code;
        s.key_count += 1;
    }
    Ok(s)
}

pub fn show_query(b: &mut Batch, s: &Screen, query: &str) -> Result<(), LvError> {
    if s.query == ROOT {
        return Ok(());
    }
    let empty = query.is_empty();
    b.text(s.query, if empty { QUERY_HINT } else { query })?;
    b.style(
        s.query,
        Prop::TextColor,
        0,
        if empty { GREY } else { WHITE },
    )
}

pub fn key_at(s: &Screen, handle: u16) -> Option<u8> {
    s.keys
        .iter()
        .take(s.key_count as usize)
        .position(|k| k.0 == handle && handle != ROOT.0)
        .map(|i| s.key_codes[i])
}

pub fn queue(b: &mut Batch, flush: Flush, m: &Model) -> Result<Screen, LvError> {
    room(b, flush)?;
    let (page, _bar) = stock::focus_page(b, 0)?;
    opaque(b, page)?;
    let mut s = Screen {
        kind: Kind::Queue,
        page,
        ..EMPTY
    };
    s.title = heading(b, flush, page, "Queue", stock::FOCUS_ROW_H)?;
    if m.queue_count == 0 {
        let text = if m.alive(m.last_rx) {
            "Nothing queued yet"
        } else {
            "Waiting for Nocturne"
        };
        s.hint = hint(b, flush, page, text)?;
    } else {
        for i in 0..m.queue_count as usize {
            let item = &m.queue[i];
            let row = focus_row(b, flush, page, item.title(), item.artist())?;
            s.rows[i] = row;
            s.row_count = (i + 1) as u8;
        }
    }
    s.back_btn = back_button(b, flush)?;
    show_queue(b, &s, m)?;
    Ok(s)
}

pub fn devices(b: &mut Batch, flush: Flush, m: &Model) -> Result<Screen, LvError> {
    room(b, flush)?;
    let (page, _bar) = stock::focus_page(b, 0)?;
    opaque(b, page)?;
    let mut s = Screen {
        kind: Kind::Devices,
        page,
        ..EMPTY
    };
    s.title = heading(b, flush, page, "Play Anywhere", stock::FOCUS_ROW_H)?;
    if m.device_count == 0 {
        let text = if m.alive(m.last_rx) {
            "No linked Nocturne devices"
        } else {
            "Waiting for Nocturne"
        };
        s.hint = hint(b, flush, page, text)?;
    } else {
        for i in 0..m.device_count as usize {
            let dev = &m.devices[i];
            let detail = if dev.is_active() {
                "Active"
            } else if dev.is_online() {
                "Tap to switch here"
            } else {
                "Offline"
            };
            let row = focus_row(b, flush, page, dev.name(), detail)?;
            s.device_rows[i] = row;
            s.device_count = (i + 1) as u8;
        }
    }
    s.back_btn = back_button(b, flush)?;
    show_devices(b, &s, m)?;
    Ok(s)
}

pub fn show_state(b: &mut Batch, s: &Screen, playing: bool) -> Result<(), LvError> {
    let hidden = &[Flag::Hidden][..];
    let shown: &[Flag] = &[];
    if s.pause_icon != ROOT {
        let (set, clear) = if playing {
            (shown, hidden)
        } else {
            (hidden, shown)
        };
        b.flags(s.pause_icon, set, clear)?;
    }
    if s.play_icon != ROOT {
        let (set, clear) = if playing {
            (hidden, shown)
        } else {
            (shown, hidden)
        };
        b.flags(s.play_icon, set, clear)?;
    }
    Ok(())
}

pub fn show_like(b: &mut Batch, s: &Screen, liked: bool) -> Result<(), LvError> {
    let hidden = &[Flag::Hidden][..];
    let shown: &[Flag] = &[];
    if s.like_on_icon != ROOT {
        let (set, clear) = if liked {
            (shown, hidden)
        } else {
            (hidden, shown)
        };
        b.flags(s.like_on_icon, set, clear)?;
    }
    if s.like_off_icon != ROOT {
        let (set, clear) = if liked {
            (hidden, shown)
        } else {
            (shown, hidden)
        };
        b.flags(s.like_off_icon, set, clear)?;
    }
    Ok(())
}

pub fn show_badge(b: &mut Batch, s: &Screen, text: &str) -> Result<(), LvError> {
    if s.badge == ROOT {
        return Ok(());
    }
    b.text(s.badge, text)?;
    b.style(s.badge, Prop::TextColor, 0, badge_colour(text))
}

pub fn show_volume(b: &mut Batch, s: &Screen, vol: u8, active: bool) -> Result<(), LvError> {
    if s.vol_fill == ROOT {
        return Ok(());
    }
    let v = vol.min(100) as u16;
    if v == 0 {
        b.flags(s.vol_fill, &[Flag::Hidden], &[])?;
        return Ok(());
    }
    let span = ((v * VOL_SPAN_DEG + 50) / 100).max(2).min(VOL_SPAN_DEG);
    let rot = (360 + VOL_BOTTOM_DEG - span) % 360;
    b.flags(s.vol_fill, &[], &[Flag::Hidden])?;
    b.angles(s.vol_fill, 0, span, rot)?;
    b.style(
        s.vol_fill,
        Prop::ArcColor,
        0,
        if active { WHITE } else { MONO_SILVER },
    )?;
    b.style(s.vol_fill, Prop::ArcOpa, 0, if active { 255 } else { 220 })
}

pub const TITLE_BOX: i32 = 380;
const TITLE_CHAR: i32 = 20;

pub fn title_width(text: &str) -> i32 {
    (text.chars().count() as i32) * TITLE_CHAR
}

pub fn title_rolls(text: &str) -> bool {
    title_width(text) > TITLE_BOX
}

fn scroller(
    b: &mut Batch,
    parent: Obj,
    y: i16,
    w: i32,
    h: i32,
    text: &str,
    colour: i32,
    font: u8,
) -> Result<Obj, LvError> {
    let win = b.create(Class::Obj, parent)?;
    b.size(win, w, h)?;
    b.align(win, Align::Center, 0, y)?;
    b.style(win, Prop::BgOpa, 0, 0)?;
    b.style(win, Prop::BorderWidth, 0, 0)?;
    b.style(win, Prop::Radius, 0, 0)?;
    b.flags(win, &[], &[Flag::Clickable, Flag::Scrollable])?;
    let l = b.create(Class::Label, win)?;
    b.style(l, Prop::TextColor, 0, colour)?;
    b.style(l, Prop::TextFont, 0, font as i32)?;
    b.text(l, text)?;
    b.align(l, Align::LeftMid, 0, 0)?;
    b.flags(l, &[Flag::Hidden], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(l)
}

pub fn roll_to(b: &mut Batch, s: &Screen, x: i16) -> Result<(), LvError> {
    if s.title_roll == ROOT {
        return Ok(());
    }
    b.style(s.title_roll, Prop::TranslateX, 0, -(x as i32))
}

pub fn show_track(b: &mut Batch, s: &Screen, text: &str) -> Result<(), LvError> {
    let fit = !title_rolls(text);
    if s.title != ROOT {
        if fit {
            b.text(s.title, text)?;
        }
        b.flags(
            s.title,
            if fit { &[] } else { &[Flag::Hidden] },
            if fit { &[Flag::Hidden] } else { &[] },
        )?;
    }
    if s.title_roll != ROOT {
        if !fit {
            b.text(s.title_roll, text)?;
            roll_to(b, s, 0)?;
        }
        b.flags(
            s.title_roll,
            if fit { &[Flag::Hidden] } else { &[] },
            if fit { &[] } else { &[Flag::Hidden] },
        )?;
    }
    Ok(())
}

pub fn show_now(
    b: &mut Batch,
    _flush: Flush,
    s: &Screen,
    m: &Model,
    badge_text: &str,
    force: bool,
) -> Result<(), LvError> {
    if force && s.artist != ROOT {
        b.text(s.artist, m.now.artist())?;
    }
    if s.progress != ROOT {
        b.value(s.progress, m.now.pos.min(100) as i32, false)?;
    }
    let centre = glow_centre_rgb(m.now.colour);
    for i in 0..GLOW_RINGS {
        let g = s.glow[i];
        if g != ROOT {
            room(b, _flush)?;
            b.style(
                g,
                Prop::BgColor,
                0,
                if m.now.has { glow_ring_565(centre, i) } else { stock::BLACK },
            )?;
            b.style(g, Prop::BgOpa, 0, if m.now.has { 255 } else { 0 })?;
        }
    }
    show_badge(b, s, badge_text)?;
    show_volume(b, s, m.now.vol, badge_text.starts_with("VOL"))?;
    show_like(b, s, m.now.liked)?;
    show_state(b, s, m.now.playing)
}

pub fn show_queue(b: &mut Batch, s: &Screen, m: &Model) -> Result<(), LvError> {
    for i in 0..s.row_count as usize {
        let row = s.rows[i];
        if row == ROOT {
            continue;
        }
        let active = i as u8 == m.queue_current;
        b.style(
            row,
            Prop::BgColor,
            0,
            if active { MONO_ACTIVE_ROW } else { ROW_BG },
        )?;
        b.style(row, Prop::BgOpa, 0, if active { 220 } else { 0 })?;
    }
    Ok(())
}

pub fn show_devices(b: &mut Batch, s: &Screen, m: &Model) -> Result<(), LvError> {
    for i in 0..s.device_count as usize {
        let row = s.device_rows[i];
        if row == ROOT {
            continue;
        }
        let active = i < m.device_count as usize && m.devices[i].is_active();
        b.style(
            row,
            Prop::BgColor,
            0,
            if active { MONO_ACTIVE_ROW } else { ROW_BG },
        )?;
        b.style(row, Prop::BgOpa, 0, if active { 220 } else { 0 })?;
    }
    Ok(())
}
