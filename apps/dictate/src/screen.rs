//! Dictate's LVGL screens: stock widgets, the system font and native scrolling for history and notes.

use crate::model::{ErrorKind, Model, Phase, Save, Screen};
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock;
use cmf_wp2_app::{Event, LV};

pub const FONT_UI: u8 = stock::FONT;
pub const FONT_SMALL: u8 = 1;

const CLICKED: i16 = 7;
const PRESSED: i16 = 1;
const RELEASED: i16 = 8;

const DANGER: i32 = 0xFAA8;
const GOOD: i32 = 0x3EED;
const ACCENT_PRESSED: i32 = 0xC8A2;

const ROW_H: i32 = 112;
const BODY_W: i32 = 390;
const MAX_BINDINGS: usize = 24;
const ROW_BUDGET: usize = 560;
const TEXT_BUDGET: usize = 260;
const BUTTON_BUDGET: usize = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    Nothing,
    TalkDown,
    TalkUp,
    NewNote,
    History,
    Row(usize),
    Previous,
    Next,
    Done,
    Delete,
    Cancel,
    ConfirmDelete,
    Retry,
    ReaderRetry,
    LoadPrev,
    LoadMore,
}

#[derive(Clone, Copy)]
struct Binding {
    handle: u16,
    input: Input,
}

pub struct Ui {
    pub root: Obj,
    pub chrome: Obj,
    pub talk: Obj,
    pub talk_label: Obj,
    pub elapsed: Obj,
    pub arc: Obj,
    bindings: [Binding; MAX_BINDINGS],
    count: u8,
}

impl Ui {
    fn new(root: Obj) -> Ui {
        Ui {
            root,
            chrome: Obj(0),
            talk: Obj(0),
            talk_label: Obj(0),
            elapsed: Obj(0),
            arc: Obj(0),
            bindings: [Binding {
                handle: 0,
                input: Input::Nothing,
            }; MAX_BINDINGS],
            count: 0,
        }
    }

    fn bind(&mut self, obj: Obj, input: Input) {
        if (self.count as usize) < MAX_BINDINGS {
            let at = self.count as usize;
            self.bindings[at] = Binding {
                handle: obj.0,
                input,
            };
            self.count += 1;
        }
    }
}

type Flush<'a> = dyn FnMut(&mut Batch) -> Result<(), LvError> + 'a;

fn open_fonts_with(b: &mut Batch, flush: &mut Flush<'_>) -> Result<(), LvError> {
    b.font(FONT_UI, stock::SYSTEM_FONT)?;
    flush(b)?;
    b.font(FONT_SMALL, StockFont::F18M)?;
    flush(b)?;
    stock::theme(b)?;
    flush(b)
}

pub fn open_fonts(b: &mut Batch, lv: &Lv) -> Result<(), LvError> {
    let mut flush = |b: &mut Batch| b.submit(lv);
    open_fonts_with(b, &mut flush)
}

fn show_with(
    b: &mut Batch,
    flush: &mut Flush<'_>,
    old: &mut Option<Ui>,
    m: &Model,
) -> Result<(), LvError> {
    if m.screen == Screen::Recording
        && old.as_ref().is_some_and(|ui| ui.talk.0 != 0)
    {
        let prev = old.take().unwrap();
        let ui = recording_in_place(b, flush, prev, m)?;
        flush(b)?;
        *old = Some(ui);
        return Ok(());
    }
    if let Some(ui) = old.take() {
        b.del(ui.root)?;
        flush(b)?;
    }
    let ui = match m.screen {
        Screen::Home => home(b, flush, m)?,
        Screen::Recording => recording(b, flush, m)?,
        Screen::Processing => processing(b, flush, m)?,
        Screen::Result => result(b, flush, m)?,
        Screen::Error => error(b, flush, m)?,
        Screen::History => history(b, flush, m)?,
        Screen::ConfirmDelete => confirm(b, flush, m)?,
    };
    flush(b)?;
    *old = Some(ui);
    Ok(())
}

pub fn show(b: &mut Batch, lv: &Lv, old: &mut Option<Ui>, m: &Model) -> Result<(), LvError> {
    let mut flush = |b: &mut Batch| b.submit(lv);
    show_with(b, &mut flush, old, m)
}

