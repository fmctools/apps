//! Home Assistant through FMC Companion. The watch knows its controls only by slot: the phone holds the address,
//! the token and every entity id, and fills them in on the way out (VIA_COMPANION.md, "Phone-only values").
//!
//! - The controls are the user's picks from the app's settings page, keys [`PICK_KEYS`], five lines each
//!   (`kind|favorite|icon|section|name`, [`parse_pick`]): what the watch shows and nothing else. Line `k` is slot `k`.
//! - The address is the phone-only value [`ADDRESS`], slot `k`'s entity id the phone-only value `$_e<k>$`
//!   ([`entity`]). The watch writes the placeholders, the phone puts the values in, and neither value is ever sent
//!   to the watch.
//! - The token is a header the phone adds to every request to the address's host.
//! - A state read is `GET $_ha$/api/states/$_e<k>$#keep=state,attributes.brightness`: the phone answers with only
//!   those two fields, so no entity id or Home Assistant name crosses the link either way.
//! - A tap is `POST $_ha$/api/services/...#keep=` for that slot's entity, answered with no body. The card stays busy
//!   until the next read of that slot shows what Home Assistant did.
//!
//! The rest of the app speaks `proto`'s frames: [`Bridge::command`] takes the frame a tap made and the answers come
//! back as frames, so `proto::Model` and the screens are the same as with the old Android companion.

use crate::proto::{self, Effect, Model, KIND_DIMMER, KIND_TOGGLE, MAX_BUTTONS, MAX_FAVORITES, NAME_MAX, SECTION_MAX};
use companion_rpc as rpc;

/// The picked controls: up to [`PICKS_PER_KEY`] lines in each key, the first key first.
pub const PICK_KEYS: [&str; 2] = ["ha.p1", "ha.p2"];
pub const PICKS_PER_KEY: usize = 5;
/// The phone-only value that holds the Home Assistant address, as the start of every request's URL.
pub const ADDRESS: &str = "$_ha$";
/// The phone answers a state read with these fields of Home Assistant's JSON only.
pub const STATE_KEEP: &str = "#keep=state,attributes.brightness";
/// A service call is answered with no body.
pub const NO_BODY: &str = "#keep=";
/// The largest body an answer brings: two pick keys of five lines (32 bytes at most each), or a state.
pub const BODY_MAX: usize = 2 * rpc::RECORD_MAX;
/// Read the states again this often while the app is shown.
pub const REFRESH_MS: u32 = 15_000;
/// After a command: Home Assistant has the new state by the time the service call answers.
pub const AFTER_COMMAND_MS: u32 = 300;
/// How long a service call may take before the watch counts it lost: the phone answers within 8 s (miniapp-rpc),
/// and a reply that comes later than the 3 s a read waits still ran. Giving up sooner drops the user's next command.
pub const COMMAND_WAIT_MS: u32 = 8_000;
/// Nothing picked yet, or the phone asks the user to allow the host: look again this often.
pub const AGAIN_MS: u32 = 5_000;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 30_000;
/// The phone's word that the user saved the settings page (companion docs/miniapp-rpc.md, "Settings changed").
pub const CHANGED: &[u8] = b"R1C";

/// What the status row (and the widget card, up to 39 bytes) says while there is no working link. The store page
/// explains each.
pub mod note {
    /// Nothing picked on the phone.
    pub const SETUP: &str = "Set up in FMC Companion";
    /// The phone asks the user to allow requests to the host.
    pub const ALLOW: &str = "Allow on phone";
    /// The user turned requests to the host off.
    pub const DENIED: &str = "Turned off on phone";
    /// The phone does not answer: out of range, asleep, FMC Companion closed.
    pub const OFFLINE: &str = "Phone not answering";
    /// The phone has no network, or Home Assistant did not answer in time.
    pub const UNREACHABLE: &str = "Can't reach Home Assistant";
    /// 401 or 403: no token, or a wrong one.
    pub const TOKEN: &str = "Check the token";
    /// Any other answer.
    pub const NO_HA: &str = "Home Assistant error";
    /// The picks can't be read, or the phone has no address or entity for them (it refused the request): the
    /// settings page saves them again, or says the companion is too old.
    pub const BAD_PICKS: &str = "Save the controls again";
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    /// `storage.get` of `PICK_KEYS[k]`.
    Pick(u8),
    /// The state read of slot `k`.
    State(u8),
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

    /// The code and the body's length, when every byte came.
    fn done(&self) -> Option<(u16, usize)> {
        let n = self.length? as usize;
        (!self.bad && n == self.end).then_some((self.code, n))
    }
}

/// The request being sent, part by part: the outbox holds 4 messages.
struct Out {
    payload: [u8; rpc::JOINED_MAX],
    len: usize,
    method: u8,
    id: u8,
    next: u8,
    total: u8,
}

/// The picks read so far from [`PICK_KEYS`], until the last key is in.
struct Staged {
    buttons: [proto::Button; MAX_BUTTONS],
    favorite: [bool; MAX_BUTTONS],
    n: usize,
}

