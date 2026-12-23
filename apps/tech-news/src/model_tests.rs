extern crate std;

use super::*;
use std::vec::Vec;

const FRONT: &[u8] = include_bytes!("fixtures/front.json");
const WALL: i32 = 1440 * 20_000 + 14 * 60 + 5;

/// `R1A id status index total record`.
fn msg(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
    let mut m = Vec::from(&b"R1A"[..]);
    m.extend_from_slice(&[id, status, index, total]);
    m.extend_from_slice(record);
    m
}

/// An `http.request` answer as the phone sends it: the head, then the body in 121-byte chunks.
fn answer(id: u8, code: u16, body: &[u8]) -> Vec<Vec<u8>> {
    let chunks: Vec<&[u8]> = body.chunks(rpc::RECORD_MAX).collect();
    let total = 1 + chunks.len() as u8;
    let mut head = Vec::from(code.to_le_bytes());
    head.extend_from_slice(&(body.len() as u16).to_le_bytes());
    let mut out = std::vec![msg(id, rpc::OK, 0, total, &head)];
    for (i, c) in chunks.iter().enumerate() {
        out.push(msg(id, rpc::OK, 1 + i as u8, total, c));
    }
    out
}

fn feed(m: &mut Model, msgs: &[Vec<u8>], now: u32) -> Got {
    let mut got = Got::Nothing;
    for x in msgs {
        if m.reply(x, now, WALL) == Got::Changed {
            got = Got::Changed;
        }
    }
    got
}

/// Sends what is due at `now` as the main loop does (every send succeeding); the messages and the request's id.
fn send_all(m: &mut Model, now: u32) -> (Vec<rpc::Msg>, Option<u8>) {
    let mut out = Vec::new();
    while let Some(q) = m.poll(now) {
        m.sent(0, now);
        out.push(q);
        assert!(out.len() <= 9);
    }
    let id = out.first().map(|q| q.as_bytes()[3]);
    (out, id)
}

/// The joined payload of a multi-part request's messages.
fn joined(msgs: &[rpc::Msg]) -> Vec<u8> {
    let mut v = Vec::new();
    for (k, q) in msgs.iter().enumerate() {
        let b = q.as_bytes();
        assert_eq!(&b[..3], b"R1Q");
        assert_eq!(b[4], rpc::method::HTTP_REQUEST);
        assert_eq!((b[5], b[6]), (k as u8, msgs.len() as u8));
        assert_eq!(b[3], msgs[0].as_bytes()[3], "one id for every part");
        v.extend_from_slice(&b[7..]);
    }
    v
}

#[test]
fn the_request_is_an_http_get_in_two_parts() {
    assert_eq!(URL.len(), 153);
    assert!(URL.len() <= 255 && URL.len() > 123, "too long for http.get, fits http.request");
    assert!(rpc::http_get(1, URL).is_none());
    assert!(URL.contains("attributesToHighlight=none") && URL.contains("hitsPerPage=8"));
    assert_eq!(PARTS, 2);
    let mut m = Model::new();
    m.refresh(0);
    let (msgs, id) = send_all(&mut m, 0);
    assert_eq!(msgs.len(), 2);
    assert_eq!(id, Some(1));
    let p = joined(&msgs);
    assert_eq!(p[0], rpc::http::GET);
    assert_eq!(p[1] as usize, URL.len());
    assert_eq!(&p[2..], URL.as_bytes()); // no body
    assert_eq!(msgs[0].as_bytes().len(), rpc::MSG_MAX);
    // the same bytes as the crate's encoder
    let mut out = [0; rpc::JOINED_MAX];
    let want: Vec<Vec<u8>> =
        rpc::http_request(1, rpc::http::GET, URL, &[], &mut out).unwrap().map(|q| q.as_bytes().to_vec()).collect();
    assert_eq!(msgs.iter().map(|q| q.as_bytes().to_vec()).collect::<Vec<_>>(), want);
}

