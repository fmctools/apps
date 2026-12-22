//! Every screen against the loader's own checker: each batch valid, the objects within budget, and an update in
//! place for a change of text.

use crate::app::App;
use crate::ui::{self, Action, Gps, Kind, Screen, Spec, View};
use cmf_wp2_app::{Api, Event, Time, lv::*, stock};
use std::cell::RefCell;
use wp2_core::lvcmd::{self, Table};

thread_local! {static STATE: RefCell<(Table, u8, usize, usize)> = RefCell::new((Table::new(), 0, 0, 0));}

extern "C" fn submit(p: *const u8, n: usize) -> i32 {
    let bytes = unsafe { std::slice::from_raw_parts(p, n) };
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
    a.focus = crate::app::Focus::Near;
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

#[test]
fn every_screen_fits_the_loader() {
    STATE.with(|s| *s.borrow_mut() = (Table::new(), 0, 0, 0));
    let api = api();
    let lv = api.lv().unwrap();
    let mut b = Batch::new().unwrap();
    ui::fonts(&mut b).unwrap();
    b.submit(&lv).unwrap();
    let app = full_app();
    let mut screen = Box::new(Screen::new());
    let mut spec = Box::new(Spec::new());
    let views = [
        View::Home,
        View::Saved(0),
        View::Saved(1),
        View::Saved(5),
        View::Near,
        View::NearStation(0),
        View::NearStop(0),
        View::Alerts,
        View::Alert(0),
        View::Alert(3),
    ];
    for v in views {
        for gps in [Gps::On, Gps::Off] {
            ui::spec(&app, v, gps, 0, &mut spec);
            screen.clear(&mut b, &lv).unwrap();
            screen.show(&mut b, &lv, &spec, stock::ACCENT).unwrap();
        }
    }
    // an empty app too: notes instead of rows
    let empty = Box::new(App::new());
    for v in [View::Home, View::Saved(0), View::Near, View::Alerts, View::Alert(0)] {
        ui::spec(&empty, v, Gps::On, 0, &mut spec);
        screen.clear(&mut b, &lv).unwrap();
        screen.show(&mut b, &lv, &spec, stock::ACCENT).unwrap();
    }
    let peak = STATE.with(|s| s.borrow().2);
    assert!(peak <= 192, "{peak} objects");
}

#[test]
fn the_home_screen_says_what_matters() {
    let app = full_app();
    let mut spec = Box::new(Spec::new());
    ui::spec(&app, View::Home, Gps::On, 0, &mut spec);
    let rows = spec.rows();
    assert_eq!(spec.title.as_str(), "Chicago Transit");
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0].title.as_str(), "Belmont");
    // walk 5: the Loop train in 242 s is too soon, the 95th one in 482 s: leave in 182 s
    assert_eq!(rows[0].line.as_str(), "Leave in 4 min");
    assert_eq!(rows[1].title.as_str(), "Clark & Belmont");
    assert_eq!(rows[2].line.as_str(), "Due, 4, 8 min");
    assert_eq!(rows[6].title.as_str(), "Near me");
    assert_eq!(rows[7].line.as_str(), "8 routes have alerts");
    assert!(rows[7].accent);
    // the leave row turns into the accent "Leave now" once it's time
    ui::spec(&app, View::Home, Gps::On, 190_000, &mut spec);
    assert_eq!((spec.rows()[0].line.as_str(), spec.rows()[0].accent), ("Leave now", true));
    assert!(spec.rows().iter().all(|r| r.kind == Kind::Note || r.action != Action::None));
}

#[test]
fn a_tick_draws_in_place() {
    STATE.with(|s| *s.borrow_mut() = (Table::new(), 0, 0, 0));
    let api = api();
    let lv = api.lv().unwrap();
    let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
    ui::fonts(&mut b).unwrap();
    b.submit(&lv).unwrap();
    let app = full_app();
    let mut screen = Box::new(Screen::new());
    let mut spec = Box::new(Spec::new());
    ui::spec(&app, View::Saved(0), Gps::On, 0, &mut spec);
    screen.show(&mut b, &lv, &spec, stock::ACCENT).unwrap();
    let objects = STATE.with(|s| (1..=192).filter(|&i| s.borrow().0.class(i).is_some()).count());
    ui::spec(&app, View::Saved(0), Gps::On, 61_000, &mut spec);
    screen.show(&mut b, &lv, &spec, stock::ACCENT).unwrap();
    let after = STATE.with(|s| (1..=192).filter(|&i| s.borrow().0.class(i).is_some()).count());
    assert_eq!(objects, after, "same objects, new text");
}

#[test]
fn near_me_lists_stations_then_bus_stops() {
    let app = full_app();
    let mut spec = Box::new(Spec::new());
    ui::spec(&app, View::Near, Gps::On, 0, &mut spec);
    let r = spec.rows();
    assert_eq!(r[0].title.as_str(), "Belmont");
    assert!(r[0].line.as_str().starts_with("0 m: ") || r[0].line.as_str().ends_with("min"), "{:?}", r[0].line);
    assert_eq!(r.last().unwrap().title.as_str(), "Back");
    ui::spec(&app, View::Near, Gps::Off, 0, &mut spec);
    assert_eq!(spec.rows()[0].line.as_str(), "No GPS on this watch");
}
