//! LVGL screens for `notes`, in the stock CMF Watch Pro 2 look (`cmf_wp2_app::stock`):
//! - `PageView`: Compact page next to the watch face — lists your notes + an "Open App" button.
//! - `HomeView`: Full Keep-style list with `+ Note`, `+ List`, `Tmpl`, and `All / Pinned / Lists` filters.
//! - `TemplateView`: One-tap starter templates (Todo, Shopping, Meeting, Pinned Note).
//! - `NoteView`: Colored note card or interactive checklist (tap to toggle, long-press to edit item),
//!   plus Edit/Title, Color, Pin, To List/To Note conversion, Back, and Delete.
//! - `ColorView`: 6-swatch Keep color picker.
//! - `ConfirmView`: Delete confirmation dialog.
//! - `KeyboardView`: Flicker-free QWERTY + `123`/symbols keyboard (borrowed from `metrolist`) with manual Shift
//!   only (never auto-capitalizes) and in-place preview updates.

use crate::model::{
    floor_char_boundary, Filter, Model, Note, NoteColor, NoteKind, Settings, StrBuf, UiPalette,
    APP_VERSION, BLOB_MAX, MAX_CHECK_ITEMS, MAX_NOTES, MAX_TEMPLATES,
};
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock::{self, BLACK, CIRCLE, PRESSED, SCREEN, WHITE};

/// Font slot 1: 24 px medium (slot 0 is the 32 px system font).
pub const F24: u8 = 1;
/// `Event.y` for LVGL `LONG_PRESSED` (`docs/abi-1.2.md`).
pub const LONG_PRESSED: i16 = 5;
/// `Event.y` for LVGL `CLICKED`.
pub const CLICKED: i16 = 7;

/// Flush batch whenever fewer than `GROUP` bytes remain in the 2 KiB buffer.
const GROUP: usize = 780;

const CARD_W: i32 = 388;
const CARD_R: i32 = 28;
const HOME_CARD_H: i32 = 104;
const CHECK_ROW_H: i32 = 76;
/// LVGL handle table holds at most 128 live objects; 20 cards * 5 objs (worst-case all pinned) + 21 chrome = 121 < 128.
pub const MAX_VISIBLE_CARDS: usize = 20;

// Muscle-memory QWERTY keyboard — 32 keys, every corner strictly inside the 466 px round screen.
// Row 2 has Shift on left and Backspace right next to 'm'; Row 3 has [123] [.] [SPACE] [Save].
pub const KEY_COUNT: usize = 32;
pub const KEY_SHIFT_IDX: usize = 19;
pub const KEY_DEL_IDX: usize = 27;
pub const KEY_MODE_IDX: usize = 28;
pub const KEY_DOT_IDX: usize = 29;
pub const KEY_SPACE_IDX: usize = 30;
pub const KEY_SAVE_IDX: usize = 31;

const KEY_H: i32 = 48;
const KEY_W: i32 = 40;
const KEY_GAP: i32 = 4;
const KEY_Y: [i16; 4] = [4, 56, 108, 160];

const ROW0_LOWER: &[u8; 10] = b"qwertyuiop";
const ROW0_UPPER: &[u8; 10] = b"QWERTYUIOP";
const ROW0_SYM: &[u8; 10] = b"1234567890";

const ROW1_LOWER: &[u8; 9] = b"asdfghjkl";
const ROW1_UPPER: &[u8; 9] = b"ASDFGHJKL";
const ROW1_SYM: &[u8; 9] = b"-/:;()&@\"";

const ROW2_LOWER: &[u8; 7] = b"zxcvbnm";
const ROW2_UPPER: &[u8; 7] = b"ZXCVBNM";
const ROW2_SYM: &[u8; 7] = b".,?!'+=";

pub type Flush<'a> = dyn FnMut(&mut Batch) -> Result<(), LvError> + 'a;

fn room(b: &mut Batch, flush: &mut Flush) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF { flush(b) } else { Ok(()) }
}

/// Opens the fonts in a batch of their own.
pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24, StockFont::F24M)
}

/// Sets the root black background and default white system font.
pub fn theme(b: &mut Batch) -> Result<(), LvError> {
    stock::theme(b)?;
    b.style(ROOT, Prop::BgColor, 0, BLACK)
}

/// Deletes a screen root and all of its children (and scroll bar).
pub fn leave(b: &mut Batch, root: Obj) -> Result<(), LvError> {
    if root != ROOT { b.del(root) } else { Ok(()) }
}

/// Creates a hidden full-screen scrollable flex column (crown-scrollable with round scroll bar).
fn scroll_root(b: &mut Batch, pal: UiPalette) -> Result<Obj, LvError> {
    let page = b.create(Class::Obj, ROOT)?;
    b.size(page, SCREEN, SCREEN)?;
    for p in [Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::Radius] {
        b.style(page, p, 0, 0)?;
    }
    b.style(page, Prop::BgColor, 0, pal.bg)?;
    b.style(page, Prop::BgOpa, 0, 255)?;
    b.style(page, Prop::PadTop, 0, stock::TITLE_Y)?;
    b.style(page, Prop::PadBottom, 0, 148)?;
    b.style(page, Prop::PadRow, 0, 10)?;
    b.flex(page, Flow::Column, FlexAlign::Start, FlexAlign::Center, FlexAlign::Center)?;
    b.flags(page, &[Flag::Hidden, Flag::Scrollable], &[])?;
    b.scroll_bar(page)?;
    b.knob(page)?;
    Ok(page)
}

/// Creates a hidden full-screen non-scrollable container (for keyboard / color / confirm).
fn fixed_root(b: &mut Batch, pal: UiPalette) -> Result<Obj, LvError> {
    let page = b.create(Class::Obj, ROOT)?;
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
    b.style(page, Prop::BgColor, 0, pal.bg)?;
    b.style(page, Prop::BgOpa, 0, 255)?;
    b.flags(page, &[Flag::Hidden], &[Flag::Scrollable])?;
    Ok(page)
}

fn page_title(b: &mut Batch, parent: Obj, text: &str, color: i32) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.size(l, 320, 40)?;
    b.style(l, Prop::TextAlign, 0, 2)?;
    b.style(l, Prop::TextColor, 0, color)?;
    b.text(l, text)?;
    Ok(l)
}

fn pill_btn(
    b: &mut Batch,
    parent: Obj,
    w: i32,
    h: i32,
    text: &str,
    bg: i32,
    pressed: i32,
    text_color: i32,
    font: u8,
) -> Result<(Obj, Obj), LvError> {
    let btn = b.create(Class::Btn, parent)?;
    b.size(btn, w, h)?;
    b.style(btn, Prop::Radius, 0, CIRCLE)?;
    b.style(btn, Prop::BgColor, 0, bg)?;
    b.style(btn, Prop::BgOpa, 0, 255)?;
    b.style(btn, Prop::BgColor, PRESSED, pressed)?;
    b.style(btn, Prop::BgOpa, PRESSED, 255)?;
    b.style(btn, Prop::BorderWidth, 0, 0)?;
    b.flags(btn, &[], &[Flag::Scrollable])?;
    b.events(btn, &[Ev::Clicked])?;

    let l = b.create(Class::Label, btn)?;
    b.style(l, Prop::TextFont, 0, font as i32)?;
    b.style(l, Prop::TextColor, 0, text_color)?;
    b.text(l, text)?;
    b.align(l, Align::Center, 0, 0)?;
    b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok((btn, l))
}

fn row_container(b: &mut Batch, parent: Obj, w: i32, h: i32, gap: i32) -> Result<Obj, LvError> {
    let row = b.create(Class::Obj, parent)?;
    b.size(row, w, h)?;
    for p in [
        Prop::PadTop,
        Prop::PadBottom,
        Prop::PadLeft,
        Prop::PadRight,
        Prop::BorderWidth,
        Prop::Radius,
        Prop::BgOpa,
    ] {
        b.style(row, p, 0, 0)?;
    }
    b.style(row, Prop::PadColumn, 0, gap)?;
    b.flex(row, Flow::Row, FlexAlign::Center, FlexAlign::Center, FlexAlign::Center)?;
    b.flags(row, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(row)
}

/// Renders one colored sticky-note card (used by both `PageView` and `HomeView`).
fn render_note_card(
    b: &mut Batch,
    flush: &mut Flush,
    parent: Obj,
    note: &Note,
    pal: UiPalette,
) -> Result<Obj, LvError> {
    room(b, flush)?;
    let card = b.create(Class::Obj, parent)?;
    b.size(card, CARD_W, HOME_CARD_H)?;
    b.style(card, Prop::BgColor, 0, pal.card_bg(note.color))?;
    b.style(card, Prop::BgOpa, 0, 255)?;
    b.style(card, Prop::BgColor, PRESSED, pal.card_pressed(note.color))?;
    b.style(card, Prop::BgOpa, PRESSED, 255)?;
    b.style(card, Prop::Radius, 0, CARD_R)?;
    b.style(card, Prop::BorderWidth, 0, 0)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight] {
        b.style(card, p, 0, 0)?;
    }
    b.flags(card, &[], &[Flag::Scrollable])?;
    b.events(card, &[Ev::Clicked])?;

    // Left color accent bar
    let bar = b.create(Class::Obj, card)?;
    b.size(bar, 10, HOME_CARD_H - 32)?;
    b.align(bar, Align::LeftMid, 16, 0)?;
    b.style(bar, Prop::BgColor, 0, pal.card_accent(note.color))?;
    b.style(bar, Prop::BgOpa, 0, 255)?;
    b.style(bar, Prop::Radius, 0, CIRCLE)?;
    b.style(bar, Prop::BorderWidth, 0, 0)?;
    b.flags(bar, &[], &[Flag::Clickable, Flag::Scrollable])?;

    // Title (single-line ellipsized)
    let title_w = if note.pinned { CARD_W - 116 } else { CARD_W - 60 };
    let t = b.create(Class::Label, card)?;
    b.size(t, title_w, 38)?;
    b.long_mode(t, LongMode::Dot)?;
    b.style(t, Prop::TextAlign, 0, 1)?;
    b.style(t, Prop::TextColor, 0, if note.title().trim().is_empty() { pal.muted } else { pal.text })?;
    b.text(t, note.display_title())?;
    b.align(t, Align::TopLeft, 38, 16)?;
    b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;

    // Optional PIN badge at top-right
    if note.pinned {
        let pin = b.create(Class::Label, card)?;
        b.style(pin, Prop::TextFont, 0, F24 as i32)?;
        b.style(pin, Prop::TextColor, 0, pal.card_accent(note.color))?;
        b.text(pin, "PIN")?;
        b.align(pin, Align::TopRight, -20, 20)?;
        b.flags(pin, &[], &[Flag::Clickable, Flag::Scrollable])?;
    }

    // Preview line (body snippet or checklist progress)
    let prev = note.preview();
    let p = b.create(Class::Label, card)?;
    b.size(p, CARD_W - 60, 30)?;
    b.long_mode(p, LongMode::Dot)?;
    b.style(p, Prop::TextFont, 0, F24 as i32)?;
    b.style(p, Prop::TextAlign, 0, 1)?;
    b.style(p, Prop::TextColor, 0, pal.muted)?;
    b.text(p, prev.as_str())?;
    b.align(p, Align::BottomLeft, 38, -16)?;
    b.flags(p, &[], &[Flag::Clickable, Flag::Scrollable])?;

    Ok(card)
}

