//! Home Assistant through FMC Companion. The settings come from the app's storage on the phone; the states and the
//! commands are Home Assistant's REST API, called with `http.request`. The sign-in stays on the phone, which adds it to
//! every request to that host.
//!
//! One request at a time: a command first, then the settings, then the states every [`REFRESH_MS`].

use crate::home::{Config, DEVICES, Device, KEYS, Kind, Want, read_states};
use companion_rpc as rpc;

/// The states again this often while the app is shown.
pub const REFRESH_MS: u32 = 15_000;
/// After a command: some devices report their new state a moment later.
const SETTLE_MS: u32 = 300;
/// After an error, or with nothing set up yet.
const AGAIN_MS: u32 = 5_000;
/// The phone answers a web request within 8 s.
const WEB_MS: u32 = 9_000;
const LONGEST_MS: u32 = 15_000;
/// The largest answer `http.request` gives.
const BODY_MAX: usize = 2048;
/// The phone's word that the settings changed.
const CHANGED: &[u8] = b"R1C";

/// `value|state` for every device, in order: the value is the brightness in percent, else the temperature it's set to.
/// Only an administrator may run a template.
const ASK_START: &str = r#"{"template":"{% for e in ["#;
const ASK_END: &str = concat!(
    r#"] %}{{(state_attr(e,'brightness')or 0)/2.55 or state_attr(e,'temperature')}}|"#,
    r#"{{(states(e,with_unit=True)|string)[:40]|replace('\\n',' ')}}\n{% endfor %}"}"#
);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Connecting,
    Ready,
    /// No address on the phone yet.
    Setup,
    NoDevices,
    /// The phone asks the user to allow requests to the host.
    Allow,
    Denied,
    /// Out of range, asleep, or FMC Companion isn't running.
    Offline,
    /// The phone has no network, or Home Assistant didn't answer in time.
    Unreachable,
    /// No sign-in, one that ended, or a user who isn't an administrator.
    Refused,
    Failed,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Status::Connecting | Status::Ready => "Connecting...",
            Status::Setup => "Set up in FMC Companion on your phone",
            Status::NoDevices => "Choose devices in FMC Companion",
            Status::Allow => "Allow requests in FMC Companion",
            Status::Denied => "Requests are off in FMC Companion",
            Status::Offline => "Phone not answering",
            Status::Unreachable => "Can't reach Home Assistant",
            Status::Refused => "Sign in again in FMC Companion",
            Status::Failed => "Home Assistant error",
        }
    }
}

/// What a message from the phone brought that the caller has to act on; the rest is in the fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Did {
    Nothing,
    /// Other settings: save `config`, build the list again.
    Settings,
    /// A command was answered: whether it worked.
    Command(bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Settings(u8),
    States,
    Command(u8, Want),
}

pub struct Link {
    pub status: Status,
    pub config: Config,
    pub devices: [Device; DEVICES],
    pub count: usize,
    call: rpc::Call,
    ids: u8,
    op: Op,
    /// The settings text to read next; `None` when all are read.
    part: Option<u8>,
    fresh: Config,
    /// The states were asked for since the start with the saved settings, so the settings can be checked now.
    asked: bool,
    /// The request being sent, a message at a time.
    out: [u8; rpc::JOINED_MAX],
    out_len: usize,
    next: u8,
    total: u8,
    body: [u8; BODY_MAX],
    end: usize,
    length: usize,
    code: u16,
    bad: bool,
    id: u8,
}

/// Appends to a buffer that has room for the longest request (a test builds it).
fn put(out: &mut [u8], n: &mut usize, b: &[u8]) -> Option<()> {
    out.get_mut(*n..*n + b.len())?.copy_from_slice(b);
    *n += b.len();
    Some(())
}

impl Link {
    pub const fn new() -> Link {
        Link {
            status: Status::Connecting,
            config: Config::EMPTY,
            devices: [Device::NONE; DEVICES],
            count: 0,
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            op: Op::States,
            part: Some(0),
            fresh: Config::EMPTY,
            asked: false,
            out: [0; rpc::JOINED_MAX],
            out_len: 0,
            next: 0,
            total: 0,
            body: [0; BODY_MAX],
            end: 0,
            length: 0,
            code: 0,
            bad: false,
            id: 0,
        }
    }

    /// At the start, with what was saved, and when the app is back on the screen: the states at once, then whether the
    /// settings are still the same.
    pub fn start(&mut self, now: u32) {
        self.forget();
        self.part = Some(0);
        self.asked = false;
        self.now(now);
    }

