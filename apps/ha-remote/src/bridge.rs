//! Home Assistant through FMC Companion: the watch calls Home Assistant's REST API itself with `http.request`,
//! so the phone needs no app of its own.
//!
//! - The address comes from the app's storage on the phone, key [`URL_KEY`] (`https://...`, no path). The user
//!   sets it in FMC Companion; nothing is typed on the watch.
//! - The token never reaches the watch: it is a header (`Authorization: Bearer ...`) the user sets on the app's
//!   page in FMC Companion, under its `http:<host>` row, and the phone adds it to every request to that host.
//! - The controls are the entities with the Home Assistant label `watch` (at most 10, sorted by entity id); those
//!   that also have `watch_fav` are the favorites. One `POST /api/template` answers all of them in one short text
//!   ([`TEMPLATE`], one line per entity), well under `http.request`'s 2048-byte limit. Templates need a token of
//!   an admin user.
//! - A tap is `POST /api/services/...` for that entity; then the states are read again.
//!
//! The rest of the app still speaks `proto`'s frames: [`Bridge::command`] takes the frame a tap made and the
//! answers come back as the frames the Android companion would have sent, so `proto::Model` and the screens are
//! unchanged.

use crate::proto::{self, Effect, Model, KIND_DIMMER, KIND_TOGGLE, MAX_BUTTONS, MAX_FAVORITES, NAME_MAX, SECTION_MAX};
use companion_rpc as rpc;

/// The app's storage key on the phone that holds the Home Assistant address.
pub const URL_KEY: &str = "ha.url";
/// The address, at most: the request URL is this plus the longest path (36 bytes), and the phone takes 255.
pub const URL_MAX: usize = 200;
pub const ENTITY_MAX: usize = 64;
/// The largest body `http.request` gives (`TOO_LARGE` above).
pub const BODY_MAX: usize = 2048;
/// Read the states again this often while the app is shown.
pub const REFRESH_MS: u32 = 15_000;
/// After a command: Home Assistant has the new state by the time the service call answers.
pub const AFTER_COMMAND_MS: u32 = 300;
/// How long a service call may take before the watch counts it lost: the phone answers within 8 s (miniapp-rpc),
/// and a reply that comes later than the 3 s a read waits still ran. Giving up sooner drops the user's next command.
pub const COMMAND_WAIT_MS: u32 = 8_000;
/// No address yet, or the phone asks the user to allow the host: look again this often.
pub const AGAIN_MS: u32 = 5_000;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 30_000;

/// The body of `POST /api/template`. One line per entity labelled `watch`:
/// `kind|on|available|brightness|favorite|area|name|entity_id`, kind `d` (a light that dims) or `t`.
pub const TEMPLATE: &str = concat!(
    r#"{"template":"{% for e in (label_entities('watch')|sort)[:10] %}"#,
    r#"{% set s=states(e) %}{% set c=state_attr(e,'supported_color_modes') or [] %}"#,
    r#"{{'d' if e[:6]=='light.' and c|reject('eq','onoff')|list|count>0 else 't'}}|"#,
    r#"{{1 if s=='on' else 0}}|{{0 if s in ['unavailable','unknown'] else 1}}|"#,
    r#"{{((state_attr(e,'brightness') or 0)/2.55)|round|int}}|{{1 if e in label_entities('watch_fav') else 0}}|"#,
    r#"{{area_name(e) or ''}}|{{state_attr(e,'friendly_name') or e}}|{{e}}\n{% endfor %}"}"#
);

/// What the status row (and the widget card, up to 39 bytes) says while there is no working link. FMC Companion's
/// Home Assistant section on this app's page explains each.
pub mod note {
    /// No address stored on the phone.
    pub const SETUP: &str = "Set up in FMC Companion";
    /// Something stored that isn't an https:// address.
    pub const BAD_ADDRESS: &str = "Address needs https://";
    /// An address longer than [`super::URL_MAX`].
    pub const TOO_LONG: &str = "Address too long";
    /// The phone asks the user to allow requests to the host.
    pub const ALLOW: &str = "Allow on phone";
    /// The user turned requests to the host off.
    pub const DENIED: &str = "Turned off on phone";
    /// The phone does not answer: out of range, asleep, FMC Companion closed.
    pub const OFFLINE: &str = "Phone not answering";
    /// The phone has no network, or Home Assistant did not answer in time.
    pub const UNREACHABLE: &str = "Can't reach Home Assistant";
    /// 401 or 403: no token, a wrong one, or one without admin rights.
    pub const TOKEN: &str = "Check the token";
    /// Any other answer: another code, or a reply too large.
    pub const NO_HA: &str = "Home Assistant error";
    /// No entity has the label `watch`.
    pub const EMPTY: &str = "No entity labeled watch";
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Url,
    Fetch,
    /// `level`: a brightness from the slider; else a tap's on or off (a dimmer keeps its last brightness).
    Command { seq: u8, slot: u8, on: bool, value: u8, level: bool },
}