// ---------------------------------------------------------------------------
// 0. PageView — Compact Watch-Face Page (notes list + Open App button)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct PageView {
    pub root: Obj,
    pub open_app_btn: Obj,
    pub cards: [Obj; MAX_VISIBLE_CARDS],
    pub note_ids: [u16; MAX_VISIBLE_CARDS],
    pub count: usize,
}

pub fn page_view(b: &mut Batch, flush: &mut Flush, m: &Model) -> Result<PageView, LvError> {
    let pal = m.settings.palette();
    room(b, flush)?;
    let page = scroll_root(b, pal)?;
    page_title(b, page, "Notes", pal.accent)?;

    let (open_app_btn, _) = pill_btn(
        b,
        page,
        210,
        48,
        "Open App",
        pal.accent,
        pal.accent_pressed,
        pal.accent_fg,
        F24,
    )?;

    let mut v = PageView {
        root: page,
        open_app_btn,
        cards: [ROOT; MAX_VISIBLE_CARDS],
        note_ids: [0; MAX_VISIBLE_CARDS],
        count: 0,
    };

    let (order, n) = m.ordered_indices();
    if n == 0 {
        room(b, flush)?;
        let msg = b.create(Class::Label, page)?;
        b.size(msg, 320, CONTENT)?;
        b.style(msg, Prop::TextAlign, 0, 2)?;
        b.style(msg, Prop::TextColor, 0, pal.text)?;
        b.style(msg, Prop::PadTop, 0, 30)?;
        b.text(msg, "No notes yet")?;

        let hint = b.create(Class::Label, page)?;
        b.size(hint, 320, CONTENT)?;
        b.style(hint, Prop::TextFont, 0, F24 as i32)?;
        b.style(hint, Prop::TextAlign, 0, 2)?;
        b.style(hint, Prop::TextColor, 0, pal.muted)?;
        b.long_mode(hint, LongMode::Wrap)?;
        b.text(hint, "Tap Open App above to add notes")?;
    } else {
        for (k, &idx) in order[..n.min(MAX_VISIBLE_CARDS)].iter().enumerate() {
            let note = &m.notes[idx];
            let card = render_note_card(b, flush, page, note, pal)?;
            v.cards[k] = card;
            v.note_ids[k] = note.id;
            v.count = k + 1;
        }
    }

    room(b, flush)?;
    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(v)
}

// ---------------------------------------------------------------------------
// 1. HomeView — Full Sticky Notes List with Create, Templates & Filters
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct HomeView {
    pub root: Obj,
    pub new_note_btn: Obj,
    pub new_list_btn: Obj,
    pub tmpl_btn: Obj,
    pub filter_all: Obj,
    pub filter_pinned: Obj,
    pub filter_lists: Obj,
    pub settings_btn: Obj,
    pub back_page_btn: Obj,
    pub cards: [Obj; MAX_VISIBLE_CARDS],
    pub note_ids: [u16; MAX_VISIBLE_CARDS],
    pub count: usize,
}

impl HomeView {
    pub const fn empty() -> Self {
        Self {
            root: ROOT,
            new_note_btn: ROOT,
            new_list_btn: ROOT,
            tmpl_btn: ROOT,
            filter_all: ROOT,
            filter_pinned: ROOT,
            filter_lists: ROOT,
            settings_btn: ROOT,
            back_page_btn: ROOT,
            cards: [ROOT; MAX_VISIBLE_CARDS],
            note_ids: [0; MAX_VISIBLE_CARDS],
            count: 0,
        }
    }
}

pub fn home_view(
    b: &mut Batch,
    flush: &mut Flush,
    m: &Model,
    filter: Filter,
    on_page: bool,
) -> Result<HomeView, LvError> {
    let pal = m.settings.palette();
    room(b, flush)?;
    let page = scroll_root(b, pal)?;
    page_title(b, page, "Notes", pal.accent)?;

    // Top quick-create row: [+ Note] [+ List] [Tmpl]
    let bar = row_container(b, page, 336, 52, 8)?;
    let (new_note_btn, _) = pill_btn(
        b,
        bar,
        112,
        48,
        "+ Note",
        pal.accent,
        pal.accent_pressed,
        pal.accent_fg,
        F24,
    )?;
    let (new_list_btn, _) = pill_btn(b, bar, 108, 48, "+ List", pal.surface, pal.surface_pressed, pal.text, F24)?;
    let (tmpl_btn, _) = pill_btn(b, bar, 94, 48, "Tmpl", pal.surface, pal.surface_pressed, pal.text, F24)?;

    // Filter + Settings row: [All] [Pin] [Lists] [Cfg]
    room(b, flush)?;
    let frow = row_container(b, page, 346, 42, 6)?;
    let filter_btn = |b: &mut Batch, label: &str, w: i32, active: bool| {
        pill_btn(
            b,
            frow,
            w,
            38,
            label,
            if active { pal.accent } else { pal.surface },
            pal.surface_pressed,
            if active { pal.accent_fg } else { pal.muted },
            F24,
        )
    };
    let (filter_all, _) = filter_btn(b, "All", 72, filter == Filter::All)?;
    let (filter_pinned, _) = filter_btn(b, "Pin", 76, filter == Filter::Pinned)?;
    let (filter_lists, _) = filter_btn(b, "Lists", 88, filter == Filter::Lists)?;
    let (settings_btn, _) = pill_btn(b, frow, 80, 38, "Cfg", pal.surface, pal.surface_pressed, pal.text, F24)?;

    let mut v = HomeView {
        root: page,
        new_note_btn,
        new_list_btn,
        tmpl_btn,
        filter_all,
        filter_pinned,
        filter_lists,
        settings_btn,
        back_page_btn: ROOT,
        cards: [ROOT; MAX_VISIBLE_CARDS],
        note_ids: [0; MAX_VISIBLE_CARDS],
        count: 0,
    };

    let (order, n) = m.filtered_indices(filter);
    if n == 0 {
        room(b, flush)?;
        let (title_msg, hint_msg) = match filter {
            Filter::All => ("No notes yet", "Tap + Note, + List, or Tmpl above"),
            Filter::Pinned => ("No pinned notes", "Open a note and tap Pin to keep it here"),
            Filter::Lists => ("No checklists", "Tap + List or Tmpl to create one"),
        };
        let msg = b.create(Class::Label, page)?;
        b.size(msg, 320, CONTENT)?;
        b.style(msg, Prop::TextAlign, 0, 2)?;
        b.style(msg, Prop::TextColor, 0, pal.text)?;
        b.style(msg, Prop::PadTop, 0, 24)?;
        b.text(msg, title_msg)?;

        let hint = b.create(Class::Label, page)?;
        b.size(hint, 320, CONTENT)?;
        b.style(hint, Prop::TextFont, 0, F24 as i32)?;
        b.style(hint, Prop::TextAlign, 0, 2)?;
        b.style(hint, Prop::TextColor, 0, pal.muted)?;
        b.long_mode(hint, LongMode::Wrap)?;
        b.text(hint, hint_msg)?;
    } else {
        for (k, &idx) in order[..n.min(MAX_VISIBLE_CARDS)].iter().enumerate() {
            let note = &m.notes[idx];
            let card = render_note_card(b, flush, page, note, pal)?;
            v.cards[k] = card;
            v.note_ids[k] = note.id;
            v.count = k + 1;
        }
    }

    // Storage capacity warning when >= 80% full or note count at cap
    let pct = m.storage_pct();
    if pct >= 80 || m.count >= MAX_NOTES {
        room(b, flush)?;
        let mut msg = StrBuf::<48>::new();
        if m.count >= MAX_NOTES {
            msg.push_str("Note limit reached (");
            msg.push_usize(MAX_NOTES);
            msg.push_byte(b')');
        } else {
            msg.push_str("Storage ");
            msg.push_usize(pct);
            msg.push_str("% full");
        }
        let warn = b.create(Class::Label, page)?;
        b.size(warn, 340, CONTENT)?;
        b.style(warn, Prop::TextFont, 0, F24 as i32)?;
        b.style(warn, Prop::TextAlign, 0, 2)?;
        b.style(warn, Prop::TextColor, 0, pal.card_accent(NoteColor::Coral))?;
        b.text(warn, msg.as_str())?;
    }

    if on_page {
        room(b, flush)?;
        let (back_btn, _) = pill_btn(b, page, 190, 48, "Back to Page", pal.surface, pal.surface_pressed, pal.text, F24)?;
        v.back_page_btn = back_btn;
    }

    room(b, flush)?;
    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(v)
}