    pub fn load(&mut self, blob: &[u8]) {
        self.config.load(blob);
        self.count_devices();
    }

    fn count_devices(&mut self) {
        self.count = if self.config.url().is_some() { self.config.devices(&mut self.devices) } else { 0 };
    }

    pub fn list(&self) -> &[Device] {
        &self.devices[..self.count]
    }

    /// Drops what the user asked for: done late, it would be a surprise.
    fn forget(&mut self) {
        self.devices.iter_mut().for_each(|d| d.want = None);
    }

    fn now(&mut self, now: u32) {
        self.next = self.total;
        self.call.now(now);
    }

    /// A tap on device `i`. False when there is nothing to do.
    pub fn tap(&mut self, i: usize, now: u32) -> bool {
        self.list().get(i).and_then(Device::tap).is_some_and(|w| self.command(i, w, now))
    }

    /// Asks for `want` as soon as the command before it is answered.
    pub fn command(&mut self, i: usize, want: Want, now: u32) -> bool {
        if self.status != Status::Ready || i >= self.count {
            return false;
        }
        self.devices[i].want = Some(want);
        if !self.commanding() {
            self.now(now); // a read in progress can wait
        }
        true
    }

    fn commanding(&self) -> bool {
        self.call.open() && matches!(self.op, Op::Command(..))
    }