/// A reply body: record 0 is the head, then the body in chunks of 121 bytes, in any order.
struct Body {
    buf: [u8; BODY_MAX],
    code: u16,
    length: Option<u16>,
    end: usize,
    bad: bool,
}

impl Body {
    const fn new() -> Body {
        Body { buf: [0; BODY_MAX], code: 0, length: None, end: 0, bad: false }
    }

    fn clear(&mut self) {
        self.code = 0;
        self.length = None;
        self.end = 0;
        self.bad = false;
    }

    /// `http`: the head is `code:u16 ‖ length:u16`; else (`storage.get`) `length:u16`.
    fn put(&mut self, index: u8, total: u8, record: &[u8], http: bool) {
        if index == 0 {
            if http {
                match rpc::HttpHead::decode(record) {
                    Some(h) => (self.code, self.length) = (h.code, Some(h.length)),
                    None => self.bad = true,
                }
            } else {
                self.code = 200;
                self.length = rpc::storage_length(record);
                self.bad |= self.length.is_none();
            }
            return;
        }
        let at = (index as usize - 1) * rpc::RECORD_MAX;
        let to = at + record.len();
        if (index + 1 < total && record.len() != rpc::RECORD_MAX) || record.len() > rpc::RECORD_MAX || to > BODY_MAX {
            self.bad = true;
            return;
        }
        self.buf[at..to].copy_from_slice(record);
        self.end = self.end.max(to);
    }

    /// The code and the whole body, when every byte came.
    fn done(&self) -> Option<(u16, &[u8])> {
        let n = self.length? as usize;
        (!self.bad && n == self.end).then(|| (self.code, &self.buf[..n]))
    }
}

/// The request being sent, part by part: the outbox holds 4 messages and a template is 8 parts.
struct Out {
    payload: [u8; rpc::JOINED_MAX],
    len: usize,
    method: u8,
    id: u8,
    next: u8,
    total: u8,
}

pub struct Bridge {
    call: rpc::Call,
    ids: u8,
    op: Op,
    out: Out,
    body: Body,
    url: [u8; URL_MAX],
    url_len: usize,
    entities: [[u8; ENTITY_MAX]; MAX_BUTTONS],
    entity_len: [u8; MAX_BUTTONS],
}

/// One parsed line of the template's answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Line<'a> {
    pub dimmer: bool,
    pub on: bool,
    pub available: bool,
    pub brightness: u8,
    pub favorite: bool,
    pub area: &'a str,
    pub name: &'a str,
    pub entity: &'a str,
}

/// The row's icon from the entity's domain; anything else gets a power symbol (from the name, unless it says
/// lamp, light or fan).
fn icon_for(entity: &str) -> u8 {
    match entity.split('.').next() {
        Some("light") => proto::ICON_LIGHT_BULB,
        Some("fan") => proto::ICON_FAN,
        _ => proto::ICON_AUTO,
    }
}

fn flag(f: &[u8]) -> Option<bool> {
    match f {
        b"1" => Some(true),
        b"0" => Some(false),
        _ => None,
    }
}

/// `kind|on|available|brightness|favorite|area|name|entity_id`; the area and the name may hold `|` (the area's
/// first one ends it), the entity id can't.
pub fn parse_line(l: &[u8]) -> Option<Line<'_>> {
    let mut f = l.splitn(6, |&c| c == b'|');
    let dimmer = match f.next()? {
        b"d" => true,
        b"t" => false,
        _ => return None,
    };
    let on = flag(f.next()?)?;
    let available = flag(f.next()?)?;
    let b = f.next()?;
    if b.is_empty() || b.len() > 3 || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let brightness = b.iter().fold(0u16, |n, d| n * 10 + (d - b'0') as u16).min(100) as u8;
    let favorite = flag(f.next()?)?;
    let rest = f.next()?;
    let last = rest.iter().rposition(|&c| c == b'|')?;
    let entity = &rest[last + 1..];
    let mid = &rest[..last];
    let cut = mid.iter().position(|&c| c == b'|')?;
    let text = |b| core::str::from_utf8(b).ok();
    if entity.is_empty() || entity.len() > ENTITY_MAX || !entity.contains(&b'.') {
        return None;
    }
    Some(Line {
        dimmer,
        on,
        available,
        brightness,
        favorite,
        area: text(&mid[..cut])?,
        name: text(&mid[cut + 1..])?,
        entity: text(entity)?,
    })
}