/// A command that went through: its slot and what it asked for, until a read of that slot shows the result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Confirm {
    slot: u8,
    on: bool,
    value: u8,
}

pub struct Bridge {
    call: rpc::Call,
    ids: u8,
    op: Op,
    out: Out,
    body: Body,
    /// How many slots were picked, usable or not.
    picks: u8,
    /// The slots with a usable pick, bit `k` for slot `k`: only these are read.
    live: u16,
    staged: Staged,
    confirm: Option<Confirm>,
}

/// One picked control: `kind|favorite|icon|section|name`, kind `d` (dims) or `t`, favorite `0` or `1`, icon `1`-`4`
/// (`proto::ICON_*`), the section up to 10 bytes and without `|`, the name up to 15 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pick<'a> {
    pub dimmer: bool,
    pub favorite: bool,
    pub icon: u8,
    pub section: &'a str,
    pub name: &'a str,
}

/// What a state read says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct State {
    pub on: bool,
    pub available: bool,
    /// Percent, 0 when Home Assistant gives none.
    pub brightness: u8,
}

fn flag(f: &[u8]) -> Option<bool> {
    match f {
        b"1" => Some(true),
        b"0" => Some(false),
        _ => None,
    }
}

/// The placeholder of slot `k`'s entity id, `$_e0$` to `$_e9$`: the phone puts the id in its place.
pub fn entity(k: u8) -> [u8; 6] {
    [b'$', b'_', b'e', b'0' + k, b'$', 0]
}

/// One line of a pick key ([`Pick`]).
pub fn parse_pick(l: &[u8]) -> Option<Pick<'_>> {
    let mut f = l.splitn(5, |&c| c == b'|');
    let dimmer = match f.next()? {
        b"d" => true,
        b"t" => false,
        _ => return None,
    };
    let favorite = flag(f.next()?)?;
    let icon = match f.next()? {
        [d @ b'1'..=b'4'] => d - b'0',
        _ => return None,
    };
    let section = core::str::from_utf8(f.next()?).ok()?;
    let name = core::str::from_utf8(f.next()?).ok()?;
    if section.len() > SECTION_MAX || name.len() > NAME_MAX || name.is_empty() {
        return None;
    }
    Some(Pick { dimmer, favorite, icon, section, name })
}

/// The answer to a state read: the phone's cut of Home Assistant's JSON, `{"state":"…"}` and, when Home Assistant
/// gave one, `"attributes.brightness":n` after it. `on` for `on`; `unavailable` and `unknown` are not available.
/// The brightness is Home Assistant's 0-255 as percent.
pub fn parse_state(body: &[u8]) -> Option<State> {
    let rest = body.strip_prefix(b"{\"state\":\"")?;
    let end = rest.iter().position(|&c| c == b'"')?;
    let s = &rest[..end];
    let after = &rest[end + 1..];
    let key = b",\"attributes.brightness\":";
    let brightness = match after.strip_prefix(key) {
        Some(n) => {
            let n = n.iter().take_while(|c| c.is_ascii_digit()).take(3);
            let b = n.fold(0u32, |v, d| v * 10 + (d - b'0') as u32).min(255);
            ((b * 200 + 255) / 510) as u8
        }
        None if after.starts_with(b"}") => 0,
        None => return None,
    };
    Some(State {
        on: s == b"on",
        available: s != b"unavailable" && s != b"unknown",
        brightness,
    })
}

/// A button's level from a read: a dimmer that's on shows at least 1 %, a toggle 0 or 100.
fn level(dimmer: bool, on: bool, brightness: u8) -> u8 {
    match (dimmer, on) {
        (true, true) => brightness.max(1),
        (false, true) => 100,
        (_, false) => 0,
    }
}

fn set_text<const N: usize>(dst: &mut [u8; N], len: &mut u8, s: &[u8]) {
    let s = rpc::utf8_cut(s, N).as_bytes();
    *dst = [0; N];
    dst[..s.len()].copy_from_slice(s);
    *len = s.len() as u8;
}

/// The same control: name, kind, icon and section.
fn same(a: &proto::Button, b: &proto::Button) -> bool {
    (a.enabled, a.kind, a.icon, a.len, a.name, a.sec_len, a.section)
        == (b.enabled, b.kind, b.icon, b.len, b.name, b.sec_len, b.section)
}

impl Bridge {
    pub const fn new() -> Bridge {
        Bridge {
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            op: Op::Pick(0),
            out: Out { payload: [0; rpc::JOINED_MAX], len: 0, method: 0, id: 0, next: 0, total: 0 },
            body: Body::new(),
            picks: 0,
            live: 0,
            staged: Staged { buttons: [proto::Button::EMPTY; MAX_BUTTONS], favorite: [false; MAX_BUTTONS], n: 0 },
            confirm: None,
        }
    }

