use crate::history::History;
use crate::session::{Fault, Session, Stage};
use crate::ui::{Action, Shown, Ui};
use cmf_look::Clock;
use cmf_wp2_app::{Api, Event, Time, lv::*};
use std::cell::RefCell;
use wp2_core::lvcmd::{self, Table};
thread_local! {static STATE:RefCell<(Table,u8,usize)>=RefCell::new((Table::new(),0,0));}
extern "C" fn submit(p: *const u8, n: usize) -> i32 {
    let bytes = unsafe { std::slice::from_raw_parts(p, n) };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Err(e) = lvcmd::validate(bytes, &s.0, s.1) {
            return e.code();
        }
        for rec in lvcmd::records(bytes) {
            let r = rec.unwrap();
            if let lvcmd::Rec::Font { slot, .. } = r {
                s.1 |= 1 << slot;
            }
            lvcmd::apply(&mut s.0, &r);
            let live = (1..=192).filter(|&i| s.0.class(i).is_some()).count();
            s.2 = s.2.max(live);
        }
        0
    })
}
extern "C" fn rect(_: i16, _: i16, _: u16, _: u16, _: u16) {}
extern "C" fn text(_: i16, _: i16, _: *const u8, _: usize, _: u16) {}
extern "C" fn noop() {}
extern "C" fn event(_: *mut Event, _: u32) -> bool {
    false
}
extern "C" fn motor(_: u16, _: u16) -> i32 {
    0
}
extern "C" fn millis() -> u32 {
    0
}
extern "C" fn exit(_: i32) -> ! {
    std::process::abort()
}
extern "C" fn bytes(_: *const u8, _: usize) -> i32 {
    0
}
extern "C" fn bytes_mut(_: *mut u8, _: usize) -> i32 {
    0
}
extern "C" fn time(_: *mut Time) -> i32 {
    0
}
extern "C" fn battery() -> i32 {
    0
}
extern "C" fn screen(_: bool) -> i32 {
    0
}
extern "C" fn flag(_: bool) {}
fn api() -> Api {
    Api {
        abi: cmf_wp2_app::ABI,
        abi_minor: cmf_wp2_app::ABI_MINOR,
        width: 466,
        height: 466,
        fill_rect: rect,
        draw_text: text,
        present: noop,
        next_event: event,
        motor,
        millis,
        exit,
        send_msg: bytes,
        recv_msg: bytes_mut,
        load_data: bytes_mut,
        save_data: bytes,
        get_time: time,
        get_battery: battery,
        screen_on: screen,
        lv_submit: submit,
        own_back: flag,
    }
}

fn reset() {
    STATE.with(|s| *s.borrow_mut() = (Table::new(), 0, 0));
}

fn peak() -> usize {
    STATE.with(|s| s.borrow().2)
}

fn live() -> usize {
    STATE.with(|s| (1..=192).filter(|&i| s.borrow().0.class(i).is_some()).count())
}

/// Every screen, the fullest of each, against the loader's checker; the most objects alive at once stays in the
/// budget, and leaving a screen frees what it made.
#[test]
fn every_screen_builds_within_the_budget() {
    reset();
    let api = Box::leak(Box::new(api()));
    let lv = api.lv().unwrap();
    let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
    cmf_look::font(&mut b).unwrap();
    b.submit(&lv).unwrap();
    cmf_look::theme(&mut b).unwrap();
    b.submit(&lv).unwrap();
    let mut clock = Clock::new(api);
    let mut ui = Box::new(Ui::new());
    let accent = cmf_look::ACCENT;

    let empty = History::new();
    ui.home(&mut b, &lv, &mut clock, &empty, accent).unwrap();
    assert_eq!(ui.on, Shown::Home);
    let mut full = History::new();
    for i in 0..10 {
        full.add(&format!("A question about something number {i} that is long"), &"A sentence of an answer. ".repeat(12));
    }
    ui.home(&mut b, &lv, &mut clock, &full, accent).unwrap();
    let home_objs = live();
    assert_eq!(ui.action(ui.ask), Action::Ask);

    ui.listening(&mut b, &lv, &mut clock, false, accent).unwrap();
    for (i, lvl) in [0, 40, 100, 100, 10].iter().enumerate() {
        ui.listening_update(&mut b, i > 0, *lvl, i as u32 * 900, accent).unwrap();
        b.submit(&lv).unwrap();
    }
    ui.thinking(&mut b, &lv, &mut clock, accent).unwrap();
    for step in 0..4 {
        ui.thinking_update(&mut b, "What is the tallest mountain in the whole world, and how tall is it?", step).unwrap();
        b.submit(&lv).unwrap();
    }

    let mut s = Box::new(Session::new());
    let long = "Mount Everest is the tallest mountain above sea level, at 8,849 meters. It sits on the border of Nepal and China. Climbers usually go up in May. ".repeat(5);
    s.show("What is the tallest mountain?", &long);
    s.cut = true;
    ui.answer(&mut b, &lv, &mut clock, &s, accent).unwrap();
    assert_eq!(ui.on, Shown::Answer);

    for f in [Fault::Key, Fault::Refused, Fault::VoiceOff, Fault::NoPhone, Fault::MicOld] {
        ui.error(&mut b, &lv, &mut clock, (f, 400, ""), accent).unwrap();
    }
    ui.home(&mut b, &lv, &mut clock, &full, accent).unwrap();
    assert_eq!(live(), home_objs, "going home frees all the overlays made");
    assert!(peak() <= 192, "peak {}", peak());
    std::println!("home {home_objs} objects, peak {}", peak());
    let _ = Stage::Idle;
}

#[test]
fn every_fault_has_words_that_fit_a_label() {
    use crate::session::Fault::*;
    for f in [Mic, MicOld, TooShort, NoSpeech, NoPhone, AllowVoice, VoiceOff, UpdateCompanion, Transcribe, AllowWeb, WebOff, Key, Credit, Busy, Network, Refused, Failed] {
        let t = crate::ui::fault_text(f);
        assert!(!t.is_empty() && t.len() <= 128 && t.is_ascii(), "{f:?}");
        assert!(!t.contains('\u{2014}'));
    }
}

#[test]
fn an_unknown_error_shows_its_status() {
    let words = |f, code| crate::ui::fault_words(f, code, "").as_str().to_string();
    assert_eq!(
        crate::ui::fault_words(Fault::Failed, 400, "anthropic-version: header is required").as_str(),
        "Error 400: anthropic-version: header is required"
    );
    assert!(crate::ui::fault_words(Fault::Failed, 400, &"long words ".repeat(30)).as_str().starts_with("Error 400: long words"));
    assert_eq!(words(Fault::Failed, 400), "Claude answered with error 400.");
    assert_eq!(words(Fault::Failed, 0), crate::ui::fault_text(Fault::Failed));
    assert_eq!(words(Fault::Credit, 402), crate::ui::fault_text(Fault::Credit));
}