#[test]
fn a_full_outbox_sends_the_part_again_and_no_phone_stops() {
    let mut m = Model::new();
    m.refresh(0);
    let a = m.poll(0).unwrap();
    m.sent(0, 0);
    let b = m.poll(0).unwrap();
    m.sent(-11, 0);
    assert!(m.poll(50).is_none());
    assert_eq!(m.wait(50), PART_RETRY_MS - 50);
    let b2 = m.poll(PART_RETRY_MS).unwrap();
    assert_eq!(b.as_bytes(), b2.as_bytes());
    assert_ne!(a.as_bytes(), b.as_bytes());
    m.sent(0, PART_RETRY_MS);
    assert!(m.poll(PART_RETRY_MS).is_none());
    // -107: no more parts; the call's timer asks again, from part 0 with a new id
    let mut m = Model::new();
    m.refresh(0);
    m.poll(0).unwrap();
    m.sent(-107, 0);
    assert!(m.poll(10).is_none());
    assert_eq!(m.wait(10), rpc::RETRY_MS - 10);
    let (msgs, id) = send_all(&mut m, rpc::RETRY_MS);
    assert_eq!((msgs.len(), id), (2, Some(2)));
    assert!(m.silent());
}

#[test]
fn an_answer_fills_the_stories() {
    let mut m = Model::new();
    assert!(m.poll(0).is_none()); // nothing until asked
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    let id = id.unwrap();
    assert!(m.running() && m.busy());
    let msgs = answer(id, 200, FRONT);
    assert!(msgs.len() > 10);
    // records in any order; nothing to redraw until the last one
    for x in msgs.iter().rev().skip(1) {
        assert_eq!(m.reply(x, 10, WALL), Got::Nothing);
    }
    assert_eq!(m.reply(&msgs[msgs.len() - 1], 10, WALL), Got::Changed);
    assert_eq!(m.count, 8);
    assert_eq!(m.stories[0].title(), "Amazon Ergo: A fast, cost-effective open-weights model");
    assert_eq!((m.stories[0].points, m.stories[0].comments), (780, Some(335)));
    assert_eq!(m.fetched, Some(WALL));
    assert_eq!(m.status, Status::Ok);
    assert!(!m.running());
    assert!(m.take_dirty() && !m.take_dirty()); // one write per answer
    // the next one in 15 minutes
    assert_eq!(m.wait(10), PERIOD_MS);
    assert!(m.poll(10 + PERIOD_MS - 1).is_none());
    let (msgs, id2) = send_all(&mut m, 10 + PERIOD_MS);
    assert_eq!((msgs.len(), id2), (2, Some(id + 1)));
}

#[test]
fn replies_for_an_old_id_are_dropped() {
    let mut m = Model::new();
    m.refresh(0);
    let (_, first) = send_all(&mut m, 0);
    // silent: asked again with a new id after 3 s
    let (_, again) = send_all(&mut m, rpc::RETRY_MS);
    assert_ne!(first, again);
    assert!(m.silent() && !m.busy());
    assert_eq!(feed(&mut m, &answer(first.unwrap(), 200, FRONT), 3_100), Got::Nothing);
    assert_eq!(m.count, 0);
    assert_eq!(feed(&mut m, &answer(again.unwrap(), 200, FRONT), 3_200), Got::Changed);
    assert!(m.count == 8 && !m.silent());
    // other prefixes and garbage are nothing
    assert_eq!(m.reply(b"hello", 0, WALL), Got::Nothing);
    assert_eq!(m.reply(b"R1A", 0, WALL), Got::Nothing);
    assert_eq!(m.reply(&msg(again.unwrap(), rpc::OK, 0, 2, &[200, 0, 5, 0]), 0, WALL), Got::Nothing); // answered
}

#[test]
fn silence_backs_off() {
    let mut m = Model::new();
    m.refresh(0);
    let mut t = 0;
    send_all(&mut m, t);
    let mut waits = Vec::new();
    for _ in 0..7 {
        let w = m.wait(t);
        waits.push(w);
        t += w;
        assert_eq!(send_all(&mut m, t).0.len(), 2);
    }
    assert_eq!(waits, [3_000, 6_000, 12_000, 24_000, 48_000, 60_000, 60_000]);
    assert!(m.silent() && m.running());
    // the Refresh pill asks a silent phone at once, with a fresh back-off
    m.refresh(t + 10);
    assert_eq!(send_all(&mut m, t + 10).0.len(), 2);
    assert_eq!(m.wait(t + 10), rpc::RETRY_MS);
}

