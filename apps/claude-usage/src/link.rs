//! The way to the numbers, without `Api`: the address from the app's storage on the phone (`storage.get`), then
//! `http.get` of it through FMC Companion, every [`PERIOD_MS`] while the app or its page is shown.

use crate::usage::{self, Clock, Usage};
use companion_rpc as rpc;

/// The app's storage key on the phone that holds the address (`settings.html`).
pub const URL_KEY: &str = "usage.url";
/// The longest URL `http.get` takes.
pub const URL_MAX: usize = 123;
/// The phone's word that the user saved something on the settings page (the companion's docs/miniapp-rpc.md).
// ponytail: companion_rpc::changed once the crate has it
const CHANGED: &[u8] = b"R1C";
/// Anthropic turns away who asks more often, and a gist's raw page is up to 5 minutes old anyway.
pub const PERIOD_MS: u32 = 5 * 60_000;
/// While the phone waits for the user: an address, an "allow".
const USER_MS: u32 = 10_000;
/// After an error.
const RETRY_MS: u32 = 60_000;
/// The longest body an answer can carry: the head and 31 records.
const BODY_MAX: usize = 31 * rpc::RECORD_MAX;

/// How the last round ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Not asked yet in this run.
    Waiting,
    Ok,
    NoAddress,
    /// The phone asked the user to allow the host.
    Ask,
    /// The user said no.
    Denied,
    /// The sign-in is over: 401.
    Expired,
    /// This sign-in may not read the usage: 403.
    Refused,
    /// Nothing at this address: 404.
    NotFound,
    /// It answered, but not with usage.
    NotUsage,
    /// No network, no answer, another HTTP error.
    Failed,
}

pub struct Link {
    pub state: State,
    pub usage: Option<Usage>,
    call: rpc::Call,
    ids: u8,
    url: [u8; URL_MAX],
    /// 0: not known yet, ask for it first.
    url_len: usize,
    /// The open call is `storage.get`.
    asking_url: bool,
    body: [u8; BODY_MAX],
    /// Bytes from 0 that some record covered.
    end: usize,
    /// The body's length by the first record, and the HTTP code.
    head: Option<(usize, u16)>,
}

impl Link {
    pub const fn new(usage: Option<Usage>) -> Link {
        Link {
            state: State::Waiting,
            usage,
            call: rpc::Call::new(RETRY_MS),
            ids: 0,
            url: [0; URL_MAX],
            url_len: 0,
            asking_url: false,
            body: [0; BODY_MAX],
            end: 0,
            head: None,
        }
    }

    /// Ask at once, the address too: at start, on `RESUME`, on a tap, when the settings changed on the phone.
    pub fn refresh(&mut self, now: u32) {
        self.url_len = 0;
        self.call.now(now);
    }

