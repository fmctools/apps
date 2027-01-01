//! The phone's side of the app through FMC Companion: the picked currencies from the app's storage, then their rates
//! from the web. One request at a time.

use crate::model::{KEY, LIST_MAX, Model};
use companion_rpc as rpc;

/// The banks publish once a day; an app left open sees the new day within the hour.
const REFRESH_MS: u32 = 3_600_000;
/// While the phone waits for the user to allow the requests.
const ASK_MS: u32 = 10_000;
/// After no network, an error of the server, or a refusal.
const AGAIN_MS: u32 = 60_000;
const LONGEST_MS: u32 = 60_000;
/// The phone answers a web request within 8 s.
const WEB_MS: u32 = 9_000;
/// The largest answer `http.get` gives.
const BODY_MAX: usize = 2048;
/// The phone's word that the settings changed.
const CHANGED: &[u8] = b"R1C";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Loading,
    Ready,
    Allow,
    Denied,
    Offline,
    Failed,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Status::Loading | Status::Ready => "Getting the rates...",
            Status::Allow => "Allow in FMC Companion",
            Status::Denied => "Off in FMC Companion",
            Status::Offline => "Phone not answering",
            Status::Failed => "Can't get the rates",
        }
    }
}

/// What a message changed in the model.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Did {
    Nothing,
    /// Other currencies: build the list again.
    List,
    Rates,
}

pub struct Link {
    pub status: Status,
    call: rpc::Call,
    ids: u8,
    /// The open request is for the settings, else for the rates.
    list: bool,
    buf: [u8; BODY_MAX],
    want: usize,
    end: usize,
    code: u16,
    bad: bool,
}

impl Link {
    pub const fn new() -> Link {
        Link {
            status: Status::Loading,
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            list: true,
            buf: [0; BODY_MAX],
            want: 0,
            end: 0,
            code: 0,
            bad: false,
        }
    }

    /// The settings and then the rates: at the start, on `RESUME`, when the settings changed.
    pub fn start(&mut self, now: u32) {
        self.list = true;
        self.call.now(now);
    }

