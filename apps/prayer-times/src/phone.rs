//! Asking the phone where the watch is: FMC Companion's `location` method (`R1Q` method `0x20`, no args), through
//! `companion-rpc`. No `Api` here: the device loop sends what [`Phone::poll`] gives and feeds every message `recv`
//! gives to [`Phone::reply`].
//!
//! One request at a time, each with a new id; answers to an older id are dropped (`rpc::Call`). A phone that doesn't
//! answer is asked again after 3 s, then 6, 12, 24, 48 and every 60 s ([`LONGEST_MS`]). `ASK` (the phone posted
//! "allow" to its user): ask again every [`ASK_AGAIN_MS`]. `DENIED`, `UNAVAILABLE` (no fix on the phone) or an answer
//! we can't read: again after [`RETRY_MS`], so the screen turns as soon as the user allows it.
//!
//! The answer's record is `lat:i16 ‖ lon:i16 ‖ age:u16 ‖ place`, 0.1° and the town (≤ 32 bytes); the town is
//! folded to what the watch's font draws here (`text::fold_place`), the age is not used.

use crate::text::{fold_place, Place};
use companion_rpc as rpc;
use companion_rpc::clock::{self, Hours};

/// While the phone waits for the user to allow location.
pub const ASK_AGAIN_MS: u32 = 10_000;
/// After `DENIED`, `UNAVAILABLE` or a bad answer.
pub const RETRY_MS: u32 = 60_000;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 60_000;

/// What the phone said where the watch is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fix {
    /// 0.1°.
    pub lat: i16,
    pub lon: i16,
    /// The town as the font draws it; empty if none is left.
    pub place: Place,
}

/// A `location` record; `None` if it is too short or out of range.
pub fn fix(record: &[u8]) -> Option<Fix> {
    let l = rpc::Location::decode(record)?;
    let ok = (-900..=900).contains(&l.lat) && (-1800..=1800).contains(&l.lon);
    ok.then(|| Fix { lat: l.lat, lon: l.lon, place: fold_place(l.place.as_str()) })
}

/// How the last request went, as the screens say it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Not asked in this run (the location is recent).
    Idle,
    /// Asked, no answer yet.
    Asking,
    /// The phone gave the location.
    Ok,
    /// The phone asks its user to allow location for this app.
    Ask,
    /// Turned off for this app in FMC Companion, or the phone's location permission is off.
    Denied,
    /// The phone has no location (or answered something we can't read).
    Unavailable,
    /// The last request went unanswered: no phone, out of range, the companion not running.
    NoPhone,
}

pub struct Phone {
    call: rpc::Call,
    /// The 12 or 24 hour choice (`clock` in the app's storage on the phone), asked at start and on `RESUME`.
    clock: clock::Fetch,
    ids: u8,
    state: State,
}

impl Phone {
    pub const fn new() -> Phone {
        Phone { call: rpc::Call::new(LONGEST_MS), clock: clock::Fetch::new(), ids: 0, state: State::Idle }
    }

    pub fn state(&self) -> State {
        if self.call.silent() { State::NoPhone } else { self.state }
    }

    /// Ask now (start, RESUME, the Retry and "Update location" pills), unless a request is open and the phone
    /// answers; a silent phone is asked again at once.
    pub fn ask(&mut self, now: u32) {
        if !self.call.open() || self.call.silent() {
            // a fresh call: "Asking…" again, 3 s before the phone counts as silent
            self.call = rpc::Call::new(LONGEST_MS);
            self.call.now(now);
            self.state = State::Asking;
        }
    }

    /// Back on screen after `PAUSE`: a request still open or scheduled goes again at once, with a new id and a fresh
    /// back-off (the time paused is no silence of the phone's).
    pub fn resume(&mut self, now: u32) {
        if self.busy() {
            self.call = rpc::Call::new(LONGEST_MS);
            self.call.now(now);
        }
    }

    /// Ask for the clock choice now (start, `RESUME`: it may have changed on the phone meanwhile).
    pub fn ask_clock(&mut self, now: u32) {
        self.clock.start(now);
    }