#[test]
fn ask_then_allowed() {
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    assert_eq!(feed(&mut m, &[msg(id.unwrap(), rpc::ASK, 0, 0, &[])], 5), Got::Changed);
    assert_eq!(m.status, Status::Ask);
    assert!(!m.running());
    assert_eq!(m.wait(5), ASK_AGAIN_MS);
    let (_, id) = send_all(&mut m, 5 + ASK_AGAIN_MS);
    assert_eq!(m.status, Status::Ask); // until the phone says otherwise
    feed(&mut m, &answer(id.unwrap(), 200, FRONT), 6 + ASK_AGAIN_MS);
    assert_eq!(m.status, Status::Ok);
    assert_eq!(m.wait(6 + ASK_AGAIN_MS), PERIOD_MS);
}

#[test]
fn denied_and_failures() {
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    feed(&mut m, &[msg(id.unwrap(), rpc::DENIED, 0, 0, &[])], 0);
    assert_eq!(m.status, Status::Denied);
    assert_eq!(m.wait(0), RETRY_FAILED_MS);

    // an HTTP error, a body that isn't the answer, TOO_LARGE, UNAVAILABLE: failed, again in a minute
    let mut t = 0;
    let fails: [Vec<Vec<u8>>; 5] = [
        answer(0, 429, b"{}"),
        answer(0, 200, b"<html>"),
        answer(0, 200, br#"{"hits":[]}"#),
        std::vec![msg(0, rpc::TOO_LARGE, 0, 0, &[])],
        std::vec![msg(0, rpc::UNAVAILABLE, 0, 0, &[])],
    ];
    for f in fails {
        let mut m = Model::new();
        m.refresh(t);
        let (_, id) = send_all(&mut m, t);
        let f: Vec<Vec<u8>> = f
            .into_iter()
            .map(|mut x| {
                x[3] = id.unwrap();
                x
            })
            .collect();
        assert_eq!(feed(&mut m, &f, t), Got::Changed);
        assert_eq!(m.status, Status::Failed);
        assert_eq!(m.count, 0);
        assert_eq!(m.wait(t), RETRY_FAILED_MS);
        t += 1;
    }

    // a failure keeps the stories there are
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    feed(&mut m, &answer(id.unwrap(), 200, FRONT), 0);
    m.refresh(1); // not running: asks at once
    let (_, id) = send_all(&mut m, 1);
    feed(&mut m, &[msg(id.unwrap(), rpc::UNAVAILABLE, 0, 0, &[])], 1);
    assert_eq!((m.status, m.count, m.fetched), (Status::Failed, 8, Some(WALL)));
}

#[test]
fn bad_request_is_asked_again_once_at_once() {
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    feed(&mut m, &[msg(id.unwrap(), rpc::BAD_REQUEST, 0, 0, &[])], 0);
    assert_eq!(m.wait(0), rpc::RETRY_MS);
    let (_, id) = send_all(&mut m, rpc::RETRY_MS);
    feed(&mut m, &[msg(id.unwrap(), rpc::BAD_REQUEST, 0, 0, &[])], rpc::RETRY_MS);
    assert_eq!(m.wait(rpc::RETRY_MS), RETRY_FAILED_MS);
    // an answer resets it
    let t = rpc::RETRY_MS + RETRY_FAILED_MS;
    let (_, id) = send_all(&mut m, t);
    feed(&mut m, &answer(id.unwrap(), 200, FRONT), t);
    m.refresh(t);
    let (_, id) = send_all(&mut m, t);
    feed(&mut m, &[msg(id.unwrap(), rpc::BAD_REQUEST, 0, 0, &[])], t);
    assert_eq!(m.wait(t), rpc::RETRY_MS);
}

#[test]
fn a_cut_or_odd_body_is_not_taken() {
    // a head that claims more than came
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    let mut msgs = answer(id.unwrap(), 200, FRONT);
    msgs[0][9] = msgs[0][9].wrapping_add(1); // the length's low byte
    feed(&mut m, &msgs, 0);
    assert_eq!((m.count, m.status), (0, Status::Failed));
    // a short chunk in the middle
    m.refresh(1);
    let (_, id) = send_all(&mut m, 1);
    let mut msgs = answer(id.unwrap(), 200, FRONT);
    msgs[2].pop();
    feed(&mut m, &msgs, 1);
    assert_eq!(m.count, 0);
    // a body over 2048 bytes in pieces past the buffer
    m.refresh(2);
    let (_, id) = send_all(&mut m, 2);
    feed(&mut m, &answer(id.unwrap(), 200, &[b' '; 2100]), 2);
    assert_eq!(m.count, 0);
    // a bad head
    m.refresh(3);
    let (_, id) = send_all(&mut m, 3);
    feed(&mut m, &[msg(id.unwrap(), rpc::OK, 0, 1, &[200])], 3);
    assert_eq!((m.count, m.status), (0, Status::Failed));
}

#[test]
fn resume_asks_again_when_old_or_open() {
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    feed(&mut m, &answer(id.unwrap(), 200, FRONT), 0);
    let now = 1000;
    m.resume(now, WALL + 1);
    assert!(m.poll(now).is_none());
    m.resume(now, WALL + RESUME_MIN);
    assert!(m.poll(now).is_some());
    // paused with a request open: asked again at once, not counted as silence
    let mut m = Model::new();
    m.refresh(0);
    let (_, first) = send_all(&mut m, 0);
    m.resume(500, WALL);
    let (_, again) = send_all(&mut m, 500);
    assert!(!m.silent());
    assert_ne!(first, again);
    // nothing cached: asked at once
    let mut m = Model::new();
    m.resume(7, WALL);
    assert!(m.poll(7).is_some());
}

#[test]
fn refresh_doesnt_restart_an_open_request() {
    let mut m = Model::new();
    m.refresh(0);
    send_all(&mut m, 0);
    assert!(m.busy());
    m.refresh(100);
    assert!(m.poll(100).is_none());
}

fn loaded() -> Model {
    let mut m = Model::new();
    m.refresh(0);
    let (_, id) = send_all(&mut m, 0);
    feed(&mut m, &answer(id.unwrap(), 200, FRONT), 0);
    m
}

#[test]
fn storage_round_trip() {
    let mut m = loaded();
    m.stories[2].comments = None;
    m.stories[3] = Story::new(&"long words ".repeat(20), u32::MAX, Some(u32::MAX - 1), u32::MAX);
    let mut blob = [0u8; BLOB_MAX];
    let n = m.save(&mut blob);
    assert!(n <= BLOB_MAX && BLOB_MAX <= cmf_wp2_app::STORE_MAX);
    let mut k = Model::new();
    assert!(k.load(&blob[..n]));
    assert_eq!(k.stories, m.stories);
    assert_eq!((k.count, k.fetched), (8, Some(WALL)));
    // the largest blob there can be
    for s in m.stories.iter_mut() {
        *s = Story::new(&"x".repeat(200), 1, Some(2), 3);
        assert_eq!(s.title().len(), parse::TITLE_MAX);
    }
    m.clock = Some(Hours::Twelve);
    assert_eq!(m.save(&mut blob), BLOB_MAX);
    assert!(k.load(&blob));
    assert_eq!(k.clock, Some(Hours::Twelve));
    // nothing yet
    let e = Model::new();
    let n = e.save(&mut blob);
    assert_eq!(n, 8);
    let mut k = loaded();
    assert!(k.load(&blob[..n]));
    assert_eq!((k.count, k.fetched), (0, None));
}

#[test]
fn a_bad_blob_loads_nothing() {
    let m = loaded();
    let mut blob = [0u8; BLOB_MAX];
    let n = m.save(&mut blob);
    let bad = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut b = blob[..n].to_vec();
        f(&mut b);
        let mut k = Model::new();
        assert!(!k.load(&b), "{b:?}");
        assert_eq!((k.count, k.fetched), (0, None));
    };
    bad(&|b| b[0] = b'X');
    bad(&|b| b[2] = 9);
    bad(&|b| b[3] = 9);
    bad(&|b| b[3] = 7); // fewer stories than the bytes hold
    bad(&|b| b[4..8].copy_from_slice(&i32::MIN.to_le_bytes())); // stories without a time
    bad(&|b| b[8 + 12] = 0); // an empty title
    bad(&|b| b[8 + 12] = 200); // a title past the end
    bad(&|b| b[8 + 13] = 0xC3); // not ASCII
    bad(&|b| b[8 + 13] = b'\n');
    bad(&|b| {
        b.pop();
    });
    bad(&|b| b.push(0));
    bad(&|b| b.truncate(5));
    bad(&|b| b.clear());
    let mut k = Model::new();
    assert!(!k.load(&[0; BLOB_MAX + 1]));
    // a good blob still loads after all that
    assert!(k.load(&blob[..n]));
}