impl Bridge {
    pub const fn new() -> Bridge {
        Bridge {
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            op: Op::Url,
            out: Out { payload: [0; rpc::JOINED_MAX], len: 0, method: 0, id: 0, next: 0, total: 0 },
            body: Body::new(),
            url: [0; URL_MAX],
            url_len: 0,
            entities: [[0; ENTITY_MAX]; MAX_BUTTONS],
            entity_len: [0; MAX_BUTTONS],
        }
    }

    /// Start (or start over): read the address, then the states.
    pub fn start(&mut self, now: u32, m: &mut Model) {
        if m.note.is_none() && !m.connected {
            m.note = Some(note::OFFLINE);
        }
        self.begin(if self.url_len == 0 { Op::Url } else { Op::Fetch }, now, 0);
    }

    fn begin(&mut self, op: Op, now: u32, after: u32) {
        self.op = op;
        self.out.next = self.out.total; // drop what is left of the last request
        self.call.now(now);
        if after > 0 {
            self.call.after(now, after);
        }
    }

    fn url(&self) -> &str {
        core::str::from_utf8(&self.url[..self.url_len]).unwrap_or("")
    }

    /// A frame from `Model::toggle_frame`, `brightness_frame` or `take_later`: start its service call now (an
    /// open read is dropped). False when there is no link; the caller cancels the command.
    pub fn command(&mut self, frame: [u8; 6], now: u32, m: &Model) -> bool {
        let slot = frame[4];
        if !m.connected || slot as usize >= MAX_BUTTONS || self.entity_len[slot as usize] == 0 {
            return false;
        }
        let b = &m.buttons[slot as usize];
        let (on, value, level) = match frame[2] {
            // until the next read says, a dimmer turned on shows the level it had, or full
            proto::TOGGLE if frame[5] == 1 => (true, if b.is_dimmer() && b.value > 0 { b.value } else { 100 }, false),
            proto::TOGGLE => (false, 0, false),
            proto::BRIGHTNESS => (frame[5] > 0, frame[5].min(100), true),
            _ => return false,
        };
        self.begin(Op::Command { seq: frame[3], slot, on, value, level }, now, 0);
        true
    }

    /// Back on screen: read the states at once.
    pub fn resume(&mut self, now: u32, m: &mut Model) {
        if !matches!(self.op, Op::Command { .. }) || !self.call.open() {
            self.start(now, m);
        }
    }

    /// The settings changed on the phone: the address again, then the states. An open service call goes first.
    pub fn changed(&mut self, now: u32) {
        if !matches!(self.op, Op::Command { .. }) || !self.call.open() {
            self.begin(Op::Url, now, 0);
        }
    }

    /// The next message to send, if one is due. When `api.send` refuses it (-11 outbox full), call
    /// [`Bridge::unsend`] and stop for this turn; a silent phone is asked again by the retry timer.
    pub fn poll(&mut self, now: u32, m: &mut Model) -> Option<rpc::Msg> {
        if self.out.next < self.out.total {
            return self.part();
        }
        let was_open = self.call.open();
        let id = self.call.due(now, &mut self.ids)?;
        if was_open && self.call.silent() {
            // the last request went unanswered: show it, and give up on a tap waiting for it
            m.note = Some(note::OFFLINE);
            m.connected = false;
            if m.pending.is_some() {
                m.cancel_pending(2);
            }
            if matches!(self.op, Op::Command { .. }) {
                self.op = Op::Fetch;
            }
        }
        if matches!(self.op, Op::Command { .. }) {
            self.call.after(now, COMMAND_WAIT_MS);
        }
        self.body.clear();
        match self.op {
            Op::Url => rpc::storage_get(id, URL_KEY),
            Op::Fetch => self.build(id, "/api/template", TEMPLATE.as_bytes()),
            Op::Command { slot, on, value, level, .. } => {
                let e = &self.entities[slot as usize][..self.entity_len[slot as usize] as usize];
                let mut body = [0u8; ENTITY_MAX + 48];
                let mut n = 0;
                let mut put = |b: &[u8]| {
                    body[n..n + b.len()].copy_from_slice(b);
                    n += b.len();
                };
                put(b"{\"entity_id\":\"");
                put(e);
                put(b"\"");
                let dim = level && m.buttons[slot as usize].is_dimmer() && value > 0;
                let path = if dim {
                    put(b",\"brightness_pct\":");
                    let mut d = [0u8; 3];
                    let k = digits(value, &mut d);
                    put(&d[..k]);
                    "/api/services/light/turn_on"
                } else if on {
                    "/api/services/homeassistant/turn_on"
                } else {
                    "/api/services/homeassistant/turn_off"
                };
                put(b"}");
                self.build(id, path, &body[..n])
            }
        }
    }

