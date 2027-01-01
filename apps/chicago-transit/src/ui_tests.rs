//! Every screen against the loader's own checker: each batch valid, the objects within budget, and an update in
//! place for a change of text.

use crate::app::App;
use crate::app::Which;
use crate::ui::{self, Action, Gps, Kind, Page, Picked, Screen, Spec};
use cmf_wp2_app::{Api, Event, Time, lv::*, stock};
use std::cell::{Cell, RefCell};
use wp2_core::lvcmd::{self, Table};

thread_local! {
    static STATE: RefCell<(Table, u8, usize, usize)> = RefCell::new((Table::new(), 0, 0, 0));
    /// The accent service answers as a Watch 3 Pro's loader: the pages then draw a clock.
    static WP3: Cell<bool> = const { Cell::new(false) };
}

/// A request to the accent service: its magic, and where the face's model is in the answer.
const ACCENT_REQ: [u8; 4] = [0x1E, 128, 0, 0];
const ACCENT_MODEL: usize = 17;

extern "C" fn submit(p: *const u8, n: usize) -> i32 {
    let bytes = unsafe { std::slice::from_raw_parts(p, n) };
    if n == 132 && bytes[..4] == ACCENT_REQ {
        if !WP3.with(Cell::get) {
            return -22;
        }
        // SAFETY: the SDK's request buffer, a static it writes and reads back
        unsafe { *p.cast_mut().add(ACCENT_MODEL) = 1 };
        return 0;
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if let Err(e) = lvcmd::validate(bytes, &s.0, s.1) {
            return e.code();
        }
        s.3 += 1;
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

const TRAIN: &[u8] = include_bytes!("fixtures/train.json");
const BUS: &[u8] = include_bytes!("fixtures/bus.json");

fn http(id: u8, v: &[u8]) -> Vec<Vec<u8>> {
    let head = [200u16.to_le_bytes(), (v.len() as u16).to_le_bytes()].concat();
    let mut rs: Vec<&[u8]> = vec![&head];
    rs.extend(v.chunks(121));
    let n = rs.len() as u8;
    rs.iter().enumerate().map(|(i, r)| [&[b'R', b'1', b'A', id, 0, i as u8, n], *r].concat()).collect()
}

fn stored(id: u8, v: &[u8]) -> Vec<Vec<u8>> {
    let head = (v.len() as u16).to_le_bytes();
    vec![[&[b'R', b'1', b'A', id, 0, 0, 2][..], &head].concat(), [&[b'R', b'1', b'A', id, 0, 1, 2][..], v].concat()]
}

/// An app with six saved stops, every one answered, and stops near Belmont.
fn full_app() -> Box<App> {
    let mut a = Box::new(App::new());
    a.refresh(0);
    let answer = |a: &mut App, f: &dyn Fn(u8, &str) -> Vec<Vec<u8>>| {
        let m = a.poll(0).unwrap().to_vec();
        a.sent();
        for r in f(m[3], std::str::from_utf8(&m[5..]).unwrap_or("")) {
            a.reply(&r, 0);
        }
    };
    answer(&mut a, &|id, _| stored(id, b"T 41320 5\nB 1820 4 22\nT 30070 0\nB 1874 2\nT 40380 3\nB 99 1"));
    answer(&mut a, &|id, _| stored(id, b"Red,Brn,22,Y,Blue,G,Org,Pink"));
    answer(&mut a, &|id, _| stored(id, b"$"));
    answer(&mut a, &|id, _| stored(id, b"$"));
    a.focus = crate::app::Focus::Board(Which::Station(0));
    a.near_on(true);
    a.position(4193970, -8765341, 0);
    while a.poll(0).is_some() {
        answer(&mut a, &|id, u| {
            let body = if u.contains("ttarrivals") {
                TRAIN.to_vec()
            } else if u.contains("getpredictions") {
                BUS.to_vec()
            } else if u.contains("routes.aspx") {
                include_bytes!("fixtures/status.json").to_vec()
            } else {
                include_bytes!("fixtures/alerts.json").to_vec()
            };
            http(id, &body)
        });
    }
    a
}

const PICKED: Picked = Picked { near: Which::Station(0), alert: None };

/// Draws the pages around `at` as the app does.
fn draw(b: &mut Batch, lv: &Lv, app: &App, screen: &mut Screen, spec: &mut Spec, at: usize, gps: Gps, picked: Picked, now: u32) {
    let (pages, n) = ui::pages(app);
    let pages = &pages[..n];
    if !screen.layout(b, lv, pages, at).unwrap() {
        screen.go(b, lv, at).unwrap();
    }
    screen.tick(b, lv, &api()).unwrap();
    let (shown, at) = screen.shown(pages, at);
    screen.keep_near(b, lv, at).unwrap();
    for (i, p) in shown.iter().enumerate() {
        if let Some(p) = p {
            ui::spec(app, *p, gps, picked, now, spec);
            screen.show(b, lv, i, spec, stock::ACCENT).unwrap();
        }
    }
}

/// A clock as `main` makes one, on a Watch 3 Pro (`wp3`, it shows) or a Watch Pro 2.
fn clock(wp3: bool) -> cmf_look::Clock {
    WP3.with(|w| w.set(wp3));
    cmf_look::Clock::new(&api())
}

fn live() -> usize {
    STATE.with(|s| (1..=192).filter(|&i| s.borrow().0.class(i).is_some()).count())
}

fn start_lv() -> (Lv, Batch) {
    STATE.with(|s| *s.borrow_mut() = (Table::new(), 0, 0, 0));
    let lv = Box::leak(Box::new(api())).lv().unwrap();
    let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
    ui::fonts(&mut b).unwrap();
    b.submit(&lv).unwrap();
    ui::theme(&mut b).unwrap();
    b.submit(&lv).unwrap();
    (lv, b)
}

#[test]
fn every_page_fits_the_loader() {
    let (lv, mut b) = start_lv();
    let app = full_app();
    let mut spec = Box::new(Spec::new());
    let (_, n) = ui::pages(&app);
    assert_eq!(n, 8, "Near you, six stops, Alerts");
    let mut first = [0; 2];
    for wp3 in [true, false] {
        let mut screen = Box::new(Screen::new());
        screen.setup(false, clock(wp3));
        draw(&mut b, &lv, &app, &mut screen, &mut spec, 0, Gps::On, PICKED, 0);
        first[wp3 as usize] = live();
        // swipe through every page and back, with every alert open
        for at in (0..n).chain((0..n).rev()) {
            for gps in [Gps::On, Gps::Off] {
                for alert in [None, Some(0), Some(3)] {
                    draw(&mut b, &lv, &app, &mut screen, &mut spec, at, gps, Picked { alert, ..PICKED }, 0);
                }
            }
        }
        // each nearby stop picked
        for near in [Which::Station(1), Which::Stop(0), Which::Stop(3)] {
            screen.reset_page(&mut b, &lv, 0).unwrap();
            draw(&mut b, &lv, &app, &mut screen, &mut spec, 0, Gps::On, Picked { near, ..PICKED }, 0);
        }
        screen.clear(&mut b, &lv).unwrap();
    }
    assert_eq!(first[1] - first[0], n, "a clock on each page of a Watch 3 Pro");
    // next to the face: one page, no pager
    let mut screen = Box::new(Screen::new());
    screen.setup(true, clock(true));
    for at in 0..n {
        draw(&mut b, &lv, &app, &mut screen, &mut spec, at, Gps::On, PICKED, 0);
    }
    screen.clear(&mut b, &lv).unwrap();
    // an empty app too: cards that say why
    let empty = Box::new(App::new());
    let mut screen = Box::new(Screen::new());
    screen.setup(false, clock(true));
    for at in 0..2 {
        draw(&mut b, &lv, &empty, &mut screen, &mut spec, at, Gps::On, PICKED, 0);
    }
    let peak = STATE.with(|s| s.borrow().2);
    assert!(peak <= 192, "{peak} objects");
}

#[test]
fn a_stop_shows_its_lines_soonest_first() {
    let app = full_app();
    let mut spec = Box::new(Spec::new());
    ui::spec(&app, Page::Saved(0), Gps::On, PICKED, 0, &mut spec);
    let r = spec.rows();
    assert_eq!((r[0].kind, r[0].title.as_str(), r[0].line.as_str()), (Kind::Header, "Belmont", "5 min walk"));
    // walk 5: the Loop train in 242 s is too soon, the 95th one in 482 s: leave in 182 s
    assert_eq!((r[1].kind, r[1].title.as_str()), (Kind::Card, "Leave in 4 min"));
    let lines: Vec<_> = r.iter().filter(|r| r.kind == Kind::Line && !r.right.is_empty()).collect();
    assert!(!lines.is_empty() && lines.len() <= 4);
    for l in &lines {
        assert!(l.right.as_str() == "Due" || l.right.as_str().parse::<u32>().is_ok(), "{:?}", l.right);
    }
    // one card per line and direction
    let mut seen: Vec<(&str, &str)> = lines.iter().map(|l| (l.title.as_str(), l.line.as_str().split(',').next().unwrap())).collect();
    let all = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), all);
    // the alerts of its lines follow, and a tap opens them on Alerts
    assert!(r.iter().any(|r| matches!(r.action, Action::Alert(_))));
    // the leave card turns into the accent "Leave now" once it's time
    ui::spec(&app, Page::Saved(0), Gps::On, PICKED, 190_000, &mut spec);
    assert_eq!((spec.rows()[1].kind, spec.rows()[1].title.as_str()), (Kind::Action, "Leave now"));
}