    /// Start (or start over): read the picks, then the states.
    pub fn start(&mut self, now: u32, m: &mut Model) {
        if m.note.is_none() && !m.connected {
            m.note = Some(note::OFFLINE);
        }
        self.restart(now, 0);
    }

    fn restart(&mut self, now: u32, after: u32) {
        self.staged.n = 0;
        self.begin(Op::Pick(0), now, after);
    }

    fn begin(&mut self, op: Op, now: u32, after: u32) {
        self.op = op;
        self.out.next = self.out.total; // drop what is left of the last request
        self.call.now(now);
        if after > 0 {
            self.call.after(now, after);
        }
    }

    /// A frame from `Model::toggle_frame`, `brightness_frame` or `take_later`: start its service call now (an
    /// open read is dropped). False when there is no link; the caller cancels the command.
    pub fn command(&mut self, frame: [u8; 6], now: u32, m: &Model) -> bool {
        let slot = frame[4];
        if !m.connected || slot as usize >= MAX_BUTTONS || self.live & (1 << slot) == 0 {
            return false;
        }
        let b = &m.buttons[slot as usize];
        let (on, value, level) = match frame[2] {
            // what a dimmer turned on should come back at: the level it had, or full
            proto::TOGGLE if frame[5] == 1 => (true, if b.is_dimmer() && b.value > 0 { b.value } else { 100 }, false),
            proto::TOGGLE => (false, 0, false),
            proto::BRIGHTNESS => (frame[5] > 0, frame[5].min(100), true),
            _ => return false,
        };
        self.begin(Op::Command { seq: frame[3], slot, on, value, level }, now, 0);
        true
    }

    /// Back on screen: read the settings and the states at once.
    pub fn resume(&mut self, now: u32, m: &mut Model) {
        if !matches!(self.op, Op::Command { .. }) || !self.call.open() {
            self.start(now, m);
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
            self.confirm = None;
            if matches!(self.op, Op::Command { .. }) {
                self.staged.n = 0;
                self.op = Op::Pick(0);
            }
        }
        if matches!(self.op, Op::Command { .. }) {
            self.call.after(now, COMMAND_WAIT_MS);
        }
        self.body.clear();
        match self.op {
            Op::Pick(k) => rpc::storage_get(id, PICK_KEYS[k as usize]),
            Op::State(k) => {
                let e = entity(k);
                self.build(id, rpc::http::GET, &[b"/api/states/", &e[..5], STATE_KEEP.as_bytes()], &[])
            }
            Op::Command { slot, on, value, level, .. } => {
                let e = entity(slot);
                let mut body = [0u8; 48];
                let mut n = 0;
                let mut put = |b: &[u8]| {
                    body[n..n + b.len()].copy_from_slice(b);
                    n += b.len();
                };
                put(b"{\"entity_id\":\"");
                put(&e[..5]);
                put(b"\"");
                let dim = level && m.buttons[slot as usize].is_dimmer() && value > 0;
                let path: &[u8] = if dim {
                    put(b",\"brightness_pct\":");
                    let mut d = [0u8; 3];
                    let k = digits(value, &mut d);
                    put(&d[..k]);
                    b"/api/services/light/turn_on"
                } else if on {
                    b"/api/services/homeassistant/turn_on"
                } else {
                    b"/api/services/homeassistant/turn_off"
                };
                put(b"}");
                self.build(id, rpc::http::POST, &[path, NO_BODY.as_bytes()], &body[..n])
            }
        }
    }

    /// The request to [`ADDRESS`] plus `path` (its pieces joined).
    fn build(&mut self, id: u8, method: u8, path: &[&[u8]], body: &[u8]) -> Option<rpc::Msg> {
        let mut url = [0u8; 96];
        let mut n = ADDRESS.len();
        url[..n].copy_from_slice(ADDRESS.as_bytes());
        for p in path {
            url.get_mut(n..n + p.len())?.copy_from_slice(p);
            n += p.len();
        }
        let url = core::str::from_utf8(&url[..n]).ok()?;
        let mut tmp = [0u8; rpc::JOINED_MAX];
        let parts = rpc::http_request(id, method, url, body, &mut tmp)?;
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
        if msg == CHANGED {
            // the settings page saved: read the picks again (a service call in flight goes first)
            self.resume(now, m);
            return Effect::Ignored;
        }
        let http = !matches!(self.op, Op::Pick(_));
        match self.call.take(msg) {
            rpc::Got::Nothing => Effect::Ignored,
            rpc::Got::Record { index, total, record, last } => {
                self.body.put(index, total, record, http);
                if !last {
                    return Effect::Ignored;
                }
                match self.body.done() {
                    Some((code, n)) => self.answered(Some(code), n, now, m),
                    None => self.failed(rpc::UNAVAILABLE, now, m),
                }
            }
            rpc::Got::Status(rpc::OK) => self.answered(None, 0, now, m),
            rpc::Got::Status(s) => self.failed(s, now, m),
        }
    }