    fn build(&mut self, id: u8, path: &str, body: &[u8]) -> Option<rpc::Msg> {
        let mut url = [0u8; URL_MAX + 40];
        let base = self.url().trim_end_matches('/');
        let n = base.len() + path.len();
        url.get_mut(..base.len())?.copy_from_slice(base.as_bytes());
        url.get_mut(base.len()..n)?.copy_from_slice(path.as_bytes());
        let url = core::str::from_utf8(&url[..n]).ok()?;
        let mut tmp = [0u8; rpc::JOINED_MAX];
        let parts = rpc::http_request(id, rpc::http::POST, url, body, &mut tmp)?;
        let total = parts.total();
        let len = 2 + url.len() + body.len();
        self.out.payload[..len].copy_from_slice(&tmp[..len]);
        self.out.len = len;
        self.out.method = rpc::method::HTTP_REQUEST;
        self.out.id = id;
        self.out.next = 0;
        self.out.total = total;
        self.part()
    }

    fn part(&mut self) -> Option<rpc::Msg> {
        let mut p = rpc::parts(self.out.id, self.out.method, &self.out.payload[..self.out.len])?;
        let m = p.nth(self.out.next as usize)?;
        self.out.next += 1;
        Some(m)
    }

    /// `api.send` refused the last message from [`Bridge::poll`].
    pub fn unsend(&mut self) {
        self.out.next = self.out.next.saturating_sub(1);
    }

    /// One message from `api.recv`. What it changed, in `proto`'s terms.
    pub fn reply(&mut self, msg: &[u8], now: u32, m: &mut Model) -> Effect {
        let http = !matches!(self.op, Op::Url);
        match self.call.take(msg) {
            rpc::Got::Nothing => Effect::Ignored,
            rpc::Got::Record { index, total, record, last } => {
                self.body.put(index, total, record, http);
                if !last {
                    return Effect::Ignored;
                }
                match self.body.done() {
                    Some((code, body)) => {
                        let (code, mut body_copy) = (code, [0u8; BODY_MAX]);
                        let n = body.len();
                        body_copy[..n].copy_from_slice(body);
                        self.answered(Some(code), &body_copy[..n], now, m)
                    }
                    None => self.failed(rpc::UNAVAILABLE, now, m),
                }
            }
            rpc::Got::Status(rpc::OK) => self.answered(None, &[], now, m),
            rpc::Got::Status(s) => self.failed(s, now, m),
        }
    }

    fn answered(&mut self, code: Option<u16>, body: &[u8], now: u32, m: &mut Model) -> Effect {
        match self.op {
            Op::Url => {
                let ok = body.starts_with(b"https://") && body.len() <= URL_MAX && core::str::from_utf8(body).is_ok();
                if code.is_none() || !ok {
                    // something is stored that isn't a usable https:// address: say which, not "Set up"
                    let n = if code.is_none() {
                        note::SETUP
                    } else if body.len() > URL_MAX {
                        note::TOO_LONG
                    } else {
                        note::BAD_ADDRESS
                    };
                    self.begin(Op::Url, now, AGAIN_MS);
                    return self.down(n, m);
                }
                self.url[..body.len()].copy_from_slice(body);
                self.url_len = body.len();
                self.begin(Op::Fetch, now, 0);
                Effect::Ignored
            }
            Op::Fetch => {
                self.begin(Op::Fetch, now, REFRESH_MS);
                match code {
                    Some(200) => self.configure(body, m),
                    // the address again first: one changed on the phone counts without reopening the app
                    Some(401) | Some(403) => {
                        self.begin(Op::Url, now, REFRESH_MS);
                        self.down(note::TOKEN, m)
                    }
                    _ => {
                        self.begin(Op::Url, now, REFRESH_MS);
                        self.down(note::NO_HA, m)
                    }
                }
            }
            Op::Command { seq, slot, on, value, .. } => {
                self.begin(Op::Fetch, now, AFTER_COMMAND_MS);
                if !matches!(code, Some(200..=299)) {
                    m.apply(&[b'H', b'1', proto::ERROR, seq, if code == Some(401) { 41 } else { 1 }]);
                    return Effect::Error(1);
                }
                m.apply(&[b'H', b'1', proto::ACK, seq]);
                m.apply(&[b'H', b'1', proto::STATE, slot, on as u8, value, proto::RESULT_OK, 1])
            }
        }
    }

