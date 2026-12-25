//! Home Assistant through FMC Companion: the watch calls Home Assistant's REST API itself with `http.request`,
//! so the phone needs no app of its own.
//!
//! - The address comes from the app's storage on the phone, key [`URL_KEY`] (`https://...`, no path). The user
//!   sets it on the app's settings page in FMC Companion; nothing is typed on the watch.
//! - The token never reaches the watch: the settings page saves it as a header (`Authorization: Bearer ...`) for
//!   the address's host, and the phone adds it to every request to that host.
//! - The controls are the user's picks from that page, keys [`PICK_KEYS`], five lines each
//!   (`entity|kind|favorite|icon|section|name`, [`parse_pick`]). Each one's state is `GET /api/states/<entity>`,
//!   which a token of any Home Assistant user may read.
//! - With nothing picked, the controls are the entities with the Home Assistant label `watch` (at most 10, sorted
//!   by entity id; `watch_fav` marks the favorites), all in one `POST /api/template` ([`TEMPLATE`]). Home Assistant
//!   answers templates for admin users only.
//! - A tap is `POST /api/services/...` for that entity. The row stays busy until the next read of that entity
//!   shows what Home Assistant did.
//!
//! The rest of the app still speaks `proto`'s frames: [`Bridge::command`] takes the frame a tap made and the
//! answers come back as the frames the Android companion would have sent, so `proto::Model` and the screens are
//! unchanged.

use crate::proto::{self, Effect, Model, KIND_DIMMER, KIND_TOGGLE, MAX_BUTTONS, MAX_FAVORITES, NAME_MAX, SECTION_MAX};
use companion_rpc as rpc;

/// The app's storage key on the phone that holds the Home Assistant address.
pub const URL_KEY: &str = "ha.url";
/// The picked controls: up to [`PICKS_PER_KEY`] lines in each key, the first key first. No first key: the labels.
pub const PICK_KEYS: [&str; 2] = ["ha.p1", "ha.p2"];
pub const PICKS_PER_KEY: usize = 5;
/// The address, at most: a service call's URL is this plus the longest path (36 bytes).
pub const URL_MAX: usize = 200;
/// The longest URL the phone takes: `http.request` gives its length one byte.
pub const REQUEST_URL_MAX: usize = 255;
/// A state read is the address, this, and the entity id, together at most [`REQUEST_URL_MAX`].
pub const STATES_PATH: &str = "/api/states/";
/// The longest entity id the watch keeps.
pub const ENTITY_MAX: usize = 64;
/// The largest body an answer brings: its head and 31 records. Companions from before 2026-12-22 stop at 2048
/// bytes; both answer `TOO_LARGE` above their limit.
pub const BODY_MAX: usize = 31 * rpc::RECORD_MAX;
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
/// The phone's word that the user saved the settings page (companion docs/miniapp-rpc.md, "Settings changed").
pub const CHANGED: &[u8] = b"R1C";

/// The body of `POST /api/template`. One line per entity labelled `watch`:
/// `kind|on|available|brightness|favorite|area|name|entity_id`, kind `d` (a light that dims) or `t`. Names are cut
/// to 15 characters and areas to 10, `|` and line breaks in them replaced, and ids over [`ENTITY_MAX`] left out,
/// so ten lines stay under the 2048 bytes every companion answers (at most 179 bytes a line).
pub const TEMPLATE: &str = concat!(
    r#"{"template":"{% for e in (label_entities('watch')|reject('search','.{65}')|sort)[:10] %}"#,
    r#"{% set s=states(e) %}{% set c=state_attr(e,'supported_color_modes') or [] %}"#,
    r#"{{'d' if e[:6]=='light.' and c|reject('eq','onoff')|list|count>0 else 't'}}|"#,
    r#"{{1 if s=='on' else 0}}|{{0 if s in ['unavailable','unknown'] else 1}}|"#,
    r#"{{((state_attr(e,'brightness') or 0)/2.55)|round|int}}|{{1 if e in label_entities('watch_fav') else 0}}|"#,
    r#"{{(area_name(e) or '')[:10]|replace('|','/')|replace('\\n',' ')}}|"#,
    r#"{{(state_attr(e,'friendly_name') or e)[:15]|replace('|','/')|replace('\\n',' ')}}|{{e}}\n{% endfor %}"}"#
);

/// What the status row (and the widget card, up to 39 bytes) says while there is no working link. The app's
/// settings page in FMC Companion explains each.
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
    /// 401 or 403 on a state read: no token, or a wrong one.
    pub const TOKEN: &str = "Check the token";
    /// 401 or 403 on the labels' template: a wrong token, or one of a user who isn't an admin.
    pub const TOKEN_OR_PICK: &str = "Check the token or pick controls";
    /// Any other answer: another code, or a reply too large.
    pub const NO_HA: &str = "Home Assistant error";
    /// Nothing picked, and no entity has the label `watch`.
    pub const EMPTY: &str = "Pick controls in FMC Companion";
    /// Picks are stored, but none the watch can use.
    pub const BAD_PICKS: &str = "Save the controls again";
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Url,
    /// `storage.get` of `PICK_KEYS[k]`.
    Pick(u8),
    /// The labels' template.
    Fetch,
    /// `GET /api/states/<entity>` of control `k`.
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

/// The request being sent, part by part: the outbox holds 4 messages and a template is 8 parts.
struct Out {
    payload: [u8; rpc::JOINED_MAX],
    len: usize,
    method: u8,
    id: u8,
    next: u8,
    total: u8,
}

/// An entity id the watch keeps: [`valid_entity`], so only `a-z 0-9 _ .`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Entity {
    id: [u8; ENTITY_MAX],
    len: u8,
}

impl Entity {
    const NONE: Entity = Entity { id: [0; ENTITY_MAX], len: 0 };

    fn new(id: &[u8]) -> Entity {
        let mut e = Entity::NONE;
        e.id[..id.len()].copy_from_slice(id);
        e.len = id.len() as u8;
        e
    }