    /// The request to send now, if one is due.
    pub fn due(&mut self, m: &Model, now: u32) -> Option<rpc::Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        if self.call.silent() {
            self.status = Status::Offline;
        }
        (self.want, self.end, self.code, self.bad) = (0, 0, 0, false);
        if self.list {
            return rpc::storage_get(id, KEY);
        }
        if !self.call.silent() {
            self.call.after(now, WEB_MS);
        }
        rpc::http_get(id, m.url().as_str())
    }

    /// Ms until [`Link::due`] has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// A message from the phone.
    pub fn take(&mut self, msg: &[u8], m: &mut Model, now: u32) -> Did {
        if msg == CHANGED {
            self.start(now);
            return Did::Nothing;
        }
        let status = match self.call.take(msg) {
            rpc::Got::Nothing => return Did::Nothing,
            rpc::Got::Status(s) => s,
            rpc::Got::Record { index, record, last, .. } => {
                self.keep(usize::from(index), record);
                if !last {
                    return Did::Nothing;
                }
                if self.bad || self.end != self.want { rpc::UNAVAILABLE } else { rpc::OK }
            }
        };
        if self.list { self.listed(status, m, now) } else { self.rated(status, m, now) }
    }

    /// Record 0 is the head, the rest is the text in chunks, in any order.
    fn keep(&mut self, index: usize, record: &[u8]) {
        if index == 0 {
            let head = if self.list {
                rpc::storage_length(record).map(|n| (200, n))
            } else {
                rpc::HttpHead::decode(record).map(|h| (h.code, h.length))
            };
            match head {
                Some((code, n)) => (self.code, self.want) = (code, usize::from(n)),
                None => self.bad = true,
            }
            return;
        }
        let at = (index - 1) * rpc::RECORD_MAX;
        match self.buf.get_mut(at..at + record.len()) {
            Some(b) => b.copy_from_slice(record),
            None => self.bad = true,
        }
        self.end = self.end.max(at + record.len());
    }

    fn listed(&mut self, status: u8, m: &mut Model, now: u32) -> Did {
        self.list = false;
        let mut did = Did::Nothing;
        // on an error the old list stays, and its rates are still worth asking for
        if status == rpc::OK && self.end <= LIST_MAX {
            let old = m.clone();
            m.set_list(&self.buf[..self.end]);
            if *m != old {
                did = Did::List;
            }
        }
        if m.asks() {
            self.call.now(now);
        } else {
            self.status = Status::Ready;
        }
        did
    }

    fn rated(&mut self, status: u8, m: &mut Model, now: u32) -> Did {
        let read = status == rpc::OK && self.code == 200 && m.read(&self.buf[..self.end]);
        let (status, again) = match status {
            _ if read => (Status::Ready, REFRESH_MS),
            rpc::ASK => (Status::Allow, ASK_MS),
            rpc::DENIED => (Status::Denied, AGAIN_MS),
            _ => (Status::Failed, AGAIN_MS),
        };
        self.status = status;
        self.call.after(now, again);
        if read { Did::Rates } else { Did::Nothing }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: &str = r#"[{"date":"2026-12-29","base":"USD","quote":"EUR","rate":0.93679},{"date":"2026-12-29","base":"USD","quote":"RUB","rate":82.14}]"#;

    /// Sends the open request's answer, head first; what the last message did.
    fn answer(l: &mut Link, m: &mut Model, now: u32, head: &[u8], text: &[u8]) -> Did {
        let id = l.due(m, now).unwrap().as_bytes()[3];
        let mut records = vec![head.to_vec()];
        records.extend(text.chunks(rpc::RECORD_MAX).map(<[u8]>::to_vec));
        let total = records.len() as u8;
        let mut did = Did::Nothing;
        for (i, r) in records.iter().enumerate() {
            did = l.take(&[&[b'R', b'1', b'A', id, rpc::OK, i as u8, total][..], r].concat(), m, now);
        }
        did
    }

    fn refuse(l: &mut Link, m: &mut Model, now: u32, status: u8) -> Did {
        let id = l.due(m, now).unwrap().as_bytes()[3];
        l.take(&[b'R', b'1', b'A', id, status, 0, 0], m, now)
    }

    fn fresh() -> (Link, Model) {
        let (mut l, mut m) = (Link::new(), Model::EMPTY);
        m.load(b"");
        l.start(0);
        (l, m)
    }

    #[test]
    fn the_list_then_its_rates() {
        let (mut l, mut m) = fresh();
        let list = "RUB|Ruble\nEUR|Euro".as_bytes();
        assert_eq!(answer(&mut l, &mut m, 0, &(list.len() as u16).to_le_bytes(), list), Did::List);
        let n = (RATES.len() as u16).to_le_bytes();
        let head = [200, 0, n[0], n[1]];
        assert_eq!(rpc::HttpHead::decode(&head).map(|h| (h.code, h.length)), Some((200, RATES.len() as u16)));
        assert_eq!(answer(&mut l, &mut m, 1, &head, RATES.as_bytes()), Did::Rates);
        assert_eq!((l.status, l.wait(1), m.known()), (Status::Ready, REFRESH_MS, true));
        assert_eq!(m.money(1).as_str(), "1.14 EUR");
        // the same list again changes nothing; a server's error keeps the rates
        l.take(CHANGED, &mut m, 2);
        assert_eq!(answer(&mut l, &mut m, 2, &(list.len() as u16).to_le_bytes(), list), Did::Nothing);
        assert_eq!(answer(&mut l, &mut m, 3, &[0xF4, 1, n[0], n[1]], RATES.as_bytes()), Did::Nothing);
        assert_eq!((l.status, m.known()), (Status::Failed, true));
    }

    #[test]
    fn says_what_the_user_has_to_do() {
        let (mut l, mut m) = fresh();
        assert_eq!(refuse(&mut l, &mut m, 0, rpc::OK), Did::Nothing); // nothing stored: the built-in ones
        assert_eq!(refuse(&mut l, &mut m, 0, rpc::ASK), Did::Nothing);
        assert_eq!((l.status, l.wait(0)), (Status::Allow, ASK_MS));
        refuse(&mut l, &mut m, ASK_MS, rpc::DENIED);
        assert_eq!(l.status, Status::Denied);
        let at = ASK_MS + AGAIN_MS;
        assert!(l.due(&m, at).is_some());
        assert!(l.due(&m, at + WEB_MS - 1).is_none());
        assert!(l.due(&m, at + WEB_MS).is_some());
        assert_eq!(l.status, Status::Offline);
    }

    #[test]
    fn dollars_alone_need_no_rates() {
        let (mut l, mut m) = fresh();
        assert_eq!(answer(&mut l, &mut m, 0, &[6, 0], b"USD|US"), Did::List);
        assert_eq!((l.status, l.wait(0)), (Status::Ready, u32::MAX));
    }
}