    /// The whole answer came: `code` None for `storage.get` with no value; the body is `self.body.buf[..n]`.
    fn answered(&mut self, code: Option<u16>, n: usize, now: u32, m: &mut Model) -> Effect {
        match self.op {
            Op::Pick(k) => {
                if code.is_none() && k == 0 {
                    // nothing picked: controls shown until now go at once
                    self.restart(now, AGAIN_MS);
                    let e = self.use_picks(m);
                    let d = self.down(note::SETUP, m);
                    return if e == Effect::Configured { e } else { d };
                }
                if code.is_some() {
                    self.stage(n);
                }
                if (k as usize + 1) < PICK_KEYS.len() {
                    self.begin(Op::Pick(k + 1), now, 0);
                    return Effect::Ignored;
                }
                if self.staged.n == 0 {
                    self.restart(now, REFRESH_MS);
                    let e = self.use_picks(m);
                    let d = self.down(note::BAD_PICKS, m);
                    return if e == Effect::Configured { e } else { d };
                }
                let e = self.use_picks(m);
                self.begin(Op::State(self.next_live(0)), now, 0);
                e
            }
            Op::State(k) => {
                let read = match code {
                    Some(200) => parse_state(&self.body.buf[..n]),
                    // renamed or deleted in Home Assistant
                    Some(404) => Some(State { on: false, available: false, brightness: 0 }),
                    Some(401) | Some(403) => {
                        self.restart(now, REFRESH_MS);
                        return self.down(note::TOKEN, m);
                    }
                    _ => {
                        self.restart(now, REFRESH_MS);
                        return self.down(note::NO_HA, m);
                    }
                };
                let s = read.unwrap_or(State { on: false, available: false, brightness: 0 });
                self.next_state(k, now);
                self.show(k, s.on, level(m.buttons[k as usize].is_dimmer(), s.on, s.brightness), s.available, m)
            }
            Op::Command { seq, slot, on, value, .. } => {
                if !matches!(code, Some(200..=299)) {
                    self.begin(Op::State(self.next_live(0)), now, AFTER_COMMAND_MS);
                    m.apply(&[b'H', b'1', proto::ERROR, seq, if code == Some(401) { 41 } else { 1 }]);
                    return Effect::Error(1);
                }
                // it ran; the card stays busy until a read of it shows the result
                m.apply(&[b'H', b'1', proto::ACK, seq]);
                self.confirm = Some(Confirm { slot, on, value });
                self.begin(Op::State(slot), now, AFTER_COMMAND_MS);
                Effect::Changed
            }
        }
    }

    /// After slot `k`'s read: the next slot at once, or all of them again in [`REFRESH_MS`]. A read that confirmed
    /// a command starts the round over later.
    fn next_state(&mut self, k: u8, now: u32) {
        let confirmed = self.confirm.is_some_and(|c| c.slot == k);
        let next = self.next_live(k + 1);
        if !confirmed && next > k {
            self.begin(Op::State(next), now, 0);
        } else {
            self.begin(Op::State(self.next_live(0)), now, REFRESH_MS);
        }
    }

    /// The first usable slot from `k` on, else the first one at all (there is one: picks with none go down).
    fn next_live(&self, k: u8) -> u8 {
        (k..MAX_BUTTONS as u8).find(|&i| self.live & (1 << i) != 0).unwrap_or_else(|| self.live.trailing_zeros() as u8)
    }

    /// Slot `k`'s state as a read showed it; a command waiting for this read is over.
    fn show(&mut self, k: u8, on: bool, value: u8, available: bool, m: &mut Model) -> Effect {
        if self.confirm.is_some_and(|c| c.slot == k) {
            self.confirm = None;
        }
        m.note = None;
        m.apply(&[b'H', b'1', proto::STATE, k, on as u8, value, proto::RESULT_OK, available as u8])
    }

    fn failed(&mut self, status: u8, now: u32, m: &mut Model) -> Effect {
        match (self.op, status) {
            // a service call whose answer is too long still ran: TOO_LARGE is only about the body
            (Op::Command { .. }, rpc::TOO_LARGE) => return self.answered(Some(200), 0, now, m),
            (Op::Command { seq, .. }, _) => {
                m.apply(&[b'H', b'1', proto::ERROR, seq, status]);
            }
            _ => {}
        }
        self.confirm = None;
        let (why, again) = match status {
            rpc::ASK => (note::ALLOW, AGAIN_MS),
            rpc::DENIED => (note::DENIED, LONGEST_MS),
            rpc::TOO_LARGE => (note::NO_HA, REFRESH_MS),
            // no address or entity on the phone for a slot, or a companion that doesn't fill them in
            rpc::BAD_REQUEST if !matches!(self.op, Op::Pick(_)) => (note::BAD_PICKS, REFRESH_MS),
            rpc::UNAVAILABLE => (note::UNREACHABLE, REFRESH_MS),
            _ => (note::OFFLINE, REFRESH_MS),
        };
        // every retry reads the picks first, so a fix on the phone counts without reopening the app
        self.restart(now, again);
        self.down(why, m)
    }

