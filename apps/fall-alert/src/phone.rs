//! The phone's part, through FMC Companion (`crates/companion-rpc`): one web request to an address the user picks.
//!
//! - The address is in the app's storage on the phone, key [`URL_KEY`], `https://` only. Nothing is typed on the
//!   watch. A secret the service needs (a token) is a header the user sets on the app's page in FMC Companion; it
//!   stays on the phone.
//! - The request is `POST <address>` with the body [`Kind::body`]: `{"event":"fall"}`, `{"event":"ok"}` or
//!   `{"event":"test"}`. Nothing personal: the service that receives it knows whom to alert and how.
//! - A fall is sent again until the service answers 2xx, while the app runs. After it, a notification on the phone
//!   (`notify`) as a second sign.

use companion_rpc as rpc;

/// The app's storage key on the phone with the address.
pub const URL_KEY: &str = "alert.url";
/// The longest address: the phone takes a request URL of up to 255 bytes, and the post goes to the address itself.
pub const URL_MAX: usize = 255;
/// Ask again this often after an answer that needs the user (no address, allow, offline, an error code).
pub const AGAIN_MS: u32 = 10_000;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 20_000;
/// A test or an "ok" gives up after this many tries; a fall never does. Waiting for the user to allow the request
/// on the phone (ASK) is no try: a test waits for it as long as the app is open.
pub const TRIES: u8 = 4;
/// A fall the phone couldn't confirm (no network, or no answer from the service in time: it may have arrived) is
/// sent again after 10 s, then 20, 40, at most this. A 2xx, or an answer too large to read, ends it.
pub const FALL_AGAIN_MAX_MS: u32 = 60_000;
/// Space between two parts of a request: the outbox holds 4 messages.
pub const PART_MS: u32 = 50;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Fall,
    Ok,
    Test,
}

impl Kind {
    pub fn body(self) -> &'static [u8] {
        match self {
            Kind::Fall => br#"{"event":"fall"}"#,
            Kind::Ok => br#"{"event":"ok"}"#,
            Kind::Test => br#"{"event":"test"}"#,
        }
    }
}

/// What the phone side is up to, for the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Note {
    /// Asking the phone for the address.
    Checking,
    /// The phone does not answer: not linked, asleep, Companion not running.
    NoLink,
    /// No address stored on the phone.
    SetUp,
    /// The address stored is longer than [`URL_MAX`].
    TooLong,
    /// What is stored is not an `https://` address.
    BadAddress,
    /// The address is there; no request was allowed yet.
    Untested,
    /// Requests to the address are allowed.
    Ready,
    /// The phone asks the user to allow the request (Companion, the app's page).
    Allow,
    /// The user said no there.
    Denied,
    /// The phone has no network, or the service did not answer in time.
    Offline,
    /// The request is on its way.
    Sending,
    /// The service answered 2xx.
    Sent,
    /// The service answered with another code (0: the phone refused the request).
    Failed(u16),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Idle,
    Url,
    Caps,
    Post(Kind),
    Notify,
}

/// The phone side as a state machine: [`Phone::due`] says what to send, [`Phone::take`] reads each answer. Pure:
/// times are `api.now()` ms.
pub struct Phone {
    call: rpc::Call,
    ids: u8,
    op: Op,
    url: [u8; URL_MAX],
    url_len: usize,
    url_total: Option<u16>,
    have_url: bool,
    /// Why there is no address: [`Note::SetUp`], [`Note::TooLong`] or [`Note::BadAddress`].
    no_url: Note,
    checked: bool,
    allowed: bool,
    note: Note,
    /// The post wanted now.
    want: Option<Kind>,
    tries: u8,
    /// A notification on the phone is due after the post: a fall's, or a test's (so its grant is asked before a fall).
    notify: Option<Kind>,
    /// The last post that ended: what it was for, and whether it got a 2xx.
    pub last: Option<(Kind, bool)>,
    joined: [u8; rpc::JOINED_MAX],
    joined_len: usize,
    part: u8,
    parts: u8,
    sent_id: u8,
}

impl Default for Phone {
    fn default() -> Self {
        Phone::new()
    }
}