#[test]
fn widget_text_fits() {
    let m = Model::new();
    let (t, v) = m.widget();
    assert_eq!((t.as_str(), v.as_str()), ("Top on HN", "No news yet\nOpen to load"));
    let mut m = loaded();
    let (t, v) = m.widget();
    assert_eq!(t.as_str(), "HN 780 pts");
    assert_eq!(v.as_str(), "Amazon Ergo: A\nfast...");
    m.stories[0] = Story::new("Cryptopocalypse", 1, None, 0);
    assert_eq!(m.widget().0.as_str(), "HN 1 pt");
    assert_eq!(m.widget().1.as_str(), "Cryptopocalypse");
    m.stories[0] = Story::new("x", u32::MAX, None, 0);
    assert_eq!(m.widget().0.as_str(), "Top on HN"); // "HN 4294967295 pts" is too wide
    // every headline of the fixture, and odd ones, on two lines of at most 15
    let mut odd: Vec<Story> = m.stories().to_vec();
    for t in ["a", "Supercalifragilisticexpialidocious and more", "I I I I I I I I I I I I I I I I I I I I", "-- -- -- -- -- -- -- --"] {
        odd.push(Story::new(t, 99_999, None, 0));
    }
    odd.push(Story::new(&"w".repeat(90), 5, None, 0));
    for s in odd.iter().chain(loaded().stories()) {
        m.stories[0] = *s;
        let (t, v) = m.widget();
        assert!(t.len() <= 23 && v.len() <= 39, "{t:?} {v:?}");
        assert!(v.as_str().matches('\n').count() <= 1);
        for line in core::iter::once(t.as_str()).chain(v.as_str().split('\n')) {
            assert!(line.len() <= WIDGET_LINE_MAX && line.is_ascii(), "{line:?} is wider than the card");
        }
    }
}

