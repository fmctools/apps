//! The app against a fake phone: what it asks, in which order, and what the answers do.

use crate::app::*;
use crate::cta::{self, Level};
use companion_rpc as rpc;

const TRAIN: &[u8] = include_bytes!("fixtures/train.json");
const BUS: &[u8] = include_bytes!("fixtures/bus.json");
const STATUS: &[u8] = include_bytes!("fixtures/status.json");
const ALERTS: &[u8] = include_bytes!("fixtures/alerts.json");
const NORMAL: &[u8] = br#"{"CTARoutes":{"RouteInfo":{"Route":"Clark","ServiceId":"22","RouteStatus":"Normal Service"}}}"#;

fn app() -> Box<App> {
    Box::new(App::new())
}

/// The phone's answer to `id`, in messages.
fn answer(id: u8, status: u8, head: &[u8], body: &[u8]) -> Vec<Vec<u8>> {
    let mut rs: Vec<&[u8]> = if status == rpc::OK && !head.is_empty() { vec![head] } else { Vec::new() };
    rs.extend(body.chunks(rpc::RECORD_MAX));
    let n = rs.len() as u8;
    if n == 0 {
        return vec![vec![b'R', b'1', b'A', id, status, 0, 0]];
    }
    rs.iter().enumerate().map(|(i, r)| [&[b'R', b'1', b'A', id, status, i as u8, n], *r].concat()).collect()
}

fn stored(id: u8, v: &[u8]) -> Vec<Vec<u8>> {
    if v.is_empty() {
        return answer(id, rpc::OK, &[], &[]);
    }
    answer(id, rpc::OK, &(v.len() as u16).to_le_bytes(), v)
}

fn http(id: u8, code: u16, v: &[u8]) -> Vec<Vec<u8>> {
    answer(id, rpc::OK, &[code.to_le_bytes(), (v.len() as u16).to_le_bytes()].concat(), v)
}

/// The request due at `now`, all its messages taken: (id, method, args of the first message).
fn asked(a: &mut App, now: u32) -> Option<(u8, u8, Vec<u8>)> {
    let m = a.poll(now)?.to_vec();
    a.sent();
    while a.poll(now).is_some() {
        a.sent();
    }
    Some((m[3], m[4], m[5..].to_vec()))
}

fn give(a: &mut App, ms: Vec<Vec<u8>>, now: u32) {
    for m in ms {
        a.reply(&m, now);
    }
}

fn url(args: &[u8]) -> &str {
    core::str::from_utf8(args).unwrap()
}

/// Starts `a` with these settings, both keys kept on the phone; returns the time.
fn start(a: &mut App, stops: &[u8], routes: &[u8]) -> u32 {
    start_keys(a, stops, routes, b"$", b"$")
}

fn start_keys(a: &mut App, stops: &[u8], routes: &[u8], train: &[u8], bus: &[u8]) -> u32 {
    a.refresh(0);
    let (id, m, args) = asked(a, 0).unwrap();
    assert_eq!((m, &args[..]), (rpc::method::STORAGE_GET, &b"stops"[..]));
    give(a, stored(id, stops), 0);
    let (id, m, args) = asked(a, 0).unwrap();
    assert_eq!((m, &args[..]), (rpc::method::STORAGE_GET, &b"alerts"[..]));
    give(a, stored(id, routes), 0);
    let (id, m, args) = asked(a, 0).unwrap();
    assert_eq!((m, &args[..]), (rpc::method::STORAGE_GET, &b"train-key"[..]));
    give(a, stored(id, train), 0);
    let (id, m, args) = asked(a, 0).unwrap();
    assert_eq!((m, &args[..]), (rpc::method::STORAGE_GET, &b"bus-key"[..]));
    give(a, stored(id, bus), 0);
    0
}

#[test]
fn a_key_on_the_phone_is_a_placeholder() {
    let mut a = app();
    let now = start(&mut a, b"T 41320 5\nB 1820 4 22", b"Red");
    let (_, m, args) = asked(&mut a, now).unwrap();
    assert_eq!(m, rpc::method::HTTP_GET);
    assert!(url(&args).ends_with("&key=$key$"), "{}", url(&args));
}