impl Phone {
    pub const fn new() -> Phone {
        Phone {
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            op: Op::Idle,
            url: [0; URL_MAX],
            url_len: 0,
            url_total: None,
            have_url: false,
            no_url: Note::SetUp,
            checked: false,
            allowed: false,
            note: Note::Checking,
            want: None,
            tries: 0,
            notify: None,
            last: None,
            joined: [0; rpc::JOINED_MAX],
            joined_len: 0,
            part: 0,
            parts: 0,
            sent_id: 0,
        }
    }

    pub fn note(&self) -> Note {
        self.note
    }

    /// A fall is waiting to go out or for the service's 2xx.
    pub fn alerting(&self) -> bool {
        self.want == Some(Kind::Fall)
    }

    /// Start and `RESUME`: read the address and the grant again, keep what is waiting.
    pub fn start(&mut self, now: u32) {
        self.checked = false;
        if self.want.is_none() {
            self.have_url = false;
        }
        self.next(now);
    }

    /// Ask the service. A fall replaces a test. An "ok" replaces a fall still being sent (it may have reached the
    /// service without an answer coming back, so the "ok" goes anyway); a test does not replace a fall.
    pub fn post(&mut self, kind: Kind, now: u32) {
        if self.want == Some(Kind::Fall) && kind == Kind::Test {
            return;
        }
        self.want = Some(kind);
        self.notify = (kind != Kind::Ok).then_some(kind);
        self.tries = 0;
        self.note = Note::Sending;
        self.next(now);
    }

    /// The user said OK before the fall was sent: nothing goes out.
    pub fn cancel(&mut self, now: u32) {
        if matches!(self.want, Some(Kind::Fall | Kind::Test)) {
            self.want = None;
            self.notify = None;
            self.parts = 0;
            self.note = self.idle_note();
            self.next(now);
        }
    }

    fn idle_note(&self) -> Note {
        if !self.have_url {
            self.no_url
        } else if self.allowed {
            Note::Ready
        } else {
            Note::Untested
        }
    }

    /// What to ask next, at once.
    fn next(&mut self, now: u32) {
        self.parts = 0;
        self.op = if !self.have_url && (self.want.is_some() || !self.checked) {
            Op::Url
        } else if let Some(k) = self.want {
            Op::Post(k)
        } else if self.notify.is_some() {
            Op::Notify
        } else if !self.checked {
            Op::Caps
        } else {
            Op::Idle
        };
        if self.op == Op::Idle {
            self.call.stop();
        } else {
            self.call.now(now);
        }
    }

    /// Ms until there is something to send.
    pub fn wait(&self, now: u32) -> u32 {
        if self.part < self.parts { PART_MS } else { self.call.wait(now) }
    }

    /// Messages to send now, through `send` (false: the outbox is full, that part goes again in [`PART_MS`]).
    pub fn due(&mut self, now: u32, mut send: impl FnMut(&[u8]) -> bool) {
        if self.part < self.parts {
            self.pump(&mut send);
            return;
        }
        let was_open = self.call.open();
        let Some(id) = self.call.due(now, &mut self.ids) else { return };
        if was_open {
            self.note = Note::NoLink;
            if let Op::Post(kind) = self.op {
                self.tries = self.tries.saturating_add(1);
                if kind != Kind::Fall && self.tries >= TRIES {
                    // the phone never answered: nothing would carry a notification either
                    self.notify = None;
                    self.end_post(kind, false, now);
                    self.note = Note::NoLink;
                    return;
                }
            }
        }
        match self.op {
            Op::Idle => self.call.stop(),
            Op::Url => {
                self.url_len = 0;
                self.url_total = None;
                if let Some(m) = rpc::storage_get(id, URL_KEY) {
                    send(&m);
                }
            }
            Op::Caps => {
                send(&rpc::caps(id));
            }
            Op::Post(kind) => {
                let url = self.url;
                let url = core::str::from_utf8(&url[..self.url_len]).unwrap_or("");
                let mut out = [0u8; rpc::JOINED_MAX];
                let Some(p) = rpc::http_request(id, rpc::http::POST, url, kind.body(), &mut out) else {
                    // an address the phone would refuse: wait for a better one
                    self.have_url = false;
                    self.no_url = Note::BadAddress;
                    self.note = Note::BadAddress;
                    self.op = Op::Url;
                    self.call.after(now, AGAIN_MS);
                    return;
                };
                self.parts = p.total();
                self.joined_len = 2 + url.len() + kind.body().len();
                self.joined[..self.joined_len].copy_from_slice(&out[..self.joined_len]);
                self.part = 0;
                self.sent_id = id;
                self.pump(&mut send);
            }
            Op::Notify => {
                let body = if self.notify == Some(Kind::Test) { "Test from the watch" } else { "No answer on the watch" };
                if let Some(m) = rpc::notify(id, rpc::NOTIFY_SOUND, "Fall alert", body) {
                    send(&m);
                }
            }
        }
    }