    fn failed(&mut self, status: u8, now: u32, m: &mut Model) -> Effect {
        // a service call whose answer is over 2048 bytes still ran: TOO_LARGE is only about the body
        if let (Op::Command { .. }, rpc::TOO_LARGE) = (self.op, status) {
            return self.answered(Some(200), &[], now, m);
        }
        if let Op::Command { seq, .. } = self.op {
            m.apply(&[b'H', b'1', proto::ERROR, seq, status]);
        }
        let (n, again) = match status {
            rpc::ASK => (note::ALLOW, AGAIN_MS),
            rpc::DENIED => (note::DENIED, LONGEST_MS),
            rpc::TOO_LARGE => (note::NO_HA, REFRESH_MS),
            rpc::BAD_REQUEST if matches!(self.op, Op::Url) => (note::SETUP, AGAIN_MS),
            rpc::UNAVAILABLE => (note::UNREACHABLE, REFRESH_MS),
            _ => (note::OFFLINE, REFRESH_MS),
        };
        // every retry reads the address first, so a fix on the phone counts without reopening the app
        self.begin(Op::Url, now, again);
        self.down(n, m)
    }

    fn down(&mut self, n: &'static str, m: &mut Model) -> Effect {
        let changed = m.note != Some(n) || m.connected;
        m.mark_disconnected();
        m.note = Some(n);
        if changed { Effect::Changed } else { Effect::Ignored }
    }

    /// The template's answer: the controls, their states, the favorites. `Configured` when the names, kinds,
    /// sections or favorites changed (the caller saves them), else `Changed`.
    fn configure(&mut self, body: &[u8], m: &mut Model) -> Effect {
        let before = (m.buttons, m.favorites);
        let mut favorites = [proto::NO_FAVORITE; MAX_FAVORITES];
        let mut nf = 0;
        let mut i = 0;
        for l in body.split(|&c| c == b'\n') {
            let l = l.strip_suffix(b"\r").unwrap_or(l);
            let Some(line) = parse_line(l) else { continue };
            if i == MAX_BUTTONS {
                break;
            }
            let b = &mut m.buttons[i];
            b.enabled = true;
            b.kind = if line.dimmer { KIND_DIMMER } else { KIND_TOGGLE };
            b.icon = icon_for(line.entity);
            b.on = line.on;
            b.available = line.available;
            b.value = if line.dimmer { if line.on { line.brightness.max(1) } else { 0 } } else if line.on { 100 } else { 0 };
            let name = rpc::utf8_cut(line.name.as_bytes(), NAME_MAX);
            b.name = [0; NAME_MAX];
            b.name[..name.len()].copy_from_slice(name.as_bytes());
            b.len = name.len() as u8;
            let area = rpc::utf8_cut(line.area.as_bytes(), SECTION_MAX);
            b.section = [0; SECTION_MAX];
            b.section[..area.len()].copy_from_slice(area.as_bytes());
            b.sec_len = area.len() as u8;
            self.entities[i] = [0; ENTITY_MAX];
            self.entities[i][..line.entity.len()].copy_from_slice(line.entity.as_bytes());
            self.entity_len[i] = line.entity.len() as u8;
            if line.favorite && nf < MAX_FAVORITES {
                favorites[nf] = i as u8;
                nf += 1;
            }
            i += 1;
        }
        for k in i..MAX_BUTTONS {
            m.buttons[k] = proto::Button::EMPTY;
            self.entity_len[k] = 0;
        }
        m.favorites = favorites;
        m.connected = true;
        m.note = if i == 0 { Some(note::EMPTY) } else { None };
        if m.pending.is_none() {
            m.error = None;
        }
        let same = |a: &proto::Button, b: &proto::Button| {
            (a.enabled, a.kind, a.len, a.name, a.sec_len, a.section) == (b.enabled, b.kind, b.len, b.name, b.sec_len, b.section)
        };
        if before.1 != m.favorites || !before.0.iter().zip(&m.buttons).all(|(a, b)| same(a, b)) {
            Effect::Configured
        } else {
            Effect::Changed
        }
    }
}