// ---------------------------------------------------------------------------
// 2. TemplateView — Editable User Templates (Add / Use / Remove)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct TemplateView {
    pub root: Obj,
    pub new_tmpl_btn: Obj,
    pub cards: [Obj; MAX_TEMPLATES],
    pub remove_btns: [Obj; MAX_TEMPLATES],
    pub count: usize,
    pub back_btn: Obj,
}

pub fn template_view(b: &mut Batch, flush: &mut Flush, m: &Model) -> Result<TemplateView, LvError> {
    let pal = m.settings.palette();
    room(b, flush)?;
    let page = scroll_root(b, pal)?;
    page_title(b, page, "Templates", pal.accent)?;

    let (new_tmpl_btn, _) = pill_btn(
        b,
        page,
        240,
        48,
        "+ New Template",
        pal.accent,
        pal.accent_pressed,
        pal.accent_fg,
        F24,
    )?;

    let mut cards = [ROOT; MAX_TEMPLATES];
    let mut remove_btns = [ROOT; MAX_TEMPLATES];
    let count = m.template_count.min(MAX_TEMPLATES);

    if count == 0 {
        room(b, flush)?;
        let empty = b.create(Class::Label, page)?;
        b.size(empty, 320, CONTENT)?;
        b.long_mode(empty, LongMode::Wrap)?;
        b.style(empty, Prop::TextFont, 0, F24 as i32)?;
        b.style(empty, Prop::TextAlign, 0, 2)?;
        b.style(empty, Prop::TextColor, 0, pal.muted)?;
        b.text(empty, "No templates. Tap + New Template or + Tpl on any note.")?;
    } else {
        for i in 0..count {
            room(b, flush)?;
            let tmpl = &m.templates[i];
            let c = tmpl.color;
            let card = b.create(Class::Obj, page)?;
            b.size(card, CARD_W, 92)?;
            b.style(card, Prop::BgColor, 0, pal.card_bg(c))?;
            b.style(card, Prop::BgOpa, 0, 255)?;
            b.style(card, Prop::BgColor, PRESSED, pal.card_pressed(c))?;
            b.style(card, Prop::BgOpa, PRESSED, 255)?;
            b.style(card, Prop::Radius, 0, CARD_R)?;
            b.style(card, Prop::BorderWidth, 0, 0)?;
            for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight] {
                b.style(card, p, 0, 0)?;
            }
            b.flags(card, &[], &[Flag::Scrollable])?;
            b.events(card, &[Ev::Clicked])?;

            let bar = b.create(Class::Obj, card)?;
            b.size(bar, 10, 60)?;
            b.align(bar, Align::LeftMid, 16, 0)?;
            b.style(bar, Prop::BgColor, 0, pal.card_accent(c))?;
            b.style(bar, Prop::BgOpa, 0, 255)?;
            b.style(bar, Prop::Radius, 0, CIRCLE)?;
            b.style(bar, Prop::BorderWidth, 0, 0)?;
            b.flags(bar, &[], &[Flag::Clickable, Flag::Scrollable])?;

            let t = b.create(Class::Label, card)?;
            b.size(t, CARD_W - 110, 36)?;
            b.long_mode(t, LongMode::Dot)?;
            b.style(t, Prop::TextAlign, 0, 1)?;
            b.style(t, Prop::TextColor, 0, pal.text)?;
            b.text(t, tmpl.display_title())?;
            b.align(t, Align::TopLeft, 38, 12)?;
            b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;

            let sub_txt = tmpl.preview();
            let sub = b.create(Class::Label, card)?;
            b.size(sub, CARD_W - 110, 28)?;
            b.long_mode(sub, LongMode::Dot)?;
            b.style(sub, Prop::TextFont, 0, F24 as i32)?;
            b.style(sub, Prop::TextAlign, 0, 1)?;
            b.style(sub, Prop::TextColor, 0, pal.muted)?;
            b.text(sub, sub_txt.as_str())?;
            b.align(sub, Align::BottomLeft, 38, -12)?;
            b.flags(sub, &[], &[Flag::Clickable, Flag::Scrollable])?;

            let (rm, _) = pill_btn(b, card, 42, 42, "x", pal.surface, pal.danger, pal.muted, F24)?;
            b.align(rm, Align::RightMid, -12, 0)?;

            cards[i] = card;
            remove_btns[i] = rm;
        }
    }

    room(b, flush)?;
    let (back_btn, _) = pill_btn(b, page, 160, 48, "Back", pal.surface, pal.surface_pressed, pal.text, F24)?;
    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(TemplateView { root: page, new_tmpl_btn, cards, remove_btns, count, back_btn })
}

// ---------------------------------------------------------------------------
// 2b. SettingsView — Theme, Accent Color, Default Note, Text Size, Sort, Auto-Caps, Version
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct SettingsView {
    pub root: Obj,
    pub theme_btn: Obj,
    pub accents: [Obj; 6],
    pub color_btn: Obj,
    pub text_size_btn: Obj,
    pub sort_btn: Obj,
    pub auto_caps_btn: Obj,
    pub haptics_btn: Obj,
    pub screen_on_btn: Obj,
    pub templates_btn: Obj,
    pub reset_tmpl_btn: Obj,
    pub clear_notes_btn: Obj,
    pub back_btn: Obj,
}

fn setting_row(
    b: &mut Batch,
    flush: &mut Flush,
    parent: Obj,
    label: &str,
    value: &str,
    val_color: i32,
    pal: UiPalette,
) -> Result<Obj, LvError> {
    room(b, flush)?;
    let row = b.create(Class::Obj, parent)?;
    b.size(row, CARD_W, 62)?;
    b.style(row, Prop::BgColor, 0, pal.surface)?;
    b.style(row, Prop::BgOpa, 0, 255)?;
    b.style(row, Prop::BgColor, PRESSED, pal.surface_pressed)?;
    b.style(row, Prop::BgOpa, PRESSED, 255)?;
    b.style(row, Prop::Radius, 0, 20)?;
    b.style(row, Prop::BorderWidth, 0, 0)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight] {
        b.style(row, p, 0, 0)?;
    }
    b.flags(row, &[], &[Flag::Scrollable])?;
    b.events(row, &[Ev::Clicked])?;

    let l = b.create(Class::Label, row)?;
    b.style(l, Prop::TextFont, 0, F24 as i32)?;
    b.style(l, Prop::TextColor, 0, pal.text)?;
    b.text(l, label)?;
    b.align(l, Align::LeftMid, 20, 0)?;
    b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let v = b.create(Class::Label, row)?;
    b.style(v, Prop::TextFont, 0, F24 as i32)?;
    b.style(v, Prop::TextColor, 0, val_color)?;
    b.text(v, value)?;
    b.align(v, Align::RightMid, -20, 0)?;
    b.flags(v, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(row)
}