    fn pump(&mut self, send: &mut impl FnMut(&[u8]) -> bool) {
        let Some(mut p) = rpc::parts(self.sent_id, rpc::method::HTTP_REQUEST, &self.joined[..self.joined_len]) else {
            self.parts = 0;
            return;
        };
        let Some(m) = p.nth(self.part as usize) else {
            self.parts = 0;
            return;
        };
        if send(&m) {
            self.part += 1;
        }
    }

    fn end_post(&mut self, kind: Kind, ok: bool, now: u32) {
        self.last = Some((kind, ok));
        self.want = None;
        self.tries = 0;
        self.next(now);
    }

    /// One message from `api.recv`.
    pub fn take(&mut self, m: &[u8], now: u32) {
        match self.call.take(m) {
            rpc::Got::Nothing => {}
            rpc::Got::Status(s) => self.status(s, now),
            rpc::Got::Record { index, record, last, .. } => self.record(index, record, last, now),
        }
    }

    fn status(&mut self, s: u8, now: u32) {
        match self.op {
            Op::Url if s == rpc::OK => {
                // no value stored
                self.have_url = false;
                self.no_url = Note::SetUp;
                self.checked = true;
                self.note = Note::SetUp;
                self.call.after(now, AGAIN_MS);
            }
            Op::Caps if s == rpc::OK => {
                // an empty list: nothing allowed yet
                self.allowed = false;
                self.checked = true;
                self.note = self.idle_note();
                self.next(now);
            }
            Op::Idle | Op::Url | Op::Caps => self.call.after(now, AGAIN_MS),
            // the request reached the service; only its answer was over 2048 bytes
            Op::Post(kind) if s == rpc::TOO_LARGE => {
                self.allowed = true;
                self.end_post(kind, true, now);
                self.note = Note::Sent;
            }
            Op::Post(kind) => {
                let note = match s {
                    rpc::ASK => Note::Allow,
                    rpc::DENIED => Note::Denied,
                    rpc::UNAVAILABLE => Note::Offline,
                    _ => Note::Failed(0),
                };
                // waiting for the user to allow it on the phone is no try
                if s != rpc::ASK {
                    self.tries = self.tries.saturating_add(1);
                }
                if kind != Kind::Fall && self.tries >= TRIES {
                    self.end_post(kind, false, now);
                } else if kind == Kind::Fall && s == rpc::UNAVAILABLE {
                    let again = AGAIN_MS << self.tries.saturating_sub(1).min(3);
                    self.call.after(now, again.min(FALL_AGAIN_MAX_MS));
                } else {
                    self.call.after(now, AGAIN_MS);
                }
                self.note = note;
            }
            Op::Notify => {
                self.notify = None;
                self.next(now);
            }
        }
    }

