//! The phone and PC side, through FMC Companion (`crates/companion-rpc`).
//!
//! - The server address is in the app's storage on the phone, key [`URL_KEY`]: an `https://` address. The pointer
//!   speed is [`GAIN_KEY`]: `1`, `2` or `3`. Both are set on the app's settings page in FMC Companion; nothing is
//!   typed on the watch. A token the PC server needs is a header the user sets on the app's page: it stays on the
//!   phone and the watch never sees it.
//! - Every command is one `POST <address>/a` with a tiny JSON body: `{"dx":12,"dy":-3}` moves the PC's pointer,
//!   `{"dx":..,"c":"l"}` also clicks (`l` left, `r` right, `m` middle, `d` double left), `{"s":3}` scrolls the
//!   wheel (positive up), `{"down":"l"}` / `{"up":"l"}` hold and release the left button for a drag. `{}` does
//!   nothing: a connectivity probe.
//! - One request is in flight at a time: the phone handles one at a time and the link is slow. Input that
//!   arrives meanwhile waits in a small queue and is coalesced: moves add up, a click, scroll or drag joins the
//!   move before it in the same body. While the PC is not known to be ready, input is dropped (never sent late)
//!   and a probe is asked for at once.

use companion_rpc as rpc;

/// The app's storage key on the phone with the server address.
pub const URL_KEY: &str = "url";
/// The app's storage key on the phone with the pointer speed (`1`, `2` or `3`).
pub const GAIN_KEY: &str = "gain";
/// The longest URL the phone takes in `http.request`.
pub const URL_MAX: usize = 255;
/// The path of the command endpoint, after the address.
pub const PATH: &str = "/a";
/// A probe: the PC server does nothing with this body.
pub const PROBE: &[u8] = b"{}";
/// Space between two parts of a request: the outbox holds 4 messages.
pub const PART_MS: u32 = 50;
/// Ask again this often after an answer that needs the user (no address, allow, denied, offline, an error code).
pub const AGAIN_MS: u32 = 10_000;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 30_000;
pub const GAIN_DEFAULT: u8 = 2;
pub const GAIN_MIN: u8 = 1;
pub const GAIN_MAX: u8 = 3;
/// Items waiting for the one request in flight.
pub const QMAX: usize = 12;
/// The longest JSON body of one item.
pub const BODY_MAX: usize = 48;

/// What the phone and the PC are up to, for the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Reading the settings from the phone, or probing the server for the first time.
    Reading,
    /// No address stored on the phone.
    SetUp,
    /// The stored address is not an `https://` address (or too long).
    BadUrl,
    /// The phone asks the user to allow requests to the host (FMC Companion, the app's page).
    Allow,
    /// The user said no there, or turned the host off.
    Denied,
    /// No answer: the phone is silent, has no network, or the PC server is down.
    Offline,
    /// The PC server answered 401 or 403: the token on the phone does not match it.
    Token,
    /// The PC server answered with another non-2xx code.
    Failed(u16),
    /// The last request went through: input is sent.
    Ready,
}

/// The action of one item, after its move.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// `l` left, `r` right, `m` middle, `d` double left.
    Click(u8),
    /// Wheel steps: positive up, negative down.
    Scroll(i16),
    /// Hold a button (`l`): a drag started.
    Down(u8),
    /// Release a button (`l`): the drag ended.
    Up(u8),
}

/// One command: a relative move, an action, or a move followed by an action.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Item {
    pub dx: i16,
    pub dy: i16,
    pub act: Option<Act>,
}

impl Item {
    pub const fn mv(dx: i16, dy: i16) -> Item {
        Item { dx, dy, act: None }
    }

    pub const fn act(act: Act) -> Item {
        Item { dx: 0, dy: 0, act: Some(act) }
    }

    pub fn is_empty(&self) -> bool {
        self.dx == 0 && self.dy == 0 && self.act.is_none()
    }
}

fn put_key(out: &mut [u8; BODY_MAX], at: &mut usize, first: &mut bool, key: &str) {
    if !*first {
        out[*at] = b',';
        *at += 1;
    }
    *first = false;
    out[*at] = b'"';
    *at += 1;
    out[*at..*at + key.len()].copy_from_slice(key.as_bytes());
    *at += key.len();
    out[*at] = b'"';
    out[*at + 1] = b':';
    *at += 2;
}

fn put_int(out: &mut [u8; BODY_MAX], at: &mut usize, v: i32) {
    let mut v = v;
    if v < 0 {
        out[*at] = b'-';
        *at += 1;
        v = -v;
    }
    let mut digits = [0u8; 10];
    let mut n = 0;
    loop {
        digits[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out[*at] = digits[i];
        *at += 1;
    }
}

fn put_str(out: &mut [u8; BODY_MAX], at: &mut usize, s: &str) {
    out[*at] = b'"';
    *at += 1;
    out[*at..*at + s.len()].copy_from_slice(s.as_bytes());
    *at += s.len();
    out[*at] = b'"';
    *at += 1;
}

/// The button name the PC server knows: only the left button is held today.
fn button(c: u8) -> &'static str {
    match c {
        b'r' => "r",
        b'm' => "m",
        _ => "l",
    }
}