    fn down(&mut self, why: &'static str, m: &mut Model) -> Effect {
        let changed = m.note != Some(why) || m.connected;
        m.mark_disconnected();
        self.confirm = None;
        m.note = Some(why);
        if changed { Effect::Changed } else { Effect::Ignored }
    }

    /// The first [`PICKS_PER_KEY`] lines of a pick key (`self.body.buf[..n]`), after the ones read so far. A line
    /// the watch can't use leaves its slot out: the slots after it keep their numbers, so each keeps its entity.
    fn stage(&mut self, n: usize) {
        let st = &mut self.staged;
        for l in self.body.buf[..n].split(|&c| c == b'\n').take(PICKS_PER_KEY) {
            if st.n == MAX_BUTTONS {
                break;
            }
            let b = &mut st.buttons[st.n];
            *b = proto::Button::EMPTY;
            st.favorite[st.n] = false;
            st.n += 1;
            let Some(p) = parse_pick(l) else { continue };
            b.enabled = true;
            b.kind = if p.dimmer { KIND_DIMMER } else { KIND_TOGGLE };
            b.icon = p.icon;
            set_text(&mut b.name, &mut b.len, p.name.as_bytes());
            set_text(&mut b.section, &mut b.sec_len, p.section.as_bytes());
            st.favorite[st.n - 1] = p.favorite;
        }
        // a key's empty last lines are not slots
        while st.n > 0 && !st.buttons[st.n - 1].enabled {
            st.n -= 1;
        }
    }