    /// Ms until [`Link::poll`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        if self.next < self.total { 20 } else { self.call.wait(now) }
    }

    /// The next message to send, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if self.next < self.total {
            return self.message();
        }
        let id = self.call.due(now, &mut self.ids)?;
        if self.call.silent() {
            self.status = Status::Offline;
            self.forget();
        }
        (self.end, self.length, self.code, self.bad, self.id) = (0, 0, 0, false, id);
        let want = self.list().iter().position(|d| d.want.is_some());
        self.op = match (want.and_then(|i| Some((i, self.devices[i].want?))), self.part) {
            (Some((i, w)), _) => Op::Command(i as u8, w),
            (None, Some(p)) if self.asked || self.count == 0 => Op::Settings(p),
            _ => Op::States,
        };
        if let Op::Settings(p) = self.op {
            return rpc::storage_get(id, KEYS[p as usize]);
        }
        self.call.after(now, if self.call.silent() { LONGEST_MS } else { WEB_MS });
        self.out_len = self.web()?;
        self.total = rpc::parts(id, rpc::method::HTTP_REQUEST, &self.out[..self.out_len])?.total();
        self.next = 0;
        self.message()
    }

    /// `api.send` had no room for the last message: it comes again.
    pub fn unsend(&mut self) {
        self.next = self.next.saturating_sub(1);
    }

    fn message(&mut self) -> Option<rpc::Msg> {
        let m = rpc::parts(self.id, rpc::method::HTTP_REQUEST, &self.out[..self.out_len])?.nth(self.next as usize);
        self.next += 1;
        m
    }

    /// Writes `method, url length, url, body` for the states or a command into `out`; its length.
    fn web(&mut self) -> Option<usize> {
        let url = self.config.url()?;
        let (out, mut n) = (&mut self.out, 2);
        put(out, &mut n, url.as_bytes())?;
        let mut path = |parts: &[&str]| -> Option<usize> {
            parts.iter().try_for_each(|p| put(out, &mut n, p.as_bytes()))?;
            out[0] = rpc::http::POST;
            out[1] = u8::try_from(n - 2).ok()?;
            Some(n)
        };
        let Op::Command(i, want) = self.op else {
            let mut n = path(&["/api/template"])?;
            put(out, &mut n, ASK_START.as_bytes())?;
            for (i, d) in self.devices[..self.count].iter().enumerate() {
                put(out, &mut n, if i == 0 { b"'" } else { b",'" })?;
                put(out, &mut n, d.id.as_str().as_bytes())?;
                put(out, &mut n, b"'")?;
            }
            put(out, &mut n, ASK_END.as_bytes())?;
            return Some(n);
        };
        let d = &self.devices[i as usize];
        let domain = d.id.as_str().split('.').next()?;
        let mut n = match (d.kind, want) {
            (Kind::Cover, Want::Off) => path(&["/api/services/cover/close_cover"]),
            (Kind::Cover, _) => path(&["/api/services/cover/open_cover"]),
            (Kind::Run, _) if matches!(domain, "button" | "input_button") => path(&["/api/services/", domain, "/press"]),
            (_, Want::Level(_)) => path(&["/api/services/light/turn_on"]),
            (_, Want::Temp(_)) => path(&["/api/services/climate/set_temperature"]),
            (_, Want::Off) => path(&["/api/services/homeassistant/turn_off"]),
            _ => path(&["/api/services/homeassistant/turn_on"]),
        }?;
        put(out, &mut n, b"{\"entity_id\":\"")?;
        put(out, &mut n, d.id.as_str().as_bytes())?;
        put(out, &mut n, b"\"")?;
        let more = match want {
            Want::Level(v) => Some((&b",\"brightness_pct\":"[..], u16::from(v) * 10)),
            Want::Temp(t) => Some((&b",\"temperature\":"[..], t)),
            _ => None,
        };
        if let Some((key, tenths)) = more {
            put(out, &mut n, key)?;
            put(out, &mut n, number(tenths, &mut [0; 6]).as_bytes())?;
        }
        put(out, &mut n, b"}")?;
        Some(n)
    }

    /// One message from `api.recv`.
    pub fn reply(&mut self, msg: &[u8], now: u32) -> Did {
        if msg == CHANGED {
            self.part = Some(0);
            self.asked = true;
            if !self.commanding() {
                self.now(now);
            }
            return Did::Nothing;
        }
        match self.call.take(msg) {
            rpc::Got::Nothing => Did::Nothing,
            rpc::Got::Status(s) => self.answered(s, now),
            rpc::Got::Record { index, total, record, last } => {
                self.keep(index as usize, index + 1 == total, record);
                if !last {
                    return Did::Nothing;
                }
                let whole = !self.bad && self.end == self.length;
                self.answered(if whole { rpc::OK } else { rpc::UNAVAILABLE }, now)
            }
        }
    }

    /// Record 0 is the head, the rest is the body in chunks, in any order.
    fn keep(&mut self, index: usize, last: bool, record: &[u8]) {
        if index == 0 {
            let head = match self.op {
                Op::Settings(_) => rpc::storage_length(record).map(|n| (200, n)),
                _ => rpc::HttpHead::decode(record).map(|h| (h.code, h.length)),
            };
            match head {
                Some((code, n)) => (self.code, self.length) = (code, n as usize),
                None => self.bad = true,
            }
            return;
        }
        let at = (index - 1) * rpc::RECORD_MAX;
        match self.body.get_mut(at..at + record.len()) {
            Some(b) if last || record.len() == rpc::RECORD_MAX => b.copy_from_slice(record),
            _ => return self.bad = true,
        }
        self.end = self.end.max(at + record.len());
    }

    /// The whole answer is here.
    fn answered(&mut self, status: u8, now: u32) -> Did {
        match self.op {
            Op::Command(i, want) => {
                // the states a service call changed can be more than the phone sends on: it ran all the same
                let ok = status == rpc::TOO_LARGE || status == rpc::OK && matches!(self.code, 200..300);
                let d = &mut self.devices[i as usize];
                if ok {
                    d.done(want);
                }
                // unless the user asked for something else meanwhile
                if d.want == Some(want) {
                    d.want = None;
                }
                let more = !ok || self.list().iter().any(|d| d.want.is_some());
                self.call.after(now, if more { 0 } else { SETTLE_MS });
                self.asked = false; // the states before the settings
                Did::Command(ok)
            }
            Op::States => {
                self.asked = true;
                let error = match (status, self.code) {
                    (rpc::OK, 200) => {
                        let read = read_states(&mut self.devices[..self.count], &self.body[..self.end]);
                        if read { None } else { Some(Status::Failed) }
                    }
                    (rpc::OK, 401 | 403) => Some(Status::Refused),
                    (rpc::ASK, _) => Some(Status::Allow),
                    (rpc::DENIED, _) => Some(Status::Denied),
                    (rpc::UNAVAILABLE, _) => Some(Status::Unreachable),
                    _ => Some(Status::Failed),
                };
                if let Some(e) = error {
                    return self.fail(e, now);
                }
                self.status = Status::Ready;
                self.call.after(now, if self.part.is_some() { 0 } else { REFRESH_MS });
                Did::Nothing
            }
            Op::Settings(p) if status == rpc::OK => {
                self.fresh.set(p as usize, &self.body[..self.end]);
                if (p as usize) < KEYS.len() - 1 {
                    self.part = Some(p + 1);
                    self.now(now);
                    return Did::Nothing;
                }
                self.settings(now)
            }
            Op::Settings(_) => self.fail(Status::Failed, now),
        }
    }

    /// Every settings text has come.
    fn settings(&mut self, now: u32) -> Did {
        self.part = None;
        let new = self.fresh != self.config;
        if new {
            self.config = self.fresh.clone();
            self.count_devices();
            self.status = Status::Connecting;
        }
        if self.count == 0 {
            self.fail(if self.config.url().is_none() { Status::Setup } else { Status::NoDevices }, now);
        } else {
            self.call.after(now, if self.status == Status::Ready { REFRESH_MS } else { 0 });
        }
        if new { Did::Settings } else { Did::Nothing }
    }

    /// Shows `s`, and tries again from the settings: the user may be changing them.
    fn fail(&mut self, s: Status, now: u32) -> Did {
        self.status = s;
        self.forget();
        self.part = Some(0);
        self.call.after(now, AGAIN_MS);
        Did::Nothing
    }
}