/// The JSON body of one item, into `out`: `{"dx":12,"dy":-3}`, `{"dx":4,"dy":0,"c":"l"}`, `{"s":3}`,
/// `{"down":"l"}`, `{"up":"l"}`, or `{}` for nothing.
pub fn body<'a>(item: &Item, out: &'a mut [u8; BODY_MAX]) -> &'a str {
    let mut at = 0usize;
    let mut first = true;
    out[at] = b'{';
    at += 1;
    if item.dx != 0 {
        put_key(out, &mut at, &mut first, "dx");
        put_int(out, &mut at, i32::from(item.dx));
    }
    if item.dy != 0 {
        put_key(out, &mut at, &mut first, "dy");
        put_int(out, &mut at, i32::from(item.dy));
    }
    match item.act {
        Some(Act::Click(c)) => {
            put_key(out, &mut at, &mut first, "c");
            out[at] = b'"';
            out[at + 1] = c;
            out[at + 2] = b'"';
            at += 3;
        }
        Some(Act::Scroll(n)) => {
            put_key(out, &mut at, &mut first, "s");
            put_int(out, &mut at, i32::from(n));
        }
        Some(Act::Down(c)) => {
            put_key(out, &mut at, &mut first, "down");
            put_str(out, &mut at, button(c));
        }
        Some(Act::Up(c)) => {
            put_key(out, &mut at, &mut first, "up");
            put_str(out, &mut at, button(c));
        }
        None => {}
    }
    out[at] = b'}';
    at += 1;
    // Only ASCII bytes were written.
    core::str::from_utf8(&out[..at]).unwrap_or("{}")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Idle,
    ReadUrl,
    ReadGain,
    Probe,
    Send,
}

/// The phone and PC side as a state machine: [`Phone::due`] says what to send, [`Phone::take`] reads each message.
/// Pure: times are `api.now()` ms.
pub struct Phone {
    call: rpc::Call,
    ids: u8,
    op: Op,
    status: Status,
    url: [u8; URL_MAX],
    url_len: usize,
    /// The address stored is `https://…`, short enough, and [`Phone::url`] holds it without trailing slashes.
    url_ok: bool,
    /// An address was stored, but not one this app can use.
    url_bad: bool,
    gain: u8,
    read_len: usize,
    read_total: Option<u16>,
    read_bad: bool,
    http_code: u16,
    joined: [u8; rpc::JOINED_MAX],
    joined_len: usize,
    part: u8,
    parts: u8,
    sent_id: u8,
    cur: Option<Item>,
    queue: [Item; QMAX],
    qlen: usize,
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
            status: Status::Reading,
            url: [0; URL_MAX],
            url_len: 0,
            url_ok: false,
            url_bad: false,
            gain: GAIN_DEFAULT,
            read_len: 0,
            read_total: None,
            read_bad: false,
            http_code: 0,
            joined: [0; rpc::JOINED_MAX],
            joined_len: 0,
            part: 0,
            parts: 0,
            sent_id: 0,
            cur: None,
            queue: [Item { dx: 0, dy: 0, act: None }; QMAX],
            qlen: 0,
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn gain(&self) -> u8 {
        self.gain
    }