    /// The staged picks become the controls. A control that keeps its slot, name and kind keeps its last state
    /// until its read comes.
    fn use_picks(&mut self, m: &mut Model) -> Effect {
        let before = (m.buttons, m.favorites);
        let st = &self.staged;
        let mut favorites = [proto::NO_FAVORITE; MAX_FAVORITES];
        let mut nf = 0;
        for i in 0..MAX_BUTTONS {
            if i >= st.n {
                m.buttons[i] = proto::Button::EMPTY;
                continue;
            }
            let mut b = st.buttons[i];
            if self.picks > 0 && same(&m.buttons[i], &b) {
                let old = m.buttons[i];
                (b.on, b.available) = (old.on, old.available);
                b.value = level(b.is_dimmer(), old.on, old.value);
            }
            m.buttons[i] = b;
            if st.favorite[i] && nf < MAX_FAVORITES {
                favorites[nf] = i as u8;
                nf += 1;
            }
        }
        self.picks = st.n as u8;
        self.live = (0..st.n).filter(|&i| st.buttons[i].enabled).fold(0, |l, i| l | 1 << i);
        m.favorites = favorites;
        let changed = before.1 != m.favorites || !before.0.iter().zip(&m.buttons).all(|(a, b)| same(a, b));
        if changed { Effect::Configured } else { Effect::Changed }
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

    /// The phone's answer to `storage.get`: the length, then the value.
    fn stored(id: u8, value: &[u8]) -> Vec<Vec<u8>> {
        let len = (value.len() as u16).to_le_bytes();
        let mut records: Vec<&[u8]> = std::vec![&len];
        records.extend(value.chunks(rpc::RECORD_MAX));
        answer(id, rpc::OK, &records)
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

    /// An `http.request` payload's method, URL and body.
    fn parts(p: &[u8]) -> (u8, &[u8], &[u8]) {
        let n = p[1] as usize;
        (p[0], &p[2..2 + n], &p[2 + n..])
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

    /// The storage request due now is for `key`; answer it with `value` (None: nothing stored).
    fn give(b: &mut Bridge, now: u32, m: &mut Model, key: &str, value: Option<&[u8]>) -> Effect {
        let (id, method, k) = request(b, now, m);
        assert_eq!((method, k.as_slice()), (rpc::method::STORAGE_GET, key.as_bytes()));
        feed(b, value.map_or_else(|| answer(id, rpc::OK, &[]), |v| stored(id, v)), now, m)
    }

    /// The state read due now is for `slot`; answer it with what the phone passes on.
    fn state(b: &mut Bridge, now: u32, m: &mut Model, slot: u8, code: u16, body: &[u8]) -> Effect {
        let (id, method, p) = request(b, now, m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        let (verb, url, data) = parts(&p);
        assert_eq!((verb, data), (rpc::http::GET, &b""[..]));
        let want = std::format!("$_ha$/api/states/$_e{slot}$#keep=state,attributes.brightness");
        assert_eq!(std::str::from_utf8(url).unwrap(), want);
        feed(b, http(id, code, body), now, m)
    }

    /// What the phone passes on of a state: the two kept fields.
    fn kept(s: &str, brightness: Option<u32>) -> Vec<u8> {
        match brightness {
            Some(n) => std::format!(r#"{{"state":"{s}","attributes.brightness":{n}}}"#),
            None => std::format!(r#"{{"state":"{s}"}}"#),
        }
        .into_bytes()
    }

    const PICKS: &[u8] = b"t|1|4|Galley|Kettle\nd|0|1|Den|Reading lamp\nt|1|3||Attic fan";

    /// `p1`/`p2` as given; ready for the first state read.
    fn picked(p1: &[u8], p2: Option<&[u8]>) -> (Bridge, Model) {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, PICK_KEYS[0], Some(p1));
        give(&mut b, 0, &mut m, PICK_KEYS[1], p2);
        (b, m)
    }

    /// Everything the watch sends: no address, no entity id, only placeholders.
    fn sent(p: &[u8]) -> &str {
        std::str::from_utf8(p).unwrap()
    }

    #[test]
    fn picks_parse() {
        let p = parse_pick(b"d|1|2|Den|Lamp|Left").unwrap();
        assert_eq!((p.dimmer, p.favorite, p.icon, p.section, p.name), (true, true, 2, "Den", "Lamp|Left"));
        for bad in [
            &b"x|0|1||Kettle"[..],
            b"t|2|1||Kettle",
            b"t|0|0||Kettle",
            b"t|0|5||Kettle",
            b"t|0|1|Elevenbytes|Kettle",
            b"t|0|1||Sixteen bytes ok",
            b"t|0|1||",
            b"t|0|1",
            // a line of 0.4.0, with the entity id first: saved again on the phone
            b"switch.kettle|t|0|1||Kettle",
        ] {
            assert!(parse_pick(bad).is_none(), "{}", std::string::String::from_utf8_lossy(bad));
        }
        // a name of 15 bytes is the most; Cyrillic counts two a letter
        assert!(parse_pick("t|0|1||Чайник Кухня".as_bytes()).is_none());
        assert!(parse_pick("t|0|1||Чайник".as_bytes()).is_some());
    }

    #[test]
    fn states_parse() {
        assert_eq!(parse_state(&kept("on", Some(153))), Some(State { on: true, available: true, brightness: 60 }));
        assert_eq!(parse_state(&kept("off", None)), Some(State { on: false, available: true, brightness: 0 }));
        assert_eq!(parse_state(br#"{"state":"off","attributes.brightness":null}"#).unwrap().brightness, 0);
        assert_eq!(parse_state(&kept("on", Some(255))).unwrap().brightness, 100);
        assert_eq!(parse_state(&kept("on", Some(1))).unwrap().brightness, 0);
        assert!(!parse_state(&kept("unavailable", None)).unwrap().available);
        assert!(!parse_state(&kept("unknown", None)).unwrap().available);
        // Home Assistant's whole answer, from a companion that doesn't cut it: not read
        assert!(parse_state(br#"{"entity_id":"light.x","state":"on","attributes":{}}"#).is_none());
        assert!(parse_state(br#"{"state":"on","attributes":{"brightness":3}}"#).is_none());
        assert!(parse_state(b"404: Not Found").is_none());
        assert!(parse_state(b"").is_none());
    }

    #[test]
    fn placeholders_name_each_slot() {
        for k in 0..MAX_BUTTONS as u8 {
            assert_eq!(&entity(k)[..5], std::format!("$_e{k}$").as_bytes());
        }
    }

    #[test]
    fn nothing_picked_says_set_up_and_asks_again() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        assert_eq!(give(&mut b, 0, &mut m, PICK_KEYS[0], None), Effect::Changed);
        assert_eq!((m.note, m.connected), (Some(note::SETUP), false));
        assert!(b.poll(AGAIN_MS - 1, &mut m).is_none());
        give(&mut b, AGAIN_MS, &mut m, PICK_KEYS[0], None);
    }

    #[test]
    fn picks_then_their_states_then_a_tap_that_waits_for_the_read() {
        let (mut b, mut m) = picked(PICKS, None);
        assert_eq!((m.buttons[0].label(), m.buttons[0].section_label()), ("Kettle", "Galley"));
        assert_eq!(m.buttons[0].icon, proto::ICON_DEVICE);
        assert!(m.buttons[1].is_dimmer() && m.buttons[1].icon == proto::ICON_LIGHT_BULB);
        assert_eq!(m.buttons[2].icon, proto::ICON_FAN);
        assert!(!m.buttons[3].enabled);
        assert_eq!(&m.favorites[..3], &[0, 2, proto::NO_FAVORITE]);
        assert!(!m.connected, "connected once a state came");

        state(&mut b, 0, &mut m, 0, 200, &kept("on", None));
        assert!(m.connected && m.note.is_none() && m.buttons[0].on);
        state(&mut b, 0, &mut m, 1, 200, &kept("on", Some(102)));
        assert_eq!(m.buttons[1].value, 40);
        state(&mut b, 0, &mut m, 2, 404, b"");
        assert!(!m.buttons[2].available);
        // the round is over: the next in REFRESH_MS
        assert!(b.poll(REFRESH_MS - 1, &mut m).is_none());
        state(&mut b, REFRESH_MS, &mut m, 0, 200, &kept("on", None));

        // tap the kettle off: the card is busy until a read shows Home Assistant's state
        let t = REFRESH_MS + 1;
        assert!(b.command(m.toggle_frame(0, 7).unwrap(), t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        let (verb, url, body) = parts(&p);
        assert_eq!((verb, sent(url)), (rpc::http::POST, "$_ha$/api/services/homeassistant/turn_off#keep="));
        assert_eq!(sent(body), r#"{"entity_id":"$_e0$"}"#);
        assert_eq!(feed(&mut b, http(id, 200, b""), t, &mut m), Effect::Changed);
        assert!(m.pending == Some(0) && m.buttons[0].on, "not shown off before the read");
        assert!(b.poll(t + AFTER_COMMAND_MS - 1, &mut m).is_none());
        // Home Assistant says it is still on (the switch refused): the watch shows that
        state(&mut b, t + AFTER_COMMAND_MS, &mut m, 0, 200, &kept("on", None));
        assert!(m.pending.is_none() && m.buttons[0].on && m.error.is_none());
        assert!(b.poll(t + AFTER_COMMAND_MS + REFRESH_MS - 1, &mut m).is_none());

        // dim the lamp to 25 %
        let t = t + 60_000;
        assert!(b.command(m.brightness_frame(1, 25, 8).unwrap(), t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        let (_, url, body) = parts(&p);
        assert_eq!(sent(url), "$_ha$/api/services/light/turn_on#keep=");
        assert_eq!(sent(body), r#"{"entity_id":"$_e1$","brightness_pct":25}"#);
        feed(&mut b, http(id, 200, b""), t, &mut m);
        assert_eq!(m.pending, Some(1));
        state(&mut b, t + AFTER_COMMAND_MS, &mut m, 1, 200, &kept("on", Some(64)));
        assert!(m.pending.is_none() && m.buttons[1].value == 25);

        // the fan back on
        let t = t + 60_000;
        assert!(b.command(m.toggle_frame(2, 9).unwrap(), t, &m));
        let (_, _, p) = request(&mut b, t, &mut m);
        assert_eq!(sent(parts(&p).1), "$_ha$/api/services/homeassistant/turn_on#keep=");
        assert_eq!(sent(parts(&p).2), r#"{"entity_id":"$_e2$"}"#);
    }

    #[test]
    fn a_failed_service_call_is_an_error_not_a_state() {
        let (mut b, mut m) = picked(b"t|0|4||Kettle", None);
        state(&mut b, 0, &mut m, 0, 200, &kept("off", None));
        assert!(b.command(m.toggle_frame(0, 3).unwrap(), 10, &m));
        let (id, _, _) = request(&mut b, 10, &mut m);
        assert_eq!(feed(&mut b, http(id, 500, b""), 10, &mut m), Effect::Error(1));
        assert!(m.pending.is_none() && !m.buttons[0].on && m.error == Some(1));
    }

    #[test]
    fn picks_span_both_keys_and_a_bad_line_keeps_the_others_in_their_slots() {
        let p1 = b"t|0|4||A\nt|0|4||B\nt|0|9||Bad\nt|0|4||C\nt|0|4||D";
        let (mut b, mut m) = picked(p1, Some(b"t|0|4||E\nt|1|4||F"));
        let names: Vec<&str> = m.buttons.iter().map(|b| b.label()).collect();
        assert_eq!(&names[..7], ["A", "B", "", "C", "D", "E", "F"]);
        assert!(!m.buttons[2].enabled && m.favorites[0] == 6);
        // slot 2 is never read and can't be tapped; C is still slot 3, so still `$_e3$`
        state(&mut b, 0, &mut m, 0, 200, &kept("on", None));
        state(&mut b, 0, &mut m, 1, 200, &kept("on", None));
        state(&mut b, 0, &mut m, 3, 200, &kept("on", None));
        assert!(m.toggle_frame(2, 1).map_or(true, |f| !b.command(f, 1, &m)));
        // nothing usable: say so
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, PICK_KEYS[0], Some(b"switch.x|t|0|1||X"));
        assert_eq!(give(&mut b, 0, &mut m, PICK_KEYS[1], None), Effect::Changed);
        assert_eq!(m.note, Some(note::BAD_PICKS));
    }

    #[test]
    fn saved_settings_are_read_again() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, 0, 200, &kept("on", None));
        assert_eq!(b.reply(CHANGED, 5, &mut m), Effect::Ignored);
        give(&mut b, 5, &mut m, PICK_KEYS[0], Some(b"t|0|4|Galley|Kettle"));
        assert_eq!(give(&mut b, 5, &mut m, PICK_KEYS[1], None), Effect::Configured);
        assert!(m.buttons[0].on, "the same control keeps its state until its read");
        assert!(!m.buttons[1].enabled && m.favorites[0] == proto::NO_FAVORITE);
        // with a tap in flight the service call finishes first
        state(&mut b, 5, &mut m, 0, 200, &kept("on", None));
        assert!(b.command(m.toggle_frame(0, 1).unwrap(), 6, &m));
        let (id, _, _) = request(&mut b, 6, &mut m);
        b.reply(CHANGED, 7, &mut m);
        feed(&mut b, http(id, 200, b""), 8, &mut m);
        state(&mut b, 8 + AFTER_COMMAND_MS, &mut m, 0, 200, &kept("off", None));
        assert!(m.pending.is_none() && !m.buttons[0].on);
    }

    #[test]
    fn picks_taken_off_leave_the_watch_at_once() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, 0, 200, &kept("on", None));
        b.reply(CHANGED, 5, &mut m);
        assert_eq!(give(&mut b, 5, &mut m, PICK_KEYS[0], None), Effect::Configured);
        assert!(m.buttons.iter().all(|b| !b.enabled) && m.favorites[0] == proto::NO_FAVORITE && b.picks == 0);
        assert_eq!(m.note, Some(note::SETUP));
        assert!(m.toggle_frame(0, 1).is_none());
    }

    #[test]
    fn a_bad_token_on_a_state_read() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, 0, 401, b"");
        assert_eq!((m.note, m.connected), (Some(note::TOKEN), false));
        let (_, method, _) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(method, rpc::method::STORAGE_GET);
    }

    #[test]
    fn a_phone_that_cant_fill_the_slots_asks_for_a_save() {
        // no address or entity saved for a slot, or a companion without phone-only values: BAD_REQUEST
        let (mut b, mut m) = picked(PICKS, None);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::BAD_REQUEST, &[]), 0, &mut m);
        assert_eq!((m.note, m.connected), (Some(note::BAD_PICKS), false));
        give(&mut b, REFRESH_MS, &mut m, PICK_KEYS[0], Some(PICKS));
    }

    #[test]
    fn refused_host() {
        let (mut b, mut m) = picked(PICKS, None);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::ASK, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::ALLOW));
        give(&mut b, AGAIN_MS, &mut m, PICK_KEYS[0], Some(PICKS));
        let (mut b, mut m) = picked(PICKS, None);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::DENIED, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::DENIED));
    }

    #[test]
    fn home_assistant_out_of_reach_is_not_the_phone() {
        let (mut b, mut m) = picked(PICKS, None);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::UNAVAILABLE, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::UNREACHABLE));
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, 0, 502, b"");
        assert_eq!(m.note, Some(note::NO_HA));
    }

    #[test]
    fn every_note_fits_the_widget_card() {
        for n in [note::SETUP, note::ALLOW, note::DENIED, note::OFFLINE, note::UNREACHABLE, note::TOKEN, note::NO_HA,
                  note::BAD_PICKS] {
            assert!(n.len() <= 39 && n.is_ascii(), "{n}");
        }
    }

    #[test]
    fn a_slow_phone_keeps_the_next_tap_and_a_silent_one_cancels() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, 0, 200, &kept("off", None));
        state(&mut b, 0, &mut m, 1, 200, &kept("off", None));
        state(&mut b, 0, &mut m, 2, 200, &kept("off", None));
        let t = 1_000;
        b.poll(t, &mut m);
        assert!(b.command(m.toggle_frame(1, 20).unwrap(), t, &m));
        let (id, _, _) = request(&mut b, t, &mut m);
        assert!(m.toggle_frame(1, 21).is_none(), "queued behind the open call");
        assert!(b.poll(t + rpc::RETRY_MS + 1_000, &mut m).is_none());
        assert!(m.pending.is_some() && m.later.is_some() && m.connected);
        feed(&mut b, http(id, 200, b""), t + 6_000, &mut m);
        assert!(m.pending.is_some(), "until the read");
        state(&mut b, t + 6_000 + AFTER_COMMAND_MS, &mut m, 1, 200, &kept("on", Some(255)));
        assert!(m.pending.is_none());
        assert_eq!(m.take_later(22), Some([b'H', b'1', proto::TOGGLE, 22, 1, 0]));
        // one the phone never answers is given up after COMMAND_WAIT_MS
        let t = t + 10_000;
        assert!(b.command([b'H', b'1', proto::TOGGLE, 22, 1, 0], t, &m));
        request(&mut b, t, &mut m);
        assert!(b.poll(t + rpc::RETRY_MS, &mut m).is_none(), "a service call gets the phone's 8 s");
        assert!(b.poll(t + COMMAND_WAIT_MS + 1, &mut m).is_some());
        assert!(m.pending.is_none() && !m.connected && m.note == Some(note::OFFLINE));
    }

    #[test]
    fn no_request_carries_anything_but_placeholders() {
        let (mut b, mut m) = picked(PICKS, None);
        for k in 0..3 {
            let (id, _, p) = request(&mut b, 0, &mut m);
            let (_, url, _) = parts(&p);
            assert!(sent(url).starts_with("$_ha$/") && !sent(url).contains("https") && !sent(url).contains("light."));
            feed(&mut b, http(id, 200, &kept("off", None)), 0, &mut m);
            let _ = k;
        }
    }
}
