extern crate std;

use super::*;
use crate::model::{
    Entry, ErrorKind, History, Model, Phase, Retry, Save, Screen, NAME_MAX, PREVIEW_MAX,
};
use cmf_wp2_app::BUTTON;
use companion_rpc as rpc;
use std::boxed::Box;
use std::vec::Vec;
use wp2_core::lvcmd::{self, Rec, Table};

const FONTS: u8 = 0b1111;

fn batch() -> Batch {
    Batch::with_buf(Box::leak(Box::new([0; BUF])))
}

struct Loader {
    table: Table,
    fonts: u8,
    sizes: Vec<usize>,
}

impl Loader {
    fn new() -> Loader {
        Loader {
            table: Table::new(),
            fonts: 0,
            sizes: Vec::new(),
        }
    }

    fn flush(&mut self, b: &mut Batch) -> Result<(), LvError> {
        if b.bytes().is_empty() {
            return Ok(());
        }
        let n = b.bytes().len();
        assert!(n <= BUF);
        assert_eq!(
            lvcmd::validate(b.bytes(), &self.table, self.fonts),
            Ok(()),
            "batch {} ({} bytes)",
            self.sizes.len(),
            n
        );
        let mut opened = 0u8;
        for r in lvcmd::records(b.bytes()) {
            let r = r.unwrap();
            if let Rec::Font { slot, .. } = r {
                opened |= 1 << slot;
            }
            lvcmd::apply(&mut self.table, &r);
        }
        self.fonts |= opened;
        self.sizes.push(n);
        b.clear();
        Ok(())
    }

    fn open_fonts(&mut self, b: &mut Batch) {
        let mut flush = |b: &mut Batch| self.flush(b);
        open_fonts_with(b, &mut flush).unwrap();
    }

    fn show(&mut self, b: &mut Batch, ui: &mut Option<Ui>, m: &Model) {
        let mut flush = |b: &mut Batch| self.flush(b);
        show_with(b, &mut flush, ui, m).unwrap();
    }
}

fn named_history(start: u8, count: u8) -> History {
    let mut h = History::new();
    h.len = count;
    for i in 0..count as usize {
        let mut e = Entry::EMPTY;
        e.slot = (start + i as u8) % 16;
        e.doc = [start.wrapping_add(i as u8) + 1; 16];
        e.revision = start.wrapping_add(i as u8) as u32;
        let name = std::format!("Dictate #{}", start as usize + i + 1);
        let preview = std::format!("Transcript number {} with a long preview", start as usize + i);
        e.name_len = name.len() as u8;
        e.name[..name.len()].copy_from_slice(name.as_bytes());
        e.preview_len = preview.len().min(PREVIEW_MAX) as u8;
        e.preview[..e.preview_len as usize]
            .copy_from_slice(&preview.as_bytes()[..e.preview_len as usize]);
        assert!(name.len() <= NAME_MAX);
        h.entries[i] = e;
    }
    h
}

fn long_text() -> Vec<u8> {
    let unit = "A long transcript with enough words to wrap onto many lines and scroll. ";
    let mut text = Vec::new();
    while text.len() + unit.len() <= rpc::TRANSCRIPT_MAX {
        text.extend_from_slice(unit.as_bytes());
    }
    assert!(text.len() > 2400);
    text
}

fn load_text(m: &mut Model, text: &[u8]) {
    m.text[..text.len()].copy_from_slice(text);
    m.text_len = text.len();
}