#[test]
fn a_tick_draws_in_place() {
    let (lv, mut b) = start_lv();
    let app = full_app();
    let mut screen = Box::new(Screen::new());
    screen.setup(false, clock(true));
    let mut spec = Box::new(Spec::new());
    draw(&mut b, &lv, &app, &mut screen, &mut spec, 1, Gps::On, PICKED, 0);
    let objects = live();
    draw(&mut b, &lv, &app, &mut screen, &mut spec, 1, Gps::On, PICKED, 61_000);
    assert_eq!(objects, live(), "same objects, new text");
}

#[test]
fn near_you_opens_on_the_nearest_stop() {
    let app = full_app();
    let mut spec = Box::new(Spec::new());
    ui::spec(&app, Page::Near, Gps::On, PICKED, 0, &mut spec);
    let r = spec.rows();
    assert_eq!(r[0].title.as_str(), "Belmont");
    assert!(r[0].line.as_str().starts_with("Near you, ") || r[0].line.as_str() == "You're here", "{:?}", r[0].line);
    // saved already: no save button; the other stops around follow, a tap shows one
    assert!(r.iter().any(|r| r.title.as_str() == "Saved"));
    assert!(r.iter().any(|r| r.action == Action::Select(Which::Station(1))));
    ui::spec(&app, Page::Near, Gps::On, Picked { near: Which::Station(1), ..PICKED }, 0, &mut spec);
    assert_eq!(spec.rows()[0].title.as_str(), "Wellington");
    assert!(spec.rows().iter().any(|r| r.action == Action::Save));
    // the watch at Belmont opens on its saved page
    let (pages, n) = ui::pages(&app);
    assert_eq!(pages[ui::start(&app, &pages[..n], true)], Page::Saved(0));
    // without the GPS: the first saved stop, and Near you says why it's empty
    let empty = Box::new(App::new());
    let (pages, n) = ui::pages(&empty);
    assert_eq!(ui::start(&empty, &pages[..n], true), 0);
    ui::spec(&app, Page::Near, Gps::Off, PICKED, 0, &mut spec);
    assert!(spec.rows().iter().any(|r| r.title.as_str() == "Belmont" || r.title.as_str() == "No GPS on this watch"));
}

#[test]
fn the_widget_gives_clock_times() {
    let app = full_app();
    let (title, value) = ui::widget(&app, 0, 0, 13, 58).unwrap();
    assert_eq!(title.as_str(), "Belmont");
    assert!(title.len() <= 23 && value.len() <= 39, "{value:?}");
    assert!(value.as_str().contains(":"), "{value:?}");
    assert!(value.as_str().contains(" 2:0") || value.as_str().contains(" 1:5"), "{value:?}");
}