pub fn settings_view(b: &mut Batch, flush: &mut Flush, m: &Model) -> Result<SettingsView, LvError> {
    let s = m.settings;
    let pal = s.palette();
    room(b, flush)?;
    let page = scroll_root(b, pal)?;
    page_title(b, page, "Settings", pal.accent)?;

    let theme_btn = setting_row(b, flush, page, "Theme", if s.light_mode { "Light" } else { "Dark" }, pal.accent, pal)?;

    // Dedicated Accent Color 2x3 swatch picker (separate from Default Note color)
    room(b, flush)?;
    let albl = b.create(Class::Label, page)?;
    b.size(albl, 340, 28)?;
    b.style(albl, Prop::TextFont, 0, F24 as i32)?;
    b.style(albl, Prop::TextAlign, 0, 2)?;
    b.style(albl, Prop::TextColor, 0, pal.muted)?;
    b.text(albl, "Accent Color")?;

    let mut accents = [ROOT; 6];
    for row_idx in 0..2 {
        room(b, flush)?;
        let arow = row_container(b, page, 360, 48, 8)?;
        for col_idx in 0..3 {
            let i = row_idx * 3 + col_idx;
            let c = NoteColor::ALL[i];
            let active = c == s.accent_color;
            let sw_bg = pal.card_accent(c);
            let sw_fg = if pal.light_mode { WHITE } else { BLACK };
            let (btn, _) = pill_btn(b, arow, 112, 44, c.short_name(), sw_bg, pal.card_pressed(c), sw_fg, F24)?;
            if active {
                b.style(btn, Prop::BorderWidth, 0, 3)?;
                b.style(btn, Prop::BorderColor, 0, pal.text)?;
            }
            accents[i] = btn;
        }
    }

    let color_btn = setting_row(
        b,
        flush,
        page,
        "Default Note",
        s.default_color.name(),
        pal.card_accent(s.default_color),
        pal,
    )?;
    let text_size_btn = setting_row(b, flush, page, "Text Size", if s.large_text { "Large" } else { "Compact" }, pal.accent, pal)?;
    let sort_btn = setting_row(b, flush, page, "Sort Order", s.sort_order.name(), pal.accent, pal)?;
    let auto_caps_btn = setting_row(b, flush, page, "Auto-Caps", if s.auto_caps { "On" } else { "Off" }, pal.accent, pal)?;
    let haptics_btn = setting_row(b, flush, page, "Haptics", if s.haptics { "On" } else { "Off" }, pal.accent, pal)?;
    let screen_on_btn = setting_row(b, flush, page, "Keep Awake", if s.keep_screen_on { "On" } else { "Off" }, pal.accent, pal)?;

    let mut tcnt = StrBuf::<8>::new();
    tcnt.push_usize(m.template_count);
    let templates_btn = setting_row(b, flush, page, "Templates", tcnt.as_str(), pal.accent, pal)?;

    room(b, flush)?;
    let mrow = row_container(b, page, 344, 52, 10)?;
    let (reset_tmpl_btn, _) = pill_btn(b, mrow, 162, 46, "Reset Tpls", pal.surface, pal.surface_pressed, pal.text, F24)?;
    let (clear_notes_btn, _) = pill_btn(b, mrow, 162, 46, "Clear All", pal.danger, pal.danger_pressed, WHITE, F24)?;

    // Storage & Version card
    room(b, flush)?;
    let vcard = b.create(Class::Obj, page)?;
    b.size(vcard, CARD_W, CONTENT)?;
    b.style(vcard, Prop::BgColor, 0, pal.surface)?;
    b.style(vcard, Prop::BgOpa, 0, 255)?;
    b.style(vcard, Prop::Radius, 0, 20)?;
    b.style(vcard, Prop::BorderWidth, 0, 0)?;
    b.style(vcard, Prop::PadTop, 0, 12)?;
    b.style(vcard, Prop::PadBottom, 0, 12)?;
    b.style(vcard, Prop::PadRow, 0, 4)?;
    b.flex(vcard, Flow::Column, FlexAlign::Center, FlexAlign::Center, FlexAlign::Center)?;
    b.flags(vcard, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let mut v1 = StrBuf::<32>::new();
    v1.push_str("notes v");
    v1.push_str(APP_VERSION);
    v1.push_str(" (ABI 1.3)");
    let l1 = b.create(Class::Label, vcard)?;
    b.style(l1, Prop::TextFont, 0, F24 as i32)?;
    b.style(l1, Prop::TextColor, 0, pal.text)?;
    b.text(l1, v1.as_str())?;

    let used_kb10 = (m.encoded_len() * 10) / 1024;
    let mut v2 = StrBuf::<48>::new();
    v2.push_usize(used_kb10 / 10);
    v2.push_byte(b'.');
    v2.push_usize(used_kb10 % 10);
    v2.push_str("/");
    v2.push_usize(BLOB_MAX / 1024);
    v2.push_str(".0 KB  (");
    v2.push_usize(m.count);
    v2.push_byte(b'/');
    v2.push_usize(MAX_NOTES);
    v2.push_byte(b')');
    let l2 = b.create(Class::Label, vcard)?;
    b.style(l2, Prop::TextFont, 0, F24 as i32)?;
    b.style(l2, Prop::TextColor, 0, pal.muted)?;
    b.text(l2, v2.as_str())?;

    room(b, flush)?;
    let (back_btn, _) = pill_btn(b, page, 160, 48, "Back", pal.accent, pal.accent_pressed, pal.accent_fg, F24)?;
    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(SettingsView {
        root: page,
        theme_btn,
        accents,
        color_btn,
        text_size_btn,
        sort_btn,
        auto_caps_btn,
        haptics_btn,
        screen_on_btn,
        templates_btn,
        reset_tmpl_btn,
        clear_notes_btn,
        back_btn,
    })
}

// ---------------------------------------------------------------------------
// 3. NoteView — Read / Customize Text Note or Interactive Checklist
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct NoteView {
    pub root: Obj,
    pub note_id: u16,
    pub title_btn: Obj,
    pub edit_btn: Obj,
    pub color_btn: Obj,
    pub pin_btn: Obj,
    pub convert_btn: Obj,
    pub save_tmpl_btn: Obj,
    pub back_btn: Obj,
    pub delete_btn: Obj,
    pub add_item_btn: Obj,
    pub clear_done_btn: Obj,
    /// Checklist item handles for in-place toggle without rebuilding the screen.
    pub item_rows: [Obj; MAX_CHECK_ITEMS],
    pub item_boxes: [Obj; MAX_CHECK_ITEMS],
    pub item_dots: [Obj; MAX_CHECK_ITEMS],
    pub item_labels: [Obj; MAX_CHECK_ITEMS],
    pub item_dels: [Obj; MAX_CHECK_ITEMS],
    pub item_count: usize,
    pub progress_label: Obj,
}

impl NoteView {
    pub const fn empty() -> Self {
        Self {
            root: ROOT,
            note_id: 0,
            title_btn: ROOT,
            edit_btn: ROOT,
            color_btn: ROOT,
            pin_btn: ROOT,
            convert_btn: ROOT,
            save_tmpl_btn: ROOT,
            back_btn: ROOT,
            delete_btn: ROOT,
            add_item_btn: ROOT,
            clear_done_btn: ROOT,
            item_rows: [ROOT; MAX_CHECK_ITEMS],
            item_boxes: [ROOT; MAX_CHECK_ITEMS],
            item_dots: [ROOT; MAX_CHECK_ITEMS],
            item_labels: [ROOT; MAX_CHECK_ITEMS],
            item_dels: [ROOT; MAX_CHECK_ITEMS],
            item_count: 0,
            progress_label: ROOT,
        }
    }
}

/// Splits `text` into at most 2 chunks, each <= 120 bytes (safely under `Batch::text`'s 128-byte cap).
pub fn split_body_chunks(text: &str) -> (&str, &str) {
    if text.len() <= 120 {
        return (text, "");
    }
    let cut = floor_char_boundary(text, 120);
    let split = text[..cut]
        .rfind(|c: char| c == '\n' || c == ' ')
        .filter(|&i| i >= 40)
        .map_or(cut, |i| i + 1);
    let first = text[..split].trim_end();
    let rest = text[split..].trim_start();
    let rest_end = floor_char_boundary(rest, 120);
    (first, &rest[..rest_end])
}

pub fn note_view(
    b: &mut Batch,
    flush: &mut Flush,
    note: &Note,
    settings: Settings,
) -> Result<NoteView, LvError> {
    let pal = settings.palette();
    let body_font = if settings.large_text { stock::FONT } else { F24 };
    room(b, flush)?;
    let page = scroll_root(b, pal)?;
    let mut v = NoteView { root: page, note_id: note.id, ..NoteView::empty() };

    let bg = pal.card_bg(note.color);
    let pressed_bg = pal.card_pressed(note.color);
    let accent = pal.card_accent(note.color);
    let accent_fg = pal.accent_fg;

    match note.kind {
        NoteKind::Text => {
            let card = b.create(Class::Obj, page)?;
            b.size(card, CARD_W, CONTENT)?;
            b.style(card, Prop::BgColor, 0, bg)?;
            b.style(card, Prop::BgOpa, 0, 255)?;
            b.style(card, Prop::Radius, 0, CARD_R)?;
            b.style(card, Prop::BorderWidth, 0, 2)?;
            b.style(card, Prop::BorderColor, 0, accent)?;
            b.style(card, Prop::PadTop, 0, 18)?;
            b.style(card, Prop::PadBottom, 0, 22)?;
            b.style(card, Prop::PadLeft, 0, 24)?;
            b.style(card, Prop::PadRight, 0, 24)?;
            b.style(card, Prop::PadRow, 0, 10)?;
            b.flex(card, Flow::Column, FlexAlign::Start, FlexAlign::Start, FlexAlign::Start)?;
            b.flags(card, &[], &[Flag::Clickable, Flag::Scrollable])?;

            if note.pinned {
                let pin = b.create(Class::Label, card)?;
                b.style(pin, Prop::TextFont, 0, F24 as i32)?;
                b.style(pin, Prop::TextColor, 0, accent)?;
                b.text(pin, "PINNED")?;
                b.flags(pin, &[], &[Flag::Clickable, Flag::Scrollable])?;
            }

            let t = b.create(Class::Label, card)?;
            b.size(t, CARD_W - 48, CONTENT)?;
            b.long_mode(t, LongMode::Wrap)?;
            b.style(t, Prop::TextAlign, 0, 1)?;
            b.style(t, Prop::TextColor, 0, if note.title().trim().is_empty() { pal.muted } else { pal.text })?;
            b.text(t, note.display_title())?;
            b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;

            let body = note.text_body().trim();
            if body.is_empty() {
                let empty = b.create(Class::Label, card)?;
                b.size(empty, CARD_W - 48, CONTENT)?;
                b.style(empty, Prop::TextFont, 0, body_font as i32)?;
                b.style(empty, Prop::TextColor, 0, pal.muted)?;
                b.text(empty, "Tap Edit to write a note")?;
            } else {
                let (c1, c2) = split_body_chunks(body);
                for chunk in [c1, c2] {
                    if !chunk.is_empty() {
                        room(b, flush)?;
                        let l = b.create(Class::Label, card)?;
                        b.size(l, CARD_W - 48, CONTENT)?;
                        b.long_mode(l, LongMode::Wrap)?;
                        b.style(l, Prop::TextFont, 0, body_font as i32)?;
                        b.style(l, Prop::TextAlign, 0, 1)?;
                        b.style(l, Prop::TextColor, 0, pal.text)?;
                        b.text(l, chunk)?;
                        b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;
                    }
                }
            }
        }
        NoteKind::Checklist => {
            // Colored header card (tap to edit title)
            let hdr = b.create(Class::Obj, page)?;
            b.size(hdr, CARD_W, CONTENT)?;
            b.style(hdr, Prop::BgColor, 0, bg)?;
            b.style(hdr, Prop::BgOpa, 0, 255)?;
            b.style(hdr, Prop::BgColor, PRESSED, pressed_bg)?;
            b.style(hdr, Prop::BgOpa, PRESSED, 255)?;
            b.style(hdr, Prop::Radius, 0, CARD_R)?;
            b.style(hdr, Prop::BorderWidth, 0, 2)?;
            b.style(hdr, Prop::BorderColor, 0, accent)?;
            b.style(hdr, Prop::PadTop, 0, 16)?;
            b.style(hdr, Prop::PadBottom, 0, 16)?;
            b.style(hdr, Prop::PadLeft, 0, 22)?;
            b.style(hdr, Prop::PadRight, 0, 22)?;
            b.style(hdr, Prop::PadRow, 0, 6)?;
            b.flex(hdr, Flow::Column, FlexAlign::Start, FlexAlign::Start, FlexAlign::Start)?;
            b.flags(hdr, &[], &[Flag::Scrollable])?;
            b.events(hdr, &[Ev::Clicked])?;
            v.title_btn = hdr;

            let t = b.create(Class::Label, hdr)?;
            b.size(t, CARD_W - 44, CONTENT)?;
            b.long_mode(t, LongMode::Wrap)?;
            b.style(t, Prop::TextAlign, 0, 1)?;
            b.style(t, Prop::TextColor, 0, pal.text)?;
            b.text(t, note.display_title())?;
            b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;

            let prog = checklist_progress_text(note);
            let pl = b.create(Class::Label, hdr)?;
            b.style(pl, Prop::TextFont, 0, F24 as i32)?;
            b.style(pl, Prop::TextColor, 0, accent)?;
            b.text(pl, prog.as_str())?;
            b.flags(pl, &[], &[Flag::Clickable, Flag::Scrollable])?;
            v.progress_label = pl;

            // Interactive checklist items (tap = toggle, long-press = edit item)
            let count = note.item_count();
            if count == 0 {
                room(b, flush)?;
                let empty = b.create(Class::Label, page)?;
                b.size(empty, 320, CONTENT)?;
                b.style(empty, Prop::TextFont, 0, F24 as i32)?;
                b.style(empty, Prop::TextAlign, 0, 2)?;
                b.style(empty, Prop::TextColor, 0, pal.muted)?;
                b.text(empty, "No items yet")?;
            } else {
                let item_h = if settings.large_text { 38 } else { 32 };
                for i in 0..count {
                    let Some(it) = note.item(i) else { break };
                    room(b, flush)?;
                    let row = b.create(Class::Obj, page)?;
                    b.size(row, CARD_W, CHECK_ROW_H)?;
                    b.style(row, Prop::BgColor, 0, bg)?;
                    b.style(row, Prop::BgOpa, 0, 255)?;
                    b.style(row, Prop::BgColor, PRESSED, pressed_bg)?;
                    b.style(row, Prop::BgOpa, PRESSED, 255)?;
                    b.style(row, Prop::Radius, 0, 22)?;
                    b.style(row, Prop::BorderWidth, 0, 0)?;
                    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight] {
                        b.style(row, p, 0, 0)?;
                    }
                    b.flags(row, &[], &[Flag::Scrollable])?;
                    b.events(row, &[Ev::Clicked, Ev::LongPressed])?;

                    let cbox = b.create(Class::Obj, row)?;
                    b.size(cbox, 34, 34)?;
                    b.align(cbox, Align::LeftMid, 18, 0)?;
                    b.style(cbox, Prop::Radius, 0, CIRCLE)?;
                    b.style(cbox, Prop::BorderColor, 0, accent)?;
                    b.style(cbox, Prop::BorderWidth, 0, 3)?;
                    b.style(cbox, Prop::BgColor, 0, accent)?;
                    b.style(cbox, Prop::BgOpa, 0, if it.done { 255 } else { 0 })?;
                    b.flags(cbox, &[], &[Flag::Clickable, Flag::Scrollable])?;

                    let dot = b.create(Class::Obj, cbox)?;
                    b.size(dot, 14, 14)?;
                    b.align(dot, Align::Center, 0, 0)?;
                    b.style(dot, Prop::Radius, 0, CIRCLE)?;
                    b.style(dot, Prop::BorderWidth, 0, 0)?;
                    b.style(dot, Prop::BgColor, 0, accent_fg)?;
                    b.style(dot, Prop::BgOpa, 0, 255)?;
                    if it.done {
                        b.flags(dot, &[], &[Flag::Clickable, Flag::Scrollable, Flag::Hidden])?;
                    } else {
                        b.flags(dot, &[Flag::Hidden], &[Flag::Clickable, Flag::Scrollable])?;
                    }

                    let lbl = b.create(Class::Label, row)?;
                    b.size(lbl, CARD_W - 124, item_h)?;
                    b.long_mode(lbl, LongMode::Dot)?;
                    b.style(lbl, Prop::TextFont, 0, body_font as i32)?;
                    b.style(lbl, Prop::TextAlign, 0, 1)?;
                    b.style(lbl, Prop::TextColor, 0, if it.done { pal.done_text } else { pal.text })?;
                    b.text(lbl, it.text)?;
                    b.align(lbl, Align::LeftMid, 64, 0)?;
                    b.flags(lbl, &[], &[Flag::Clickable, Flag::Scrollable])?;

                    let del = b.create(Class::Btn, row)?;
                    b.size(del, 44, 44)?;
                    b.align(del, Align::RightMid, -12, 0)?;
                    b.style(del, Prop::Radius, 0, CIRCLE)?;
                    b.style(del, Prop::BgColor, 0, pal.surface)?;
                    b.style(del, Prop::BgOpa, 0, 180)?;
                    b.style(del, Prop::BgColor, PRESSED, pal.danger)?;
                    b.style(del, Prop::BgOpa, PRESSED, 255)?;
                    b.style(del, Prop::BorderWidth, 0, 0)?;
                    b.flags(del, &[], &[Flag::Scrollable])?;
                    b.events(del, &[Ev::Clicked])?;
                    let xl = b.create(Class::Label, del)?;
                    b.style(xl, Prop::TextFont, 0, F24 as i32)?;
                    b.style(xl, Prop::TextColor, 0, pal.muted)?;
                    b.text(xl, "x")?;
                    b.align(xl, Align::Center, 0, 0)?;
                    b.flags(xl, &[], &[Flag::Clickable, Flag::Scrollable])?;

                    v.item_rows[i] = row;
                    v.item_boxes[i] = cbox;
                    v.item_dots[i] = dot;
                    v.item_labels[i] = lbl;
                    v.item_dels[i] = del;
                    v.item_count = i + 1;
                }
            }

            // + Add item button
            room(b, flush)?;
            let (add_btn, _) = pill_btn(
                b,
                page,
                300,
                56,
                "+ Add item",
                accent,
                pressed_bg,
                accent_fg,
                F24,
            )?;
            v.add_item_btn = add_btn;

            let (done, _) = note.checklist_progress();
            if done > 0 {
                room(b, flush)?;
                let (clr_btn, _) = pill_btn(
                    b,
                    page,
                    240,
                    48,
                    "Clear checked",
                    pal.surface,
                    pal.surface_pressed,
                    pal.muted,
                    F24,
                )?;
                v.clear_done_btn = clr_btn;
            }
        }
    }

    // Action grid (3x2): [Edit/Title][Color] / [Pin/Unpin][To List/To Note] / [+ Save as Tpl] / [Back][Delete]
    room(b, flush)?;
    let r1 = row_container(b, page, 340, 56, 12)?;
    let edit_lbl = if note.kind == NoteKind::Text { "Edit" } else { "Title" };
    let (edit_btn, _) = pill_btn(
        b,
        r1,
        158,
        52,
        edit_lbl,
        accent,
        pressed_bg,
        accent_fg,
        F24,
    )?;
    let (color_btn, _) = pill_btn(b, r1, 158, 52, "Color", pal.surface, pal.surface_pressed, pal.text, F24)?;

    room(b, flush)?;
    let r2 = row_container(b, page, 340, 56, 12)?;
    let pin_lbl = if note.pinned { "Unpin" } else { "Pin" };
    let (pin_btn, _) = pill_btn(b, r2, 158, 52, pin_lbl, pal.surface, pal.surface_pressed, pal.text, F24)?;
    let conv_lbl = if note.kind == NoteKind::Text { "To List" } else { "To Note" };
    let (convert_btn, _) = pill_btn(b, r2, 158, 52, conv_lbl, pal.surface, pal.surface_pressed, pal.text, F24)?;

    room(b, flush)?;
    let (save_tmpl_btn, _) = pill_btn(b, page, 240, 46, "+ Save as Tpl", pal.surface, pal.surface_pressed, accent, F24)?;

    room(b, flush)?;
    let r3 = row_container(b, page, 340, 56, 12)?;
    let (back_btn, _) = pill_btn(b, r3, 158, 52, "Back", pal.surface, pal.surface_pressed, pal.text, F24)?;
    let (delete_btn, _) = pill_btn(
        b,
        r3,
        158,
        52,
        "Delete",
        pal.danger,
        pal.danger_pressed,
        WHITE,
        F24,
    )?;

    v.edit_btn = edit_btn;
    v.color_btn = color_btn;
    v.pin_btn = pin_btn;
    v.convert_btn = convert_btn;
    v.save_tmpl_btn = save_tmpl_btn;
    v.back_btn = back_btn;
    v.delete_btn = delete_btn;

    room(b, flush)?;
    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(v)
}