    /// Commands waiting for the phone (tests).
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.qlen
    }

    /// Start, `RESUME` or a settings change on the phone: read the address and the speed again, forget what was
    /// waiting.
    pub fn reload(&mut self, now: u32) {
        self.queue_clear();
        self.cur = None;
        self.part = 0;
        self.parts = 0;
        self.op = Op::ReadUrl;
        self.status = Status::Reading;
        self.url_len = 0;
        self.url_ok = false;
        self.url_bad = false;
        self.read_len = 0;
        self.read_total = None;
        self.read_bad = false;
        self.call.now(now);
    }

    /// A command from the gesture side. Sent when the PC is ready; otherwise dropped and a probe asked for now.
    pub fn push(&mut self, item: Item, now: u32) {
        if item.is_empty() {
            return;
        }
        if self.status == Status::Ready {
            self.enqueue(item);
            if self.op == Op::Idle && self.qlen > 0 {
                self.op = Op::Send;
                self.call.now(now);
            }
        } else {
            self.wake(now);
        }
    }

    /// Ask now instead of waiting for the retry timer, when a request is waiting for the user or the network.
    fn wake(&mut self, now: u32) {
        if matches!(self.op, Op::Probe | Op::ReadUrl) && !self.call.open() && self.call.wait(now) > 0 {
            self.call.now(now);
        }
    }

    fn queue_clear(&mut self) {
        self.qlen = 0;
    }

    fn pop_front(&mut self) -> Item {
        let first = self.queue[0];
        for i in 1..self.qlen {
            self.queue[i - 1] = self.queue[i];
        }
        self.qlen -= 1;
        first
    }

    /// Coalesce `item` into the queue: moves add up with the move before them, an action joins the move before it,
    /// scrolls add up with a scroll before them.
    fn enqueue(&mut self, item: Item) {
        if item.is_empty() {
            return;
        }
        let last = self.qlen.checked_sub(1).map(|i| self.queue[i]);
        match (item.act, last) {
            // a further move: add up with the last item when it has no action yet
            (None, Some(mut l)) if l.act.is_none() => {
                l.dx = l.dx.saturating_add(item.dx);
                l.dy = l.dy.saturating_add(item.dy);
                self.queue[self.qlen - 1] = l;
                return;
            }
            // scroll: add up with a scroll before it, or join a move without an action
            (Some(Act::Scroll(n)), Some(mut l)) => match l.act {
                Some(Act::Scroll(m)) => {
                    l.act = Some(Act::Scroll(m.saturating_add(n)));
                    self.queue[self.qlen - 1] = l;
                    return;
                }
                None => {
                    l.act = Some(Act::Scroll(n));
                    self.queue[self.qlen - 1] = l;
                    return;
                }
                _ => {}
            },
            // a click, drag step or other action: join the move before it
            (Some(act), Some(mut l)) if l.act.is_none() => {
                l.act = Some(act);
                self.queue[self.qlen - 1] = l;
                return;
            }
            _ => {}
        }
        if self.qlen < QMAX {
            self.queue[self.qlen] = item;
            self.qlen += 1;
        }
    }

    /// Ms until there is something to send or pump.
    pub fn wait(&self, now: u32) -> u32 {
        if self.part < self.parts { PART_MS } else { self.call.wait(now) }
    }

    /// The full URL (`address` + [`PATH`]) into `out`.
    fn full_url<'a>(&self, out: &'a mut [u8; URL_MAX + 4]) -> Option<&'a str> {
        let n = self.url_len + PATH.len();
        if !self.url_ok || self.url_len == 0 || n > URL_MAX {
            return None;
        }
        out[..self.url_len].copy_from_slice(&self.url[..self.url_len]);
        out[self.url_len..n].copy_from_slice(PATH.as_bytes());
        core::str::from_utf8(&out[..n]).ok()
    }

    /// Messages to send now, through `send` (false: the outbox is full, that part goes again in [`PART_MS`]).
    pub fn due(&mut self, now: u32, mut send: impl FnMut(&[u8]) -> bool) {
        if self.part < self.parts {
            self.pump(&mut send);
            return;
        }
        let was_open = self.call.open();
        let Some(id) = self.call.due(now, &mut self.ids) else {
            return;
        };
        if was_open {
            // No answer to the previous request: count it as lost (never send a click or a move twice), report
            // offline, and probe instead of the command that timed out.
            if self.op == Op::Send {
                self.cur = None;
                self.queue_clear();
                self.op = Op::Probe;
            }
            if self.op != Op::Idle {
                self.status = Status::Offline;
            }
        }
        match self.op {
            Op::Idle => self.call.stop(),
            Op::ReadUrl => {
                self.read_len = 0;
                self.read_total = None;
                self.read_bad = false;
                if let Some(m) = rpc::storage_get(id, URL_KEY) {
                    send(&m);
                }
            }
            Op::ReadGain => {
                if let Some(m) = rpc::storage_get(id, GAIN_KEY) {
                    send(&m);
                }
            }
            Op::Probe | Op::Send => {
                let item = if self.op == Op::Send {
                    if self.cur.is_none() {
                        if self.qlen == 0 {
                            self.op = Op::Idle;
                            self.call.stop();
                            return;
                        }
                        self.cur = Some(self.pop_front());
                    }
                    self.cur
                } else {
                    None
                };
                let mut body_buf = [0u8; BODY_MAX];
                let body = match item {
                    Some(it) => body(&it, &mut body_buf).as_bytes(),
                    None => PROBE,
                };
                let mut full = [0u8; URL_MAX + 4];
                let Some(url) = self.full_url(&mut full) else {
                    self.url_failed(now);
                    return;
                };
                let mut out = [0u8; rpc::JOINED_MAX];
                let Some(p) = rpc::http_request(id, rpc::http::POST, url, body, &mut out) else {
                    // an address the phone would refuse
                    self.url_failed(now);
                    return;
                };
                self.parts = p.total();
                self.joined_len = 2 + url.len() + body.len();
                self.joined[..self.joined_len].copy_from_slice(&out[..self.joined_len]);
                self.part = 0;
                self.sent_id = id;
                self.pump(&mut send);
            }
        }
    }

    /// The address turned out unusable while building a request: read the settings again later.
    fn url_failed(&mut self, now: u32) {
        self.cur = None;
        self.queue_clear();
        self.url_ok = false;
        self.url_bad = true;
        self.status = Status::BadUrl;
        self.op = Op::ReadUrl;
        self.parts = 0;
        self.part = 0;
        self.call.after(now, AGAIN_MS);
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

    /// One message from `api.recv`.
    pub fn take(&mut self, m: &[u8], now: u32) {
        if m == b"R1C" {
            self.reload(now);
            return;
        }
        match self.call.take(m) {
            rpc::Got::Nothing => {}
            rpc::Got::Status(s) => self.status_reply(s, now),
            rpc::Got::Record { index, record, last, .. } => self.record(index, record, last, now),
        }
    }

    fn status_reply(&mut self, s: u8, now: u32) {
        match self.op {
            Op::ReadUrl => {
                if s == rpc::OK {
                    // no value stored
                    self.url_len = 0;
                    self.url_ok = false;
                    self.url_bad = false;
                    self.read_len = 0;
                    self.read_total = Some(0);
                    self.url_read(now);
                } else {
                    self.status = Status::Offline;
                    self.call.after(now, AGAIN_MS);
                }
            }
            Op::ReadGain => self.gain_read(now),
            Op::Probe | Op::Send => self.http_status(s, now),
            Op::Idle => {}
        }
    }

    fn record(&mut self, index: u8, record: &[u8], last: bool, now: u32) {
        match self.op {
            Op::ReadUrl => {
                if index == 0 {
                    self.read_total = rpc::storage_length(record);
                } else {
                    let at = (index as usize - 1) * rpc::RECORD_MAX;
                    if at + record.len() <= URL_MAX {
                        self.url[at..at + record.len()].copy_from_slice(record);
                        self.read_len = self.read_len.max(at + record.len());
                    } else {
                        self.read_bad = true;
                    }
                }
                if last {
                    self.url_read(now);
                }
            }
            Op::ReadGain => {
                if index == 1
                    && let Some(&b) = record.first()
                    && record.len() == 1
                    && (b'1'..=b'3').contains(&b)
                {
                    self.gain = b - b'0';
                }
                if last {
                    self.gain_read(now);
                }
            }
            Op::Probe | Op::Send => {
                if index == 0
                    && let Some(head) = rpc::HttpHead::decode(record)
                {
                    self.http_code = head.code;
                }
                if last {
                    self.http_answered(now);
                }
            }
            Op::Idle => {}
        }
    }

    /// The address value is complete: check it, then read the speed.
    fn url_read(&mut self, now: u32) {
        let n = self.read_len;
        let whole = self.read_total == Some(n as u16) && n > 0 && !self.read_bad;
        let has_value = self.read_total.is_some_and(|t| t > 0) || n > 0 || self.read_bad;
        let mut len = n;
        while len > 0 && self.url[len - 1] == b'/' {
            len -= 1;
        }
        let ok = whole
            && len > "https://".len()
            && self.url[..len].starts_with(b"https://")
            && core::str::from_utf8(&self.url[..len]).is_ok()
            && len + PATH.len() <= URL_MAX;
        self.url_len = if ok { len } else { 0 };
        self.url_ok = ok;
        self.url_bad = has_value && !ok;
        self.op = Op::ReadGain;
        self.call.now(now);
    }

    fn gain_read(&mut self, now: u32) {
        if self.url_ok {
            self.status = Status::Reading;
            self.op = Op::Probe;
            self.call.now(now);
        } else {
            self.status = if self.url_bad { Status::BadUrl } else { Status::SetUp };
            self.op = Op::ReadUrl;
            self.call.after(now, AGAIN_MS);
        }
    }

    /// `ASK`, `DENIED` and `UNAVAILABLE` to a probe or a command: the phone's own status, no HTTP reply.
    fn http_status(&mut self, s: u8, now: u32) {
        self.cur = None;
        self.queue_clear();
        match s {
            rpc::ASK => {
                self.status = Status::Allow;
                self.op = Op::Probe;
            }
            rpc::DENIED => {
                self.status = Status::Denied;
                self.op = Op::Probe;
            }
            rpc::BAD_REQUEST => {
                self.url_ok = false;
                self.url_bad = true;
                self.status = Status::BadUrl;
                self.op = Op::ReadUrl;
                self.read_len = 0;
                self.read_total = None;
                self.read_bad = false;
            }
            rpc::TOO_LARGE => {
                self.status = Status::Failed(0);
                self.op = Op::Probe;
            }
            _ => {
                self.status = Status::Offline;
                self.op = Op::Probe;
            }
        }
        self.call.after(now, AGAIN_MS);
    }

    /// The HTTP reply of a probe or a command: record 0 is `code:u16 ‖ length:u16`.
    fn http_answered(&mut self, now: u32) {
        let code = self.http_code;
        self.cur = None;
        let st = if (200..300).contains(&code) {
            Status::Ready
        } else if code == 401 || code == 403 {
            Status::Token
        } else if code == 0 {
            Status::Offline
        } else {
            Status::Failed(code)
        };
        self.status = st;
        if st == Status::Ready {
            if self.qlen > 0 {
                self.op = Op::Send;
                self.call.now(now);
            } else {
                self.op = Op::Idle;
                self.call.stop();
            }
        } else {
            self.queue_clear();
            self.op = Op::Probe;
            self.call.after(now, AGAIN_MS);
        }
    }

    /// Best effort with no reply expected, when the app pauses or exits with a button held: one request for
    /// `item` sent directly, then the state is forgotten. True if it was handed to `send`.
    pub fn farewell(&mut self, item: Item, mut send: impl FnMut(&[u8]) -> bool) -> bool {
        self.queue_clear();
        self.cur = None;
        self.parts = 0;
        self.part = 0;
        self.call.stop();
        self.op = Op::Idle;
        if item.is_empty() {
            return false;
        }
        let mut body_buf = [0u8; BODY_MAX];
        let body = body(&item, &mut body_buf);
        let mut full = [0u8; URL_MAX + 4];
        let Some(url) = self.full_url(&mut full) else {
            return false;
        };
        self.ids = self.ids.wrapping_add(1);
        let id = self.ids;
        let mut out = [0u8; rpc::JOINED_MAX];
        let Some(p) = rpc::http_request(id, rpc::http::POST, url, body.as_bytes(), &mut out) else {
            return false;
        };
        let mut sent = false;
        for m in p {
            if send(&m) {
                sent = true;
            } else {
                break;
            }
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://pc.example.com";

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

        fn id(&self) -> u8 {
            self.last()[3]
        }

        fn method(&self) -> u8 {
            self.last()[4]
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

        fn give(&mut self, value: &[u8]) {
            assert_eq!(self.method(), rpc::method::STORAGE_GET);
            let len = (value.len() as u16).to_le_bytes();
            let mut records: Vec<&[u8]> = vec![&len];
            records.extend(value.chunks(rpc::RECORD_MAX));
            self.answer(rpc::OK, &records);
        }

        fn http(&mut self, code: u16) {
            let mut head = code.to_le_bytes().to_vec();
            head.extend_from_slice(&0u16.to_le_bytes());
            self.answer(rpc::OK, &[&head]);
        }

        /// The last request's key (storage.get) as text.
        fn key(&self) -> String {
            String::from_utf8(self.last()[5..].to_vec()).unwrap()
        }

        /// The joined payload of the last multi-part request (all its parts sent so far).
        fn joined(&self) -> Vec<u8> {
            let id = self.last()[3];
            let mut joined = Vec::new();
            for m in self.sent.iter().filter(|m| m[3] == id && m[4] == rpc::method::HTTP_REQUEST) {
                joined.extend_from_slice(&m[7..]);
            }
            joined
        }

        /// Further loop turns while the parts of the open request are still going out.
        fn rest(&mut self) {
            let mut guard = 0;
            while self.phone.wait(self.now) == PART_MS && guard < 10 {
                self.tick(0);
                guard += 1;
            }
        }

        /// The last request's method, URL and body.
        fn call(&self) -> (u8, String, String) {
            let j = self.joined();
            let ulen = j[1] as usize;
            let url = String::from_utf8(j[2..2 + ulen].to_vec()).unwrap();
            let body = String::from_utf8(j[2 + ulen..].to_vec()).unwrap();
            (j[0], url, body)
        }
    }

    /// Start the app against a phone with `value` stored under "url": through the settings reads to the probe.
    fn boot(f: &mut Fake, value: Option<&[u8]>) -> Status {
        f.phone.reload(f.now);
        f.tick(0);
        assert_eq!(f.method(), rpc::method::STORAGE_GET);
        assert_eq!(f.key(), "url");
        match value {
            Some(v) => f.give(v),
            None => f.answer(rpc::OK, &[]),
        }
        f.tick(0);
        assert_eq!(f.method(), rpc::method::STORAGE_GET);
        assert_eq!(f.key(), "gain");
        f.give(b"2");
        f.tick(0);
        if f.phone.status() == Status::Reading {
            assert_eq!(f.method(), rpc::method::HTTP_REQUEST);
            f.rest();
            f.http(200);
        }
        f.phone.status()
    }

    #[test]
    fn bodies_are_compact_json() {
        let mut b = [0u8; BODY_MAX];
        assert_eq!(body(&Item::mv(12, -3), &mut b), r#"{"dx":12,"dy":-3}"#);
        assert_eq!(body(&Item::mv(-5, 0), &mut b), r#"{"dx":-5}"#);
        assert_eq!(body(&Item::act(Act::Click(b'l')), &mut b), r#"{"c":"l"}"#);
        assert_eq!(body(&Item::act(Act::Scroll(-3)), &mut b), r#"{"s":-3}"#);
        assert_eq!(body(&Item::act(Act::Down(b'l')), &mut b), r#"{"down":"l"}"#);
        assert_eq!(body(&Item::act(Act::Up(b'l')), &mut b), r#"{"up":"l"}"#);
        assert_eq!(body(&Item { dx: 4, dy: 0, act: Some(Act::Click(b'r')) }, &mut b), r#"{"dx":4,"c":"r"}"#);
        assert_eq!(body(&Item::default(), &mut b), "{}");
        assert_eq!(body(&Item::mv(i16::MIN, i16::MAX), &mut b), r#"{"dx":-32768,"dy":32767}"#);
    }

    #[test]
    fn boot_reads_settings_and_probes() {
        let mut f = Fake::new();
        assert_eq!(f.phone.status(), Status::Reading);
        f.phone.reload(f.now);
        f.tick(0);
        assert_eq!(f.key(), "url");
        f.give(URL.as_bytes());
        f.tick(0);
        assert_eq!(f.key(), "gain");
        assert_eq!(f.phone.gain(), 2);
        f.give(b"2");
        f.tick(0);
        assert_eq!(f.method(), rpc::method::HTTP_REQUEST);
        let (m, url, body) = f.call();
        assert_eq!((m, url.as_str(), body.as_str()), (rpc::http::POST, "https://pc.example.com/a", "{}"));
        assert_eq!(f.last()[5], 0, "index");
        assert_eq!(f.last()[6], 1, "total: one part");
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
        assert_eq!(f.phone.wait(f.now), u32::MAX);
    }

    #[test]
    fn trailing_slashes_are_trimmed_and_path_kept() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(b"https://pc.example.com/mouse///")), Status::Ready);
        assert_eq!(f.call().1, "https://pc.example.com/mouse/a");
    }

    #[test]
    fn no_address_is_set_up_and_polls() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, None), Status::SetUp);
        let sent = f.sent.len();
        f.tick(AGAIN_MS - 1);
        assert_eq!(f.sent.len(), sent);
        f.tick(1);
        assert_eq!(f.method(), rpc::method::STORAGE_GET);
        assert_eq!(f.key(), "url");
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"1");
        f.tick(0);
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
        assert_eq!(f.phone.gain(), 1);
    }

    #[test]
    fn non_https_address_is_bad() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(b"http://192.168.1.10:8765")), Status::BadUrl);
        let mut g = Fake::new();
        assert_eq!(boot(&mut g, Some(b"ftp://pc.example.com")), Status::BadUrl);
        let mut h = Fake::new();
        assert_eq!(boot(&mut h, Some(b"https://")), Status::BadUrl);
    }

    #[test]
    fn too_long_address_is_bad() {
        let mut f = Fake::new();
        let mut long = b"https://pc.example.com/".to_vec();
        long.resize(300, b'a');
        assert_eq!(boot(&mut f, Some(&long)), Status::BadUrl);
    }

    #[test]
    fn address_at_the_limit_fits() {
        let mut f = Fake::new();
        let mut base = b"https://pc.example.com/".to_vec();
        base.resize(URL_MAX - PATH.len(), b'a');
        assert_eq!(boot(&mut f, Some(&base)), Status::Ready);
        assert_eq!(f.call().1.len(), URL_MAX);
    }

    #[test]
    fn unknown_gain_keeps_the_default() {
        for stored in [&b"x"[..], b"", b"12", b"9"] {
            let mut f = Fake::new();
            f.phone.reload(f.now);
            f.tick(0);
            f.give(URL.as_bytes());
            f.tick(0);
            f.give(stored);
            assert_eq!(f.phone.gain(), GAIN_DEFAULT, "{stored:?}");
        }
    }

    #[test]
    fn ask_waits_for_the_user_then_goes_ready() {
        let mut f = Fake::new();
        f.phone.reload(f.now);
        f.tick(0);
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"2");
        f.tick(0);
        let first = f.id();
        f.answer(rpc::ASK, &[]);
        assert_eq!(f.phone.status(), Status::Allow);
        let sent = f.sent.len();
        f.tick(AGAIN_MS - 1);
        assert_eq!(f.sent.len(), sent, "waits for the retry timer");
        f.tick(1);
        assert_eq!(f.method(), rpc::method::HTTP_REQUEST);
        assert_ne!(f.id(), first);
        assert_eq!(f.call().2, "{}");
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
    }

    #[test]
    fn denied_and_offline_are_told_apart() {
        let mut f = Fake::new();
        boot(&mut f, None);
        f.phone.reload(f.now);
        f.tick(0);
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"2");
        f.tick(0);
        f.answer(rpc::DENIED, &[]);
        assert_eq!(f.phone.status(), Status::Denied);
        let mut g = Fake::new();
        g.phone.reload(g.now);
        g.tick(0);
        g.give(URL.as_bytes());
        g.tick(0);
        g.give(b"2");
        g.tick(0);
        g.answer(rpc::UNAVAILABLE, &[]);
        assert_eq!(g.phone.status(), Status::Offline);
    }

    #[test]
    fn token_and_server_errors_are_distinct() {
        for (code, want) in [(401, Status::Token), (403, Status::Token), (500, Status::Failed(500)), (404, Status::Failed(404))] {
            let mut f = Fake::new();
            f.phone.reload(f.now);
            f.tick(0);
            f.give(URL.as_bytes());
            f.tick(0);
            f.give(b"2");
            f.tick(0);
            f.http(code);
            assert_eq!(f.phone.status(), want, "{code}");
        }
    }

    #[test]
    fn unanswerable_phone_times_out_and_probes() {
        let mut f = Fake::new();
        f.phone.reload(f.now);
        f.tick(0);
        let first = f.id();
        // no answer for 3 s: the same read is asked again with a new id
        f.tick(rpc::RETRY_MS);
        assert_eq!(f.method(), rpc::method::STORAGE_GET);
        assert_ne!(f.id(), first);
        assert_eq!(f.phone.status(), Status::Offline);
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"2");
        f.tick(0);
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
    }

    #[test]
    fn moves_while_ready_are_one_request_each() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        let before = f.sent.len();
        f.phone.push(Item::mv(10, -3), f.now);
        f.tick(0);
        assert_eq!(f.sent.len(), before + 1);
        assert_eq!(f.call().2, r#"{"dx":10,"dy":-3}"#, "the gesture side scales by gain");
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
        assert_eq!(f.phone.queued(), 0);
    }

    #[test]
    fn input_while_in_flight_coalesces_into_the_next_request() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        f.phone.push(Item::mv(6, 0), f.now);
        f.tick(0);
        assert_eq!(f.call().2, r#"{"dx":6}"#);
        let in_flight = f.sent.len();
        f.phone.push(Item::mv(4, 2), f.now);
        f.phone.push(Item::mv(-1, 1), f.now);
        f.phone.push(Item::act(Act::Click(b'l')), f.now);
        f.phone.push(Item::mv(9, 9), f.now);
        f.phone.push(Item::act(Act::Scroll(3)), f.now);
        f.phone.push(Item::act(Act::Scroll(3)), f.now);
        f.tick(0);
        assert_eq!(f.sent.len(), in_flight, "one request in flight");
        f.http(200);
        f.tick(0);
        assert_eq!(f.call().2, r#"{"dx":3,"dy":3,"c":"l"}"#);
        f.http(200);
        f.tick(0);
        assert_eq!(f.call().2, r#"{"dx":9,"dy":9,"s":6}"#);
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
        assert_eq!(f.phone.queued(), 0);
        assert_eq!(f.phone.wait(f.now), u32::MAX);
    }

    #[test]
    fn a_timed_out_command_is_never_sent_twice() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        f.phone.push(Item::act(Act::Click(b'l')), f.now);
        f.tick(0);
        assert_eq!(f.call().2, r#"{"c":"l"}"#);
        let lost = f.id();
        f.phone.push(Item::mv(5, 5), f.now);
        // no answer: the retry at 3 s is a probe, not the click again
        f.tick(rpc::RETRY_MS);
        assert_eq!(f.phone.status(), Status::Offline);
        assert_eq!(f.id(), lost.wrapping_add(1));
        assert_eq!(f.call().2, "{}");
        assert_eq!(f.phone.queued(), 0, "stale input dropped");
        // the probe is in flight: input is dropped, nothing else is sent
        let sent = f.sent.len();
        f.phone.push(Item::mv(7, 7), f.now);
        f.tick(0);
        assert_eq!(f.sent.len(), sent);
        assert_eq!(f.phone.queued(), 0);
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
        assert_eq!(f.phone.queued(), 0);
        f.tick(0);
        assert_eq!(f.sent.len(), sent, "the dropped move is not sent late");
    }

    #[test]
    fn input_while_not_ready_wakes_a_waiting_probe() {
        let mut f = Fake::new();
        f.phone.reload(f.now);
        f.tick(0);
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"2");
        f.tick(0);
        f.answer(rpc::ASK, &[]);
        assert_eq!(f.phone.status(), Status::Allow);
        f.tick(100);
        let sent = f.sent.len();
        f.phone.push(Item::mv(3, 0), f.now);
        f.tick(0);
        assert_eq!(f.sent.len(), sent + 1, "probe now, not after 10 s");
        assert_eq!(f.call().2, "{}");
        assert_eq!(f.phone.queued(), 0, "the move was dropped");
    }

    #[test]
    fn a_command_answer_that_is_not_2xx_drops_what_waited() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        f.phone.push(Item::act(Act::Click(b'l')), f.now);
        f.tick(0);
        f.phone.push(Item::mv(100, 0), f.now);
        f.http(401);
        assert_eq!(f.phone.status(), Status::Token);
        assert_eq!(f.phone.queued(), 0);
        assert_eq!(f.phone.wait(f.now), AGAIN_MS);
    }

    #[test]
    fn long_address_goes_in_two_paced_parts() {
        let mut f = Fake::new();
        let mut base = b"https://pc.example.com/".to_vec();
        base.resize(180, b'a');
        f.phone.reload(f.now);
        f.tick(0);
        f.give(&base);
        f.tick(0);
        f.give(b"2");
        f.tick(0);
        assert_eq!(f.last()[6], 2, "two parts");
        assert_eq!(f.last()[5], 0, "first part now");
        assert_eq!(f.phone.wait(f.now), PART_MS, "the second part waits its turn");
        let sent = f.sent.len();
        f.tick(0);
        assert_eq!(f.sent.len(), sent + 1);
        assert_eq!(f.last()[5], 1);
        let (m, url, body) = f.call();
        assert_eq!(m, rpc::http::POST);
        assert!(url.ends_with("/a") && url.len() > 180);
        assert_eq!(body, "{}");
        assert_eq!(f.phone.wait(f.now), rpc::RETRY_MS, "all parts sent: waiting for the reply");
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
    }

    #[test]
    fn a_full_outbox_retries_the_same_part() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        f.full = true;
        let before = f.sent.len();
        f.phone.push(Item::mv(4, 0), f.now);
        f.tick(0);
        assert_eq!(f.sent.len(), before, "outbox full: nothing went out");
        assert_eq!(f.phone.wait(f.now), PART_MS, "tries again in PART_MS");
        f.tick(PART_MS);
        assert_eq!(f.sent.len(), before, "still full");
        f.full = false;
        f.tick(0);
        assert_eq!(f.sent.len(), before + 1);
        assert_eq!(f.call().2, r#"{"dx":4}"#);
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
    }

    #[test]
    fn settings_changed_on_the_phone_rereads_them() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        f.phone.take(b"R1C", f.now);
        assert_eq!(f.phone.status(), Status::Reading);
        f.tick(0);
        assert_eq!(f.method(), rpc::method::STORAGE_GET);
        assert_eq!(f.key(), "url");
    }

    #[test]
    fn only_r1c_and_replies_are_taken() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        let sent = f.sent.len();
        f.phone.take(b"R1Z", f.now);
        f.phone.take(b"hello", f.now);
        f.phone.take(&[b'R', b'1', b'A', 99, 0, 0, 0], f.now);
        assert_eq!(f.phone.status(), Status::Ready);
        assert_eq!(f.phone.queued(), 0);
        f.tick(1000);
        assert_eq!(f.sent.len(), sent);
    }

    #[test]
    fn stored_speed_is_read_on_every_reload() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        assert_eq!(f.phone.gain(), 2);
        // the settings page changed the speed to 3x: R1C makes the app read it again
        f.phone.take(b"R1C", f.now);
        f.tick(0);
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"3");
        f.tick(0);
        assert_eq!(f.phone.gain(), 3);
        f.http(200);
        assert_eq!(f.phone.status(), Status::Ready);
        // and back to 1x
        f.phone.reload(f.now);
        f.tick(0);
        f.give(URL.as_bytes());
        f.tick(0);
        f.give(b"1");
        f.tick(0);
        assert_eq!(f.phone.gain(), 1);
        f.http(200);
    }

    #[test]
    fn farewell_sends_a_drag_release_without_waiting_for_a_reply() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        let before = f.sent.len();
        let mut sent = Vec::new();
        assert!(f.phone.farewell(Item::act(Act::Up(b'l')), |m| {
            sent.push(m.to_vec());
            true
        }));
        assert_eq!(sent.len(), 1, "one part");
        assert_eq!(sent[0][4], rpc::method::HTTP_REQUEST);
        let j_len = sent[0][7 + 1] as usize;
        assert_eq!(&sent[0][7 + 2 + j_len..], br#"{"up":"l"}"#);
        assert_eq!(f.sent.len(), before);
        assert!(!f.phone.farewell(Item::default(), |_| true));
        f.tick(1000);
        assert_eq!(f.sent.len(), before, "nothing scheduled");
    }

    #[test]
    fn queue_is_bounded() {
        let mut f = Fake::new();
        assert_eq!(boot(&mut f, Some(URL.as_bytes())), Status::Ready);
        f.full = true;
        // keep one request "in flight" so everything else queues
        f.phone.push(Item::mv(1, 0), f.now);
        f.tick(0);
        for _ in 0..(QMAX as i32 * 3) {
            f.phone.push(Item::act(Act::Click(b'l')), f.now);
            f.phone.push(Item::mv(2, 0), f.now);
        }
        assert!(f.phone.queued() <= QMAX);
    }
}