/// `tenths` in decimal: 215 is "21.5", 220 is "22".
pub fn number(tenths: u16, buf: &mut [u8; 6]) -> &str {
    let mut at = buf.len();
    let (mut v, part) = (tenths / 10, tenths % 10);
    if part != 0 {
        at -= 2;
        (buf[at], buf[at + 1]) = (b'.', b'0' + part as u8);
    }
    loop {
        at -= 1;
        buf[at] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            return core::str::from_utf8(&buf[at..]).unwrap_or("");
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::home::{ID_MAX, URL_MAX, tests::config};

    const LISTS: (&[u8], &[u8]) = (b"d|light.a|A\nt|switch.b|B", b"r|button.c|C\nc|cover.d|D");
    const STATES: &[u8] = b"50|on\n0|off\n0|unknown\n0|closed";

    /// The request the watch sends now: its id and method, and the joined payload.
    fn sent(l: &mut Link, now: u32) -> (u8, u8, Vec<u8>) {
        let first = l.poll(now).expect("a request is due").to_vec();
        let (id, method) = (first[3], first[4]);
        if method != rpc::method::HTTP_REQUEST {
            return (id, method, first[5..].to_vec());
        }
        let mut all = first[7..].to_vec();
        for i in 1..first[6] {
            let m = l.poll(now).unwrap().to_vec();
            assert_eq!((m[3], m[5], m[6]), (id, i, first[6]));
            all.extend(&m[7..]);
        }
        (id, method, all)
    }

    fn web(l: &mut Link, now: u32) -> (u8, String, String) {
        let (id, method, p) = sent(l, now);
        assert_eq!((method, p[0]), (rpc::method::HTTP_REQUEST, rpc::http::POST));
        let cut = 2 + p[1] as usize;
        (id, String::from_utf8(p[2..cut].to_vec()).unwrap(), String::from_utf8(p[cut..].to_vec()).unwrap())
    }

    /// The phone's answer: a head, then the body in chunks, the last one first.
    fn give(l: &mut Link, id: u8, head: &[u8], body: &[u8], now: u32) -> Did {
        let mut records = vec![head.to_vec()];
        records.extend(body.chunks(rpc::RECORD_MAX).map(<[u8]>::to_vec));
        let total = records.len() as u8;
        let mut did = Did::Nothing;
        for (i, r) in records.iter().enumerate().rev() {
            did = l.reply(&[&[b'R', b'1', b'A', id, 0, i as u8, total], &r[..]].concat(), now);
        }
        did
    }

    fn http(l: &mut Link, id: u8, code: u16, body: &[u8], now: u32) -> Did {
        give(l, id, &[code.to_le_bytes(), (body.len() as u16).to_le_bytes()].concat(), body, now)
    }

    fn status(l: &mut Link, id: u8, s: u8, now: u32) -> Did {
        l.reply(&[b'R', b'1', b'A', id, s, 0, 0], now)
    }

    /// Answers the three settings requests.
    fn settings(l: &mut Link, texts: [&[u8]; 3], now: u32) -> Did {
        let mut did = Did::Nothing;
        for (key, text) in KEYS.iter().zip(texts) {
            let (id, method, asked) = sent(l, now);
            assert_eq!((method, &asked[..]), (rpc::method::STORAGE_GET, key.as_bytes()));
            did = if text.is_empty() {
                status(l, id, rpc::OK, now)
            } else {
                give(l, id, &(text.len() as u16).to_le_bytes(), text, now)
            };
        }
        did
    }

    /// Set up, with the states in.
    fn ready() -> Link {
        let mut l = Link::new();
        l.load(&config(b"https://ha.example", LISTS.0, LISTS.1).blob);
        l.start(0);
        let (id, ..) = web(&mut l, 0);
        http(&mut l, id, 200, STATES, 0);
        assert_eq!(settings(&mut l, [b"https://ha.example", LISTS.0, LISTS.1], 0), Did::Nothing);
        assert_eq!((l.status, l.wait(0)), (Status::Ready, REFRESH_MS));
        l
    }

    #[test]
    fn the_first_start_reads_the_settings_then_the_states() {
        let mut l = Link::new();
        l.start(0);
        assert_eq!(settings(&mut l, [b"", b"", b""], 0), Did::Nothing);
        assert_eq!((l.status, l.wait(0)), (Status::Setup, AGAIN_MS));
        assert_eq!(settings(&mut l, [b"https://ha.example", b"", b""], AGAIN_MS), Did::Settings);
        assert_eq!(l.status, Status::NoDevices);
        let t = 2 * AGAIN_MS;
        assert_eq!(settings(&mut l, [b"https://ha.example", LISTS.0, LISTS.1], t), Did::Settings);
        assert_eq!((l.status, l.count), (Status::Connecting, 4));
        let (id, url, body) = web(&mut l, t);
        assert_eq!(url, "https://ha.example/api/template");
        assert!(body.starts_with(r#"{"template":"{% for e in ['light.a','switch.b','button.c','cover.d'] %}{{"#), "{body}");
        http(&mut l, id, 200, STATES, t);
        assert_eq!((l.status, l.devices[0].level), (Status::Ready, 50));
    }

    #[test]
    fn commands_go_one_at_a_time_and_none_is_lost() {
        let mut l = ready();
        assert!(l.tap(0, 10) && l.tap(1, 10) && l.tap(2, 10) && l.tap(3, 10));
        let mut asked = vec![];
        for _ in 0..4 {
            let (id, url, body) = web(&mut l, 10);
            assert_eq!(l.poll(10).map(|_| ()), None);
            asked.push(format!("{} {body}", url.strip_prefix("https://ha.example/api/services/").unwrap()));
            assert_eq!(http(&mut l, id, 200, b"[]", 10), Did::Command(true));
        }
        assert_eq!(asked, [
            r#"homeassistant/turn_off {"entity_id":"light.a"}"#,
            r#"homeassistant/turn_on {"entity_id":"switch.b"}"#,
            r#"button/press {"entity_id":"button.c"}"#,
            r#"cover/open_cover {"entity_id":"cover.d"}"#,
        ]);
        assert!(!l.devices[0].on && l.devices[1].on);
        assert_eq!(l.wait(10), SETTLE_MS);
        assert!(web(&mut l, 10 + SETTLE_MS).1.ends_with("/api/template"));
    }

    #[test]
    fn a_change_of_mind_during_a_command_is_sent_after_it() {
        let mut l = ready();
        l.command(0, Want::Level(30), 10);
        let (id, url, body) = web(&mut l, 10);
        assert!(url.ends_with("/light/turn_on"));
        assert_eq!(body, r#"{"entity_id":"light.a","brightness_pct":30}"#);
        l.command(0, Want::Level(80), 20);
        assert!(l.poll(20).is_none());
        http(&mut l, id, 200, b"[]", 30);
        assert!(web(&mut l, 30).2.ends_with(":80}"));
    }

    #[test]
    fn a_temperature_is_set_with_its_own_service() {
        let mut l = Link::new();
        let list = b"a16-30-0.5|climate.a|A";
        l.load(&config(b"https://ha.example", list, b"").blob);
        l.start(0);
        let (id, ..) = web(&mut l, 0);
        http(&mut l, id, 200, b"21|cool", 0);
        assert_eq!((l.status, l.devices[0].temp), (Status::Ready, 210));
        l.command(0, Want::Temp(225), 10);
        let (id, url, body) = web(&mut l, 10);
        assert_eq!(url, "https://ha.example/api/services/climate/set_temperature");
        assert_eq!(body, r#"{"entity_id":"climate.a","temperature":22.5}"#);
        http(&mut l, id, 200, b"[]", 10);
        assert_eq!(l.devices[0].temp, 225);
        l.tap(0, 10);
        assert_eq!(web(&mut l, 10).1, "https://ha.example/api/services/homeassistant/turn_off");
    }

    #[test]
    fn numbers() {
        for (v, s) in [(0, "0"), (5, "0.5"), (215, "21.5"), (220, "22"), (1000, "100"), (u16::MAX, "6553.5")] {
            assert_eq!(number(v, &mut [0; 6]), s);
        }
    }

    #[test]
    fn a_failed_command_goes_back_to_what_is_true() {
        let mut l = ready();
        l.tap(1, 10);
        assert!(l.devices[1].shown_on());
        let (id, ..) = web(&mut l, 10);
        assert_eq!(http(&mut l, id, 500, b"", 10), Did::Command(false));
        assert!(!l.devices[1].shown_on());
        // more changed states than the phone sends on: it did run
        l.tap(1, 10);
        let (id, ..) = web(&mut l, 10);
        assert_eq!(status(&mut l, id, rpc::TOO_LARGE, 10), Did::Command(true));
        assert!(l.devices[1].on);
    }

    #[test]
    fn a_command_the_phone_never_answered_is_not_sent_again() {
        let mut l = ready();
        l.tap(0, 10);
        l.tap(1, 10);
        web(&mut l, 10);
        assert!(l.poll(10 + WEB_MS - 1).is_none());
        let (id, method, _) = sent(&mut l, 10 + WEB_MS);
        assert_eq!((l.status, method), (Status::Offline, rpc::method::HTTP_REQUEST));
        assert!(!l.tap(0, 10 + WEB_MS));
        http(&mut l, id, 200, STATES, 10 + WEB_MS);
        assert_eq!(l.status, Status::Ready);
        assert!(l.list().iter().all(|d| d.want.is_none()));
    }

    #[test]
    fn errors_say_what_to_do() {
        for (answer, want) in [
            (Err(rpc::ASK), Status::Allow),
            (Err(rpc::DENIED), Status::Denied),
            (Err(rpc::UNAVAILABLE), Status::Unreachable),
            (Ok((401, &b"401: Unauthorized"[..])), Status::Refused),
            (Ok((502, b"")), Status::Failed),
            (Ok((200, b"0|on")), Status::Failed),
        ] {
            let mut l = ready();
            let (id, ..) = web(&mut l, REFRESH_MS);
            match answer {
                Ok((code, body)) => http(&mut l, id, code, body, REFRESH_MS),
                Err(s) => status(&mut l, id, s, REFRESH_MS),
            };
            assert_eq!((l.status, l.wait(REFRESH_MS)), (want, AGAIN_MS));
            // the settings may have been the reason: they are read again first
            settings(&mut l, [b"https://ha.example", LISTS.0, LISTS.1], REFRESH_MS + AGAIN_MS);
            assert!(web(&mut l, REFRESH_MS + AGAIN_MS).1.ends_with("/api/template"));
        }
    }

    #[test]
    fn settings_changed_on_the_phone_are_read_at_once() {
        let mut l = ready();
        l.reply(CHANGED, 10);
        assert_eq!(settings(&mut l, [b"https://ha.example", LISTS.1, b""], 10), Did::Settings);
        assert_eq!((l.count, l.devices[0].id.as_str(), l.devices[0].available), (2, "button.c", false));
        web(&mut l, 10);
    }

    #[test]
    fn a_full_outbox_sends_the_same_part_again() {
        let mut l = ready();
        let a = l.poll(REFRESH_MS).unwrap().to_vec();
        l.unsend();
        assert_eq!(l.wait(REFRESH_MS), 20);
        assert_eq!(l.poll(REFRESH_MS).unwrap().to_vec(), a);
    }

    #[test]
    fn the_longest_settings_fit_a_request() {
        let url = format!("https://{}", "a".repeat(URL_MAX - 8));
        let line = format!("t|light.{}|{}\n", "a".repeat(ID_MAX - 6), "n".repeat(24)).repeat(5);
        let list = line.trim_end().as_bytes();
        let mut l = Link::new();
        l.load(&config(url.as_bytes(), list, list).blob);
        assert_eq!(l.count, DEVICES);
        l.start(0);
        let (_, sent, body) = web(&mut l, 0);
        assert_eq!(sent.len(), URL_MAX + "/api/template".len());
        assert!(body.ends_with(r#"{% endfor %}"}"#));
    }
}