fn checklist_progress_text(note: &Note) -> StrBuf<40> {
    let mut s = StrBuf::new();
    if note.pinned {
        s.push_str("PINNED - ");
    }
    let (done, total) = note.checklist_progress();
    s.push_usize(done);
    s.push_str(" / ");
    s.push_usize(total);
    s.push_str(" done");
    s
}

/// Updates one checklist row and the header progress label in-place after toggling an item.
pub fn refresh_check_item(
    b: &mut Batch,
    v: &NoteView,
    note: &Note,
    idx: usize,
    pal: UiPalette,
) -> Result<(), LvError> {
    if idx >= v.item_count {
        return Ok(());
    }
    let Some(it) = note.item(idx) else { return Ok(()) };
    b.style(v.item_boxes[idx], Prop::BgOpa, 0, if it.done { 255 } else { 0 })?;
    if it.done {
        b.flags(v.item_dots[idx], &[], &[Flag::Hidden])?;
    } else {
        b.flags(v.item_dots[idx], &[Flag::Hidden], &[])?;
    }
    b.style(v.item_labels[idx], Prop::TextColor, 0, if it.done { pal.done_text } else { pal.text })?;
    if v.progress_label != ROOT {
        let prog = checklist_progress_text(note);
        b.text(v.progress_label, prog.as_str())?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. ColorView — 6 Keep-Style Swatches
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct ColorView {
    pub root: Obj,
    pub note_id: u16,
    pub swatches: [Obj; 6],
    pub cancel_btn: Obj,
}

pub fn color_view(
    b: &mut Batch,
    flush: &mut Flush,
    note: &Note,
    pal: UiPalette,
) -> Result<ColorView, LvError> {
    room(b, flush)?;
    let page = fixed_root(b, pal)?;

    let title = b.create(Class::Label, page)?;
    b.size(title, 300, 40)?;
    b.style(title, Prop::TextAlign, 0, 2)?;
    b.style(title, Prop::TextColor, 0, pal.card_accent(note.color))?;
    b.text(title, "Note Color")?;
    b.align(title, Align::TopMid, 0, 56)?;

    let mut swatches = [ROOT; 6];
    let xs: [i16; 2] = [-92, 92];
    let ys: [i16; 3] = [-76, 4, 84];
    for (i, &c) in NoteColor::ALL.iter().enumerate() {
        room(b, flush)?;
        let col = i % 2;
        let row = i / 2;
        let btn = b.create(Class::Btn, page)?;
        b.size(btn, 168, 66)?;
        b.align(btn, Align::Center, xs[col], ys[row])?;
        b.style(btn, Prop::Radius, 0, 24)?;
        b.style(btn, Prop::BgColor, 0, pal.card_bg(c))?;
        b.style(btn, Prop::BgOpa, 0, 255)?;
        b.style(btn, Prop::BgColor, PRESSED, pal.card_pressed(c))?;
        b.style(btn, Prop::BgOpa, PRESSED, 255)?;
        if c == note.color {
            b.style(btn, Prop::BorderWidth, 0, 3)?;
            b.style(btn, Prop::BorderColor, 0, pal.text)?;
        } else {
            b.style(btn, Prop::BorderWidth, 0, 2)?;
            b.style(btn, Prop::BorderColor, 0, pal.card_accent(c))?;
        }
        b.flags(btn, &[], &[Flag::Scrollable])?;
        b.events(btn, &[Ev::Clicked])?;

        let dot = b.create(Class::Obj, btn)?;
        b.size(dot, 24, 24)?;
        b.align(dot, Align::LeftMid, 16, 0)?;
        b.style(dot, Prop::Radius, 0, CIRCLE)?;
        b.style(dot, Prop::BorderWidth, 0, 0)?;
        b.style(dot, Prop::BgColor, 0, pal.card_accent(c))?;
        b.style(dot, Prop::BgOpa, 0, 255)?;
        b.flags(dot, &[], &[Flag::Clickable, Flag::Scrollable])?;

        let lbl = b.create(Class::Label, btn)?;
        b.style(lbl, Prop::TextFont, 0, F24 as i32)?;
        b.style(lbl, Prop::TextColor, 0, pal.text)?;
        b.text(lbl, c.name())?;
        b.align(lbl, Align::LeftMid, 48, 0)?;
        b.flags(lbl, &[], &[Flag::Clickable, Flag::Scrollable])?;

        swatches[i] = btn;
    }

    room(b, flush)?;
    let (cancel_btn, _) = pill_btn(b, page, 160, 50, "Back", pal.surface, pal.surface_pressed, pal.text, F24)?;
    b.align(cancel_btn, Align::Center, 0, 162)?;
    b.flags(page, &[], &[Flag::Hidden])?;

    Ok(ColorView { root: page, note_id: note.id, swatches, cancel_btn })
}

// ---------------------------------------------------------------------------
// 5. ConfirmView — Delete Confirmation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct ConfirmView {
    pub root: Obj,
    pub note_id: u16,
    pub confirm_btn: Obj,
    pub cancel_btn: Obj,
}

pub fn confirm_view(
    b: &mut Batch,
    flush: &mut Flush,
    note: &Note,
    pal: UiPalette,
) -> Result<ConfirmView, LvError> {
    room(b, flush)?;
    let page = fixed_root(b, pal)?;

    let title = b.create(Class::Label, page)?;
    b.size(title, 320, 40)?;
    b.style(title, Prop::TextAlign, 0, 2)?;
    b.style(title, Prop::TextColor, 0, pal.card_accent(NoteColor::Coral))?;
    b.text(title, "Delete note?")?;
    b.align(title, Align::TopMid, 0, 72)?;

    let name = b.create(Class::Label, page)?;
    b.size(name, 340, CONTENT)?;
    b.long_mode(name, LongMode::Wrap)?;
    b.style(name, Prop::TextAlign, 0, 2)?;
    b.style(name, Prop::TextColor, 0, pal.text)?;
    b.text(name, note.display_title())?;
    b.align(name, Align::TopMid, 0, 148)?;

    room(b, flush)?;
    let (cancel_btn, _) = pill_btn(b, page, 156, 74, "Cancel", pal.surface, pal.surface_pressed, pal.text, stock::FONT)?;
    b.align(cancel_btn, Align::TopMid, -88, 286)?;
    let (confirm_btn, _) = pill_btn(b, page, 156, 74, "Delete", pal.danger, pal.danger_pressed, WHITE, stock::FONT)?;
    b.align(confirm_btn, Align::TopMid, 88, 286)?;

    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(ConfirmView { root: page, note_id: note.id, confirm_btn, cancel_btn })
}

// ---------------------------------------------------------------------------
// 6. KeyboardView — Flicker-Free QWERTY + 123/Symbols (NO auto-capitalization)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditField {
    Title,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    /// Editing a text note (shows Title / Body tab switcher).
    TextNote(EditField),
    /// Editing a checklist's title.
    ChecklistTitle,
    /// Adding a new item to a checklist.
    ChecklistItem,
    /// Editing an existing checklist item.
    EditChecklistItem,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyboardView {
    pub root: Obj,
    pub tab_title: Obj,
    pub tab_title_lbl: Obj,
    pub tab_body: Obj,
    pub tab_body_lbl: Obj,
    pub cancel_btn: Obj,
    pub preview: Obj,
    pub keys: [Obj; KEY_COUNT],
    pub key_labels: [Obj; KEY_COUNT],
    pub accent: i32,
    pub pal: UiPalette,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Char(u8),
    ToggleShift,
    ToggleSymbols,
    Backspace,
    Space,
    Save,
}

/// Maps key index `0..KEY_COUNT` to its action without any auto-capitalization side effects.
pub fn key_action(idx: usize, shift: bool, symbols: bool) -> Option<KeyAction> {
    match idx {
        0..=9 => {
            let row = if symbols { ROW0_SYM } else if shift { ROW0_UPPER } else { ROW0_LOWER };
            Some(KeyAction::Char(row[idx]))
        }
        10..=18 => {
            let row = if symbols { ROW1_SYM } else if shift { ROW1_UPPER } else { ROW1_LOWER };
            Some(KeyAction::Char(row[idx - 10]))
        }
        KEY_SHIFT_IDX => {
            if symbols { Some(KeyAction::Char(b'#')) } else { Some(KeyAction::ToggleShift) }
        }
        20..=26 => {
            let row = if symbols { ROW2_SYM } else if shift { ROW2_UPPER } else { ROW2_LOWER };
            Some(KeyAction::Char(row[idx - 20]))
        }
        KEY_DEL_IDX => Some(KeyAction::Backspace),
        KEY_MODE_IDX => Some(KeyAction::ToggleSymbols),
        KEY_DOT_IDX => Some(KeyAction::Char(b'.')),
        KEY_SPACE_IDX => Some(KeyAction::Space),
        KEY_SAVE_IDX => Some(KeyAction::Save),
        _ => None,
    }
}

/// Label text for key `idx` in the current `(shift, symbols)` state.
pub fn key_label_str(idx: usize, shift: bool, symbols: bool, scratch: &mut [u8; 4]) -> &str {
    match idx {
        0..=9 => {
            let row = if symbols { ROW0_SYM } else if shift { ROW0_UPPER } else { ROW0_LOWER };
            scratch[0] = row[idx];
            core::str::from_utf8(&scratch[..1]).unwrap_or("?")
        }
        10..=18 => {
            let row = if symbols { ROW1_SYM } else if shift { ROW1_UPPER } else { ROW1_LOWER };
            scratch[0] = row[idx - 10];
            core::str::from_utf8(&scratch[..1]).unwrap_or("?")
        }
        KEY_SHIFT_IDX => {
            if symbols { "#" } else { "^" }
        }
        20..=26 => {
            let row = if symbols { ROW2_SYM } else if shift { ROW2_UPPER } else { ROW2_LOWER };
            scratch[0] = row[idx - 20];
            core::str::from_utf8(&scratch[..1]).unwrap_or("?")
        }
        KEY_DEL_IDX => "<-",
        KEY_MODE_IDX => {
            if symbols { "abc" } else { "123" }
        }
        KEY_DOT_IDX => ".",
        KEY_SPACE_IDX => "SPACE",
        KEY_SAVE_IDX => "Save",
        _ => "",
    }
}

fn kbd_key(
    b: &mut Batch,
    flush: &mut Flush,
    parent: Obj,
    x: i16,
    y: i16,
    w: i32,
    label: &str,
    fill: i32,
    pressed: i32,
    text_color: i32,
) -> Result<(Obj, Obj), LvError> {
    room(b, flush)?;
    let key = b.create(Class::Btn, parent)?;
    b.size(key, w, KEY_H)?;
    b.align(key, Align::Center, x, y)?;
    b.style(key, Prop::Radius, 0, 12)?;
    b.style(key, Prop::BgColor, 0, fill)?;
    b.style(key, Prop::BgOpa, 0, 255)?;
    b.style(key, Prop::BgColor, PRESSED, pressed)?;
    b.style(key, Prop::BgOpa, PRESSED, 255)?;
    b.style(key, Prop::BorderWidth, 0, 0)?;
    b.flags(key, &[], &[Flag::Scrollable])?;
    b.events(key, &[Ev::Clicked])?;

    let l = b.create(Class::Label, key)?;
    b.style(l, Prop::TextFont, 0, F24 as i32)?;
    b.style(l, Prop::TextColor, 0, text_color)?;
    b.text(l, label)?;
    b.align(l, Align::Center, 0, 0)?;
    b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok((key, l))
}

pub fn keyboard_view(
    b: &mut Batch,
    flush: &mut Flush,
    mode: EditMode,
    text: &str,
    accent: i32,
    pal: UiPalette,
    shift: bool,
    symbols: bool,
) -> Result<KeyboardView, LvError> {
    room(b, flush)?;
    let page = fixed_root(b, pal)?;

    // Top bar at y = -162 (fits cleanly inside the 293 px chord):
    // TextNote: [Title] [Body] [X]   |   Checklist: [Heading] [X]
    let (tab_title, tab_title_lbl, tab_body, tab_body_lbl, cancel_btn) = match mode {
        EditMode::TextNote(active) => {
            let (tt, ttl) = pill_btn(
                b,
                page,
                92,
                38,
                "Title",
                if active == EditField::Title { accent } else { pal.surface },
                pal.surface_pressed,
                if active == EditField::Title { pal.accent_fg } else { pal.text },
                F24,
            )?;
            b.align(tt, Align::Center, -76, -162)?;
            let (tb, tbl) = pill_btn(
                b,
                page,
                92,
                38,
                "Body",
                if active == EditField::Body { accent } else { pal.surface },
                pal.surface_pressed,
                if active == EditField::Body { pal.accent_fg } else { pal.text },
                F24,
            )?;
            b.align(tb, Align::Center, 24, -162)?;
            let (cx, _) = pill_btn(b, page, 44, 38, "x", pal.surface, pal.danger, pal.muted, F24)?;
            b.align(cx, Align::Center, 100, -162)?;
            (tt, ttl, tb, tbl, cx)
        }
        EditMode::ChecklistTitle | EditMode::ChecklistItem | EditMode::EditChecklistItem => {
            let heading = match mode {
                EditMode::ChecklistTitle => "Checklist Title",
                EditMode::ChecklistItem => "New Item",
                _ => "Edit Item",
            };
            let h = b.create(Class::Label, page)?;
            b.size(h, 190, 34)?;
            b.style(h, Prop::TextFont, 0, F24 as i32)?;
            b.style(h, Prop::TextAlign, 0, 2)?;
            b.style(h, Prop::TextColor, 0, accent)?;
            b.text(h, heading)?;
            b.align(h, Align::Center, -22, -162)?;
            let (cx, _) = pill_btn(b, page, 44, 38, "x", pal.surface, pal.danger, pal.muted, F24)?;
            b.align(cx, Align::Center, 100, -162)?;
            (ROOT, ROOT, ROOT, ROOT, cx)
        }
    };

    // Text preview box (360 x 96 px), centered at y = -84
    room(b, flush)?;
    let box_obj = b.create(Class::Obj, page)?;
    b.size(box_obj, 360, 96)?;
    b.align(box_obj, Align::Center, 0, -84)?;
    b.style(box_obj, Prop::Radius, 0, 20)?;
    b.style(box_obj, Prop::BgColor, 0, pal.surface)?;
    b.style(box_obj, Prop::BgOpa, 0, 255)?;
    b.style(box_obj, Prop::BorderWidth, 0, 2)?;
    b.style(box_obj, Prop::BorderColor, 0, accent)?;
    b.style(box_obj, Prop::PadTop, 0, 8)?;
    b.style(box_obj, Prop::PadBottom, 0, 8)?;
    b.style(box_obj, Prop::PadLeft, 0, 14)?;
    b.style(box_obj, Prop::PadRight, 0, 14)?;
    b.flags(box_obj, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let preview = b.create(Class::Label, box_obj)?;
    b.size(preview, 332, 80)?;
    b.long_mode(preview, LongMode::Wrap)?;
    b.style(preview, Prop::TextFont, 0, F24 as i32)?;
    b.style(preview, Prop::TextAlign, 0, 1)?;
    b.align(preview, Align::TopLeft, 0, 0)?;
    b.flags(preview, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let mut keys = [ROOT; KEY_COUNT];
    let mut key_labels = [ROOT; KEY_COUNT];
    let mut scratch = [0u8; 4];

    for i in 0..10 {
        let x = ((i as i32 * 2 - 9) * (KEY_W + KEY_GAP)) / 2;
        let lbl = key_label_str(i, shift, symbols, &mut scratch);
        let (k, l) = kbd_key(b, flush, page, x as i16, KEY_Y[0], KEY_W, lbl, pal.surface, pal.surface_pressed, pal.text)?;
        keys[i] = k;
        key_labels[i] = l;
    }

    for i in 0..9 {
        let idx = 10 + i;
        let x = ((i as i32 * 2 - 8) * (KEY_W + KEY_GAP)) / 2;
        let lbl = key_label_str(idx, shift, symbols, &mut scratch);
        let (k, l) = kbd_key(b, flush, page, x as i16, KEY_Y[1], KEY_W, lbl, pal.surface, pal.surface_pressed, pal.text)?;
        keys[idx] = k;
        key_labels[idx] = l;
    }

    // Row 2: [^] [z..m] [<-] (Backspace right next to 'm'!)
    {
        let lbl = key_label_str(KEY_SHIFT_IDX, shift, symbols, &mut scratch);
        let fill = if !symbols && shift { accent } else { pal.key_fn };
        let fg = if !symbols && shift { pal.accent_fg } else { pal.text };
        let (k, l) = kbd_key(b, flush, page, -164, KEY_Y[2], 38, lbl, fill, pal.surface_pressed, fg)?;
        keys[KEY_SHIFT_IDX] = k;
        key_labels[KEY_SHIFT_IDX] = l;
    }
    for i in 0..7 {
        let idx = 20 + i;
        let x = -117 + (i as i16) * 39;
        let lbl = key_label_str(idx, shift, symbols, &mut scratch);
        let (k, l) = kbd_key(b, flush, page, x, KEY_Y[2], 36, lbl, pal.surface, pal.surface_pressed, pal.text)?;
        keys[idx] = k;
        key_labels[idx] = l;
    }
    {
        let lbl = key_label_str(KEY_DEL_IDX, shift, symbols, &mut scratch);
        let (k, l) = kbd_key(b, flush, page, 164, KEY_Y[2], 42, lbl, pal.key_fn, pal.surface_pressed, pal.text)?;
        keys[KEY_DEL_IDX] = k;
        key_labels[KEY_DEL_IDX] = l;
    }

    // Row 3: [123] [.] [SPACE] [Save]
    let row3: [(usize, i16, i32, i32, i32); 4] = [
        (KEY_MODE_IDX, -104, 48, pal.key_fn, pal.text),
        (KEY_DOT_IDX, -58, 34, pal.surface, pal.text),
        (KEY_SPACE_IDX, 10, 92, pal.surface, pal.text),
        (KEY_SAVE_IDX, 96, 66, accent, pal.accent_fg),
    ];
    for (idx, x, w, fill, fg) in row3 {
        let lbl = key_label_str(idx, shift, symbols, &mut scratch);
        let (k, l) = kbd_key(b, flush, page, x, KEY_Y[3], w, lbl, fill, pal.surface_pressed, fg)?;
        keys[idx] = k;
        key_labels[idx] = l;
    }

    let kv = KeyboardView {
        root: page,
        tab_title,
        tab_title_lbl,
        tab_body,
        tab_body_lbl,
        cancel_btn,
        preview,
        keys,
        key_labels,
        accent,
        pal,
    };
    room(b, flush)?;
    update_preview(b, &kv, mode, text)?;
    b.flags(page, &[], &[Flag::Hidden])?;
    Ok(kv)
}

/// Formats the keyboard preview text with a trailing `_` cursor, strictly <= 124 bytes.
pub fn format_preview(text: &str) -> StrBuf<124> {
    let mut out = StrBuf::new();
    const TAIL_LIMIT: usize = 112;
    if text.len() <= TAIL_LIMIT {
        out.push_str(text);
    } else {
        let mut start = text.len() - TAIL_LIMIT;
        while start < text.len() && !text.is_char_boundary(start) {
            start += 1;
        }
        out.push_str("...");
        out.push_str(&text[start..]);
    }
    out.push_byte(b'_');
    out
}

/// Updates the keyboard's preview box in-place (zero flicker).
pub fn update_preview(b: &mut Batch, kv: &KeyboardView, mode: EditMode, text: &str) -> Result<(), LvError> {
    if text.is_empty() {
        let hint = match mode {
            EditMode::TextNote(EditField::Title) | EditMode::ChecklistTitle => "Type title...",
            EditMode::TextNote(EditField::Body) => "Type note...",
            EditMode::ChecklistItem | EditMode::EditChecklistItem => "Type item...",
        };
        b.style(kv.preview, Prop::TextColor, 0, kv.pal.muted)?;
        b.text(kv.preview, hint)
    } else {
        let shown = format_preview(text);
        b.style(kv.preview, Prop::TextColor, 0, kv.pal.text)?;
        b.text(kv.preview, shown.as_str())
    }
}

/// Updates keyboard key labels & Shift highlight in-place when toggling Shift or `123`/`abc` (zero flicker).
pub fn update_key_labels(
    b: &mut Batch,
    flush: &mut Flush,
    kv: &KeyboardView,
    shift: bool,
    symbols: bool,
) -> Result<(), LvError> {
    let mut scratch = [0u8; 4];
    for idx in 0..=KEY_MODE_IDX {
        room(b, flush)?;
        let lbl = key_label_str(idx, shift, symbols, &mut scratch);
        b.text(kv.key_labels[idx], lbl)?;
    }
    room(b, flush)?;
    let shift_on = !symbols && shift;
    b.style(kv.keys[KEY_SHIFT_IDX], Prop::BgColor, 0, if shift_on { kv.accent } else { kv.pal.key_fn })?;
    b.style(
        kv.key_labels[KEY_SHIFT_IDX],
        Prop::TextColor,
        0,
        if shift_on { kv.pal.accent_fg } else { kv.pal.text },
    )?;
    Ok(())
}

/// Updates the Title / Body tab highlight in-place when switching fields on a TextNote keyboard.
pub fn update_tabs(b: &mut Batch, kv: &KeyboardView, active: EditField) -> Result<(), LvError> {
    if kv.tab_title == ROOT || kv.tab_body == ROOT {
        return Ok(());
    }
    let title_on = active == EditField::Title;
    b.style(kv.tab_title, Prop::BgColor, 0, if title_on { kv.accent } else { kv.pal.surface })?;
    b.style(kv.tab_title_lbl, Prop::TextColor, 0, if title_on { kv.pal.accent_fg } else { kv.pal.text })?;
    b.style(kv.tab_body, Prop::BgColor, 0, if title_on { kv.pal.surface } else { kv.accent })?;
    b.style(kv.tab_body_lbl, Prop::TextColor, 0, if title_on { kv.pal.text } else { kv.pal.accent_fg })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    const FONTS_MASK: u8 = 0b11;

    fn batch() -> Batch {
        Batch::with_buf(Box::leak(Box::new([0u8; BUF])))
    }

    fn run_validated<T>(
        t: &mut Table,
        b: &mut Batch,
        build: impl FnOnce(&mut Batch, &mut Flush) -> Result<T, LvError>,
    ) -> T {
        let mut flush = |b: &mut Batch| -> Result<(), LvError> {
            if !b.bytes().is_empty() {
                assert_eq!(lvcmd::validate(b.bytes(), t, FONTS_MASK), Ok(()));
                for r in lvcmd::records(b.bytes()) {
                    lvcmd::apply(t, &r.unwrap());
                }
                b.clear();
            }
            Ok(())
        };
        let out = build(b, &mut flush).unwrap();
        flush(b).unwrap();
        out
    }

    #[test]
    fn fonts_validate_against_firmware_loader() {
        let mut b = batch();
        fonts(&mut b).unwrap();
        assert_eq!(lvcmd::validate(b.bytes(), &Table::new(), 0), Ok(()));
    }

    #[test]
    fn all_screens_validate_within_firmware_budgets_and_free_handles() {
        let mut t = Table::new();
        let mut b = batch();
        run_validated(&mut t, &mut b, |b, _| theme(b));

        // 0. PageView (empty & full 20 notes)
        let empty = Model::new();
        let pv0 = run_validated(&mut t, &mut b, |b, f| page_view(b, f, &empty));
        assert_eq!(pv0.count, 0);
        run_validated(&mut t, &mut b, |b, _| leave(b, pv0.root));

        let mut m = Model::new();
        m.init_default_templates();
        m.seed_demo();
        while m.count < MAX_NOTES {
            let Some(idx) = m.create_note(NoteKind::Text, NoteColor::Lavender, "Extra note") else {
                break;
            };
            m.notes[idx].pinned = true; // worst-case object count: every card has a PIN badge!
            m.notes[idx].set_text_body("Some body content to preview");
        }

        for &(light_mode, accent_color, large_text) in &[
            (false, NoteColor::Amber, false),
            (true, NoteColor::Sky, true),
        ] {
            m.settings.light_mode = light_mode;
            m.settings.accent_color = accent_color;
            m.settings.large_text = large_text;
            let pal = m.settings.palette();

            let pv = run_validated(&mut t, &mut b, |b, f| page_view(b, f, &m));
            assert_eq!(pv.count, m.count.min(MAX_VISIBLE_CARDS));
            run_validated(&mut t, &mut b, |b, _| leave(b, pv.root));

            // 1. HomeView (all filters, on_page = true with worst-case pinned notes)
            for flt in [Filter::All, Filter::Pinned, Filter::Lists] {
                let hv = run_validated(&mut t, &mut b, |b, f| home_view(b, f, &m, flt, true));
                run_validated(&mut t, &mut b, |b, _| leave(b, hv.root));
            }

            // 2. TemplateView & SettingsView
            let tv = run_validated(&mut t, &mut b, |b, f| template_view(b, f, &m));
            run_validated(&mut t, &mut b, |b, _| leave(b, tv.root));
            let sv = run_validated(&mut t, &mut b, |b, f| settings_view(b, f, &m));
            run_validated(&mut t, &mut b, |b, _| leave(b, sv.root));

            // 3. Text NoteView with maximum 240-byte body
            let mut long_note = Note::empty();
            long_note.id = 99;
            long_note.pinned = true;
            long_note.set_title("Long note title");
            long_note.set_text_body(&"word ".repeat(48));
            let nv = run_validated(&mut t, &mut b, |b, f| note_view(b, f, &long_note, m.settings));
            run_validated(&mut t, &mut b, |b, _| leave(b, nv.root));

            // 4. Checklist NoteView with maximum 12 items + in-place toggle
            let mut cl = Note::empty();
            cl.id = 100;
            cl.kind = NoteKind::Checklist;
            cl.color = NoteColor::Mint;
            cl.set_title("Full checklist");
            for i in 0..MAX_CHECK_ITEMS {
                assert!(cl.add_item("short item", i % 2 == 0));
            }
            let clv = run_validated(&mut t, &mut b, |b, f| note_view(b, f, &cl, m.settings));
            assert_eq!(clv.item_count, MAX_CHECK_ITEMS);
            cl.toggle_item(0);
            run_validated(&mut t, &mut b, |b, _| refresh_check_item(b, &clv, &cl, 0, pal));
            run_validated(&mut t, &mut b, |b, _| leave(b, clv.root));

            // 5. ColorView & ConfirmView
            let cv = run_validated(&mut t, &mut b, |b, f| color_view(b, f, &cl, pal));
            run_validated(&mut t, &mut b, |b, _| leave(b, cv.root));
            let cfv = run_validated(&mut t, &mut b, |b, f| confirm_view(b, f, &cl, pal));
            run_validated(&mut t, &mut b, |b, _| leave(b, cfv.root));

            // 6. KeyboardView (TextNote + EditChecklistItem)
            let kv = run_validated(&mut t, &mut b, |b, f| {
                keyboard_view(
                    b,
                    f,
                    EditMode::TextNote(EditField::Body),
                    &"a".repeat(240),
                    pal.accent,
                    pal,
                    false,
                    false,
                )
            });
            run_validated(&mut t, &mut b, |b, _| update_tabs(b, &kv, EditField::Title));
            run_validated(&mut t, &mut b, |b, f| update_key_labels(b, f, &kv, true, false));
            run_validated(&mut t, &mut b, |b, f| update_key_labels(b, f, &kv, false, true));
            run_validated(&mut t, &mut b, |b, _| {
                update_preview(b, &kv, EditMode::TextNote(EditField::Body), &"z".repeat(240))
            });
            run_validated(&mut t, &mut b, |b, _| leave(b, kv.root));

            let kv2 = run_validated(&mut t, &mut b, |b, f| {
                keyboard_view(
                    b,
                    f,
                    EditMode::EditChecklistItem,
                    "milk",
                    pal.card_accent(NoteColor::Mint),
                    pal,
                    false,
                    false,
                )
            });
            run_validated(&mut t, &mut b, |b, _| leave(b, kv2.root));
        }

        // Verify zero leaked handles
        assert_eq!(b.create(Class::Obj, ROOT), Ok(Obj(1)));
    }

    #[test]
    fn keyboard_never_auto_capitalizes_and_maps_all_keys() {
        assert_eq!(key_action(0, false, false), Some(KeyAction::Char(b'q')));
        assert_eq!(key_action(10, false, false), Some(KeyAction::Char(b'a')));
        assert_eq!(key_action(20, false, false), Some(KeyAction::Char(b'z')));
        assert_eq!(key_action(KEY_SHIFT_IDX, false, false), Some(KeyAction::ToggleShift));
        assert_eq!(key_action(0, true, false), Some(KeyAction::Char(b'Q')));
        assert_eq!(key_action(0, false, true), Some(KeyAction::Char(b'1')));
        assert_eq!(key_action(KEY_SHIFT_IDX, false, true), Some(KeyAction::Char(b'#')));
        assert_eq!(key_action(KEY_MODE_IDX, false, true), Some(KeyAction::ToggleSymbols));
        assert_eq!(key_action(KEY_DEL_IDX, false, false), Some(KeyAction::Backspace));
        assert_eq!(key_action(KEY_SPACE_IDX, false, false), Some(KeyAction::Space));
        assert_eq!(key_action(KEY_SAVE_IDX, false, false), Some(KeyAction::Save));
    }

    #[test]
    fn split_body_and_preview_never_exceed_lvgl_128_byte_limit() {
        let s = "hello ".repeat(40);
        let (a, b) = split_body_chunks(&s);
        assert!(a.len() <= 120);
        assert!(b.len() <= 120);
        assert!(!a.is_empty() && !b.is_empty());

        let prev = format_preview(&s);
        assert!(prev.as_str().len() <= 124);
        assert!(prev.as_str().starts_with("..."));
        assert!(prev.as_str().ends_with('_'));
    }
}