    /// The phone left the last call unanswered.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// The request to send now, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        (self.end, self.head) = (0, None);
        self.asking_url = self.url_len == 0;
        if self.asking_url {
            return rpc::storage_get(id, URL_KEY);
        }
        rpc::http_get(id, core::str::from_utf8(&self.url[..self.url_len]).unwrap_or(""))
    }

    /// Ms until [`Link::poll`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// Shown again: ask now, unless the last numbers are still good.
    pub fn resume(&mut self, now: u32) {
        if self.state != State::Ok || self.silent() {
            self.refresh(now);
        }
    }

    /// One message from `api.recv`, at `clock`; `true` when it brought new numbers.
    pub fn reply(&mut self, m: &[u8], now: u32, clock: Option<Clock>) -> bool {
        if m == CHANGED {
            self.refresh(now);
            return false;
        }
        let state = match self.call.take(m) {
            rpc::Got::Nothing => return false,
            rpc::Got::Status(rpc::ASK) => State::Ask,
            rpc::Got::Status(rpc::DENIED) => State::Denied,
            rpc::Got::Status(rpc::OK) if self.asking_url => State::NoAddress,
            rpc::Got::Status(rpc::TOO_LARGE) => State::NotUsage,
            rpc::Got::Status(_) => State::Failed,
            rpc::Got::Record { index, record, last, .. } => {
                self.put(index, record);
                if !last {
                    return false;
                }
                if self.asking_url {
                    if self.take_url() {
                        self.call.now(now); // the numbers next
                        return false;
                    }
                    State::NoAddress
                } else {
                    self.take_usage(clock)
                }
            }
        };
        self.state = state;
        self.call.after(now, match state {
            // the last one: the server itself said no, "too many requests" (429) say
            State::Ok | State::Expired | State::Refused => PERIOD_MS,
            State::Failed if self.head.is_some() => PERIOD_MS,
            State::NoAddress | State::Ask | State::Denied => USER_MS,
            _ => RETRY_MS,
        });
        if state != State::Ok {
            self.url_len = 0; // the address again first, in case the page wrote another one
        }
        state == State::Ok
    }

    /// Record 0 is the head, the body follows in chunks of [`rpc::RECORD_MAX`], in any order.
    fn put(&mut self, index: u8, record: &[u8]) {
        if index == 0 {
            self.head = if self.asking_url {
                rpc::storage_length(record).map(|n| (n as usize, 200))
            } else {
                rpc::HttpHead::decode(record).map(|h| (h.length as usize, h.code))
            };
            return;
        }
        let at = (index as usize - 1) * rpc::RECORD_MAX;
        let to = at + record.len();
        if let Some(b) = self.body.get_mut(at..to) {
            b.copy_from_slice(record);
        }
        self.end = self.end.max(to); // past the buffer too: `whole` refuses it
    }

    /// The body, if all of it came and fits.
    fn whole(&self) -> Option<&[u8]> {
        let (n, _) = self.head?;
        (n == self.end).then(|| self.body.get(..n))?
    }

    fn take_url(&mut self) -> bool {
        let ok = |u: &&[u8]| u.len() <= URL_MAX && u.starts_with(b"https://") && u.iter().all(u8::is_ascii_graphic);
        let Some(u) = self.whole().filter(ok) else { return false };
        let n = u.len();
        self.url[..n].copy_from_slice(&self.body[..n]);
        self.url_len = n;
        true
    }

    fn take_usage(&mut self, clock: Option<Clock>) -> State {
        match self.head {
            Some((_, 200)) => match self.whole().and_then(|b| usage::parse(b, clock)) {
                Some(u) => {
                    self.usage = Some(u);
                    State::Ok
                }
                None => State::NotUsage,
            },
            Some((_, 401)) => State::Expired,
            Some((_, 403)) => State::Refused,
            Some((_, 404)) => State::NotFound,
            _ => State::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    const URL: &[u8] = b"https://gist.githubusercontent.com/raw/0123456789abcdef0123456789abcdef";
    const BODY: &[u8] = br#"{"at":1766400000,"five_hour":{"used_percentage":42.9,"resets_at":1766410800},"seven_day":{"used_percentage":18,"resets_at":1766700000}}"#;

    /// The phone's answer to `id`, in messages.
    fn answer(id: u8, status: u8, head: &[u8], body: &[u8]) -> Vec<Vec<u8>> {
        let mut rs: Vec<&[u8]> = if status == rpc::OK { std::vec![head] } else { Vec::new() };
        rs.extend(body.chunks(rpc::RECORD_MAX));
        let n = rs.len() as u8;
        if n == 0 {
            return std::vec![std::vec![b'R', b'1', b'A', id, status, 0, 0]];
        }
        rs.iter().enumerate().map(|(i, r)| [&[b'R', b'1', b'A', id, status, i as u8, n], *r].concat()).collect()
    }

    fn stored(id: u8, v: &[u8]) -> Vec<Vec<u8>> {
        answer(id, rpc::OK, &(v.len() as u16).to_le_bytes(), v)
    }

    fn http(id: u8, code: u16, v: &[u8]) -> Vec<Vec<u8>> {
        answer(id, rpc::OK, &[code.to_le_bytes(), (v.len() as u16).to_le_bytes()].concat(), v)
    }

    /// The request due at `now`: its id, method and args.
    fn asked(l: &mut Link, now: u32) -> (u8, u8, Vec<u8>) {
        let m = l.poll(now).expect("a request");
        (m[3], m[4], m[5..].to_vec())
    }

    /// Starts `l` and answers with the address; the id of the web request.
    fn to_web(l: &mut Link, now: u32) -> u8 {
        let (id, method, args) = asked(l, now);
        assert_eq!((method, &args[..]), (rpc::method::STORAGE_GET, URL_KEY.as_bytes()));
        for m in stored(id, URL) {
            assert!(!l.reply(&m, now, None));
        }
        let (id, method, args) = asked(l, now);
        assert_eq!((method, &args[..]), (rpc::method::HTTP_GET, URL));
        id
    }

    #[test]
    fn the_address_then_the_numbers() {
        let mut l = Link::new(None);
        l.refresh(0);
        let id = to_web(&mut l, 0);
        let mut ms = http(id, 200, BODY);
        ms.reverse(); // any order
        let (last, rest) = ms.split_last().unwrap();
        assert!(rest.iter().all(|m| !l.reply(m, 0, None)));
        assert!(l.reply(last, 0, None));
        assert_eq!((l.state, l.usage.unwrap().five_hour.unwrap().used), (State::Ok, 42));
        // the next one after a while, without asking for the address
        assert!(l.poll(PERIOD_MS - 1).is_none());
        assert_eq!(asked(&mut l, PERIOD_MS).1, rpc::method::HTTP_GET);
    }

    #[test]
    fn every_other_end_keeps_the_last_numbers() {
        let old = usage::parse(BODY, None);
        let ends: [(Vec<Vec<u8>>, State, u32); 9] = [
            (answer(2, rpc::ASK, &[], &[]), State::Ask, USER_MS),
            (answer(2, rpc::DENIED, &[], &[]), State::Denied, USER_MS),
            (answer(2, rpc::UNAVAILABLE, &[], &[]), State::Failed, RETRY_MS),
            (http(2, 401, b"no"), State::Expired, PERIOD_MS),
            (http(2, 403, b"no"), State::Refused, PERIOD_MS),
            (http(2, 429, b"{}"), State::Failed, PERIOD_MS),
            (http(2, 404, b"404: Not Found"), State::NotFound, RETRY_MS),
            (http(2, 200, b"<html>"), State::NotUsage, RETRY_MS),
            (http(2, 200, &[b' '; BODY_MAX]), State::NotUsage, RETRY_MS),
        ];
        for (ms, state, wait) in ends {
            let mut l = Link::new(old);
            l.refresh(0);
            assert_eq!(to_web(&mut l, 0), 2);
            assert!(ms.iter().all(|m| !l.reply(m, 0, None)));
            assert_eq!((l.state, l.usage), (state, old));
            // the address is read again before the next try
            assert!(l.poll(wait - 1).is_none());
            assert_eq!(asked(&mut l, wait).1, rpc::method::STORAGE_GET);
        }
    }

    #[test]
    fn good_numbers_last_a_while() {
        let mut l = Link::new(None);
        l.refresh(0);
        let id = to_web(&mut l, 0);
        assert_eq!(http(id, 200, BODY).iter().filter(|m| l.reply(m, 0, None)).count(), 1);
        l.resume(1_000);
        assert!(l.poll(PERIOD_MS - 1).is_none());
        l.resume(PERIOD_MS + 1);
        let (id, method, _) = asked(&mut l, PERIOD_MS + 1);
        assert_eq!(method, rpc::method::HTTP_GET);
        for m in http(id, 401, b"no") {
            l.reply(&m, PERIOD_MS + 1, None);
        }
        // a new token may be there by now
        l.resume(PERIOD_MS + 2);
        assert_eq!(asked(&mut l, PERIOD_MS + 2).1, rpc::method::STORAGE_GET);
    }

    #[test]
    fn no_address_until_the_page_saves_one() {
        for v in [&b""[..], b"http://x", b"https://a b", &[b'a'; 300]] {
            let mut l = Link::new(None);
            l.refresh(0);
            let (id, ..) = asked(&mut l, 0);
            let ms = if v.is_empty() { std::vec![std::vec![b'R', b'1', b'A', id, rpc::OK, 0, 0]] } else { stored(id, v) };
            assert!(ms.iter().all(|m| !l.reply(m, 0, None)));
            assert_eq!(l.state, State::NoAddress);
            // the settings changed: at once
            assert!(!l.reply(CHANGED, 5, None));
            to_web(&mut l, 5);
        }
    }
}