    /// A message about the clock: `Some(choice)` once the phone answered (`Some(None)`: nothing chosen). Give
    /// every message here before [`Phone::reply`].
    pub fn reply_clock(&mut self, m: &[u8]) -> Option<Option<Hours>> {
        self.clock.take(m)
    }

    /// Something is scheduled or waits for an answer.
    pub fn busy(&self) -> bool {
        self.call.open() || self.call.wait(0) != u32::MAX
    }

    /// The request to send now, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        let Some(id) = self.call.due(now, &mut self.ids) else { return self.clock.due(now, &mut self.ids) };
        if self.state == State::Idle {
            self.state = State::Asking;
        }
        Some(rpc::location(id))
    }

    /// Ms until [`Phone::poll`] has something to do, `u32::MAX` for never.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now).min(self.clock.wait(now))
    }

    /// One message from the phone; the location when it is the answer.
    pub fn reply(&mut self, m: &[u8], now: u32) -> Option<Fix> {
        match self.call.take(m) {
            rpc::Got::Nothing => None,
            rpc::Got::Status(s) => {
                self.state = match s {
                    rpc::ASK => State::Ask,
                    rpc::DENIED => State::Denied,
                    _ => State::Unavailable, // UNAVAILABLE, BAD_REQUEST, an empty OK
                };
                self.call.after(now, if s == rpc::ASK { ASK_AGAIN_MS } else { RETRY_MS });
                None
            }
            // one record; should the phone send more, the first is the answer and the call stays open for the rest
            rpc::Got::Record { index, record, last, .. } => {
                let got = if index == 0 { fix(record) } else { None };
                if index == 0 && got.is_none() {
                    self.state = State::Unavailable;
                    self.call.after(now, RETRY_MS);
                    return None;
                }
                if index == 0 && last {
                    self.state = State::Ok;
                    self.call.stop();
                }
                got
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn answer(id: u8, status: u8, record: &[u8]) -> Vec<u8> {
        let total = if record.is_empty() { 0 } else { 1 };
        let mut m = Vec::from(*b"R1A");
        m.extend_from_slice(&[id, status, 0, total]);
        m.extend_from_slice(record);
        m
    }

    fn record(lat: i16, lon: i16, age: u16, place: &[u8]) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&lat.to_le_bytes());
        r.extend_from_slice(&lon.to_le_bytes());
        r.extend_from_slice(&age.to_le_bytes());
        r.extend_from_slice(place);
        r
    }

    /// The id of the request `poll` sent.
    fn sent(p: &mut Phone, now: u32) -> u8 {
        let m = p.poll(now).expect("a request");
        assert_eq!(&m.as_bytes()[..3], b"R1Q");
        assert_eq!(m.as_bytes()[4], rpc::method::LOCATION);
        assert_eq!(m.as_bytes().len(), 5, "no args");
        m.as_bytes()[3]
    }

    /// The position and town of a record, as `(lat, lon, town)`.
    fn got(f: Option<Fix>) -> Option<(i16, i16, String)> {
        f.map(|f| (f.lat, f.lon, String::from(f.place.as_str())))
    }

    fn at(lat: i16, lon: i16, place: &str) -> Option<(i16, i16, String)> {
        Some((lat, lon, String::from(place)))
    }

    #[test]
    fn records() {
        // Cairo, with and without a place, a fresh fix and one of unknown age
        assert_eq!(got(fix(&record(300, 312, 5, b"Cairo"))), at(300, 312, "Cairo"));
        assert_eq!(got(fix(&record(300, 312, 0xFFFF, b""))), at(300, 312, ""));
        // southern and western: negative both; a name the font can't draw is none
        assert_eq!(got(fix(&record(-339, -1800, 0, "Москва".as_bytes()))), at(-339, -1800, ""));
        assert_eq!(got(fix(&record(-229, -432, 12, "Niterói".as_bytes()))), at(-229, -432, "Niteroi"));
        // a place over 32 bytes is cut; bytes that are no UTF-8 are left out
        assert_eq!(got(fix(&record(515, -1, 1, &[b'x'; 115]))), at(515, -1, &"x".repeat(32)));
        assert_eq!(got(fix(&record(515, -1, 1, &[b'A', 0xFF, 0xFE, 0xC3]))), at(515, -1, "A"));
        // truncated: no age, half a longitude, nothing
        assert_eq!(fix(&record(300, 312, 5, b"")[..5]), None);
        assert_eq!(fix(&record(300, 312, 5, b"")[..3]), None);
        assert_eq!(fix(b""), None);
        // out of range
        assert_eq!(fix(&record(901, 0, 0, b"")), None);
        assert_eq!(fix(&record(0, -1801, 0, b"")), None);
        assert_eq!(fix(&record(i16::MIN, 0, 0, b"")), None);
    }

    #[test]
    fn the_answer() {
        let mut p = Phone::new();
        assert_eq!(p.state(), State::Idle);
        assert!(!p.busy() && p.poll(0).is_none(), "nothing asked before ask()");
        p.ask(100);
        assert_eq!(p.state(), State::Asking);
        let id = sent(&mut p, 100);
        assert!(p.busy());
        assert!(p.poll(200).is_none(), "one request at a time");
        assert_eq!(got(p.reply(&answer(id, rpc::OK, &record(300, 312, 3, "Zürich".as_bytes())), 900)), at(300, 312, "Zurich"));
        assert_eq!(p.state(), State::Ok);
        assert!(!p.busy() && p.wait(900) == u32::MAX, "done: nothing more to ask");
        // a repeat of it is nothing
        assert_eq!(p.reply(&answer(id, rpc::OK, &record(300, 312, 3, b"")), 950), None);
        // other messages on the channel are nothing
        assert_eq!(p.reply(b"hello", 960), None);
    }

    #[test]
    fn allow_on_the_phone() {
        let mut p = Phone::new();
        p.ask(0);
        let id = sent(&mut p, 0);
        assert_eq!(p.reply(&answer(id, rpc::ASK, &[]), 500), None);
        assert_eq!(p.state(), State::Ask);
        assert_eq!(p.wait(500), ASK_AGAIN_MS);
        assert!(p.poll(500 + ASK_AGAIN_MS - 1).is_none());
        let id2 = sent(&mut p, 500 + ASK_AGAIN_MS);
        assert_ne!(id, id2, "a new id each time");
        assert_eq!(p.state(), State::Ask, "still waiting for the user");
        // the user allowed it
        assert_eq!(p.reply(&answer(id2, rpc::OK, &record(300, 312, 0, b"")), 11_000).map(|f| (f.lat, f.lon)), Some((300, 312)));
        assert_eq!(p.state(), State::Ok);
    }

    #[test]
    fn denied_and_unavailable() {
        for (status, state) in [(rpc::DENIED, State::Denied), (rpc::UNAVAILABLE, State::Unavailable), (rpc::BAD_REQUEST, State::Unavailable)] {
            let mut p = Phone::new();
            p.ask(0);
            let id = sent(&mut p, 0);
            assert_eq!(p.reply(&answer(id, status, &[]), 300), None);
            assert_eq!(p.state(), state, "{status}");
            assert_eq!(p.wait(300), RETRY_MS);
            // Retry asks at once
            p.ask(1_000);
            assert_eq!(p.state(), State::Asking);
            assert!(p.poll(1_000).is_some());
        }
        // an empty OK and a record we can't read count as no location
        let mut p = Phone::new();
        p.ask(0);
        let id = sent(&mut p, 0);
        assert_eq!(p.reply(&answer(id, rpc::OK, &[]), 10), None);
        assert_eq!(p.state(), State::Unavailable);
        p.ask(20);
        let id = sent(&mut p, 20);
        assert_eq!(p.reply(&answer(id, rpc::OK, &[1, 2, 3]), 30), None);
        assert_eq!((p.state(), p.wait(30)), (State::Unavailable, RETRY_MS));
    }

    #[test]
    fn a_silent_phone_is_asked_less_and_less_often() {
        let mut p = Phone::new();
        p.ask(0);
        let mut now = 0;
        let mut ids = Vec::new();
        ids.push(sent(&mut p, now));
        assert_eq!(p.state(), State::Asking);
        let mut gaps = Vec::new();
        for _ in 0..7 {
            let w = p.wait(now);
            gaps.push(w / 1000);
            now += w;
            ids.push(sent(&mut p, now));
            assert_eq!(p.state(), State::NoPhone);
        }
        assert_eq!(gaps, [3, 6, 12, 24, 48, 60, 60]);
        // the answer to an old request is dropped; the latest one counts
        let old = ids[ids.len() - 2];
        assert_eq!(p.reply(&answer(old, rpc::OK, &record(300, 312, 0, b"")), now + 10), None);
        assert_eq!(p.state(), State::NoPhone);
        let last = *ids.last().unwrap();
        assert_eq!(p.reply(&answer(last, rpc::OK, &record(300, 312, 0, b"")), now + 20).map(|f| (f.lat, f.lon)), Some((300, 312)));
        assert_eq!(p.state(), State::Ok);
        // Retry on a silent phone asks at once with a fresh back-off
        let mut p = Phone::new();
        p.ask(0);
        sent(&mut p, 0);
        sent(&mut p, 3_000);
        assert_eq!(p.state(), State::NoPhone);
        p.ask(4_000);
        assert_eq!(p.state(), State::Asking);
        sent(&mut p, 4_000);
        assert_eq!(p.wait(4_000), 3_000);
        sent(&mut p, 7_000);
        assert_eq!(p.state(), State::NoPhone);
        // a request that is open and not overdue is not sent twice
        let mut p = Phone::new();
        p.ask(0);
        sent(&mut p, 0);
        p.ask(1_000);
        assert!(p.poll(1_000).is_none());
    }

    #[test]
    fn resume_asks_again_at_once() {
        let mut p = Phone::new();
        p.resume(0);
        assert!(!p.busy(), "nothing to resume");
        p.ask(0);
        let id = sent(&mut p, 0);
        assert_eq!(p.reply(&answer(id, rpc::ASK, &[]), 100), None);
        // paused for a minute, back
        p.resume(60_000);
        assert_eq!(p.state(), State::Ask, "what the phone said stays until it says more");
        let id2 = sent(&mut p, 60_000);
        assert_ne!(id, id2);
        // paused while a request was open: not silent for it
        p.resume(200_000);
        sent(&mut p, 200_000);
        assert_eq!(p.state(), State::Ask);
        assert_eq!(p.wait(200_000), 3_000);
    }

    #[test]
    fn ids_wrap() {
        let mut p = Phone::new();
        let mut last = None;
        for k in 0..300u32 {
            p.ask(k * 100_000);
            let id = sent(&mut p, k * 100_000);
            assert_ne!(Some(id), last);
            last = Some(id);
            assert_eq!(p.reply(&answer(id, rpc::OK, &record(1, 2, 0, b"")), k * 100_000 + 1).map(|f| (f.lat, f.lon)), Some((1, 2)));
        }
    }

    #[test]
    fn the_clock_is_asked_next_to_the_location() {
        let mut p = Phone::new();
        p.ask(0);
        p.ask_clock(0);
        let loc = p.poll(0).unwrap();
        assert_eq!(loc.as_bytes()[4], 0x20);
        let clock = p.poll(0).unwrap();
        assert_eq!(&clock.as_bytes()[4..], b"\x60clock");
        assert_ne!(loc.as_bytes()[3], clock.as_bytes()[3]);
        let (lid, cid) = (loc.as_bytes()[3], clock.as_bytes()[3]);
        assert_eq!(p.reply_clock(&answer(lid, rpc::OK, &[0x2C, 1, 0x38, 1, 0, 0])), None, "the location is not the clock");
        let mut m = Vec::from(*b"R1A");
        m.extend_from_slice(&[cid, rpc::OK, 0, 2, 2, 0]);
        assert_eq!(p.reply_clock(&m), None);
        let mut m = Vec::from(*b"R1A");
        m.extend_from_slice(&[cid, rpc::OK, 1, 2]);
        m.extend_from_slice(b"12");
        assert_eq!(p.reply_clock(&m), Some(Some(Hours::Twelve)));
    }
}