fn for_each_screen(mut visit: impl FnMut(&'static str, &Model)) {

    visit("home empty", &Model::new());
    let mut m = Model::new();
    m.history = named_history(0, 12);
    m.selected = Some(m.history.entries[0].doc);
    load_text(&mut m, b"Existing transcript");
    visit("home append", &m);

    for samples in [0, 8, 12_000, crate::model::MAX_SAMPLES] {
        let mut m = Model::new();
        m.screen = Screen::Recording;
        m.samples = samples;
        visit("recording", &m);
    }

    for phase in [
        Phase::Idle,
        Phase::Starting,
        Phase::Streaming,
        Phase::Ending,
        Phase::Finishing,
    ] {
        let mut m = Model::new();
        m.screen = Screen::Processing;
        m.phase = phase;
        visit("processing", &m);
    }

    for save in [Save::None, Save::Pending, Save::Saved, Save::Failed] {
        let mut m = Model::new();
        m.screen = Screen::Result;
        load_text(&mut m, &long_text());
        m.save = save;
        visit("result transcript", &m);
    }

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.save = Save::Failed;
    m.save_error = ErrorKind::Conflict;
    load_text(&mut m, &long_text());
    visit("result save failed", &m);

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    m.browser.busy = true;
    visit("reader loading", &m);

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    m.browser.failed = true;
    visit("reader failed", &m);

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    m.browser.more = true;
    m.browser.text_offset = 2400;
    load_text(&mut m, &long_text());
    visit("reader parts", &m);

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    visit("reader empty", &m);

    for kind in [
        ErrorKind::Mic,
        ErrorKind::TooShort,
        ErrorKind::NoSpeech,
        ErrorKind::NoPhone,
        ErrorKind::Ask,
        ErrorKind::Denied,
        ErrorKind::Unavailable,
        ErrorKind::UpdateCompanion,
        ErrorKind::TooLarge,
        ErrorKind::BadRequest,
        ErrorKind::Timeout,
        ErrorKind::Protocol,
        ErrorKind::Conflict,
        ErrorKind::NotFound,
        ErrorKind::None,
    ] {
        let mut m = Model::new();
        m.screen = Screen::Error;
        m.error = kind;
        visit("error", &m);
        if matches!(
            kind,
            ErrorKind::Ask | ErrorKind::Denied | ErrorKind::Unavailable | ErrorKind::Timeout
        ) {
            let mut m = Model::new();
            m.screen = Screen::Error;
            m.error = kind;
            m.retry = if kind == ErrorKind::Ask {
                Retry::Start
            } else if kind == ErrorKind::Timeout {
                Retry::Finish
            } else {
                Retry::Start
            };
            visit("error retry", &m);
        }
    }

    let mut m = Model::new();
    m.screen = Screen::History;
    visit("history offline empty", &m);

    let mut m = Model::new();
    m.screen = Screen::History;
    m.history = named_history(0, 12);
    visit("history offline", &m);

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.busy = true;
    visit("history loading", &m);

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.failed = true;
    m.browser.total = 31;
    m.browser.history = named_history(6, 6);
    visit("history failed", &m);

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.total = 31;
    m.browser.offset = 0;
    m.browser.history = named_history(0, 15);
    visit("history first page", &m);

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.total = 31;
    m.browser.offset = 15;
    m.browser.history = named_history(15, 15);
    visit("history middle page", &m);

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.total = 31;
    m.browser.offset = 30;
    m.browser.history = named_history(30, 1);
    visit("history last page", &m);

    {
        let mut m = Model::new();
        m.screen = Screen::ConfirmDelete;
        visit("confirm delete", &m);
        let mut m = Model::new();
        m.screen = Screen::ConfirmDelete;
        m.history = named_history(0, 1);
        m.select_doc(0).unwrap();
        m.screen = Screen::ConfirmDelete;
        m.start_delete(1);
        visit("confirm delete busy", &m);
    }

    let mut m = Model::new();
    m.screen = Screen::ConfirmDelete;
    m.history = named_history(0, 1);
    m.select_doc(0).unwrap();
    m.screen = Screen::ConfirmDelete;
    m.start_delete(1);
    let msg = m.poll(1).unwrap();
    let id = msg.as_bytes()[3];
    m.sent(0);
    let mut fail = std::vec![b'R', b'1', b'A', id, rpc::UNAVAILABLE, 0, 0];
    fail.clear();
    fail.extend_from_slice(&[b'R', b'1', b'A', id, rpc::UNAVAILABLE, 0, 0]);
    m.reply(&fail, 2);
    visit("confirm delete failed", &m);

}

#[test]
fn fonts_and_every_screen_validate_within_budget() {
    let mut loader = Loader::new();
    let mut b = batch();
    loader.open_fonts(&mut b);
    assert_eq!(loader.fonts, FONTS);
    assert_eq!(loader.sizes.len(), 2);

    let mut ui = None;
    for_each_screen(|label, m| {
        let before = loader.sizes.len();
        loader.show(&mut b, &mut ui, m);
        assert!(ui.is_some(), "{label}");
        assert!(loader.sizes.len() > before, "{label}");
    });
    assert!(loader.sizes.iter().all(|&n| n <= BUF));
}

#[test]
fn history_and_reader_replace_their_screen_cleanly() {
    let mut loader = Loader::new();
    let mut b = batch();
    loader.open_fonts(&mut b);
    let mut ui = None;

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.total = 31;
    m.browser.history = named_history(0, 15);
    for _ in 0..3 {
        loader.show(&mut b, &mut ui, &m);
        m.browser.offset = 15;
        m.browser.history = named_history(15, 15);
        load_text(&mut m, &long_text());
        m.reading = true;
        m.screen = Screen::Result;
        loader.show(&mut b, &mut ui, &m);
        let reader = ui.as_ref().unwrap();
        assert_ne!(reader.footer.0, 0);
        assert_ne!(reader.footer.0, reader.root.0);
        assert_eq!(click_input(reader, Input::Done), Some(Input::Done));
        m.reading = false;
        m.screen = Screen::History;
        m.browser.offset = 0;
        m.browser.history = named_history(0, 15);
    }
    assert!(loader.sizes.iter().all(|&n| n <= BUF));
}

fn event(kind: u8, x: i16, y: i16) -> Event {
    Event {
        kind,
        _pad: 0,
        x,
        y,
        delta: 0,
    }
}

fn clicked(handle: u16) -> Event {
    event(LV, handle as i16, CLICKED)
}

fn handle(ui: &Ui, input: Input) -> u16 {
    ui.bindings[..ui.count as usize]
        .iter()
        .find(|b| b.input == input)
        .unwrap_or_else(|| panic!("missing binding for {input:?}"))
        .handle
}

fn has(ui: &Ui, input: Input) -> bool {
    ui.bindings[..ui.count as usize]
        .iter()
        .any(|b| b.input == input)
}

fn click_input(ui: &Ui, want: Input) -> Option<Input> {
    crate::screen::input(ui, &clicked(handle(ui, want)))
}

#[test]
fn inputs_bind_to_widget_handles_not_coordinates() {
    let mut loader = Loader::new();
    let mut b = batch();
    loader.open_fonts(&mut b);
    let mut ui = None;

    let m = Model::new();
    loader.show(&mut b, &mut ui, &m);
    let home_empty = ui.as_ref().unwrap();
    assert_eq!(input(home_empty, &event(LV, home_empty.talk.0 as i16, PRESSED)), Some(Input::TalkDown));
    assert_eq!(input(home_empty, &event(LV, home_empty.talk.0 as i16, RELEASED)), Some(Input::TalkUp));
    assert_eq!(input(home_empty, &event(LV, home_empty.talk.0 as i16, CLICKED)), None);
    assert_eq!(click_input(home_empty, Input::History), Some(Input::History));
    assert!(!has(home_empty, Input::NewNote));
    assert_eq!(input(home_empty, &event(BUTTON, home_empty.talk.0 as i16, PRESSED)), None);
    assert_eq!(input(home_empty, &event(LV, -1, CLICKED)), None);
    assert_eq!(input(home_empty, &event(LV, u16::MAX as i16, CLICKED)), None);

    let mut m = Model::new();
    m.history = named_history(0, 12);
    m.selected = Some(m.history.entries[0].doc);
    load_text(&mut m, b"Existing");
    loader.show(&mut b, &mut ui, &m);
    let home_append = ui.as_ref().unwrap();
    assert_eq!(click_input(home_append, Input::NewNote), Some(Input::NewNote));
    assert_eq!(click_input(home_append, Input::History), Some(Input::History));

    let mut m = Model::new();
    m.screen = Screen::Error;
    m.error = ErrorKind::Ask;
    m.retry = Retry::Start;
    loader.show(&mut b, &mut ui, &m);
    let err = ui.as_ref().unwrap();
    assert_eq!(click_input(err, Input::Retry), Some(Input::Retry));
    assert!(!has(err, Input::Done));

    let mut m = Model::new();
    m.screen = Screen::Error;
    m.error = ErrorKind::NoSpeech;
    loader.show(&mut b, &mut ui, &m);
    let err_done = ui.as_ref().unwrap();
    assert_eq!(click_input(err_done, Input::Done), Some(Input::Done));

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    m.browser.more = true;
    m.browser.text_offset = 2400;
    m.selected = Some([3; 16]);
    load_text(&mut m, &long_text());
    loader.show(&mut b, &mut ui, &m);
    let reader = ui.as_ref().unwrap();
    for want in [Input::LoadPrev, Input::LoadMore, Input::Delete, Input::Done] {
        assert_eq!(click_input(reader, want), Some(want));
    }

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    m.browser.failed = true;
    loader.show(&mut b, &mut ui, &m);
    let reader_failed = ui.as_ref().unwrap();
    assert_eq!(click_input(reader_failed, Input::ReaderRetry), Some(Input::ReaderRetry));
    assert!(!has(reader_failed, Input::Done));

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.reading = true;
    m.browser.online = true;
    m.selected = None;
    load_text(&mut m, b"Local cache note");
    loader.show(&mut b, &mut ui, &m);
    let reader_local = ui.as_ref().unwrap();
    assert_eq!(click_input(reader_local, Input::Done), Some(Input::Done));
    assert!(!has(reader_local, Input::Delete));

    let mut m = Model::new();
    m.screen = Screen::Result;
    m.save = Save::Pending;
    load_text(&mut m, b"Saving");
    loader.show(&mut b, &mut ui, &m);
    let pending_result = ui.as_ref().unwrap();
    assert!(!has(pending_result, Input::Done));
    assert!(!has(pending_result, Input::Delete));

    let mut m = Model::new();
    m.screen = Screen::Result;
    load_text(&mut m, b"Done");
    loader.show(&mut b, &mut ui, &m);
    let result = ui.as_ref().unwrap();
    assert_eq!(click_input(result, Input::Done), Some(Input::Done));
    assert!(!has(result, Input::Delete));

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.total = 31;
    m.browser.offset = 15;
    m.browser.history = named_history(15, 15);
    loader.show(&mut b, &mut ui, &m);
    let history = ui.as_ref().unwrap();
    assert_eq!(click_input(history, Input::Row(0)), Some(Input::Row(0)));
    assert_eq!(click_input(history, Input::Row(14)), Some(Input::Row(14)));
    assert_eq!(click_input(history, Input::Previous), Some(Input::Previous));
    assert_eq!(click_input(history, Input::Next), Some(Input::Next));

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.total = 31;
    m.browser.offset = 0;
    m.browser.history = named_history(0, 15);
    loader.show(&mut b, &mut ui, &m);
    let first = ui.as_ref().unwrap();
    assert!(!has(first, Input::Previous));
    assert_eq!(click_input(first, Input::Next), Some(Input::Next));

    let mut m = Model::new();
    m.screen = Screen::History;
    m.browser.online = true;
    m.browser.failed = true;
    loader.show(&mut b, &mut ui, &m);
    let empty_failed = ui.as_ref().unwrap();
    assert_eq!(click_input(empty_failed, Input::Retry), Some(Input::Retry));

    let mut m = Model::new();
    m.screen = Screen::ConfirmDelete;
    loader.show(&mut b, &mut ui, &m);
    let confirm = ui.as_ref().unwrap();
    assert_eq!(click_input(confirm, Input::Cancel), Some(Input::Cancel));
    assert_eq!(click_input(confirm, Input::ConfirmDelete), Some(Input::ConfirmDelete));

    let mut m = Model::new();
    m.screen = Screen::ConfirmDelete;
    m.history = named_history(0, 1);
    m.select_doc(0).unwrap();
    m.screen = Screen::ConfirmDelete;
    m.start_delete(1);
    loader.show(&mut b, &mut ui, &m);
    let busy_confirm = ui.as_ref().unwrap();
    assert_eq!(busy_confirm.count, 0);
}

#[test]
fn labels_format_duration_and_history_count() {
    assert_eq!(elapsed(0).as_str(), "0.0s");
    assert_eq!(elapsed(8 * 65_123).as_str(), "65.1s");
    assert_eq!(history_label(0).as_str(), "History");
    assert_eq!(history_label(12).as_str(), "History (12)");
}

#[test]
fn home_to_recording_preserves_talk_handle_and_accepts_release() {
    let mut loader = Loader::new();
    let mut b = batch();
    loader.open_fonts(&mut b);
    let mut ui = None;

    let mut m = Model::new();
    loader.show(&mut b, &mut ui, &m);
    let home = ui.as_ref().unwrap();
    let root = home.root.0;
    let talk = home.talk.0;
    assert_ne!(talk, 0);
    assert_eq!(input(home, &event(LV, talk as i16, PRESSED)), Some(Input::TalkDown));

    m.screen = Screen::Recording;
    loader.show(&mut b, &mut ui, &m);
    for samples in [0, 800, 2400, 4000, 4800, 8000] {
        m.samples = samples;
        loader.show(&mut b, &mut ui, &m);
        let frame = ui.as_ref().unwrap();
        assert_ne!(frame.arc.0, 0);
        assert_eq!(frame.talk.0, talk);
    }
    let rec = ui.as_ref().unwrap();
    assert_eq!(rec.root.0, root);
    assert_eq!(rec.talk.0, talk);
    assert_eq!(input(rec, &event(LV, talk as i16, RELEASED)), Some(Input::TalkUp));

    m.screen = Screen::Processing;
    loader.show(&mut b, &mut ui, &m);
    let proc_ui = ui.as_ref().unwrap();
    assert_eq!(proc_ui.talk.0, 0);
}

#[test]
fn text_chunks_with_invalid_utf8_show_the_empty_fallback() {
    let mut m = Model::new();
    m.screen = Screen::Result;
    load_text(&mut m, &[b'o', b'k', 0xff, 0xfe]);
    let mut loader = Loader::new();
    let mut b = batch();
    loader.open_fonts(&mut b);
    let mut ui = None;
    let before = loader.sizes.len();
    loader.show(&mut b, &mut ui, &m);
    assert!(loader.sizes.len() > before);
}

#[test]
fn compact_screens_replace_in_one_submission() {
    let mut loader = Loader::new();
    let mut b = batch();
    loader.open_fonts(&mut b);
    let mut ui = None;
    let mut m = Box::new(Model::new());
    for screen in [Screen::Home, Screen::Recording, Screen::Processing, Screen::Home] {
        m.screen = screen;
        let before = loader.sizes.len();
        loader.show(&mut b, &mut ui, &m);
        assert_eq!(loader.sizes.len() - before, 1, "{screen:?}");
    }
}