#[test]
fn a_key_on_the_watch_goes_in_the_address() {
    // a companion without setSecret: the watch has the key, and the address no longer fits one message
    let key = "0123456789abcdef0123456789abcdef";
    let mut a = app();
    let now = start_keys(&mut a, b"T 41320 5", b"Red", key.as_bytes(), b"$");
    let mut parts = Vec::new();
    let first = a.poll(now).unwrap().to_vec();
    a.sent();
    parts.push(first);
    while let Some(m) = a.poll(now) {
        parts.push(m.to_vec());
        a.sent();
    }
    assert_eq!(parts[0][4], rpc::method::HTTP_REQUEST);
    assert_eq!(parts.len(), 2);
    // index, total, then method GET, the address's length and the address
    let joined: Vec<u8> = parts.iter().flat_map(|m| m[7..].to_vec()).collect();
    assert_eq!(joined[0], rpc::http::GET);
    let address = url(&joined[2..2 + joined[1] as usize]);
    assert_eq!(address, cta::train_url(41320, 6, key).as_str());
    assert!(address.ends_with(&format!("&key={key}")));
}

#[test]
fn no_key_asks_nothing() {
    let mut a = app();
    let now = start_keys(&mut a, b"T 41320 5\nB 1820 4 22", b"", b"", b"$");
    // the train has no key: its board says so without asking, and the bus is asked for
    assert!(asked(&mut a, now).is_none());
    assert_eq!(a.wait(now), 0);
    let (_, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("getpredictions"), "{}", url(&args));
    assert_eq!(a.saved[0].state, State::NoKey);
}

#[test]
fn settings_then_arrivals_then_alerts() {
    let mut a = app();
    let now = start(&mut a, b"T 41320 5\nB 1820 4 22", b"");
    assert_eq!(a.config.saved().len(), 2);
    assert_eq!(a.saved[0].name.as_str(), "Belmont");
    assert_eq!(a.saved[1].name.as_str(), "Stop 1820");
    // the routes of the saved stops: Belmont's three lines and the 22
    let r: Vec<_> = a.alerts().iter().map(|x| x.route.code()).collect();
    assert_eq!(r, ["Red", "Brn", "P", "22"]);

    let (id, m, args) = asked(&mut a, now).unwrap();
    assert_eq!(m, rpc::method::HTTP_GET);
    assert_eq!(url(&args), cta::train_url(41320, 6, "$key$").as_str());
    give(&mut a, http(id, 200, TRAIN), now);
    assert_eq!((a.saved[0].state, a.saved[0].list.n), (State::Ok, 4));

    let (id, _, args) = asked(&mut a, now).unwrap();
    assert_eq!(url(&args), cta::bus_url(&[1820], "22", 6, "$key$").as_str());
    give(&mut a, http(id, 200, BUS), now);
    assert_eq!(a.saved[1].name.as_str(), "Clark & Belmont");
    assert_eq!(a.saved[1].list.n, 2);

    // the Red Line's status, then its headline (the sudden alerts first), then the other routes
    let (id, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("routes.aspx?routeid=Red&"), "{}", url(&args));
    give(&mut a, http(id, 200, STATUS), now);
    assert_eq!((a.alerts()[0].status.as_str(), a.alerts()[0].level), ("Minor Delays", Level::Trouble));
    assert!(!a.buzz, "no buzz for what was there when the app opened");
    let (id, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("alerts.aspx?routeid=Red&activeonly=true&planned=false"), "{}", url(&args));
    give(&mut a, http(id, 200, ALERTS), now);
    for code in ["Brn", "P", "22"] {
        let (id, _, args) = asked(&mut a, now).unwrap();
        assert!(url(&args).contains(&format!("routes.aspx?routeid={code}&")), "{}", url(&args));
        give(&mut a, http(id, 200, NORMAL), now);
    }
    assert_eq!(a.alerts()[0].headline.as_str(), "Red Line Trains Operating with Residual Delays");
    // nothing more until the arrivals are 30 s old
    assert!(asked(&mut a, now + 1000).is_none());
    assert_eq!(a.wait(now), BOARD_MS);
    let (_, _, args) = asked(&mut a, BOARD_MS).unwrap();
    assert!(url(&args).contains("ttarrivals"));
}

