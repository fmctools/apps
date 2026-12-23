extern crate std;

use super::*;
use std::vec::Vec;

const GSPC: &[u8] = include_bytes!("fixtures/yahoo-gspc.json");
const CG: &[u8] = include_bytes!("fixtures/coingecko.json");
const WALL: i32 = 1440 * 20_000 + 14 * 60 + 5;

/// `R1A id status index total record`.
fn msg(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
    let mut m = Vec::from(&b"R1A"[..]);
    m.extend_from_slice(&[id, status, index, total]);
    m.extend_from_slice(record);
    m
}

/// An `http.get` answer as the phone sends it: the head, then the body in 121-byte chunks.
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

/// The id of a request message.
fn id(m: &rpc::Msg) -> u8 {
    m.as_bytes()[3]
}

fn url(m: &rpc::Msg) -> &str {
    core::str::from_utf8(&m.as_bytes()[5..]).unwrap()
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

/// A small chart body for index `i`.
fn chart(price: &str, prev: &str) -> Vec<u8> {
    std::format!(r#"{{"chart":{{"result":[{{"meta":{{"regularMarketPrice":{price},"chartPreviousClose":{prev}}}}}]}}}}"#)
        .into_bytes()
}

/// Answers a whole round with good data, from `now`; the time after it.
fn full_round(m: &mut Model, mut now: u32) -> u32 {
    for r in 0..REQS {
        let q = m.poll(now).unwrap_or_else(|| panic!("call {r} due at {now}"));
        let body = if r < 6 { GSPC.to_vec() } else { CG.to_vec() };
        assert_eq!(feed(m, &answer(id(&q), 200, &body), now), Got::Changed);
        now += PACE_MS;
    }
    now
}

#[test]
fn every_url_fits_one_request() {
    for r in 0..REQS {
        let (_, u) = request(r);
        assert!(u.len() <= 123 && u.starts_with("https://"), "{u}");
        assert!(rpc::http_get(1, u).is_some());
    }
    assert_eq!(request(0).1, "https://query1.finance.yahoo.com/v8/finance/chart/%5EGSPC?range=1d&interval=1d");
}

#[test]
fn a_round_asks_one_at_a_time_and_fills_every_quote() {
    let mut m = Model::new();
    assert!(m.poll(0).is_none()); // nothing until asked
    m.refresh(0);
    let q = m.poll(0).unwrap();
    assert!(m.running());
    assert_eq!(url(&q), request(0).1);
    assert!(m.poll(1).is_none()); // one in flight
    let msgs = answer(id(&q), 200, GSPC);
    assert!(msgs.len() > 2);
    // records in any order; nothing to redraw until the last one
    for x in msgs.iter().rev().skip(1) {
        assert_eq!(m.reply(x, 10, WALL), Got::Nothing);
    }
    assert_eq!(m.reply(&msgs[msgs.len() - 1], 10, WALL), Got::Changed);
    assert_eq!(m.quotes[0], Some(Quote { price: 73_447_300, change: Some(65), at: WALL }));
    assert!(!m.take_dirty()); // kept at the round's end
    m.flush();
    assert!(m.take_dirty() && !m.take_dirty());
    assert!(m.poll(10).is_none()); // paced
    assert_eq!(m.wait(10), PACE_MS);
    let q = m.poll(10 + PACE_MS).unwrap();
    assert_eq!(url(&q), request(1).1);

    let mut m = Model::new();
    m.refresh(0);
    let end = full_round(&mut m, 0);
    assert!(!m.running());
    assert!(m.take_dirty());
    assert!(m.quotes.iter().all(Option::is_some));
    assert_eq!(m.quotes[BTC].unwrap().price, 591_050_000);
    assert_eq!(m.status, [Status::Ok; 2]);
    assert_eq!(m.wait(end - PACE_MS), PERIOD_MS); // the next round
    assert!(m.poll(end - PACE_MS + PERIOD_MS).is_some_and(|q| url(&q) == request(0).1));
}

#[test]
fn replies_for_an_old_id_are_dropped() {
    let mut m = Model::new();
    m.refresh(0);
    let first = m.poll(0).unwrap();
    // silent: asked again with a new id after 3 s
    let again = m.poll(rpc::RETRY_MS).unwrap();
    assert_ne!(id(&first), id(&again));
    assert_eq!(url(&first), url(&again));
    assert!(m.silent());
    assert_eq!(feed(&mut m, &answer(id(&first), 200, GSPC), 3_100), Got::Nothing);
    assert_eq!(m.quotes[0], None);
    assert_eq!(feed(&mut m, &answer(id(&again), 200, GSPC), 3_200), Got::Changed);
    assert!(m.quotes[0].is_some() && !m.silent());
    // other prefixes and garbage are nothing
    assert_eq!(m.reply(b"hello", 0, WALL), Got::Nothing);
    assert_eq!(m.reply(b"R1A", 0, WALL), Got::Nothing);
}

#[test]
fn silence_backs_off() {
    let mut m = Model::new();
    m.refresh(0);
    let mut t = 0;
    m.poll(t).unwrap();
    let mut waits = Vec::new();
    for _ in 0..7 {
        let w = m.wait(t);
        waits.push(w);
        t += w;
        assert!(m.poll(t).is_some());
    }
    assert_eq!(waits, [3_000, 6_000, 12_000, 24_000, 48_000, 60_000, 60_000]);
    assert!(m.silent() && m.running());
}

#[test]
fn ask_skips_the_host_and_asks_again_soon() {
    let mut m = Model::new();
    m.refresh(0);
    let q = m.poll(0).unwrap();
    assert_eq!(feed(&mut m, &[msg(id(&q), rpc::ASK, 0, 0, &[])], 5), Got::Changed);
    assert_eq!(m.status[0], Status::Ask);
    // the other Yahoo URLs are skipped: CoinGecko next
    let q = m.poll(5 + PACE_MS).unwrap();
    assert_eq!(request(6).1, url(&q));
    feed(&mut m, &answer(id(&q), 200, CG), 10 + PACE_MS);
    assert!(!m.running());
    assert_eq!(m.status, [Status::Ask, Status::Ok]);
    assert_eq!(m.wait(10 + PACE_MS), ASK_AGAIN_MS);
    // allowed now: the next round fills the indices
    let end = full_round(&mut m, 10 + PACE_MS + ASK_AGAIN_MS);
    assert_eq!(m.status, [Status::Ok; 2]);
    assert_eq!(m.wait(end - PACE_MS), PERIOD_MS);
}

#[test]
fn denied_and_failures() {
    let mut m = Model::new();
    m.refresh(0);
    let q = m.poll(0).unwrap();
    feed(&mut m, &[msg(id(&q), rpc::DENIED, 0, 0, &[])], 0);
    let q = m.poll(PACE_MS).unwrap();
    feed(&mut m, &[msg(id(&q), rpc::UNAVAILABLE, 0, 0, &[])], PACE_MS);
    assert_eq!(m.status, [Status::Denied, Status::Failed]);
    assert!(!m.running());
    assert_eq!(m.wait(PACE_MS), RETRY_ROUND_MS);

    // an HTTP error, a body we can't read, TOO_LARGE: that call fails, the round goes on
    let mut m = Model::new();
    m.refresh(0);
    let mut t = 0;
    let q = m.poll(t).unwrap();
    feed(&mut m, &answer(id(&q), 429, b"{}"), t);
    assert_eq!(m.status[0], Status::Failed);
    t += PACE_MS;
    let q = m.poll(t).unwrap();
    feed(&mut m, &answer(id(&q), 200, b"<html>"), t);
    t += PACE_MS;
    let q = m.poll(t).unwrap();
    feed(&mut m, &[msg(id(&q), rpc::TOO_LARGE, 0, 0, &[])], t);
    t += PACE_MS;
    let q = m.poll(t).unwrap();
    feed(&mut m, &answer(id(&q), 200, GSPC), t);
    assert_eq!(m.status[0], Status::Ok);
    assert_eq!(&m.quotes[..4].iter().map(Option::is_some).collect::<Vec<_>>(), &[false, false, false, true]);
    // a failure after a success in the same round keeps the source Ok
    t += PACE_MS;
    let q = m.poll(t).unwrap();
    feed(&mut m, &[msg(id(&q), rpc::UNAVAILABLE, 0, 0, &[])], t);
    assert_eq!(m.status[0], Status::Ok);
}

#[test]
fn a_cut_or_odd_body_is_not_taken() {
    let body = chart("7344.73", "7297.49");
    // a head that claims more than came
    let mut m = Model::new();
    m.refresh(0);
    let q = m.poll(0).unwrap();
    let mut msgs = answer(id(&q), 200, &body);
    msgs[0][9] = 0xFF; // the length's low byte
    feed(&mut m, &msgs, 0);
    assert_eq!(m.quotes[0], None);
    assert_eq!(m.status[0], Status::Failed);
    // a short chunk in the middle
    let long = GSPC;
    let q = m.poll(PACE_MS).unwrap();
    let mut msgs = answer(id(&q), 200, long);
    msgs[1].pop();
    feed(&mut m, &msgs, PACE_MS);
    assert_eq!(m.quotes[1], None);
    // a body over 2048 bytes in pieces past the buffer
    let q = m.poll(2 * PACE_MS).unwrap();
    let big = [b' '; 2100];
    let msgs = answer(id(&q), 200, &big);
    feed(&mut m, &msgs, 2 * PACE_MS);
    assert_eq!(m.quotes[2], None);
    assert!(m.running());
}

#[test]
fn resume_asks_again_when_old_or_open() {
    let mut m = Model::new();
    m.refresh(0);
    let end = full_round(&mut m, 0);
    let now = end + 1000;
    // fresh: nothing until the period is over
    m.resume(now, WALL + 1);
    assert!(m.poll(now).is_none());
    m.resume(now, WALL + RESUME_MIN);
    assert!(m.poll(now).is_some());
    // paused with a call open: asked again at once, not counted as silence
    let mut m = Model::new();
    m.refresh(0);
    let first = m.poll(0).unwrap();
    m.resume(500, WALL);
    let again = m.poll(500).unwrap();
    assert!(!m.silent());
    assert_ne!(id(&first), id(&again));
    assert_eq!(url(&first), url(&again));
}

#[test]
fn refresh_doesnt_restart_a_running_round() {
    let mut m = Model::new();
    m.refresh(0);
    let first = m.poll(0).unwrap();
    assert!(m.busy());
    m.refresh(100);
    assert!(m.poll(100).is_none());
    // a silent phone: the button asks again at once, with a fresh back-off
    for t in [3_000, 9_000] {
        m.poll(t).unwrap();
    }
    assert!(m.silent() && !m.busy());
    assert_eq!(m.wait(9_000), 12_000);
    m.refresh(9_500);
    let q = m.poll(9_500).unwrap();
    assert_eq!(url(&q), url(&first));
    assert_eq!(m.wait(9_500), rpc::RETRY_MS);
}

#[test]
fn storage_round_trip() {
    let mut m = Model::new();
    m.refresh(0);
    full_round(&mut m, 0);
    m.quotes[3] = None;
    m.quotes[4] = Some(Quote { price: 5, change: None, at: -7 });
    assert!(m.pin(7));
    assert!(!m.pin(7));
    assert!(!m.pin(N));
    let mut blob = [0u8; BLOB_MAX];
    assert_eq!(m.save(&mut blob), BLOB_MAX);
    let mut n = Model::new();
    assert!(n.load(&blob));
    assert_eq!(n.quotes, m.quotes);
    assert_eq!(n.pinned, 7);
    assert!(BLOB_MAX <= 4096);
}

#[test]
fn a_bad_blob_loads_nothing() {
    let mut m = Model::new();
    m.quotes[0] = Some(Quote { price: 1, change: Some(2), at: 3 });
    let mut blob = [0u8; BLOB_MAX];
    m.save(&mut blob);
    let bad = |f: &dyn Fn(&mut [u8; BLOB_MAX]) -> usize| {
        let mut b = blob;
        let n = f(&mut b);
        let mut n2 = Model::new();
        assert!(!n2.load(&b[..n]));
        assert_eq!(n2.quotes, [None; N]);
        assert_eq!(n2.pinned, 0);
    };
    bad(&|b| {
        b[0] = b'X';
        BLOB_MAX
    });
    bad(&|b| {
        b[2] = 9;
        BLOB_MAX
    });
    bad(&|b| {
        b[3] = N as u8;
        BLOB_MAX
    });
    bad(&|b| {
        b[5..13].fill(0xFF); // a negative price
        BLOB_MAX
    });
    bad(&|_| BLOB_MAX - 2);
    bad(&|_| 0);
}

#[test]
fn widget_text_fits() {
    let mut m = Model::new();
    let (t, v) = m.widget();
    assert_eq!((t.as_str(), v.as_str()), ("S&P 500", "No price yet\nOpen to load"));
    m.refresh(0);
    full_round(&mut m, 0);
    let (t, v) = m.widget();
    assert_eq!(t.as_str(), "S&P 500 +0.65%");
    assert_eq!(v.as_str(), "7,344.73\nBTC 59,105");
    m.pin(BTC);
    let (t, v) = m.widget();
    assert_eq!(t.as_str(), "Bitcoin -0.27%");
    assert_eq!(v.as_str(), "59,105\nS&P 7,344.73");
    // every line fits the card's width for any price up to 9,999,999.99 and any change down to -99.99%
    for (price, change) in [(99_999_999_900, -9_999), (73_447_300, 65), (10_000, 0), (1, -1)] {
        for i in 0..N {
            m.quotes[i] = Some(Quote { price, change: Some(change), at: 0 });
        }
        for p in 0..N {
            m.pin(p);
            let (t, v) = m.widget();
            for line in core::iter::once(t.as_str()).chain(v.as_str().split('\n')) {
                assert!(line.len() <= WIDGET_LINE_MAX, "{line:?} is wider than the card");
            }
        }
    }
    m.pin(5);
    for i in 0..N {
        m.quotes[i] = Some(Quote { price: 999_999_999_900, change: Some(123), at: 0 });
    }
    assert_eq!(m.widget().0.as_str(), "N225 +1.23%");
    // the longest texts there can be stay inside the card's limits
    for i in 0..N {
        m.quotes[i] = Some(Quote { price: i64::MAX, change: Some(i32::MIN), at: 0 });
    }
    for p in 0..N {
        m.pin(p);
        let (t, v) = m.widget();
        assert!(t.len() <= 23 && v.len() <= 39, "{t:?} {v:?}");
        assert!(v.as_str().matches('\n').count() <= 1);
    }
    for i in 0..N {
        m.quotes[i] = Some(Quote { price: 999_999_999_999, change: Some(-99_999), at: 0 });
    }
    for p in 0..N {
        m.pin(p);
        let (t, v) = m.widget();
        assert!(t.len() <= 23 && v.len() <= 39, "{t:?} {v:?}");
        assert!(v.as_str().contains('\n'), "{v:?}");
    }
}

#[test]
fn wall_clock_minutes() {
    assert_eq!(days(1970, 1, 1), 0);
    assert_eq!(wall_min(2026, 12, 1, 14, 5) % 1440, 14 * 60 + 5);
    assert_eq!(wall_min(2026, 12, 2, 0, 0) - wall_min(2026, 12, 1, 0, 0), 1440);
}

#[test]
fn the_clock_comes_from_the_phone_and_stays_in_the_cache() {
    let mut m = Model::new();
    m.quotes[0] = Some(Quote { price: 1, change: Some(2), at: 3 });
    assert_eq!(m.hours(), Hours::TwentyFour);
    m.ask_clock(0);
    let q = m.poll(0).unwrap();
    assert_eq!(&q[4..], b"\x60clock");
    assert_eq!(m.reply(&msg(q[3], 0, 0, 2, &2u16.to_le_bytes()), 10, 0), Got::Nothing);
    assert_eq!(m.reply(&msg(q[3], 0, 1, 2, b"12"), 10, 0), Got::Changed);
    assert_eq!(m.hours(), Hours::Twelve);
    assert!(m.take_dirty());
    let mut blob = [0u8; BLOB_MAX];
    m.save(&mut blob);
    let mut back = Model::new();
    assert!(back.load(&blob));
    assert_eq!((back.quotes, back.clock), (m.quotes, Some(Hours::Twelve)));
    // a blob of before the choice still loads, with the default
    let mut old = Model::new();
    assert!(old.load(&blob[..BLOB_MAX - 1]));
    assert_eq!((old.quotes, old.clock), (m.quotes, None));
    // nothing stored on the phone any more
    m.ask_clock(20);
    let q = m.poll(20).unwrap();
    assert_eq!(m.reply(&msg(q[3], 0, 0, 0, &[]), 30, 0), Got::Changed);
    assert_eq!(m.hours(), Hours::TwentyFour);
}