#[test]
fn clock_and_ages() {
    assert_eq!(days(1970, 1, 1), 0);
    assert_eq!(wall_min(2026, 12, 1, 14, 5) % 1440, 14 * 60 + 5);
    // the fixture's first story, 1796147550 = 2026-12-01 17:52:30 UTC, seen at 22:22 in UTC+2
    let c = Clock::new(wall_min(2026, 12, 1, 22, 22), 120);
    assert_eq!(c.age(1_796_147_550), 150);
    assert_eq!(format::age(c.age(1_796_147_550)).as_str(), "2h");
    // no zone from the phone: taken as UTC
    let c = Clock::new(wall_min(2026, 12, 1, 18, 0), i16::MIN);
    assert_eq!(c.age(1_796_147_550), 8);
}

#[test]
fn the_clock_comes_from_the_phone_and_stays_in_the_cache() {
    let mut m = loaded();
    assert_eq!(m.hours(), Hours::TwentyFour);
    m.ask_clock(0);
    let q = m.poll(0).unwrap();
    assert_eq!(&q[4..], b"\x60clock");
    m.sent(q.len() as i32, 0);
    assert_eq!(m.reply(&msg(q[3], 0, 0, 2, &2u16.to_le_bytes()), 10, WALL), Got::Nothing);
    assert_eq!(m.reply(&msg(q[3], 0, 1, 2, b"12"), 10, WALL), Got::Changed);
    assert_eq!(m.hours(), Hours::Twelve);
    assert!(m.take_dirty());
    let mut blob = [0u8; BLOB_MAX];
    let n = m.save(&mut blob);
    let mut back = Model::new();
    assert!(back.load(&blob[..n]));
    assert_eq!((back.stories, back.clock), (m.stories, Some(Hours::Twelve)));
    // a blob of before the choice still loads, with the default
    let mut old = Model::new();
    assert!(old.load(&blob[..n - 1]));
    assert_eq!((old.count, old.clock), (m.count, None));
    // nothing stored on the phone any more
    m.ask_clock(20);
    let q = m.poll(20).unwrap();
    assert_eq!(m.reply(&msg(q[3], 0, 0, 0, &[]), 30, WALL), Got::Changed);
    assert_eq!(m.hours(), Hours::TwentyFour);
}

#[test]
fn the_clock_between_the_parts_of_a_request() {
    let mut m = Model::new();
    m.refresh(0);
    m.ask_clock(0);
    let mut kinds = Vec::new();
    while let Some(q) = m.poll(0) {
        kinds.push(q[4]);
        m.sent(q.len() as i32, 0);
    }
    assert_eq!(kinds.iter().filter(|&&k| k == 0x60).count(), 1);
    assert_eq!(kinds.iter().filter(|&&k| k == 0x41).count() as u8, PARTS);
}