#[test]
fn no_planned_alert_fits_then_the_status_is_enough() {
    let mut a = app();
    let now = start(&mut a, b"", b"22");
    let (id, ..) = asked(&mut a, now).unwrap();
    give(&mut a, http(id, 200, br#"{"CTARoutes":{"RouteInfo":{"RouteStatus":"Planned Reroute"}}}"#), now);
    assert_eq!(a.alerts()[0].level, Level::Note);
    let (id, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("planned=false"));
    give(&mut a, http(id, 200, br#"{"CTAAlerts":{"ErrorCode":"0"}}"#), now);
    let (id, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("accessibility=false"), "{}", url(&args));
    give(&mut a, answer(id, rpc::TOO_LARGE, &[], &[]), now);
    assert!(a.alerts()[0].headline.is_empty());
    assert!(asked(&mut a, now + 1000).is_none());
}

#[test]
fn trouble_that_starts_while_open_buzzes() {
    let mut a = app();
    let now = start(&mut a, b"", b"Red");
    let (id, ..) = asked(&mut a, now).unwrap();
    give(&mut a, http(id, 200, br#"{"CTARoutes":{"RouteInfo":{"RouteStatus":"Normal Service"}}}"#), now);
    assert!(!a.buzz);
    let t = STATUS_MS;
    let (id, ..) = asked(&mut a, t).unwrap();
    give(&mut a, http(id, 200, STATUS), t);
    assert!(a.buzz);
}

#[test]
fn time_to_leave_buzzes_once_per_train() {
    let mut a = app();
    let now = start(&mut a, b"T 41320 4", b"Y");
    let (id, ..) = asked(&mut a, now).unwrap();
    give(&mut a, http(id, 200, TRAIN), now);
    // Howard in 62 s can't be made with a 4-minute walk; the Loop train in 242 s is the one: leave in 2 s
    let (arr, lead) = a.leave(0, now).unwrap();
    assert_eq!((arr.dest.as_str(), lead), ("Loop", 2));
    a.tick(now);
    assert!(!a.buzz);
    a.tick(now + 2_000);
    assert!(a.buzz);
    a.buzz = false;
    a.tick(now + 20_000);
    assert!(!a.buzz, "the same train buzzes once");
    // 35 s late: that one is gone, the next is 95th in 482 s
    let (arr, _) = a.leave(0, now + 35_000).unwrap();
    assert_eq!(arr.dest.as_str(), "95th/Dan Ryan");
    // no walk time: no buzz
    let mut b = app();
    let now = start(&mut b, b"T 41320 0", b"Y");
    let (id, ..) = asked(&mut b, now).unwrap();
    give(&mut b, http(id, 200, TRAIN), now);
    assert!(b.leave(0, now).is_none());
    b.tick(now + 60_000);
    assert!(!b.buzz);
}

#[test]
fn old_arrivals_never_buzz() {
    let mut a = app();
    let now = start(&mut a, b"T 41320 4", b"Y");
    let (id, ..) = asked(&mut a, now).unwrap();
    give(&mut a, http(id, 200, TRAIN), now);
    a.saved[0].at = now;
    a.tick(now + 4 * 60_000);
    assert!(!a.buzz);
}

#[test]
fn a_body_too_large_asks_for_fewer() {
    let mut a = app();
    let now = start(&mut a, b"B 1820 3", b"Y");
    let (id, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("top=6"));
    give(&mut a, answer(id, rpc::TOO_LARGE, &[], &[]), now);
    let (_, _, args) = asked(&mut a, now).unwrap();
    assert!(url(&args).contains("top=3"), "{}", url(&args));
}

#[test]
fn keys_and_allowing() {
    let cases: [(Vec<Vec<u8>>, State); 5] = [
        (answer(5, rpc::ASK, &[], &[]), State::Ask),
        (answer(5, rpc::DENIED, &[], &[]), State::Denied),
        (http(5, 200, br#"{"ctatt":{"tmst":"2026-12-22T15:54:58","errCd":"100"}}"#), State::NoKey),
        (http(5, 200, br#"{"ctatt":{"tmst":"2026-12-22T15:54:58","errCd":"101"}}"#), State::BadKey),
        (http(5, 503, b"busy"), State::Failed),
    ];
    for (ms, state) in cases {
        let mut a = app();
        let now = start(&mut a, b"T 30256 2", b"Y");
        let (id, ..) = asked(&mut a, now).unwrap();
        assert_eq!(id, 5);
        give(&mut a, ms, now);
        assert_eq!(a.saved[0].state, state);
        assert!(!a.saved[0].got);
    }
}

#[test]
fn settings_saved_on_the_phone_are_read_again() {
    let mut a = app();
    let now = start(&mut a, b"T 41320 5", b"Y");
    a.reply(b"R1C", now);
    let (id, _, args) = asked(&mut a, now).unwrap();
    assert_eq!(args, b"stops");
    give(&mut a, stored(id, b"B 1820 2"), now);
    asked(&mut a, now).unwrap(); // alerts
    assert_eq!(a.config.saved()[0].id, 1820);
    assert_eq!(a.saved[0].name.as_str(), "Stop 1820");
}

#[test]
fn no_phone_keeps_asking_slower() {
    let mut a = app();
    a.refresh(0);
    assert!(asked(&mut a, 0).is_some());
    assert!(asked(&mut a, 2_999).is_none());
    assert!(asked(&mut a, 3_000).is_some());
    assert!(a.silent());
    assert!(asked(&mut a, 8_999).is_none());
    assert!(asked(&mut a, 9_000).is_some());
}

#[test]
fn near_the_watch_and_saving_a_stop() {
    let mut a = app();
    let now = start(&mut a, b"T 41320 5", b"Y");
    a.focus = Focus::Board(Which::Station(0));
    a.near_on(true);
    // Belmont and Sheffield
    a.position(4193970, -8765341, now);
    assert_eq!(a.near.n_stations, 2);
    assert_eq!(a.near.boards[0].name.as_str(), "Belmont");
    assert!(a.near.n_stops >= 2, "{}", a.near.n_stops);
    let stops: Vec<u16> = a.near.stops[..a.near.n_stops as usize].iter().map(|s| s.0).collect();
    // a small move keeps them
    a.position(4193975, -8765340, now);
    assert_eq!(a.near.stops[..a.near.n_stops as usize].iter().map(|s| s.0).collect::<Vec<_>>(), stops);
    // all asked for: the saved stop, two stations, each bus stop
    let mut urls = Vec::new();
    while let Some((id, _, args)) = asked(&mut a, now) {
        let u = url(&args).to_string();
        let body = if u.contains("getpredictions") {
            BUS.to_vec()
        } else if u.contains("ttarrivals") {
            TRAIN.to_vec()
        } else {
            NORMAL.to_vec()
        };
        // the first stop's answer: the fixture's stop 1820 as the stop asked for
        let body = if u.contains("getpredictions") {
            String::from_utf8(body).unwrap().replace("\"1820\"", &format!("\"{}\"", stops[0])).into_bytes()
        } else {
            body
        };
        give(&mut a, http(id, 200, &body), now);
        urls.push(u);
    }
    assert_eq!(urls.iter().filter(|u| u.contains("ttarrivals")).count(), 3, "{urls:?}");
    let bus: Vec<_> = urls.iter().filter(|u| u.contains("getpredictions")).collect();
    assert_eq!(bus.len(), stops.len(), "one request a bus stop");
    for (u, s) in bus.iter().zip(&stops) {
        assert!(u.contains(&format!("stpid={s}&")), "{u}");
    }
    let near_bus = &a.near.boards[NEAR_STATIONS];
    assert_eq!((near_bus.name.as_str(), near_bus.list.n), ("Clark & Belmont", 2));

    // save the first bus stop: storage.put of the whole list
    assert!(!a.is_saved(true, stops[0]));
    a.save_near(Which::Stop(0), now);
    let m = a.poll(now).unwrap().to_vec();
    assert_eq!(m[4], rpc::method::STORAGE_PUT);
    let mut parts = vec![m];
    a.sent();
    while let Some(p) = a.poll(now) {
        parts.push(p.to_vec());
        a.sent();
    }
    let id = parts[0][3];
    give(&mut a, answer(id, rpc::OK, &[], &[]), now);
    assert_eq!(a.saving, Saving::Done);
    assert!(a.is_saved(true, stops[0]));
    assert_eq!(a.config.saved().len(), 2);
}
