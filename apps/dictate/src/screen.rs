//! Dictate's LVGL screens: stock widgets, the system font and native scrolling for history and notes.

use crate::model::{ErrorKind, Model, Phase, Save, Screen};
use cmf_look as look;
use cmf_wp2_app::lv::*;
use cmf_wp2_app::{Event, LV};

const CLICKED: i16 = 7;
const PRESSED: i16 = 1;
const RELEASED: i16 = 8;

const DANGER: i32 = 0xFAA8;
const GOOD: i32 = 0x3EED;
const MAX_BINDINGS: usize = 24;
const ROW_BUDGET: usize = 560;
const TEXT_BUDGET: usize = 400;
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
    footer: Obj,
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
            footer: Obj(0),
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
    look::font(b)?;
    flush(b)?;
    look::theme(b)?;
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
    if m.screen == Screen::Recording && old.as_ref().is_some_and(|ui| ui.talk.0 != 0) {
        let prev = old.take().unwrap();
        let ui = recording_in_place(b, flush, prev, m)?;
        flush(b)?;
        *old = Some(ui);
        return Ok(());
    }
    if let Some(ui) = old.take() {
        // Delete and paint in the same LVGL submission to avoid a blank frame.
        if ui.footer.0 != 0 {
            b.del(ui.footer)?;
        }
        b.del(ui.root)?;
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

fn placed(b: &mut Batch, parent: Obj, text: &str, y: i16, width: i32) -> Result<Obj, LvError> {
    let l = look::caption(b, parent, text)?;
    b.align(l, Align::TopMid, 0, y)?;
    b.long_mode(l, LongMode::Dot)?;
    b.size(l, width, 44)?;
    Ok(l)
}

fn home(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let root = look::layer(b)?;
    let mut ui = Ui::new(root);
    let chrome = root;
    let title = look::caption(b, chrome, "Dictate")?;
    ui.chrome = title;
    look::ink(b, title, look::accent_text(look::ACCENT))?;
    if let Some(entry) = m.selected_entry() {
        let name = if entry.name().is_empty() {
            entry.preview()
        } else {
            entry.name()
        };
        let l = placed(b, chrome, clip(name, 100), 98, 334)?;
        ui.elapsed = l;
        look::ink(b, l, look::WHITE)?;
    } else {
        let l = look::caption(b, chrome, "Speak, then release")?;
        ui.elapsed = l;
        b.align(l, Align::TopMid, 0, 102)?;
    }
    room(b, flush, 1050)?;
    let (talk, label) = look::action_row(
        b,
        root,
        if m.selected.is_some() {
            "Append"
        } else {
            "Hold"
        },
        look::ACCENT,
    )?;
    b.size(talk, 164, 164)?;
    b.style(talk, Prop::Radius, 0, 82)?;
    b.align(talk, Align::Center, 0, -9)?;
    b.events(talk, &[Ev::Pressed, Ev::Released])?;
    ui.talk = talk;
    ui.talk_label = label;
    if m.selected.is_some() {
        let (new, _) = look::button_row(b, chrome, "New note")?;
        b.size(new, 268, 58)?;
        b.align(new, Align::TopMid, 0, 316)?;
        ui.bind(new, Input::NewNote);
    }
    let (history, _) = look::button_row(b, chrome, history_label(m.history.len).as_str())?;
    b.size(
        history,
        if m.selected.is_some() { 210 } else { 218 },
        if m.selected.is_some() { 56 } else { 68 },
    )?;
    b.align(
        history,
        Align::TopMid,
        0,
        if m.selected.is_some() { 382 } else { 354 },
    )?;
    ui.bind(history, Input::History);
    Ok(ui)
}

// Match the app icon without a bitmap. Keep all hit testing on the held button.
fn microphone(b: &mut Batch, parent: Obj) -> Result<(), LvError> {
    let color = look::on_accent(look::ACCENT);
    for (w, h, y) in [(32, 54, -14), (8, 18, 29), (38, 7, 38)] {
        let part = b.create(Class::Obj, parent)?;
        b.size(part, w, h)?;
        b.align(part, Align::Center, 0, y)?;
        b.style(part, Prop::Radius, 0, w.min(h) / 2)?;
        b.style(part, Prop::BgColor, 0, color)?;
        b.style(part, Prop::BgOpa, 0, 255)?;
        b.style(part, Prop::BorderWidth, 0, 0)?;
        b.flags(part, &[], &[Flag::Clickable, Flag::Scrollable])?;
    }
    let cradle = look::ring(b, parent, 60, 7, 100, color)?;
    b.angles(cradle, 0, 180, 0)?;
    b.style(cradle, Prop::ArcColor, 0, color)?;
    b.align(cradle, Align::Center, 0, -5)
}

fn recording_in_place(
    b: &mut Batch,
    flush: &mut Flush<'_>,
    mut ui: Ui,
    m: &Model,
) -> Result<Ui, LvError> {
    // Keep the pressed object alive until release.
    if ui.chrome.0 == 0 {
        update_meter(b, &ui, m)?;
        return Ok(ui);
    }
    b.del(ui.chrome)?;
    b.del(ui.elapsed)?;
    for binding in &ui.bindings[..ui.count as usize] {
        b.del(Obj(binding.handle))?;
    }
    ui.chrome = Obj(0);
    ui.count = 0;
    b.del(ui.talk_label)?;
    ui.talk_label = Obj(0);
    b.size(ui.talk, 200, 200)?;
    b.style(ui.talk, Prop::Radius, 0, 100)?;
    b.align(ui.talk, Align::Center, 0, -9)?;
    microphone(b, ui.talk)?;
    let title = look::caption(b, ui.root, "Recording")?;
    look::ink(b, title, look::WHITE)?;
    room(b, flush, 500)?;
    let value = (m.samples.min(crate::model::MAX_SAMPLES) * 100 / crate::model::MAX_SAMPLES) as i32;
    ui.arc = look::ring(b, ui.root, 238, 8, value, look::ACCENT)?;
    b.align(ui.arc, Align::Center, 0, -9)?;

    ui.elapsed = look::big_text(b, ui.root, elapsed(m.samples).as_str(), 240)?;
    b.align(ui.elapsed, Align::TopMid, 0, 347)?;
    let hint = look::caption(b, ui.root, "Release to save")?;
    b.style(hint, Prop::TextFont, 0, look::NOTE_FONT as i32)?;
    b.align(hint, Align::TopMid, 0, 404)?;
    Ok(ui)
}

fn recording(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let ui = home(b, flush, m)?;
    flush(b)?;
    recording_in_place(b, flush, ui, m)
}

fn message(b: &mut Batch, title: &str, detail: &str) -> Result<Ui, LvError> {
    let root = look::layer(b)?;
    let l = look::caption(b, root, title)?;
    look::ink(b, l, look::WHITE)?;
    b.align(l, Align::Center, 0, -26)?;
    let sub = look::caption(b, root, detail)?;
    b.align(sub, Align::Center, 0, 26)?;
    Ok(Ui::new(root))
}

fn processing(b: &mut Batch, _: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    match m.phase {
        Phase::Starting => message(b, "Connecting...", "Waiting for your phone"),
        _ => message(b, "Transcribing...", "Processing on phone"),
    }
}
fn error_text(e: ErrorKind) -> (&'static str, &'static [&'static str]) {
    match e {
        ErrorKind::Mic => (
            "Mic unavailable",
            &[
                "The microphone could",
                "not start. Close other",
                "apps and try again.",
            ],
        ),
        ErrorKind::TooShort => (
            "Too short",
            &["Hold the button and", "speak for at least", "one second."],
        ),
        ErrorKind::NoSpeech => (
            "No speech",
            &[
                "We couldn't hear any",
                "words. Hold and speak",
                "clearly, then release.",
            ],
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
            &[
                "Turn on Dictation for",
                "this app in",
                "FMC Companion, then",
                "tap Retry.",
            ],
        ),
        ErrorKind::UpdateCompanion => (
            "Update FMC Companion",
            &["Install the latest version", "on your phone."],
        ),
        ErrorKind::Unavailable => (
            "Speech unavailable",
            &[
                "Check offline languages",
                "or speech settings",
                "on your phone,",
                "then tap Retry.",
            ],
        ),
        ErrorKind::TooLarge => (
            "Too long",
            &["That recording was", "too long. Try a", "shorter message."],
        ),
        ErrorKind::BadRequest => (
            "Request failed",
            &[
                "FMC Companion could",
                "not process the audio.",
                "Try again.",
            ],
        ),
        ErrorKind::Timeout => (
            "Timed out",
            &[
                "The phone took too long",
                "to answer. Check your",
                "connection and retry.",
            ],
        ),
        ErrorKind::Protocol => (
            "Phone error",
            &[
                "FMC Companion sent an",
                "unexpected reply. Update",
                "it and try again.",
            ],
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

fn action(
    b: &mut Batch,
    flush: &mut Flush<'_>,
    ui: &mut Ui,
    text: &str,
    input: Input,
) -> Result<(), LvError> {
    room(b, flush, 400)?;
    let (row, _) = look::button_row(b, ui.root, text)?;
    ui.bind(row, input);
    Ok(())
}

// Keep final actions outside the scrolling content so long notes stay readable.
fn footer(
    b: &mut Batch,
    flush: &mut Flush<'_>,
    ui: &mut Ui,
    buttons: &[(&str, Input)],
) -> Result<(), LvError> {
    room(b, flush, 1000)?;
    b.size(ui.root, look::SCREEN, 336)?;
    ui.footer = look::layer(b)?;
    b.size(ui.footer, look::SCREEN, 130)?;
    b.align(ui.footer, Align::BottomMid, 0, 0)?;
    for (i, &(text, input)) in buttons.iter().enumerate() {
        let (btn, label) = look::button_row(b, ui.footer, text)?;
        let (width, x, y) = if buttons.len() == 1 {
            (200, 0, 22)
        } else {
            (146, if i == 0 { -77 } else { 77 }, 6)
        };
        b.size(btn, width, 66)?;
        b.style(btn, Prop::Radius, 0, 33)?;
        b.align(btn, Align::TopMid, x, y)?;
        if buttons.len() > 1 {
            b.style(label, Prop::TextFont, 0, look::SMALL_FONT as i32)?;
        }
        if matches!(input, Input::Delete | Input::ConfirmDelete) || (buttons.len() == 2 && input == Input::Done && i == 1) {
            look::ink(b, label, DANGER)?;
        }
        ui.bind(btn, input);
    }
    Ok(())
}

fn error(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let (title, body) = error_text(m.error);
    let mut ui = Ui::new(look::layer(b)?);
    let heading = look::caption(b, ui.root, title)?;
    b.align(heading, Align::TopMid, 0, 84)?;
    look::ink(b, heading, look::WHITE)?;
    for (idx, line) in body.iter().enumerate() {
        let l = look::caption(b, ui.root, line)?;
        b.align(l, Align::TopMid, 0, 143 + idx as i16 * 40)?;
    }
    room(b, flush, 400)?;
    let (label, input) = if m.can_retry() {
        ("Retry", Input::Retry)
    } else if m.error_back() == Screen::History {
        ("History", Input::Done)
    } else {
        ("Done", Input::Done)
    };
    let (btn, _) = look::button_row(b, ui.root, label)?;
    b.size(btn, 200, 66)?;
    b.align(btn, Align::TopMid, 0, 358)?;
    ui.bind(btn, input);
    Ok(ui)
}
fn text_chunks(
    b: &mut Batch,
    flush: &mut Flush<'_>,
    parent: Obj,
    text: &[u8],
) -> Result<usize, LvError> {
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
        let l = look::note(b, parent, chunk)?;
        look::ink(b, l, look::WHITE)?;
        at = end;
        count += 1;
    }
    Ok(count)
}

fn save_text(save: Save, error: ErrorKind) -> (&'static str, i32) {
    match save {
        Save::Pending => ("Saving to history...", look::GREY),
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
        Save::None => ("", look::GREY),
    }
}

fn result(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    let (page, _) = look::titled_list(
        b,
        if m.reading { "Note" } else { "Transcript" },
        look::WHITE,
    )?;
    let mut ui = Ui::new(page);
    let (status, color) = if m.reading {
        if m.browser.busy {
            ("Loading...", look::GREY)
        } else if m.browser.failed {
            ("Couldn't open note", DANGER)
        } else if m.browser.more {
            ("Scroll for more", look::GREY)
        } else {
            ("", look::GREY)
        }
    } else {
        save_text(m.save, m.save_error)
    };
    if !status.is_empty() {
        let label = look::note(b, page, status)?;
        look::ink(b, label, color)?;
    }
    if m.reading && m.browser.busy {
        return Ok(ui);
    }
    if m.reading && m.browser.failed {
        footer(b, flush, &mut ui, &[("Retry", Input::ReaderRetry)])?;
        return Ok(ui);
    }
    if text_chunks(b, flush, page, &m.text[..m.text_len])? == 0 {
        look::note(b, page, "No text")?;
    }
    if m.reading {
        if m.browser.text_offset > 0 {
            action(b, flush, &mut ui, "Previous part", Input::LoadPrev)?;
        }
        if m.browser.more {
            action(b, flush, &mut ui, "Next part", Input::LoadMore)?;
        }
        if m.can_delete() {
            footer(b, flush, &mut ui, &[("Continue", Input::Done), ("Delete", Input::Delete)])?;
        } else {
            footer(b, flush, &mut ui, &[("Continue", Input::Done)])?;
        }
    } else if m.save == Save::Failed {
        footer(b, flush, &mut ui, &[("Retry", Input::Retry), ("Discard", Input::Done)])?;
    } else if !m.save_busy() && m.save != Save::Pending {
        footer(b, flush, &mut ui, &[("Done", Input::Done)])?;
    }
    Ok(ui)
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

    let (page, _) = look::titled_list(b, "History", look::WHITE)?;
    let mut ui = Ui::new(page);
    if count == 0 {
        look::note(
            b,
            page,
            if m.browser.busy {
                "Loading notes..."
            } else if m.browser.failed {
                "Unable to load notes"
            } else {
                "No saved notes"
            },
        )?;
        if m.browser.failed {
            footer(b, flush, &mut ui, &[("Retry", Input::Retry)])?;
        }
        return Ok(ui);
    }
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
        look::note(b, page, sub.as_str())?;
    }
    for i in 0..count {
        let Some(entry) = entries.get(i) else { break };
        room(b, flush, ROW_BUDGET)?;
        let named = !entry.name().is_empty();
        let name = if named { entry.name() } else { entry.preview() };
        let line = if named { entry.preview() } else { "" };
        let row = if line.is_empty() {
            look::row(b, page, clip(name, 128))?.0
        } else {
            look::value_row(b, page, clip(name, 128), clip(line, 128))?.0
        };
        ui.bind(row, Input::Row(i));
    }
    let (previous, next) = history_footer(m);

    if !m.browser.busy {
        if previous {
            action(b, flush, &mut ui, "Previous page", Input::Previous)?;
        }
        if next {
            action(b, flush, &mut ui, "Next page", Input::Next)?;
        }
        if m.browser.failed {
            footer(b, flush, &mut ui, &[("Retry", Input::Retry)])?;
        }
    }
    Ok(ui)
}

fn confirm(b: &mut Batch, flush: &mut Flush<'_>, m: &Model) -> Result<Ui, LvError> {
    if m.delete_busy() {
        return message(b, "Deleting...", "Please wait");
    }
    let mut ui = Ui::new(look::titled_list(b, "Delete note?", look::WHITE)?.0);
    look::note(
        b,
        ui.root,
        if m.delete_failed() {
            "Could not delete this note."
        } else {
            "This deletes the file on your phone."
        },
    )?;
    let label = if m.delete_failed() { "Retry" } else { "Delete" };
    footer(b, flush, &mut ui, &[("Cancel", Input::Cancel), (label, Input::ConfirmDelete)])?;
    Ok(ui)
}
pub fn update_recording(b: &mut Batch, lv: &Lv, ui: &Ui, m: &Model) -> Result<(), LvError> {
    if ui.elapsed.0 == 0 {
        return Ok(());
    }
    update_meter(b, ui, m)?;
    b.submit(lv)
}

fn update_meter(b: &mut Batch, ui: &Ui, m: &Model) -> Result<(), LvError> {
    let t = elapsed(m.samples);
    b.text(ui.elapsed, t.as_str())?;
    let value = (m.samples.min(crate::model::MAX_SAMPLES) * 100 / crate::model::MAX_SAMPLES) as i32;
    b.value(ui.arc, value.clamp(0, 100), false)
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