/// `v` in decimal into `out`; its length.
fn digits(v: u8, out: &mut [u8; 3]) -> usize {
    if v >= 100 {
        out.copy_from_slice(b"100");
        3
    } else if v >= 10 {
        out[0] = b'0' + v / 10;
        out[1] = b'0' + v % 10;
        2
    } else {
        out[0] = b'0' + v;
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    /// The phone's answer to the open request: `R1A id status index total record` per record.
    fn answer(id: u8, status: u8, records: &[&[u8]]) -> Vec<Vec<u8>> {
        if records.is_empty() {
            return std::vec![std::vec![b'R', b'1', b'A', id, status, 0, 0]];
        }
        let total = records.len() as u8;
        records
            .iter()
            .enumerate()
            .map(|(i, r)| [&[b'R', b'1', b'A', id, status, i as u8, total][..], r].concat())
            .collect()
    }

    fn http(id: u8, code: u16, body: &[u8]) -> Vec<Vec<u8>> {
        let mut head = Vec::new();
        head.extend_from_slice(&code.to_le_bytes());
        head.extend_from_slice(&(body.len() as u16).to_le_bytes());
        let mut recs: Vec<&[u8]> = std::vec![&head];
        recs.extend(body.chunks(rpc::RECORD_MAX));
        answer(id, rpc::OK, &recs)
    }

    /// Every part of the request due now, joined: (id, method, payload).
    fn request(b: &mut Bridge, now: u32, m: &mut Model) -> (u8, u8, Vec<u8>) {
        let mut out = Vec::new();
        let (mut id, mut method) = (0, 0);
        while let Some(msg) = b.poll(now, m) {
            assert_eq!(&msg[..3], b"R1Q");
            id = msg[3];
            method = msg[4];
            if method == rpc::method::HTTP_REQUEST {
                out.extend_from_slice(&msg[7..]);
            } else {
                out.extend_from_slice(&msg[5..]);
            }
        }
        (id, method, out)
    }

    fn feed(b: &mut Bridge, msgs: Vec<Vec<u8>>, now: u32, m: &mut Model) -> Effect {
        let mut last = Effect::Ignored;
        for msg in msgs {
            let e = b.reply(&msg, now, m);
            if e != Effect::Ignored {
                last = e;
            }
        }
        last
    }

    const STATES: &[u8] = b"t|1|1|0|1|Kitchen|Coffee|switch.coffee\nd|1|1|60|0|Kitchen|Ceiling|light.ceiling\nt|0|0|0|1||Fan|fan.hall\n";

    #[test]
    fn lines_parse() {
        let l = parse_line(b"d|1|1|60|0|Living|Room|Lamp|Big|light.lamp").unwrap();
        assert!(l.dimmer && l.on && l.available && !l.favorite);
        assert_eq!((l.brightness, l.area, l.name, l.entity), (60, "Living", "Room|Lamp|Big", "light.lamp"));
        assert!(parse_line(b"x|1|1|0|0|a|b|c.d").is_none());
        assert!(parse_line(b"t|1|1|0|0|a|b|nodot").is_none());
        assert!(parse_line(b"t|2|1|0|0|a|b|c.d").is_none());
        assert!(parse_line(b"").is_none());
    }

    #[test]
    fn template_is_one_json_string_that_fits() {
        assert!(TEMPLATE.starts_with("{\"template\":\"") && TEMPLATE.ends_with("\"}"));
        assert_eq!(TEMPLATE.matches('"').count(), 4);
        assert!(2 + URL_MAX + "/api/template".len() + TEMPLATE.len() <= rpc::JOINED_MAX);
    }

    #[test]
    fn no_address_says_set_up_and_asks_again() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, method, key) = request(&mut b, 0, &mut m);
        assert_eq!((method, key.as_slice()), (rpc::method::STORAGE_GET, URL_KEY.as_bytes()));
        assert_eq!(feed(&mut b, answer(id, rpc::OK, &[]), 0, &mut m), Effect::Changed);
        assert_eq!((m.note, m.connected), (Some(note::SETUP), false));
        assert!(b.poll(AGAIN_MS - 1, &mut m).is_none());
        assert!(b.poll(AGAIN_MS, &mut m).is_some());
    }

    #[test]
    fn address_then_states_then_a_tap() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        let url = b"https://ha.example.net/";
        let len = (url.len() as u16).to_le_bytes();
        feed(&mut b, answer(id, rpc::OK, &[&len, url]), 0, &mut m);

        let (id, method, p) = request(&mut b, 0, &mut m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        assert_eq!(p[0], rpc::http::POST);
        let u = &p[2..2 + p[1] as usize];
        assert_eq!(u, b"https://ha.example.net/api/template");
        assert_eq!(&p[2 + p[1] as usize..], TEMPLATE.as_bytes());
        assert_eq!(feed(&mut b, http(id, 200, STATES), 0, &mut m), Effect::Configured);
        assert!(m.connected && m.note.is_none());
        assert_eq!((m.buttons[0].label(), m.buttons[0].on, m.buttons[0].section_label()), ("Coffee", true, "Kitchen"));
        assert!(m.buttons[1].is_dimmer() && m.buttons[1].value == 60);
        assert!(!m.buttons[2].available && !m.buttons[3].enabled);
        assert_eq!(&m.favorites[..3], &[0, 2, proto::NO_FAVORITE]);
        // the same states again: nothing to save
        let (id, _, _) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(feed(&mut b, http(id, 200, STATES), REFRESH_MS, &mut m), Effect::Changed);

        // tap the toggle: turn_off for its entity, then the states again
        let t = REFRESH_MS + 1;
        let frame = m.toggle_frame(0, 7).unwrap();
        assert!(b.command(frame, t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        let n = p[1] as usize;
        assert_eq!(&p[2..2 + n], b"https://ha.example.net/api/services/homeassistant/turn_off");
        assert_eq!(&p[2 + n..], br#"{"entity_id":"switch.coffee"}"#);
        assert_eq!(feed(&mut b, http(id, 200, b"[]"), t, &mut m), Effect::Changed);
        assert!(m.pending.is_none() && !m.buttons[0].on && m.error.is_none());
        assert!(b.poll(t + AFTER_COMMAND_MS, &mut m).is_some());

        // dim the light to 25 %: a body over 2048 bytes still means it ran
        let t = t + 10_000;
        b.poll(t, &mut m);
        let frame = m.brightness_frame(1, 25, 8).unwrap();
        assert!(b.command(frame, t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        let n = p[1] as usize;
        assert_eq!(&p[2..2 + n], b"https://ha.example.net/api/services/light/turn_on");
        assert_eq!(&p[2 + n..], br#"{"entity_id":"light.ceiling","brightness_pct":25}"#);
        feed(&mut b, answer(id, rpc::TOO_LARGE, &[]), t, &mut m);
        assert!(m.pending.is_none() && m.buttons[1].value == 25 && m.error.is_none());

        // tap the dimmer: off, then on again with no brightness, so Home Assistant brings back its last one
        for (k, path) in [(0u32, &b"turn_off"[..]), (1, b"turn_on")] {
            let t = t + 10_000 * (k + 1);
            b.poll(t, &mut m);
            let frame = m.toggle_frame(1, 9 + k as u8).unwrap();
            assert!(b.command(frame, t, &m));
            let (id, _, p) = request(&mut b, t, &mut m);
            let n = p[1] as usize;
            assert!(p[2..2 + n].ends_with(&[b"/api/services/homeassistant/", path].concat()));
            assert_eq!(&p[2 + n..], br#"{"entity_id":"light.ceiling"}"#);
            feed(&mut b, http(id, 200, b"[]"), t, &mut m);
        }
        assert!(m.buttons[1].on && m.buttons[1].value == 100);

        // a slow phone: a service call is not given up after a read's 3 s, so a tap behind it is not dropped
        let t = t + 60_000;
        b.poll(t, &mut m);
        assert!(b.command(m.toggle_frame(1, 20).unwrap(), t, &m));
        let (id, _, _) = request(&mut b, t, &mut m);
        assert!(m.toggle_frame(1, 21).is_none(), "queued behind the open call");
        assert!(b.poll(t + rpc::RETRY_MS + 1_000, &mut m).is_none());
        assert!(m.pending.is_some() && m.later.is_some() && m.connected);
        feed(&mut b, http(id, 200, b"[]"), t + 6_000, &mut m);
        assert!(m.pending.is_none() && !m.buttons[1].on);
        assert_eq!(m.take_later(22), Some([b'H', b'1', proto::TOGGLE, 22, 1, 1]));
        // and one the phone never answers is given up after COMMAND_WAIT_MS
        let t = t + 7_000;
        assert!(b.command([b'H', b'1', proto::TOGGLE, 22, 1, 1], t, &m));
        request(&mut b, t, &mut m);
        assert!(b.poll(t + COMMAND_WAIT_MS + 1, &mut m).is_some());
        assert!(m.pending.is_none() && !m.connected);
    }

    #[test]
    fn refused_host_and_bad_token() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.url[..18].copy_from_slice(b"https://ha.example");
        b.url_len = 18;
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::ASK, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::ALLOW));
        let (id, method, _) = request(&mut b, AGAIN_MS, &mut m);
        assert_eq!(method, rpc::method::STORAGE_GET);
        feed(&mut b, stored(id, b"https://ha.example"), AGAIN_MS, &mut m);
        let (id, _, _) = request(&mut b, AGAIN_MS, &mut m);
        feed(&mut b, http(id, 401, b"401: Unauthorized"), AGAIN_MS, &mut m);
        assert_eq!((m.note, m.connected), (Some(note::TOKEN), false));
    }

    #[test]
    fn settings_changed_on_the_phone_are_read_at_once() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.url[..18].copy_from_slice(b"https://ha.example");
        b.url_len = 18;
        b.start(0, &mut m);
        request(&mut b, 0, &mut m);
        b.changed(10);
        let (id, method, _) = request(&mut b, 10, &mut m);
        assert_eq!(method, rpc::method::STORAGE_GET);
        feed(&mut b, stored(id, b"https://new.example"), 10, &mut m);
        assert_eq!(b.url(), "https://new.example");
    }

    /// The phone's answer to `storage.get`: the length, then the value.
    fn stored(id: u8, value: &[u8]) -> Vec<Vec<u8>> {
        let len = (value.len() as u16).to_le_bytes();
        let mut records: Vec<&[u8]> = vec![&len];
        records.extend(value.chunks(rpc::RECORD_MAX));
        answer(id, rpc::OK, &records)
    }

    #[test]
    fn something_else_stored_says_bad_address() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        assert_eq!(feed(&mut b, stored(id, b"not-an-address"), 0, &mut m), Effect::Changed);
        assert_eq!((m.note, m.connected), (Some(note::BAD_ADDRESS), false));
        let (_, method, key) = request(&mut b, AGAIN_MS, &mut m);
        assert_eq!((method, key.as_slice()), (rpc::method::STORAGE_GET, URL_KEY.as_bytes()));
    }

    #[test]
    fn each_kind_of_address_problem_has_its_own_note() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, stored(id, b"http://homeassistant.local:8123"), 0, &mut m);
        assert_eq!(m.note, Some(note::BAD_ADDRESS));
        let long = [b"https://".as_slice(), &[b'a'; URL_MAX]].concat();
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, stored(id, &long), 0, &mut m);
        assert_eq!(m.note, Some(note::TOO_LONG));
        // the longest address the watch takes still works
        let ok = [b"https://".as_slice(), &[b'a'; URL_MAX - 8]].concat();
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, stored(id, &ok), 0, &mut m);
        let (_, method, p) = request(&mut b, 0, &mut m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        assert!(p[2..2 + p[1] as usize].ends_with(b"/api/template"));
    }

    #[test]
    fn home_assistant_out_of_reach_is_not_the_phone() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.url[..18].copy_from_slice(b"https://ha.example");
        b.url_len = 18;
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::UNAVAILABLE, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::UNREACHABLE));
    }

    #[test]
    fn every_note_fits_the_widget_card() {
        for n in [note::SETUP, note::BAD_ADDRESS, note::TOO_LONG, note::ALLOW, note::DENIED, note::OFFLINE,
                  note::UNREACHABLE, note::TOKEN, note::NO_HA, note::EMPTY] {
            assert!(n.len() <= 39 && n.is_ascii(), "{n}");
        }
    }

    #[test]
    fn an_address_fixed_on_the_phone_counts_without_reopening() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, stored(id, b"https://wrong.example"), 0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, http(id, 404, b""), 0, &mut m);
        assert_eq!(m.note, Some(note::NO_HA));
        let (id, method, _) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(method, rpc::method::STORAGE_GET);
        feed(&mut b, stored(id, b"https://ha.example.net"), REFRESH_MS, &mut m);
        let (_, method, p) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        assert_eq!(&p[2..2 + p[1] as usize], b"https://ha.example.net/api/template");
    }

    #[test]
    fn a_silent_phone_cancels_the_tap() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.url[..18].copy_from_slice(b"https://ha.example");
        b.url_len = 18;
        b.start(0, &mut m);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, http(id, 200, STATES), 0, &mut m);
        let frame = m.toggle_frame(0, 1).unwrap();
        assert!(b.command(frame, 100, &m));
        request(&mut b, 100, &mut m);
        assert!(b.poll(100 + rpc::RETRY_MS, &mut m).is_none(), "a service call gets the phone's 8 s");
        assert!(b.poll(100 + COMMAND_WAIT_MS, &mut m).is_some());
        assert!(m.pending.is_none() && m.error == Some(2) && m.note == Some(note::OFFLINE));
    }
}