    fn bytes(&self) -> &[u8] {
        &self.id[..self.len as usize]
    }
}

/// The picks read so far from [`PICK_KEYS`], until the last key is in.
struct Staged {
    buttons: [proto::Button; MAX_BUTTONS],
    entities: [Entity; MAX_BUTTONS],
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
    url: [u8; URL_MAX],
    url_len: usize,
    entities: [Entity; MAX_BUTTONS],
    /// How many controls were picked; 0: the labels.
    picks: u8,
    staged: Staged,
    confirm: Option<Confirm>,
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

/// One picked control: `entity|kind|favorite|icon|section|name`, kind `d` (dims; lights only) or `t`, favorite
/// `0` or `1`, icon `0`-`4` (`proto::ICON_*`), the section up to 10 bytes and without `|`, the name up to 15 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pick<'a> {
    pub entity: &'a [u8],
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

/// Home Assistant's own rule for an entity id (`VALID_ENTITY_ID` in homeassistant/core.py): `domain.object_id`, each
/// of `a-z 0-9 _`, neither starting nor ending with `_`, and no `__` anywhere. Plus the watch's [`ENTITY_MAX`]. So
/// a valid id needs no escaping in a JSON string or a URL path.
pub fn valid_entity(e: &[u8]) -> bool {
    let part = |p: &[u8]| {
        !p.is_empty()
            && p[0] != b'_'
            && p[p.len() - 1] != b'_'
            && p.iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    };
    let Some(dot) = e.iter().position(|&c| c == b'.') else { return false };
    e.len() <= ENTITY_MAX && part(&e[..dot]) && part(&e[dot + 1..]) && !e.windows(2).any(|w| w == b"__")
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
    if !valid_entity(entity) {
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

/// One line of a pick key ([`Pick`]). `url_len`: the stored address's, so that its state read fits the phone's URL.
pub fn parse_pick(l: &[u8], url_len: usize) -> Option<Pick<'_>> {
    let mut f = l.splitn(6, |&c| c == b'|');
    let entity = f.next()?;
    if !valid_entity(entity) || url_len + STATES_PATH.len() + entity.len() > REQUEST_URL_MAX {
        return None;
    }
    let dimmer = match f.next()? {
        b"d" if entity.starts_with(b"light.") => true,
        b"d" | b"t" => false,
        _ => return None,
    };
    let favorite = flag(f.next()?)?;
    let icon = match f.next()? {
        [d @ b'0'..=b'4'] => d - b'0',
        _ => return None,
    };
    let section = core::str::from_utf8(f.next()?).ok()?;
    let name = core::str::from_utf8(f.next()?).ok()?;
    if section.len() > SECTION_MAX || name.len() > NAME_MAX || name.is_empty() {
        return None;
    }
    Some(Pick { entity, dimmer, favorite, icon, section, name })
}

/// The answer to `GET /api/states/<entity>`: Home Assistant's compact JSON, `{"entity_id":"…","state":"…",
/// "attributes":{…},…}` in that order. The id must be the one asked for. `on` for `on`; `unavailable` and
/// `unknown` are not available. The brightness is Home Assistant's 0-255 as percent.
pub fn parse_state(body: &[u8], entity: &[u8]) -> Option<State> {
    let rest = body.strip_prefix(b"{\"entity_id\":\"")?.strip_prefix(entity)?.strip_prefix(b"\",\"state\":\"")?;
    let end = rest.iter().position(|&c| c == b'"')?;
    let s = &rest[..end];
    let key = b"\"brightness\":";
    // a key, not text inside a value: in a value a quote comes escaped, so never right after `{` or `,`
    let brightness = (1..rest.len())
        .find(|&i| rest[i..].starts_with(key) && matches!(rest[i - 1], b'{' | b','))
        .map(|i| {
            let n = rest[i + key.len()..].iter().take_while(|c| c.is_ascii_digit()).take(3);
            let b = n.fold(0u32, |v, d| v * 10 + (d - b'0') as u32).min(255);
            ((b * 200 + 255) / 510) as u8
        })
        .unwrap_or(0);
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

/// The names, kinds, sections, icons and favorites changed: the caller saves them.
fn configured(before: &([proto::Button; MAX_BUTTONS], [u8; MAX_FAVORITES]), m: &Model) -> bool {
    let same = |a: &proto::Button, b: &proto::Button| {
        (a.enabled, a.kind, a.icon, a.len, a.name, a.sec_len, a.section)
            == (b.enabled, b.kind, b.icon, b.len, b.name, b.sec_len, b.section)
    };
    before.1 != m.favorites || !before.0.iter().zip(&m.buttons).all(|(a, b)| same(a, b))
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
            entities: [Entity::NONE; MAX_BUTTONS],
            picks: 0,
            staged: Staged {
                buttons: [proto::Button::EMPTY; MAX_BUTTONS],
                entities: [Entity::NONE; MAX_BUTTONS],
                favorite: [false; MAX_BUTTONS],
                n: 0,
            },
            confirm: None,
        }
    }

    /// Start (or start over): read the address and the picks, then the states.
    pub fn start(&mut self, now: u32, m: &mut Model) {
        if m.note.is_none() && !m.connected {
            m.note = Some(note::OFFLINE);
        }
        self.begin(Op::Url, now, 0);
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

    /// How control `k`'s state is read: on its own, or with all of them in the labels' template.
    fn read_op(&self, k: u8) -> Op {
        if self.picks > 0 { Op::State(k) } else { Op::Fetch }
    }

    /// A frame from `Model::toggle_frame`, `brightness_frame` or `take_later`: start its service call now (an
    /// open read is dropped). False when there is no link; the caller cancels the command.
    pub fn command(&mut self, frame: [u8; 6], now: u32, m: &Model) -> bool {
        let slot = frame[4];
        if !m.connected || slot as usize >= MAX_BUTTONS || self.entities[slot as usize].len == 0 {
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
                self.op = Op::Url;
            }
        }
        if matches!(self.op, Op::Command { .. }) {
            self.call.after(now, COMMAND_WAIT_MS);
        }
        self.body.clear();
        match self.op {
            Op::Url => rpc::storage_get(id, URL_KEY),
            Op::Pick(k) => rpc::storage_get(id, PICK_KEYS[k as usize]),
            Op::Fetch => self.build(id, rpc::http::POST, &[b"/api/template"], TEMPLATE.as_bytes()),
            Op::State(k) => {
                let e = self.entities[k as usize];
                self.build(id, rpc::http::GET, &[STATES_PATH.as_bytes(), e.bytes()], &[])
            }
            Op::Command { slot, on, value, level, .. } => {
                let e = self.entities[slot as usize];
                let mut body = [0u8; ENTITY_MAX + 48];
                let mut n = 0;
                let mut put = |b: &[u8]| {
                    body[n..n + b.len()].copy_from_slice(b);
                    n += b.len();
                };
                // the id passed `valid_entity`: nothing in it needs escaping
                put(b"{\"entity_id\":\"");
                put(e.bytes());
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
                self.build(id, rpc::http::POST, &[path], &body[..n])
            }
        }
    }

    /// The request to the stored address plus `path` (its pieces joined).
    fn build(&mut self, id: u8, method: u8, path: &[&[u8]], body: &[u8]) -> Option<rpc::Msg> {
        let mut url = [0u8; REQUEST_URL_MAX];
        let base = self.url().trim_end_matches('/');
        let mut n = base.len();
        url.get_mut(..n)?.copy_from_slice(base.as_bytes());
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
            // the settings page saved: read the address and the picks again (a service call in flight goes first)
            self.resume(now, m);
            return Effect::Ignored;
        }
        let http = !matches!(self.op, Op::Url | Op::Pick(_));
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
            Op::Url => {
                let body = &self.body.buf[..n];
                let ok = body.starts_with(b"https://") && n <= URL_MAX && core::str::from_utf8(body).is_ok();
                if code.is_none() || !ok {
                    // something is stored that isn't a usable https:// address: say which, not "Set up"
                    let why = if code.is_none() {
                        note::SETUP
                    } else if n > URL_MAX {
                        note::TOO_LONG
                    } else {
                        note::BAD_ADDRESS
                    };
                    self.begin(Op::Url, now, AGAIN_MS);
                    return self.down(why, m);
                }
                self.url[..n].copy_from_slice(body);
                self.url_len = n;
                self.staged.n = 0;
                self.begin(Op::Pick(0), now, 0);
                Effect::Ignored
            }
            Op::Pick(k) => {
                if code.is_none() && k == 0 {
                    // nothing picked: the labels. Picks shown until now go at once (`staged` is empty), so a
                    // template Home Assistant refuses doesn't leave controls on screen that were taken off the watch.
                    self.begin(Op::Fetch, now, 0);
                    return if self.picks > 0 { self.use_picks(m) } else { Effect::Ignored };
                }
                if code.is_some() {
                    self.stage(n);
                }
                if (k as usize + 1) < PICK_KEYS.len() {
                    self.begin(Op::Pick(k + 1), now, 0);
                    return Effect::Ignored;
                }
                if self.staged.n == 0 {
                    self.begin(Op::Url, now, REFRESH_MS);
                    return self.down(note::BAD_PICKS, m);
                }
                self.begin(Op::State(0), now, 0);
                self.use_picks(m)
            }
            Op::State(k) => {
                let e = self.entities[k as usize];
                let read = match code {
                    Some(200) => parse_state(&self.body.buf[..n], e.bytes()),
                    // renamed or deleted in Home Assistant
                    Some(404) => Some(State { on: false, available: false, brightness: 0 }),
                    Some(401) | Some(403) => {
                        self.begin(Op::Url, now, REFRESH_MS);
                        return self.down(note::TOKEN, m);
                    }
                    _ => {
                        self.begin(Op::Url, now, REFRESH_MS);
                        return self.down(note::NO_HA, m);
                    }
                };
                let s = read.unwrap_or(State { on: false, available: false, brightness: 0 });
                self.next_state(k, now);
                self.show(k, s.on, level(m.buttons[k as usize].is_dimmer(), s.on, s.brightness), s.available, m)
            }
            Op::Fetch => {
                self.begin(Op::Fetch, now, REFRESH_MS);
                match code {
                    Some(200) => {
                        let e = configure(&self.body.buf[..n], &mut self.entities, m);
                        if let Some(c) = self.confirm.take() {
                            m.settle(c.slot as usize);
                        }
                        e
                    }
                    // the address again first: one changed on the phone counts without reopening the app
                    Some(401) | Some(403) => {
                        self.begin(Op::Url, now, REFRESH_MS);
                        self.down(note::TOKEN_OR_PICK, m)
                    }
                    _ => {
                        self.begin(Op::Url, now, REFRESH_MS);
                        self.down(note::NO_HA, m)
                    }
                }
            }
            Op::Command { seq, slot, on, value, .. } => {
                if !matches!(code, Some(200..=299)) {
                    self.begin(self.read_op(0), now, AFTER_COMMAND_MS);
                    m.apply(&[b'H', b'1', proto::ERROR, seq, if code == Some(401) { 41 } else { 1 }]);
                    return Effect::Error(1);
                }
                // it ran; the row stays busy until a read of it shows the result
                m.apply(&[b'H', b'1', proto::ACK, seq]);
                self.confirm = Some(Confirm { slot, on, value });
                self.begin(self.read_op(slot), now, AFTER_COMMAND_MS);
                Effect::Changed
            }
        }
    }

    /// After control `k`'s read: the next control at once, or all of them again in [`REFRESH_MS`]. A read that
    /// confirmed a command starts the round over later.
    fn next_state(&mut self, k: u8, now: u32) {
        let confirmed = self.confirm.is_some_and(|c| c.slot == k);
        if !confirmed && k + 1 < self.picks {
            self.begin(Op::State(k + 1), now, 0);
        } else {
            self.begin(Op::State(0), now, REFRESH_MS);
        }
    }

    /// Control `k`'s state as a read showed it; a command waiting for this read is over.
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
            // a state too long for the phone to pass on (a light with a long list of effects): the watch
            // can't see it, so it shows what the last command asked for
            (Op::State(k), rpc::TOO_LARGE) => {
                let b = m.buttons[k as usize];
                let (on, value) = match self.confirm {
                    Some(c) if c.slot == k => (c.on, level(b.is_dimmer(), c.on, c.value)),
                    _ => (b.on, b.value),
                };
                self.next_state(k, now);
                return self.show(k, on, value, true, m);
            }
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
            rpc::BAD_REQUEST if matches!(self.op, Op::Url | Op::Pick(_)) => (note::SETUP, AGAIN_MS),
            rpc::UNAVAILABLE => (note::UNREACHABLE, REFRESH_MS),
            _ => (note::OFFLINE, REFRESH_MS),
        };
        // every retry reads the address first, so a fix on the phone counts without reopening the app
        self.begin(Op::Url, now, again);
        self.down(why, m)
    }

    fn down(&mut self, why: &'static str, m: &mut Model) -> Effect {
        let changed = m.note != Some(why) || m.connected;
        m.mark_disconnected();
        self.confirm = None;
        m.note = Some(why);
        if changed { Effect::Changed } else { Effect::Ignored }
    }

    /// The first [`PICKS_PER_KEY`] lines of a pick key (`self.body.buf[..n]`), after the ones read so far; a line
    /// the watch can't use is left out.
    fn stage(&mut self, n: usize) {
        let st = &mut self.staged;
        for l in self.body.buf[..n].split(|&c| c == b'\n').take(PICKS_PER_KEY) {
            let Some(p) = parse_pick(l, self.url_len) else { continue };
            if st.n == MAX_BUTTONS {
                break;
            }
            let b = &mut st.buttons[st.n];
            *b = proto::Button::EMPTY;
            b.enabled = true;
            b.kind = if p.dimmer { KIND_DIMMER } else { KIND_TOGGLE };
            b.icon = p.icon;
            set_text(&mut b.name, &mut b.len, p.name.as_bytes());
            set_text(&mut b.section, &mut b.sec_len, p.section.as_bytes());
            st.entities[st.n] = Entity::new(p.entity);
            st.favorite[st.n] = p.favorite;
            st.n += 1;
        }
    }

    /// The staged picks become the controls. A control that keeps its entity and slot keeps its last state
    /// until its read comes.
    fn use_picks(&mut self, m: &mut Model) -> Effect {
        let before = (m.buttons, m.favorites);
        let st = &self.staged;
        let mut favorites = [proto::NO_FAVORITE; MAX_FAVORITES];
        let mut nf = 0;
        for i in 0..MAX_BUTTONS {
            if i >= st.n {
                m.buttons[i] = proto::Button::EMPTY;
                self.entities[i] = Entity::NONE;
                continue;
            }
            let kept = self.picks > 0 && self.entities[i] == st.entities[i];
            let mut b = st.buttons[i];
            if kept {
                let old = m.buttons[i];
                (b.on, b.available) = (old.on, old.available);
                b.value = level(b.is_dimmer(), old.on, old.value);
            }
            m.buttons[i] = b;
            self.entities[i] = st.entities[i];
            if st.favorite[i] && nf < MAX_FAVORITES {
                favorites[nf] = i as u8;
                nf += 1;
            }
        }
        self.picks = st.n as u8;
        m.favorites = favorites;
        if configured(&before, m) { Effect::Configured } else { Effect::Changed }
    }
}