    fn record(&mut self, index: u8, record: &[u8], last: bool, now: u32) {
        match self.op {
            Op::Url => {
                if index == 0 {
                    self.url_total = rpc::storage_length(record);
                } else {
                    let at = (index as usize - 1) * rpc::RECORD_MAX;
                    if let Some(dst) = self.url.get_mut(at..at + record.len()) {
                        dst.copy_from_slice(record);
                        self.url_len = self.url_len.max(at + record.len());
                    } else {
                        self.url_total = None; // too long
                    }
                }
                if last {
                    let n = self.url_len;
                    let whole = self.url_total == Some(n as u16);
                    self.have_url =
                        whole && self.url[..n].starts_with(b"https://") && core::str::from_utf8(&self.url[..n]).is_ok();
                    if self.have_url {
                        // a new address: ask for its grant
                        self.checked = false;
                        self.next(now);
                    } else {
                        self.no_url = if whole { Note::BadAddress } else { Note::TooLong };
                        self.checked = true;
                        self.note = self.no_url;
                        self.call.after(now, AGAIN_MS);
                    }
                }
            }
            Op::Caps => {
                self.allowed = record.contains(&rpc::method::HTTP_REQUEST);
                self.checked = true;
                if self.want.is_none() {
                    self.note = self.idle_note();
                }
                if last {
                    self.next(now);
                }
            }
            Op::Post(kind) => {
                if index != 0 {
                    return;
                }
                let code = rpc::HttpHead::decode(record).map_or(0, |h| h.code);
                let ok = (200..300).contains(&code);
                self.allowed = true;
                self.checked = true;
                if !last {
                    // the body does not matter
                    self.call.stop();
                }
                if ok || kind != Kind::Fall {
                    self.end_post(kind, ok, now);
                    self.note = if ok { Note::Sent } else { Note::Failed(code) };
                } else {
                    self.note = Note::Failed(code);
                    self.call.after(now, AGAIN_MS);
                }
            }
            Op::Notify | Op::Idle => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://hooks.example.com/api/webhook/fall-test";

    /// A fake phone: what the watch sent, and answers built as Companion would.
    struct Fake {
        phone: Phone,
        sent: Vec<Vec<u8>>,
        now: u32,
        full: bool,
    }

    impl Fake {
        fn new() -> Fake {
            Fake { phone: Phone::new(), sent: Vec::new(), now: 1000, full: false }
        }

        fn tick(&mut self, ms: u32) {
            self.now += ms;
            let (sent, full) = (&mut self.sent, self.full);
            self.phone.due(self.now, |m| {
                if !full {
                    sent.push(m.to_vec());
                }
                !full
            });
        }

        fn last(&self) -> &[u8] {
            self.sent.last().unwrap()
        }

        fn method(&self) -> u8 {
            self.last()[4]
        }

        fn id(&self) -> u8 {
            self.last()[3]
        }

        fn answer(&mut self, status: u8, records: &[&[u8]]) {
            let id = self.id();
            if records.is_empty() {
                self.phone.take(&[b'R', b'1', b'A', id, status, 0, 0], self.now);
            }
            for (i, r) in records.iter().enumerate() {
                let mut m = vec![b'R', b'1', b'A', id, status, i as u8, records.len() as u8];
                m.extend_from_slice(r);
                self.phone.take(&m, self.now);
            }
        }

        fn give_url(&mut self, url: &str) {
            assert_eq!(self.method(), rpc::method::STORAGE_GET);
            let len = (url.len() as u16).to_le_bytes();
            let mut records: Vec<&[u8]> = vec![&len];
            records.extend(url.as_bytes().chunks(rpc::RECORD_MAX));
            self.answer(rpc::OK, &records);
        }

        fn http(&mut self, code: u16) {
            assert_eq!(self.method(), rpc::method::HTTP_REQUEST);
            let mut head = code.to_le_bytes().to_vec();
            head.extend_from_slice(&0u16.to_le_bytes());
            self.answer(rpc::OK, &[&head]);
        }

        /// The joined http.request payload of the last request (all its parts).
        fn posted(&self) -> (String, String) {
            let id = self.id();
            let mut joined = Vec::new();
            for m in self.sent.iter().filter(|m| m[3] == id && m[4] == rpc::method::HTTP_REQUEST) {
                joined.extend_from_slice(&m[7..]);
            }
            assert_eq!(joined[0], rpc::http::POST);
            let n = joined[1] as usize;
            (String::from_utf8(joined[2..2 + n].to_vec()).unwrap(), String::from_utf8(joined[2 + n..].to_vec()).unwrap())
        }

        fn ready(&mut self) {
            self.phone.start(self.now);
            self.tick(0);
            self.give_url(URL);
            self.tick(0);
            assert_eq!(self.method(), rpc::method::CAPS);
            self.answer(rpc::OK, &[&[rpc::method::HTTP_REQUEST, rpc::method::NOTIFY]]);
            assert_eq!(self.phone.note(), Note::Ready);
        }
    }

    #[test]
    fn start_reads_the_address_and_the_grant() {
        let mut f = Fake::new();
        f.ready();
        let n = f.sent.len();
        f.tick(60_000);
        assert_eq!(f.sent.len(), n, "nothing more to ask while all is well");
    }

    #[test]
    fn no_address_says_set_up_and_looks_again() {
        let mut f = Fake::new();
        f.phone.start(f.now);
        f.tick(0);
        f.answer(rpc::OK, &[]);
        assert_eq!(f.phone.note(), Note::SetUp);
        f.tick(AGAIN_MS);
        f.give_url(URL);
        f.tick(0);
        f.answer(rpc::OK, &[]);
        assert_eq!(f.phone.note(), Note::Untested);
    }

    #[test]
    fn an_address_that_is_not_https_is_no_address() {
        let mut f = Fake::new();
        f.phone.start(f.now);
        f.tick(0);
        f.give_url("http://hooks.example.com/x");
        assert_eq!(f.phone.note(), Note::BadAddress);
    }

    #[test]
    fn an_address_too_long_says_so() {
        let mut f = Fake::new();
        f.phone.start(f.now);
        f.tick(0);
        f.give_url(&("https://hooks.example.com/".to_string() + &"a".repeat(URL_MAX)));
        assert_eq!(f.phone.note(), Note::TooLong);
        // fixed on the phone: taken on the next look
        f.tick(AGAIN_MS);
        f.give_url(URL);
        f.tick(0);
        assert_eq!(f.method(), rpc::method::CAPS);
    }

    #[test]
    fn a_test_waits_while_the_phone_asks_then_notifies() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Test, f.now);
        f.tick(0);
        // the user takes a while to allow it: far more than TRIES answers of ASK
        for _ in 0..TRIES * 3 {
            f.answer(rpc::ASK, &[]);
            assert_eq!(f.phone.note(), Note::Allow);
            f.tick(AGAIN_MS);
            assert_eq!(f.method(), rpc::method::HTTP_REQUEST);
        }
        f.http(200);
        assert_eq!(f.phone.last, Some((Kind::Test, true)));
        // then the test's notification, so its grant is asked now and not at the first fall
        f.tick(0);
        assert_eq!(f.method(), rpc::method::NOTIFY);
        assert!(f.last().windows(19).any(|w| w == b"Test from the watch"));
        f.answer(rpc::OK, &[]);
        let n = f.sent.len();
        f.tick(LONGEST_MS);
        assert_eq!(f.sent.len(), n);
    }