fn room(b: &mut Batch, flush: &mut Flush<'_>, needed: usize) -> Result<(), LvError> {
    if b.bytes().len() + needed > BUF {
        flush(b)?;
    }
    Ok(())
}

pub fn input(ui: &Ui, e: &Event) -> Option<Input> {
    if e.kind != LV || e.x < 0 {
        return None;
    }
    let handle = e.x as u16;
    if ui.talk.0 != 0 && handle == ui.talk.0 {
        return match e.y {
            PRESSED => Some(Input::TalkDown),
            RELEASED => Some(Input::TalkUp),
            _ => None,
        };
    }
    if e.y != CLICKED {
        return None;
    }
    ui.bindings[..ui.count as usize]
        .iter()
        .find(|b| b.handle == handle)
        .map(|b| b.input)
}

struct Text {
    buf: [u8; 96],
    len: usize,
}

impl Text {
    const fn new() -> Text {
        Text {
            buf: [0; 96],
            len: 0,
        }
    }

    fn push(&mut self, s: &str) {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
    }

    fn u32(&mut self, mut n: u32) {
        let mut b = [0u8; 10];
        let mut i = b.len();
        loop {
            i -= 1;
            b[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if let Ok(s) = core::str::from_utf8(&b[i..]) {
            self.push(s);
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

fn clip(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn plain_page(b: &mut Batch) -> Result<Obj, LvError> {
    let p = b.create(Class::Obj, ROOT)?;
    b.size(p, stock::SCREEN, stock::SCREEN)?;
    for prop in [
        Prop::PadTop,
        Prop::PadBottom,
        Prop::PadLeft,
        Prop::PadRight,
        Prop::BorderWidth,
        Prop::Radius,
        Prop::BgOpa,
    ] {
        b.style(p, prop, 0, 0)?;
    }
    b.flags(p, &[], &[Flag::Scrollable])?;
    Ok(p)
}

fn chrome_layer(b: &mut Batch, parent: Obj) -> Result<Obj, LvError> {
    let c = b.create(Class::Obj, parent)?;
    b.size(c, stock::SCREEN, stock::SCREEN)?;
    for prop in [
        Prop::PadTop,
        Prop::PadBottom,
        Prop::PadLeft,
        Prop::PadRight,
        Prop::BorderWidth,
        Prop::Radius,
        Prop::BgOpa,
    ] {
        b.style(c, prop, 0, 0)?;
    }
    b.flags(c, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(c)
}

fn label(
    b: &mut Batch,
    parent: Obj,
    text: &str,
    w: i32,
    h: i32,
    font: u8,
    color: i32,
) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.size(l, w, h)?;
    if font != FONT_UI {
        b.style(l, Prop::TextFont, 0, font as i32)?;
    }
    if color != stock::WHITE {
        b.style(l, Prop::TextColor, 0, color)?;
    }
    b.text(l, clip(text, 128))?;
    Ok(l)
}

fn centered(
    b: &mut Batch,
    parent: Obj,
    text: &str,
    w: i32,
    h: i32,
    font: u8,
    color: i32,
    align: Align,
    y: i16,
) -> Result<Obj, LvError> {
    let l = column_label(b, parent, text, w, h, font, color)?;
    b.align(l, align, 0, y)?;
    Ok(l)
}

fn column_label(
    b: &mut Batch,
    parent: Obj,
    text: &str,
    w: i32,
    h: i32,
    font: u8,
    color: i32,
) -> Result<Obj, LvError> {
    let l = label(b, parent, text, w, h, font, color)?;
    b.style(l, Prop::TextAlign, 0, 2)?;
    Ok(l)
}

fn button(
    b: &mut Batch,
    parent: Obj,
    text: &str,
    w: i32,
    h: i32,
    bg: i32,
    fg: i32,
    font: u8,
) -> Result<Obj, LvError> {
    let o = b.create(Class::Obj, parent)?;
    b.size(o, w, h)?;
    b.style(o, Prop::Radius, 0, stock::CIRCLE)?;
    b.style(o, Prop::BgColor, 0, bg)?;
    b.style(o, Prop::BgOpa, 0, 255)?;
    b.style(o, Prop::BgColor, stock::PRESSED, stock::ROW_PRESSED)?;
    b.style(o, Prop::BorderWidth, 0, 0)?;
    b.flags(o, &[Flag::Clickable], &[Flag::Scrollable])?;
    b.events(o, &[Ev::Clicked])?;
    let l = b.create(Class::Label, o)?;
    b.align(l, Align::Center, 0, 0)?;
    b.style(l, Prop::TextColor, 0, fg)?;
    if font != FONT_UI {
        b.style(l, Prop::TextFont, 0, font as i32)?;
    }
    b.text(l, clip(text, 128))?;
    Ok(o)
}

fn history_label(n: u8) -> Text {
    let mut t = Text::new();
    t.push("History");
    if n > 0 {
        t.push(" (");
        t.u32(n as u32);
        t.push(")");
    }
    t
}

fn elapsed(samples: u32) -> Text {
    let ms = samples / 8;
    let mut t = Text::new();
    t.u32(ms / 1000);
    t.push(".");
    t.u32(ms / 100 % 10);
    t.push("s");
    t
}

fn home(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let page = plain_page(b)?;
    let mut ui = Ui::new(page);
    let chrome = chrome_layer(b, page)?;
    ui.chrome = chrome;
    let title = centered(
        b,
        chrome,
        "Dictate",
        320,
        40,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        38,
    )?;
    let _ = title;
    if let Some(entry) = m.selected_entry() {
        centered(
            b,
            chrome,
            "Hold to append",
            360,
            34,
            FONT_UI,
            stock::WHITE,
            Align::TopMid,
            84,
        )?;
        let transcript = core::str::from_utf8(&m.text[..m.text_len])
            .unwrap_or("")
            .trim();
        let preview = if transcript.is_empty() {
            entry.preview()
        } else {
            transcript
        };
        let p = centered(
            b,
            chrome,
            preview,
            330,
            28,
            FONT_SMALL,
            stock::GREY,
            Align::TopMid,
            116,
        )?;
        b.long_mode(p, LongMode::Dot)?;
    } else {
        centered(
            b,
            chrome,
            "Speak, then release",
            340,
            34,
            FONT_UI,
            stock::GREY,
            Align::TopMid,
            92,
        )?;
    }

    room(b, flush, 500)?;
    let talk = b.create(Class::Obj, page)?;
    b.size(talk, 164, 164)?;
    b.align(talk, Align::Center, 0, -5)?;
    b.style(talk, Prop::Radius, 0, stock::CIRCLE)?;
    b.style(talk, Prop::BgColor, 0, stock::ACCENT)?;
    b.style(talk, Prop::BgOpa, 0, 255)?;
    b.style(talk, Prop::BgColor, stock::PRESSED, ACCENT_PRESSED)?;
    b.style(talk, Prop::BorderWidth, 0, 0)?;
    b.flags(talk, &[Flag::Clickable], &[Flag::Scrollable])?;
    b.events(talk, &[Ev::Pressed, Ev::Released])?;
    let hold = b.create(Class::Label, talk)?;
    b.align(hold, Align::Center, 0, 0)?;
    b.style(hold, Prop::TextColor, 0, stock::BLACK)?;
    b.text(hold, "HOLD")?;
    ui.talk = talk;
    ui.talk_label = hold;

    if m.selected.is_some() {
        room(b, flush, BUTTON_BUDGET)?;
        let new_note = button(
            b,
            chrome,
            "New note",
            200,
            52,
            stock::ROW_BG,
            stock::WHITE,
            FONT_UI,
        )?;
        b.align(new_note, Align::TopMid, 0, 314)?;
        ui.bind(new_note, Input::NewNote);
    }

    room(b, flush, BUTTON_BUDGET)?;
    let history = history_label(m.history.len);
    let history_button = button(
        b,
        chrome,
        history.as_str(),
        200,
        52,
        stock::ROW_BG,
        stock::WHITE,
        FONT_UI,
    )?;
    b.align(history_button, Align::TopMid, 0, 372)?;
    ui.bind(history_button, Input::History);
    Ok(ui)
}

fn recording_in_place(
    b: &mut Batch,
    flush: &mut Flush<'_>,
    prev: Ui,
    m: &Model,
) -> Result<Ui, LvError> {
    if prev.chrome.0 != 0 {
        b.del(prev.chrome)?;
        flush(b)?;
    }
    let mut ui = Ui::new(prev.root);
    ui.talk = prev.talk;
    ui.talk_label = prev.talk_label;

    room(b, flush, 200)?;
    b.align(ui.talk, Align::Center, 0, 0)?;
    if ui.talk_label.0 != 0 {
        b.text(ui.talk_label, "Speak")?;
    }

    let chrome = chrome_layer(b, ui.root)?;
    ui.chrome = chrome;
    centered(
        b,
        chrome,
        "Listening",
        360,
        40,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        44,
    )?;
    let t = elapsed(m.samples);
    let text = core::str::from_utf8(&t.buf[..t.len]).unwrap_or("");
    ui.elapsed = centered(
        b,
        chrome,
        text,
        260,
        42,
        FONT_UI,
        stock::WHITE,
        Align::TopMid,
        84,
    )?;
    room(b, flush, 600)?;
    let arc = b.create(Class::Arc, chrome)?;
    b.size(arc, 230, 230)?;
    b.align(arc, Align::Center, 0, 0)?;
    b.flags(arc, &[], &[Flag::Clickable, Flag::Scrollable])?;
    stock::arc(b, arc, 12)?;
    let value = (m.samples.min(crate::model::MAX_SAMPLES) * 100 / crate::model::MAX_SAMPLES) as i32;
    b.value(arc, value.clamp(0, 100), false)?;
    ui.arc = arc;
    centered(
        b,
        chrome,
        "Release to transcribe",
        320,
        28,
        FONT_SMALL,
        stock::GREY,
        Align::TopMid,
        360,
    )?;
    Ok(ui)
}

fn recording(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let page = plain_page(b)?;
    let mut ui = Ui::new(page);
    centered(
        b,
        page,
        "Listening",
        360,
        40,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        44,
    )?;
    let t = elapsed(m.samples);
    let text = core::str::from_utf8(&t.buf[..t.len]).unwrap_or("");
    ui.elapsed = centered(
        b,
        page,
        text,
        260,
        42,
        FONT_UI,
        stock::WHITE,
        Align::TopMid,
        84,
    )?;
    room(b, flush, 600)?;
    let arc = b.create(Class::Arc, page)?;
    b.size(arc, 230, 230)?;
    b.align(arc, Align::Center, 0, 0)?;
    b.flags(arc, &[], &[Flag::Clickable, Flag::Scrollable])?;
    stock::arc(b, arc, 12)?;
    let value = (m.samples.min(crate::model::MAX_SAMPLES) * 100 / crate::model::MAX_SAMPLES) as i32;
    b.value(arc, value.clamp(0, 100), false)?;
    let speak = b.create(Class::Label, arc)?;
    b.align(speak, Align::Center, 0, 0)?;
    b.text(speak, "Speak")?;
    ui.arc = arc;
    centered(
        b,
        page,
        "Release to transcribe",
        320,
        28,
        FONT_SMALL,
        stock::GREY,
        Align::TopMid,
        360,
    )?;
    Ok(ui)
}

fn processing(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let page = plain_page(b)?;
    let ui = Ui::new(page);
    centered(
        b,
        page,
        "Dictate",
        320,
        40,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        44,
    )?;
    room(b, flush, 600)?;
    let arc = b.create(Class::Arc, page)?;
    b.size(arc, 190, 190)?;
    b.align(arc, Align::Center, 0, -4)?;
    stock::arc(b, arc, 12)?;
    b.value(arc, 60, false)?;
    let dots = b.create(Class::Label, arc)?;
    b.align(dots, Align::Center, 0, 0)?;
    b.text(dots, "...")?;
    let (title, sub) = match m.phase {
        Phase::Starting => ("Connecting...", "Waiting for your phone"),
        Phase::Ending => ("Sending...", "Uploading your audio"),
        Phase::Finishing => ("Transcribing...", "This can take a moment"),
        _ => ("Working...", "Please wait"),
    };
    centered(
        b,
        page,
        title,
        340,
        40,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        310,
    )?;
    centered(
        b,
        page,
        sub,
        340,
        28,
        FONT_SMALL,
        stock::GREY,
        Align::TopMid,
        350,
    )?;
    Ok(ui)
}

fn error_text(e: ErrorKind) -> (&'static str, &'static [&'static str]) {
    match e {
        ErrorKind::Mic => (
            "Mic unavailable",
            &["The microphone could", "not start. Close other", "apps and try again."],
        ),
        ErrorKind::TooShort => (
            "Too short",
            &["Hold the button and", "speak for at least", "one second."],
        ),
        ErrorKind::NoSpeech => (
            "No speech",
            &["We couldn't hear any", "words. Hold and speak", "clearly, then release."],
        ),
        ErrorKind::NoPhone => (
            "No phone",
            &["Open FMC Companion", "on your phone and", "try again."],
        ),
        ErrorKind::Ask => (
            "Allow on phone",
            &["Tap Allow in", "FMC Companion,", "then tap Retry."],
        ),
        ErrorKind::Denied => (
            "Not allowed",
            &["Turn on Dictation for", "this app in", "FMC Companion, then", "tap Retry."],
        ),
        ErrorKind::UpdateCompanion => (
            "Update FMC Companion",
            &["Install the latest version", "on your phone."],
        ),
        ErrorKind::Unavailable => (
            "Phone unavailable",
            &["Check that your phone", "is nearby and", "FMC Companion is open,", "then tap Retry."],
        ),
        ErrorKind::TooLarge => (
            "Too long",
            &["That recording was", "too long. Try a", "shorter message."],
        ),
        ErrorKind::BadRequest => (
            "Request failed",
            &["FMC Companion could", "not process the audio.", "Try again."],
        ),
        ErrorKind::Timeout => (
            "Timed out",
            &["The phone took too long", "to answer. Check your", "connection and retry."],
        ),
        ErrorKind::Protocol => (
            "Phone error",
            &["FMC Companion sent an", "unexpected reply. Update", "it and try again."],
        ),
        ErrorKind::Conflict => (
            "Note changed",
            &["The note changed on your", "phone. Try saving again."],
        ),
        ErrorKind::NotFound => (
            "Note not found",
            &["It may have been deleted", "on your phone."],
        ),
        ErrorKind::None => ("Something went wrong", &["Try again."]),
    }
}

fn error(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let page = plain_page(b)?;
    let mut ui = Ui::new(page);
    room(b, flush, 500)?;
    let badge = b.create(Class::Obj, page)?;
    b.size(badge, 56, 56)?;
    b.align(badge, Align::TopMid, 0, 58)?;
    b.style(badge, Prop::Radius, 0, stock::CIRCLE)?;
    b.style(badge, Prop::BgColor, 0, DANGER)?;
    b.style(badge, Prop::BgOpa, 0, 255)?;
    b.style(badge, Prop::BorderWidth, 0, 0)?;
    let bang = b.create(Class::Label, badge)?;
    b.align(bang, Align::Center, 0, 0)?;
    b.text(bang, "!")?;
    let (title, body) = error_text(m.error);
    centered(
        b,
        page,
        title,
        380,
        38,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        126,
    )?;
    for (i, line) in body.iter().enumerate() {
        centered(
            b,
            page,
            line,
            340,
            28,
            FONT_SMALL,
            stock::WHITE,
            Align::TopMid,
            176 + i as i16 * 30,
        )?;
    }
    room(b, flush, BUTTON_BUDGET)?;
    let retry = m.can_retry();
    let text = if retry {
        "Retry"
    } else if m.error_back() == Screen::History {
        "Back"
    } else {
        "Done"
    };
    let bg = if retry { stock::ACCENT } else { stock::ROW_BG };
    let fg = if retry { stock::BLACK } else { stock::WHITE };
    let action = button(b, page, text, 190, 62, bg, fg, FONT_UI)?;
    b.align(action, Align::BottomMid, 0, -74)?;
    ui.bind(action, if retry { Input::Retry } else { Input::Done });
    Ok(ui)
}

fn text_chunks(b: &mut Batch, flush: &mut Flush<'_>, parent: Obj, text: &[u8]) -> Result<usize, LvError> {
    if core::str::from_utf8(text).is_err() {
        return Ok(0);
    }
    let mut at = 0usize;
    let mut count = 0usize;
    while at < text.len() {
        let mut end = (at + 128).min(text.len());
        while end > at && core::str::from_utf8(&text[at..end]).is_err() {
            end -= 1;
        }
        if end == at {
            break;
        }
        room(b, flush, TEXT_BUDGET)?;
        let chunk = core::str::from_utf8(&text[at..end]).unwrap_or("");
        let l = b.create(Class::Label, parent)?;
        b.size(l, BODY_W, CONTENT)?;
        b.text(l, chunk)?;
        at = end;
        count += 1;
    }
    Ok(count)
}

fn save_text(save: Save, error: ErrorKind) -> (&'static str, i32) {
    match save {
        Save::Pending => ("Saving to history...", stock::GREY),
        Save::Saved => ("Saved to Markdown", GOOD),
        Save::Failed => match error {
            ErrorKind::Conflict => ("Note changed - tap Retry", DANGER),
            ErrorKind::NotFound => ("Note not found on phone", DANGER),
            ErrorKind::NoPhone | ErrorKind::Unavailable => ("Offline - tap Retry", DANGER),
            ErrorKind::Denied => ("Not allowed - tap Retry", DANGER),
            ErrorKind::Timeout => ("Save timed out - tap Retry", DANGER),
            ErrorKind::TooLarge => ("Note too long to save", DANGER),
            _ => ("Couldn't save - tap Retry", DANGER),
        },
        Save::None => ("", stock::GREY),
    }
}

fn result(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let (page, _bar) = stock::page(b)?;
    let mut ui = Ui::new(page);
    if m.reading {
        stock::title(b, page, "Note")?;
        let status = if m.browser.busy {
            "Loading..."
        } else if m.browser.failed {
            "Couldn't open - tap Retry"
        } else if m.browser.more {
            "Scroll for more"
        } else {
            ""
        };
        let _st = column_label(
            b,
            page,
            status,
            434,
            28,
            FONT_SMALL,
            stock::GREY,
        )?;
        if !m.browser.busy && !m.browser.failed {
            let n = text_chunks(b, flush, page, &m.text[..m.text_len])?;
            if n == 0 {
                room(b, flush, TEXT_BUDGET)?;
                let l = label(b, page, "No text", 340, 32, FONT_UI, stock::GREY)?;
                b.style(l, Prop::TextAlign, 0, 2)?;
            }
        }
        if !m.browser.busy {
            if m.browser.failed {
                room(b, flush, BUTTON_BUDGET)?;
                let retry = button(
                    b,
                    page,
                    "Retry",
                    220,
                    62,
                    stock::ROW_BG,
                    stock::WHITE,
                    FONT_UI,
                )?;
                ui.bind(retry, Input::ReaderRetry);
            } else {
                if m.browser.text_offset > 0 {
                    room(b, flush, BUTTON_BUDGET)?;
                    let prev = button(
                        b,
                        page,
                        "Previous part",
                        300,
                        62,
                        stock::ROW_BG,
                        stock::WHITE,
                        FONT_UI,
                    )?;
                    ui.bind(prev, Input::LoadPrev);
                }
                if m.browser.more {
                    room(b, flush, BUTTON_BUDGET)?;
                    let more = button(
                        b,
                        page,
                        "Next part",
                        300,
                        62,
                        stock::ROW_BG,
                        stock::WHITE,
                        FONT_UI,
                    )?;
                    ui.bind(more, Input::LoadMore);
                }
                room(b, flush, BUTTON_BUDGET)?;
                let cont = button(
                    b,
                    page,
                    "Continue",
                    300,
                    64,
                    stock::ROW_BG,
                    stock::WHITE,
                    FONT_UI,
                )?;
                ui.bind(cont, Input::Done);
                if m.can_delete() {
                    room(b, flush, BUTTON_BUDGET)?;
                    let del = button(
                        b,
                        page,
                        "Delete",
                        300,
                        64,
                        DANGER,
                        stock::WHITE,
                        FONT_UI,
                    )?;
                    ui.bind(del, Input::Delete);
                }
            }
        }
    } else {
        stock::title(b, page, "Transcript")?;
        let (status, color) = save_text(m.save, m.save_error);
        let _st = column_label(b, page, status, 434, 28, FONT_SMALL, color)?;
        let n = text_chunks(b, flush, page, &m.text[..m.text_len])?;
        if n == 0 {
            room(b, flush, TEXT_BUDGET)?;
            let l = label(b, page, "No text", 340, 32, FONT_UI, stock::GREY)?;
            b.style(l, Prop::TextAlign, 0, 2)?;
        }
        if m.save == Save::Failed {
            room(b, flush, BUTTON_BUDGET)?;
            let retry = button(
                b,
                page,
                "Retry save",
                260,
                58,
                stock::ACCENT,
                stock::BLACK,
                FONT_UI,
            )?;
            ui.bind(retry, Input::Retry);
        }
        if !m.save_busy() && m.save != Save::Pending {
            room(b, flush, BUTTON_BUDGET)?;
            let done = button(
                b,
                page,
                if m.save == Save::Failed { "Discard" } else { "Done" },
                260,
                64,
                stock::ROW_BG,
                stock::WHITE,
                FONT_UI,
            )?;
            ui.bind(done, Input::Done);
        }
    }
    Ok(ui)
}

fn history_row(b: &mut Batch, parent: Obj, name: &str, line: &str) -> Result<Obj, LvError> {
    let row = stock::card(b, parent, ROW_H)?;
    b.style(row, Prop::BgColor, stock::PRESSED, stock::ROW_PRESSED)?;
    b.events(row, &[Ev::Clicked])?;
    let n = b.create(Class::Label, row)?;
    b.size(n, 380, 46)?;
    b.align(n, Align::LeftMid, 24, if line.is_empty() { 0 } else { -23 })?;
    b.long_mode(n, LongMode::Dot)?;
    b.text(n, clip(name, 128))?;
    if !line.is_empty() {
        let s = b.create(Class::Label, row)?;
        b.size(s, 380, 42)?;
        b.align(s, Align::LeftMid, 24, 23)?;
        b.style(s, Prop::TextColor, 0, stock::GREY)?;
        b.long_mode(s, LongMode::Dot)?;
        b.text(s, clip(line, 128))?;
    }
    Ok(row)
}

fn history_footer(m: &Model) -> (bool, bool) {
    if !m.browser.online {
        return (false, false);
    }
    (
        m.browser.offset > 0,
        m.browser.offset + (m.browser.history.len as u32) < m.browser.total,
    )
}

fn history(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let entries = m.visible_history();
    let count = entries.len as usize;
    if count == 0 {
        let page = plain_page(b)?;
        let mut ui = Ui::new(page);
        centered(
            b,
            page,
            "History",
            320,
            40,
            FONT_UI,
            stock::ACCENT,
            Align::TopMid,
            38,
        )?;
        if m.browser.busy {
            centered(
                b,
                page,
                "Loading notes...",
                340,
                32,
                FONT_SMALL,
                stock::GREY,
                Align::Center,
                0,
            )?;
        } else {
            centered(
                b,
                page,
                "No notes",
                340,
                40,
                FONT_UI,
                stock::WHITE,
                Align::Center,
                0,
            )?;
        }
        if m.browser.failed {
            room(b, flush, BUTTON_BUDGET)?;
            let retry = button(
                b,
                page,
                "Retry",
                200,
                52,
                stock::ROW_BG,
                stock::WHITE,
                FONT_UI,
            )?;
            b.align(retry, Align::TopMid, 0, 372)?;
            ui.bind(retry, Input::Retry);
        }
        return Ok(ui);
    }

    let (page, _bar) = stock::page(b)?;
    let mut ui = Ui::new(page);
    stock::title(b, page, "History")?;
    let mut sub = Text::new();
    if m.browser.online {
        if m.browser.busy {
            sub.push("Loading notes...");
        } else if m.browser.failed {
            sub.push("Offline - tap Retry");
        } else {
            sub.push("Notes ");
            sub.u32(m.browser.offset + 1);
            sub.push("-");
            sub.u32(m.browser.offset + m.browser.history.len as u32);
            sub.push(" of ");
            sub.u32(m.browser.total);
        }
    } else {
        sub.u32(count as u32);
        sub.push(" saved");
    }
    if !sub.as_str().is_empty() {
        let _st = column_label(b, page, sub.as_str(), 434, 28, FONT_SMALL, stock::GREY)?;
    }
    for i in 0..count {
        let Some(entry) = entries.get(i) else { break };
        room(b, flush, ROW_BUDGET)?;
        let named = !entry.name().is_empty();
        let name = if named { entry.name() } else { entry.preview() };
        let line = if named { entry.preview() } else { "" };
        let row = history_row(b, page, name, line)?;
        ui.bind(row, Input::Row(i));
    }
    let (previous, next) = history_footer(m);
    if previous {
        room(b, flush, BUTTON_BUDGET)?;
        let btn = button(
            b,
            page,
            "Previous page",
            340,
            64,
            stock::ROW_BG,
            stock::WHITE,
            FONT_UI,
        )?;
        if !m.browser.busy {
            ui.bind(btn, Input::Previous);
        }
    }
    if next {
        room(b, flush, BUTTON_BUDGET)?;
        let btn = button(
            b,
            page,
            "Next page",
            340,
            64,
            stock::ROW_BG,
            stock::WHITE,
            FONT_UI,
        )?;
        if !m.browser.busy {
            ui.bind(btn, Input::Next);
        }
    }
    if m.browser.failed {
        room(b, flush, BUTTON_BUDGET)?;
        let retry = button(
            b,
            page,
            "Retry",
            200,
            58,
            stock::ROW_BG,
            stock::WHITE,
            FONT_UI,
        )?;
        ui.bind(retry, Input::Retry);
    }
    Ok(ui)
}

fn confirm(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let page = plain_page(b)?;
    let mut ui = Ui::new(page);
    centered(
        b,
        page,
        "Delete note?",
        360,
        42,
        FONT_UI,
        stock::ACCENT,
        Align::TopMid,
        70,
    )?;
    let status = if m.delete_busy() {
        "Deleting..."
    } else if m.delete_failed() {
        "Delete failed. Tap Retry."
    } else {
        "Delete the file on your phone?"
    };
    centered(
        b,
        page,
        status,
        360,
        66,
        FONT_SMALL,
        stock::WHITE,
        Align::TopMid,
        154,
    )?;
    centered(
        b,
        page,
        "This can't be undone.",
        340,
        28,
        FONT_SMALL,
        stock::GREY,
        Align::TopMid,
        224,
    )?;
    if !m.delete_busy() {
        room(b, flush, BUTTON_BUDGET * 2)?;
        let cancel = button(
            b,
            page,
            "Cancel",
            240,
            60,
            stock::ROW_BG,
            stock::WHITE,
            FONT_UI,
        )?;
        b.align(cancel, Align::TopMid, 0, 300)?;
        ui.bind(cancel, Input::Cancel);
        let del = button(
            b,
            page,
            if m.delete_failed() { "Retry" } else { "Delete" },
            240,
            60,
            DANGER,
            stock::WHITE,
            FONT_UI,
        )?;
        b.align(del, Align::TopMid, 0, 370)?;
        ui.bind(del, Input::ConfirmDelete);
    }
    Ok(ui)
}

pub fn update_recording(b: &mut Batch, lv: &Lv, ui: &Ui, m: &Model) -> Result<(), LvError> {
    if ui.elapsed.0 == 0 {
        return Ok(());
    }
    let t = elapsed(m.samples);
    b.text(ui.elapsed, t.as_str())?;
    let value = (m.samples.min(crate::model::MAX_SAMPLES) * 100 / crate::model::MAX_SAMPLES) as i32;
    b.value(ui.arc, value.clamp(0, 100), false)?;
    b.submit(lv)
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