/// The template's answer: the controls, their states, the favorites. `Configured` when the names, kinds,
/// sections or favorites changed (the caller saves them), else `Changed`.
fn configure(body: &[u8], entities: &mut [Entity; MAX_BUTTONS], m: &mut Model) -> Effect {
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
        b.value = level(line.dimmer, line.on, line.brightness);
        set_text(&mut b.name, &mut b.len, line.name.as_bytes());
        set_text(&mut b.section, &mut b.sec_len, line.area.as_bytes());
        entities[i] = Entity::new(line.entity.as_bytes());
        if line.favorite && nf < MAX_FAVORITES {
            favorites[nf] = i as u8;
            nf += 1;
        }
        i += 1;
    }
    for k in i..MAX_BUTTONS {
        m.buttons[k] = proto::Button::EMPTY;
        entities[k] = Entity::NONE;
    }
    m.favorites = favorites;
    m.connected = true;
    m.note = if i == 0 { Some(note::EMPTY) } else { None };
    if m.pending.is_none() {
        m.error = None;
    }
    if configured(&before, m) { Effect::Configured } else { Effect::Changed }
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

    /// The state read due now is for `entity`; answer it.
    fn state(b: &mut Bridge, now: u32, m: &mut Model, entity: &str, code: u16, body: &[u8]) -> Effect {
        let (id, method, p) = request(b, now, m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        let (verb, url, data) = parts(&p);
        assert_eq!((verb, data), (rpc::http::GET, &b""[..]));
        assert_eq!(url, [&b"https://ha.example.net/api/states/"[..], entity.as_bytes()].concat());
        feed(b, http(id, code, body), now, m)
    }

    /// Home Assistant's answer for one entity, as `GET /api/states/<id>` gives it.
    fn json(entity: &str, s: &str, attributes: &str) -> Vec<u8> {
        std::format!(
            r#"{{"entity_id":"{entity}","state":"{s}","attributes":{{{attributes}}},"last_changed":"2026-12-25T08:00:00+00:00","context":{{"id":"x","parent_id":null,"user_id":null}}}}"#
        )
        .into_bytes()
    }

    const LABELLED: &[u8] = b"t|1|1|0|1|Kitchen|Coffee|switch.coffee\nd|1|1|60|0|Kitchen|Ceiling|light.ceiling\nt|0|0|0|1||Fan|fan.hall\n";
    const PICKS: &[u8] = b"switch.kettle|t|1|0|Galley|Kettle\nlight.reading_lamp|d|0|1|Den|Reading lamp\nfan.attic|t|1|3||Attic fan";

    /// Address read, `p1`/`p2` as given; ready for the first state read.
    fn picked(p1: &[u8], p2: Option<&[u8]>) -> (Bridge, Model) {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(b"https://ha.example.net/"));
        give(&mut b, 0, &mut m, PICK_KEYS[0], Some(p1));
        give(&mut b, 0, &mut m, PICK_KEYS[1], p2);
        (b, m)
    }

    #[test]
    fn entity_ids_follow_home_assistant() {
        for ok in ["light.kitchen", "switch.a1", "sensor.x_y", "a.b", "light.0"] {
            assert!(valid_entity(ok.as_bytes()), "{ok}");
        }
        for bad in [
            "", "light", ".x", "x.", "light.Kitchen", "light.a.b", "light._a", "light.a_", "_l.a", "li__ght.a",
            "light.a__b", "light.a b", "light.\"a", "light.a\\", "light.a/b", "light.a?b", "light.a%20", "light.ä",
            "light.a\"},\"x\":\"", "light.a\n",
        ] {
            assert!(!valid_entity(bad.as_bytes()), "{bad:?}");
        }
        let long = [&b"light."[..], &[b'a'; ENTITY_MAX - 6]].concat();
        assert!(valid_entity(&long));
        assert!(!valid_entity(&[long.as_slice(), b"a"].concat()));
    }

    #[test]
    fn lines_parse() {
        let l = parse_line(b"d|1|1|60|0|Living|Room|Lamp|Big|light.lamp").unwrap();
        assert!(l.dimmer && l.on && l.available && !l.favorite);
        assert_eq!((l.brightness, l.area, l.name, l.entity), (60, "Living", "Room|Lamp|Big", "light.lamp"));
        assert!(parse_line(b"x|1|1|0|0|a|b|c.d").is_none());
        assert!(parse_line(b"t|1|1|0|0|a|b|nodot").is_none());
        assert!(parse_line(b"t|1|1|0|0|a|b|light.A").is_none());
        assert!(parse_line(b"t|2|1|0|0|a|b|c.d").is_none());
        assert!(parse_line(b"").is_none());
    }

    #[test]
    fn picks_parse() {
        let p = parse_pick(b"light.reading_lamp|d|1|2|Den|Lamp|Left", 23).unwrap();
        assert_eq!((p.entity, p.dimmer, p.favorite, p.icon, p.section, p.name), (&b"light.reading_lamp"[..], true, true, 2, "Den", "Lamp|Left"));
        // only a light dims
        assert!(!parse_pick(b"switch.kettle|d|0|0||Kettle", 23).unwrap().dimmer);
        for bad in [
            &b"switch.Kettle|t|0|0||Kettle"[..],
            b"switch.kettle|x|0|0||Kettle",
            b"switch.kettle|t|2|0||Kettle",
            b"switch.kettle|t|0|5||Kettle",
            b"switch.kettle|t|0|0|Elevenbytes|Kettle",
            b"switch.kettle|t|0|0||Sixteen bytes ok",
            b"switch.kettle|t|0|0||",
            b"switch.kettle|t|0|0",
        ] {
            assert!(parse_pick(bad, 23).is_none(), "{}", std::string::String::from_utf8_lossy(bad));
        }
        // a name of 15 bytes is the most; Cyrillic counts two a letter
        assert!(parse_pick("switch.k|t|0|0||Чайник Кухня".as_bytes(), 23).is_none());
        assert!(parse_pick("switch.k|t|0|0||Чайник".as_bytes(), 23).is_some());
        // the state read's URL must fit the phone's 255 bytes
        let id = [&b"switch."[..], &[b'k'; 40]].concat();
        let line = [id.as_slice(), b"|t|0|0||K"].concat();
        assert!(parse_pick(&line, REQUEST_URL_MAX - STATES_PATH.len() - id.len()).is_some());
        assert!(parse_pick(&line, REQUEST_URL_MAX - STATES_PATH.len() - id.len() + 1).is_none());
    }

    #[test]
    fn states_parse() {
        let s = parse_state(&json("light.reading_lamp", "on", r#""supported_color_modes":["brightness"],"brightness":153,"friendly_name":"Reading lamp""#), b"light.reading_lamp").unwrap();
        assert_eq!(s, State { on: true, available: true, brightness: 60 });
        let s = parse_state(&json("light.reading_lamp", "off", r#""brightness":null"#), b"light.reading_lamp").unwrap();
        assert_eq!(s, State { on: false, available: true, brightness: 0 });
        assert_eq!(parse_state(&json("light.x", "on", r#""brightness":255"#), b"light.x").unwrap().brightness, 100);
        assert_eq!(parse_state(&json("light.x", "on", r#""brightness":1"#), b"light.x").unwrap().brightness, 0);
        assert!(!parse_state(&json("switch.k", "unavailable", ""), b"switch.k").unwrap().available);
        assert!(!parse_state(&json("switch.k", "unknown", ""), b"switch.k").unwrap().available);
        assert!(!parse_state(&json("fan.attic", "off", ""), b"fan.attic").unwrap().on);
        // "brightness" inside a name is not the attribute
        let s = parse_state(&json("light.x", "on", r#""friendly_name":"a,\"brightness\":99""#), b"light.x").unwrap();
        assert_eq!(s.brightness, 0);
        // another entity's answer, or no JSON at all
        assert!(parse_state(&json("light.y", "on", ""), b"light.x").is_none());
        assert!(parse_state(&json("light.xy", "on", ""), b"light.x").is_none());
        assert!(parse_state(b"404: Not Found", b"light.x").is_none());
    }

    #[test]
    fn template_is_one_json_string_that_fits() {
        assert!(TEMPLATE.starts_with("{\"template\":\"") && TEMPLATE.ends_with("\"}"));
        assert_eq!(TEMPLATE.matches('"').count(), 4);
        assert!(2 + URL_MAX + "/api/template".len() + TEMPLATE.len() <= rpc::JOINED_MAX);
        // ten of the longest lines: four bytes a character in the name and the area, the longest id
        let line = 1 + 1 + 1 + 3 + 1 + 10 * 4 + 15 * 4 + ENTITY_MAX + 7 + 1;
        assert!(10 * line <= 2048, "{}", 10 * line);
        assert!(TEMPLATE.contains(&std::format!(".{{{}}}", ENTITY_MAX + 1)));
    }

    #[test]
    fn no_address_says_set_up_and_asks_again() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        assert_eq!(give(&mut b, 0, &mut m, URL_KEY, None), Effect::Changed);
        assert_eq!((m.note, m.connected), (Some(note::SETUP), false));
        assert!(b.poll(AGAIN_MS - 1, &mut m).is_none());
        assert!(b.poll(AGAIN_MS, &mut m).is_some());
    }

    #[test]
    fn picks_then_their_states_then_a_tap_that_waits_for_the_read() {
        let (mut b, mut m) = picked(PICKS, None);
        assert_eq!((m.buttons[0].label(), m.buttons[0].section_label()), ("Kettle", "Galley"));
        assert!(m.buttons[1].is_dimmer() && m.buttons[1].icon == proto::ICON_LIGHT_BULB);
        assert_eq!(m.buttons[2].icon, proto::ICON_FAN);
        assert!(!m.buttons[3].enabled);
        assert_eq!(&m.favorites[..3], &[0, 2, proto::NO_FAVORITE]);
        assert!(!m.connected, "connected once a state came");

        state(&mut b, 0, &mut m, "switch.kettle", 200, &json("switch.kettle", "on", r#""friendly_name":"Kettle""#));
        assert!(m.connected && m.note.is_none() && m.buttons[0].on);
        state(&mut b, 0, &mut m, "light.reading_lamp", 200, &json("light.reading_lamp", "on", r#""brightness":102"#));
        assert_eq!(m.buttons[1].value, 40);
        state(&mut b, 0, &mut m, "fan.attic", 404, b"");
        assert!(!m.buttons[2].available);
        // the round is over: the next in REFRESH_MS
        assert!(b.poll(REFRESH_MS - 1, &mut m).is_none());
        state(&mut b, REFRESH_MS, &mut m, "switch.kettle", 200, &json("switch.kettle", "on", ""));

        // tap the kettle off: the row is busy until a read shows Home Assistant's state
        let t = REFRESH_MS + 1;
        let frame = m.toggle_frame(0, 7).unwrap();
        assert!(b.command(frame, t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        let (verb, url, body) = parts(&p);
        assert_eq!((verb, url), (rpc::http::POST, &b"https://ha.example.net/api/services/homeassistant/turn_off"[..]));
        assert_eq!(body, br#"{"entity_id":"switch.kettle"}"#);
        assert_eq!(feed(&mut b, http(id, 200, b"[]"), t, &mut m), Effect::Changed);
        assert!(m.pending == Some(0) && m.buttons[0].on, "not shown off before the read");
        assert!(b.poll(t + AFTER_COMMAND_MS - 1, &mut m).is_none());
        // Home Assistant says it is still on (the switch refused): the watch shows that
        state(&mut b, t + AFTER_COMMAND_MS, &mut m, "switch.kettle", 200, &json("switch.kettle", "on", ""));
        assert!(m.pending.is_none() && m.buttons[0].on && m.error.is_none());
        // and the round starts over later
        assert!(b.poll(t + AFTER_COMMAND_MS + REFRESH_MS - 1, &mut m).is_none());

        // dim the lamp to 25 %
        let t = t + 60_000;
        let frame = m.brightness_frame(1, 25, 8).unwrap();
        assert!(b.command(frame, t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        let (_, url, body) = parts(&p);
        assert_eq!(url, b"https://ha.example.net/api/services/light/turn_on");
        assert_eq!(body, br#"{"entity_id":"light.reading_lamp","brightness_pct":25}"#);
        feed(&mut b, http(id, 200, b"[]"), t, &mut m);
        assert_eq!(m.pending, Some(1));
        state(&mut b, t + AFTER_COMMAND_MS, &mut m, "light.reading_lamp", 200, &json("light.reading_lamp", "on", r#""brightness":64"#));
        assert!(m.pending.is_none() && m.buttons[1].value == 25);
    }

    #[test]
    fn a_state_too_long_to_read_shows_the_command() {
        let (mut b, mut m) = picked(b"light.strip|d|0|1||Strip", None);
        state(&mut b, 0, &mut m, "light.strip", 200, &json("light.strip", "off", ""));
        let frame = m.toggle_frame(0, 1).unwrap();
        assert!(b.command(frame, 10, &m));
        let (id, _, _) = request(&mut b, 10, &mut m);
        feed(&mut b, http(id, 200, b"[]"), 10, &mut m);
        let (id, _, _) = request(&mut b, 10 + AFTER_COMMAND_MS, &mut m);
        feed(&mut b, answer(id, rpc::TOO_LARGE, &[]), 10 + AFTER_COMMAND_MS, &mut m);
        assert!(m.pending.is_none() && m.buttons[0].on && m.buttons[0].value == 100 && m.connected);
    }

    #[test]
    fn a_failed_service_call_is_an_error_not_a_state() {
        let (mut b, mut m) = picked(b"switch.kettle|t|0|0||Kettle", None);
        state(&mut b, 0, &mut m, "switch.kettle", 200, &json("switch.kettle", "off", ""));
        assert!(b.command(m.toggle_frame(0, 3).unwrap(), 10, &m));
        let (id, _, _) = request(&mut b, 10, &mut m);
        assert_eq!(feed(&mut b, http(id, 500, b"500 Internal Server Error"), 10, &mut m), Effect::Error(1));
        assert!(m.pending.is_none() && !m.buttons[0].on && m.error == Some(1));
    }

    #[test]
    fn picks_span_both_keys_and_bad_lines_are_left_out() {
        let p1 = b"switch.a|t|0|0||A\nswitch.b|t|0|0||B\nswitch.C|t|0|0||Bad\nswitch.c|t|0|0||C\nswitch.d|t|0|0||D";
        let (b, m) = picked(p1, Some(b"switch.e|t|0|0||E\nswitch.f|t|1|0||F"));
        let names: Vec<&str> = m.buttons.iter().filter(|b| b.enabled).map(|b| b.label()).collect();
        assert_eq!(names, ["A", "B", "C", "D", "E", "F"]);
        assert_eq!(m.favorites[0], 5);
        assert_eq!(b.picks, 6);
        // nothing usable: say so, not the labels
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(b"https://ha.example.net"));
        give(&mut b, 0, &mut m, PICK_KEYS[0], Some(b"light.\"x\"|t|0|0||X"));
        assert_eq!(give(&mut b, 0, &mut m, PICK_KEYS[1], None), Effect::Changed);
        assert_eq!(m.note, Some(note::BAD_PICKS));
    }

    #[test]
    fn saved_settings_are_read_again() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, "switch.kettle", 200, &json("switch.kettle", "on", ""));
        assert_eq!(b.reply(CHANGED, 5, &mut m), Effect::Ignored);
        give(&mut b, 5, &mut m, URL_KEY, Some(b"https://ha.example.net"));
        give(&mut b, 5, &mut m, PICK_KEYS[0], Some(b"switch.kettle|t|0|0|Galley|Kettle"));
        assert_eq!(give(&mut b, 5, &mut m, PICK_KEYS[1], None), Effect::Configured);
        assert!(m.buttons[0].on, "the same control keeps its state until its read");
        assert!(!m.buttons[1].enabled && m.favorites[0] == proto::NO_FAVORITE);
        // with a tap in flight the service call finishes first
        state(&mut b, 5, &mut m, "switch.kettle", 200, &json("switch.kettle", "on", ""));
        assert!(b.command(m.toggle_frame(0, 1).unwrap(), 6, &m));
        let (id, _, _) = request(&mut b, 6, &mut m);
        b.reply(CHANGED, 7, &mut m);
        feed(&mut b, http(id, 200, b"[]"), 8, &mut m);
        state(&mut b, 8 + AFTER_COMMAND_MS, &mut m, "switch.kettle", 200, &json("switch.kettle", "off", ""));
        assert!(m.pending.is_none() && !m.buttons[0].on);
    }

    #[test]
    fn picks_taken_off_go_before_the_labels_answer() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, "switch.kettle", 200, &json("switch.kettle", "on", ""));
        b.reply(CHANGED, 5, &mut m);
        give(&mut b, 5, &mut m, URL_KEY, Some(b"https://ha.example.net"));
        assert_eq!(give(&mut b, 5, &mut m, PICK_KEYS[0], None), Effect::Configured);
        assert!(m.buttons.iter().all(|b| !b.enabled) && m.favorites[0] == proto::NO_FAVORITE && b.picks == 0);
        assert!(m.toggle_frame(0, 1).is_none());
        let (id, _, p) = request(&mut b, 5, &mut m);
        assert_eq!(parts(&p).1, b"https://ha.example.net/api/template");
        feed(&mut b, http(id, 401, b"401: Unauthorized"), 5, &mut m);
        assert!(m.note == Some(note::TOKEN_OR_PICK) && m.buttons.iter().all(|b| !b.enabled));
    }

    #[test]
    fn a_bad_token_on_a_state_read() {
        let (mut b, mut m) = picked(PICKS, None);
        state(&mut b, 0, &mut m, "switch.kettle", 401, b"401: Unauthorized");
        assert_eq!((m.note, m.connected), (Some(note::TOKEN), false));
        let (_, method, _) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(method, rpc::method::STORAGE_GET);
    }

    /// Nothing picked: the labels' template.
    fn labelled() -> (Bridge, Model) {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(b"https://ha.example.net/"));
        give(&mut b, 0, &mut m, PICK_KEYS[0], None);
        (b, m)
    }

    #[test]
    fn labels_then_a_tap_that_waits_for_the_template() {
        let (mut b, mut m) = labelled();
        let (id, method, p) = request(&mut b, 0, &mut m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        let (verb, url, body) = parts(&p);
        assert_eq!((verb, url, body), (rpc::http::POST, &b"https://ha.example.net/api/template"[..], TEMPLATE.as_bytes()));
        assert_eq!(feed(&mut b, http(id, 200, LABELLED), 0, &mut m), Effect::Configured);
        assert!(m.connected && m.note.is_none());
        assert_eq!((m.buttons[0].label(), m.buttons[0].on, m.buttons[0].section_label()), ("Coffee", true, "Kitchen"));
        assert!(m.buttons[1].is_dimmer() && m.buttons[1].value == 60);
        assert!(!m.buttons[2].available && !m.buttons[3].enabled);
        assert_eq!(&m.favorites[..3], &[0, 2, proto::NO_FAVORITE]);
        // the same states again: nothing to save
        let (id, _, _) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(feed(&mut b, http(id, 200, LABELLED), REFRESH_MS, &mut m), Effect::Changed);

        let t = REFRESH_MS + 1;
        assert!(b.command(m.toggle_frame(0, 7).unwrap(), t, &m));
        let (id, _, p) = request(&mut b, t, &mut m);
        assert_eq!(parts(&p).2, br#"{"entity_id":"switch.coffee"}"#);
        feed(&mut b, http(id, 200, b"[]"), t, &mut m);
        assert!(m.pending == Some(0) && m.buttons[0].on);
        let (id, _, p) = request(&mut b, t + AFTER_COMMAND_MS, &mut m);
        assert_eq!(parts(&p).1, b"https://ha.example.net/api/template");
        let off = [&b"t|0"[..], &LABELLED[3..]].concat();
        feed(&mut b, http(id, 200, &off), t + AFTER_COMMAND_MS, &mut m);
        assert!(m.pending.is_none() && !m.buttons[0].on);

        // a slow phone: a service call is not given up after a read's 3 s, so a tap behind it is not dropped
        let t = t + 60_000;
        b.poll(t, &mut m);
        assert!(b.command(m.toggle_frame(1, 20).unwrap(), t, &m));
        let (id, _, _) = request(&mut b, t, &mut m);
        assert!(m.toggle_frame(1, 21).is_none(), "queued behind the open call");
        assert!(b.poll(t + rpc::RETRY_MS + 1_000, &mut m).is_none());
        assert!(m.pending.is_some() && m.later.is_some() && m.connected);
        feed(&mut b, http(id, 200, b"[]"), t + 6_000, &mut m);
        assert!(m.pending.is_some(), "until the read");
        let (id, _, _) = request(&mut b, t + 6_000 + AFTER_COMMAND_MS, &mut m);
        feed(&mut b, http(id, 200, LABELLED), t + 6_000 + AFTER_COMMAND_MS, &mut m);
        assert!(m.pending.is_none());
        assert_eq!(m.take_later(22), Some([b'H', b'1', proto::TOGGLE, 22, 1, 1]));
        // and one the phone never answers is given up after COMMAND_WAIT_MS
        let t = t + 10_000;
        assert!(b.command([b'H', b'1', proto::TOGGLE, 22, 1, 1], t, &m));
        request(&mut b, t, &mut m);
        assert!(b.poll(t + COMMAND_WAIT_MS + 1, &mut m).is_some());
        assert!(m.pending.is_none() && !m.connected);
    }

    #[test]
    fn labels_with_a_token_that_cant_read_templates() {
        let (mut b, mut m) = labelled();
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, http(id, 401, b"401: Unauthorized"), 0, &mut m);
        assert_eq!((m.note, m.connected), (Some(note::TOKEN_OR_PICK), false));
        let (mut b, mut m) = labelled();
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, http(id, 200, b""), 0, &mut m);
        assert_eq!(m.note, Some(note::EMPTY));
    }

    #[test]
    fn refused_host() {
        let (mut b, mut m) = labelled();
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::ASK, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::ALLOW));
        give(&mut b, AGAIN_MS, &mut m, URL_KEY, Some(b"https://ha.example.net"));
    }

    #[test]
    fn something_else_stored_says_bad_address() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        assert_eq!(give(&mut b, 0, &mut m, URL_KEY, Some(b"not-an-address")), Effect::Changed);
        assert_eq!((m.note, m.connected), (Some(note::BAD_ADDRESS), false));
        give(&mut b, AGAIN_MS, &mut m, URL_KEY, None);
    }

    #[test]
    fn each_kind_of_address_problem_has_its_own_note() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(b"http://homeassistant.local:8123"));
        assert_eq!(m.note, Some(note::BAD_ADDRESS));
        let long = [b"https://".as_slice(), &[b'a'; URL_MAX]].concat();
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(&long));
        assert_eq!(m.note, Some(note::TOO_LONG));
        // the longest address the watch takes still works, for the template and for a service call
        let ok = [b"https://".as_slice(), &[b'a'; URL_MAX - 8]].concat();
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(&ok));
        give(&mut b, 0, &mut m, PICK_KEYS[0], None);
        let (id, method, p) = request(&mut b, 0, &mut m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        assert!(parts(&p).1.ends_with(b"/api/template"));
        feed(&mut b, http(id, 200, LABELLED), 0, &mut m);
        assert!(b.command(m.toggle_frame(0, 1).unwrap(), 1, &m));
        let (_, _, p) = request(&mut b, 1, &mut m);
        assert!(parts(&p).1.ends_with(b"/api/services/homeassistant/turn_off"));
    }

    #[test]
    fn home_assistant_out_of_reach_is_not_the_phone() {
        let (mut b, mut m) = labelled();
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, answer(id, rpc::UNAVAILABLE, &[]), 0, &mut m);
        assert_eq!(m.note, Some(note::UNREACHABLE));
    }

    #[test]
    fn every_note_fits_the_widget_card() {
        for n in [note::SETUP, note::BAD_ADDRESS, note::TOO_LONG, note::ALLOW, note::DENIED, note::OFFLINE,
                  note::UNREACHABLE, note::TOKEN, note::TOKEN_OR_PICK, note::NO_HA, note::EMPTY, note::BAD_PICKS] {
            assert!(n.len() <= 39 && n.is_ascii(), "{n}");
        }
    }

    #[test]
    fn an_address_fixed_on_the_phone_counts_without_reopening() {
        let (mut b, mut m) = (Bridge::new(), Model::new());
        b.start(0, &mut m);
        give(&mut b, 0, &mut m, URL_KEY, Some(b"https://wrong.example"));
        give(&mut b, 0, &mut m, PICK_KEYS[0], None);
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, http(id, 404, b""), 0, &mut m);
        assert_eq!(m.note, Some(note::NO_HA));
        give(&mut b, REFRESH_MS, &mut m, URL_KEY, Some(b"https://ha.example.net"));
        give(&mut b, REFRESH_MS, &mut m, PICK_KEYS[0], None);
        let (_, method, p) = request(&mut b, REFRESH_MS, &mut m);
        assert_eq!(method, rpc::method::HTTP_REQUEST);
        assert_eq!(parts(&p).1, b"https://ha.example.net/api/template");
    }

    #[test]
    fn a_silent_phone_cancels_the_tap() {
        let (mut b, mut m) = labelled();
        let (id, _, _) = request(&mut b, 0, &mut m);
        feed(&mut b, http(id, 200, LABELLED), 0, &mut m);
        let frame = m.toggle_frame(0, 1).unwrap();
        assert!(b.command(frame, 100, &m));
        request(&mut b, 100, &mut m);
        assert!(b.poll(100 + rpc::RETRY_MS, &mut m).is_none(), "a service call gets the phone's 8 s");
        assert!(b.poll(100 + COMMAND_WAIT_MS, &mut m).is_some());
        assert!(m.pending.is_none() && m.error == Some(2) && m.note == Some(note::OFFLINE));
    }
}