    #[test]
    fn a_fall_whose_answer_is_too_large_was_sent() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        f.answer(rpc::TOO_LARGE, &[]);
        assert_eq!(f.phone.last, Some((Kind::Fall, true)));
        assert!(!f.phone.alerting());
        f.tick(0);
        assert_eq!(f.method(), rpc::method::NOTIFY);
        f.answer(rpc::OK, &[]);
        let posts = f.sent.iter().filter(|m| m[4] == rpc::method::HTTP_REQUEST).count();
        f.tick(10 * AGAIN_MS);
        assert_eq!(f.sent.iter().filter(|m| m[4] == rpc::method::HTTP_REQUEST).count(), posts, "posted once");
    }

    #[test]
    fn a_fall_with_no_confirmation_backs_off() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        let mut gaps = Vec::new();
        let mut at = f.now;
        for _ in 0..6 {
            f.answer(rpc::UNAVAILABLE, &[]);
            let n = f.sent.len();
            let mut waited = 0;
            while f.sent.len() == n {
                f.tick(1_000);
                waited += 1_000;
            }
            gaps.push(waited);
            at = f.now;
        }
        let _ = at;
        assert_eq!(gaps, [10_000, 20_000, 40_000, 60_000, 60_000, 60_000]);
        assert!(f.phone.alerting(), "a fall never gives up");
    }

    #[test]
    fn a_fall_posts_then_notifies() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        assert_eq!(f.posted(), (URL.to_string(), r#"{"event":"fall"}"#.to_string()));
        assert_eq!(f.phone.note(), Note::Sending);
        f.http(200);
        assert_eq!(f.phone.note(), Note::Sent);
        assert_eq!(f.phone.last, Some((Kind::Fall, true)));
        f.tick(0);
        assert_eq!(f.method(), rpc::method::NOTIFY);
        assert!(!f.phone.alerting());
    }

    #[test]
    fn a_fall_keeps_trying_while_the_phone_is_silent() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        for _ in 0..20 {
            let n = f.sent.len();
            f.tick(LONGEST_MS);
            assert!(f.sent.len() > n, "sent again");
            assert_eq!(f.phone.note(), Note::NoLink);
        }
        f.http(204);
        assert_eq!(f.phone.note(), Note::Sent);
    }

    #[test]
    fn a_fall_keeps_trying_after_an_error_code() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        f.http(500);
        assert_eq!(f.phone.note(), Note::Failed(500));
        assert!(f.phone.alerting());
        f.tick(AGAIN_MS);
        f.http(200);
        assert_eq!(f.phone.note(), Note::Sent);
    }

    #[test]
    fn allow_on_the_phone_then_it_goes() {
        let mut f = Fake::new();
        f.phone.start(f.now);
        f.tick(0);
        f.give_url(URL);
        f.tick(0);
        f.answer(rpc::OK, &[]);
        assert_eq!(f.phone.note(), Note::Untested);
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        f.answer(rpc::ASK, &[]);
        assert_eq!(f.phone.note(), Note::Allow);
        f.tick(AGAIN_MS);
        f.answer(rpc::DENIED, &[]);
        assert_eq!(f.phone.note(), Note::Denied);
        f.tick(AGAIN_MS);
        f.http(200);
        assert_eq!(f.phone.note(), Note::Sent);
    }

    #[test]
    fn a_fall_without_an_address_waits_for_one() {
        let mut f = Fake::new();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        f.answer(rpc::OK, &[]);
        assert_eq!(f.phone.note(), Note::SetUp);
        f.tick(AGAIN_MS);
        f.give_url(URL);
        f.tick(0);
        assert_eq!(f.method(), rpc::method::HTTP_REQUEST);
    }

    #[test]
    fn ok_after_the_alert_tells_the_service() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        f.http(200);
        f.tick(0);
        assert_eq!(f.method(), rpc::method::NOTIFY);
        f.answer(rpc::OK, &[]);
        f.phone.post(Kind::Ok, f.now);
        f.tick(0);
        assert_eq!(f.posted().1, r#"{"event":"ok"}"#);
        f.http(200);
        assert_eq!(f.phone.last, Some((Kind::Ok, true)));
    }

    #[test]
    fn ok_while_the_fall_is_still_out_replaces_it() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Fall, f.now);
        f.tick(0);
        let fall_id = f.id();
        f.phone.post(Kind::Ok, f.now);
        f.tick(0);
        assert_eq!(f.posted().1, r#"{"event":"ok"}"#);
        // the fall's late answer is not the ok's
        f.phone.take(&[b'R', b'1', b'A', fall_id, rpc::OK, 0, 1, 200, 0, 0, 0], f.now);
        assert_eq!(f.phone.note(), Note::Sending);
        assert!(!f.phone.alerting());
        f.http(200);
        assert_eq!(f.phone.last, Some((Kind::Ok, true)));
        f.tick(LONGEST_MS);
        assert_ne!(f.method(), rpc::method::NOTIFY, "no fall notification after the all-clear");
    }

    #[test]
    fn cancel_before_sending_sends_nothing() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Test, f.now);
        f.phone.cancel(f.now);
        let n = f.sent.len();
        f.tick(0);
        f.tick(LONGEST_MS);
        assert_eq!(f.sent.len(), n);
        assert_eq!(f.phone.note(), Note::Ready);
    }

    #[test]
    fn a_test_gives_up() {
        let mut f = Fake::new();
        f.ready();
        f.phone.post(Kind::Test, f.now);
        f.tick(0);
        assert_eq!(f.posted().1, r#"{"event":"test"}"#);
        for _ in 0..TRIES {
            f.tick(LONGEST_MS);
        }
        assert_eq!(f.phone.last, Some((Kind::Test, false)));
        let n = f.sent.len();
        f.tick(LONGEST_MS);
        assert_eq!(f.sent.len(), n);
    }

    #[test]
    fn a_long_address_goes_in_parts_when_the_outbox_has_room() {
        let mut f = Fake::new();
        let long = "https://hooks.example.com/".to_string() + &"a".repeat(URL_MAX - 26);
        f.phone.start(f.now);
        f.tick(0);
        f.give_url(&long);
        f.tick(0);
        f.answer(rpc::OK, &[&[rpc::method::HTTP_REQUEST]]);
        f.phone.post(Kind::Fall, f.now);
        f.full = true;
        f.tick(0);
        f.full = false;
        // 2 + 255 + 16 bytes: three parts
        for _ in 0..3 {
            f.tick(PART_MS);
        }
        assert_eq!(f.posted(), (long, r#"{"event":"fall"}"#.to_string()));
    }
}
