//! What HA Link knows, without the watch: the devices the phone page picked, the Home Assistant address, each
//! device's entity id (or the phone's placeholder for it), what Home Assistant last said about it and what the user
//! asked of it. Everything that came over Bluetooth is untrusted: each part is checked and bounded here.

use crate::state::Reading;

/// Picks the phone page keeps, and the longest name of one.
pub const PICKS: usize = 10;
pub const NAME_BYTES: usize = 20;
/// EntityRef ids past this many bytes are refused, so that a request's address stays within 255 bytes.
pub const ENTITY_MAX: usize = 80;
/// The longest Home Assistant address, `https://` and port included.
pub const BASE_MAX: usize = 100;
/// The phone's storage keys: the address, the picks, and one entity id per slot (`e0` to `e9`).
pub const URL_KEY: &str = "url";
pub const PICKS_KEY: &str = "picks";
/// Longest wait for Home Assistant to show what the watch asked, before the tile says it didn't change.
pub const CONFIRM_MS: u32 = 15 * 1000;
/// How long a tile says that a change didn't happen.
pub const MISSED_MS: u32 = 4 * 1000;

/// What a device is to the watch. The letter is how the phone page stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// On and off: a light without brightness, a switch, an input boolean, an automation.
    Switch,
    /// A light with brightness.
    Dimmer,
    /// A scene or a script: a tap runs it.
    Run,
    Climate,
    Cover,
    Fan,
    /// Read only: a sensor or a binary sensor.
    Sensor,
}

impl Kind {
    fn from(c: u8) -> Option<Kind> {
        Some(match c {
            b's' => Kind::Switch,
            b'd' => Kind::Dimmer,
            b'r' => Kind::Run,
            b'c' => Kind::Climate,
            b'v' => Kind::Cover,
            b'f' => Kind::Fan,
            b'n' => Kind::Sensor,
            _ => return None,
        })
    }

    /// Whether a tap on its tile opens a dial.
    pub fn has_dial(self) -> bool {
        matches!(self, Kind::Dimmer | Kind::Climate | Kind::Cover | Kind::Fan)
    }
}

/// A short text that came from the phone: bytes, checked UTF-8 without control characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Name {
    bytes: [u8; NAME_BYTES],
    used: u8,
}

impl Name {
    pub const EMPTY: Name = Name { bytes: [0; NAME_BYTES], used: 0 };

    fn new(text: &[u8]) -> Option<Name> {
        let fits = (1..=NAME_BYTES).contains(&text.len());
        let clean = core::str::from_utf8(text).is_ok_and(|t| !t.chars().any(char::is_control));
        if !(fits && clean) {
            return None;
        }
        let mut made = Name::EMPTY;
        made.bytes[..text.len()].copy_from_slice(text);
        made.used = text.len() as u8;
        Some(made)
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..usize::from(self.used)]).unwrap_or("")
    }
}

/// One device on the watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    /// 0-9: which entity id (storage key `eN`, or the phone's secret `eN`) is this one's. Stays with the device
    /// when the user reorders them.
    pub slot: u8,
    pub kind: Kind,
    pub name: Name,
    /// Shown first, and on the app's page beside the watch face.
    pub starred: bool,
    /// The tile's icon: `cmf_look::Shape::from`.
    pub shape: u8,
}

impl Pick {
    /// No device: what an empty place holds.
    pub const NONE: Pick = Pick { slot: 0, kind: Kind::Sensor, shape: 0, starred: false, name: Name::EMPTY };
}

/// The phone page's `picks`: one device a line, in the user's order, `<slot><kind><shape><* or -><name>`, as
/// `3d0*Desk lamp`. A line that isn't one, or repeats a slot, is left out.
pub fn parse_picks(text: &[u8], out: &mut [Pick; PICKS]) -> usize {
    let mut n = 0;
    // a CR of a CRLF ends a line too; the empty line after it is no pick
    for line in text.split(|b| matches!(*b, b'\n' | b'\r')) {
        let [slot @ b'0'..=b'9', kind, shape @ b'0'..=b'8', fav @ (b'*' | b'-'), name @ ..] = line else { continue };
        let (Some(kind), Some(name)) = (Kind::from(*kind), Name::new(name)) else { continue };
        let slot = slot - b'0';
        if n == PICKS || out[..n].iter().any(|p| p.slot == slot) {
            continue;
        }
        out[n] = Pick { slot, kind, shape: shape - b'0', starred: *fav == b'*', name };
        n += 1;
    }
    n
}

/// The order the watch shows `picks` in: favorites first, each group in the user's order. On the page next to the
/// watch face, only the favorites. Indexes into `picks`; how many.
pub fn order(picks: &[Pick], favorites_only: bool, out: &mut [usize; PICKS]) -> usize {
    let mut n = 0;
    for fav in [true, false] {
        if !fav && favorites_only {
            break;
        }
        for (i, p) in picks.iter().enumerate() {
            if p.starred == fav && n < PICKS {
                out[n] = i;
                n += 1;
            }
        }
    }
    n
}

/// The Home Assistant address: `https://`, a host and maybe a port; no path, user, query or fragment. A `/` at the
/// end is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Base {
    text: [u8; BASE_MAX],
    used: u8,
}

impl Base {
    pub fn parse(b: &[u8]) -> Option<Base> {
        let b = b.strip_suffix(b"/").unwrap_or(b);
        let rest = b.strip_prefix(b"https://")?;
        let host = rest.split(|b| *b == b':').next()?;
        let port = &rest[host.len()..];
        let host_ok = !host.is_empty()
            && host.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
            && !host.starts_with(b".")
            && !host.starts_with(b"-");
        let port_ok = port.is_empty() || (port.len() >= 2 && port.len() <= 6 && port[1..].iter().all(u8::is_ascii_digit));
        if !host_ok || !port_ok || b.len() > BASE_MAX {
            return None;
        }
        let mut out = Base { text: [0; BASE_MAX], used: b.len() as u8 };
        out.text[..b.len()].copy_from_slice(b);
        Some(out)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.text[..usize::from(self.used)]
    }
}

/// Whether `id` is one Home Assistant would accept (its `valid_entity_id`). Walked byte by byte: lowercase letters,
/// digits, `_` and exactly one `.`; an underscore never next to another, to the dot, or at either end.
pub fn entity_ok(candidate: &[u8]) -> bool {
    if candidate.len() > ENTITY_MAX {
        return false;
    }
    let mut dots = 0;
    // before the first byte, as after a dot: a word has to start
    let mut prev = b'.';
    for &c in candidate {
        let fine = match c {
            b'a'..=b'z' | b'0'..=b'9' => true,
            b'.' => {
                dots += 1;
                !matches!(prev, b'.' | b'_')
            }
            b'_' => !matches!(prev, b'.' | b'_'),
            _ => false,
        };
        if !fine {
            return false;
        }
        prev = c;
    }
    dots == 1 && !matches!(prev, b'.' | b'_')
}

/// Where a device's entity id is: read from the phone's storage (it crossed Bluetooth), or kept by the phone as the
/// secret `eN`, which it fills into `$eN$` in the address and the body (FMC Companion with `setSecret`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityRef {
    /// The id itself and how many of its bytes are used.
    Here { text: [u8; ENTITY_MAX], used: u8 },
    OnPhone(u8),
}

impl EntityRef {
    /// The storage value for slot `slot`: empty means the phone keeps it. A value that isn't an entity id: `None`.
    pub fn from_storage(slot: u8, v: &[u8]) -> Option<EntityRef> {
        if v.is_empty() {
            return Some(EntityRef::OnPhone(slot));
        }
        if !entity_ok(v) {
            return None;
        }
        let mut text = [0; ENTITY_MAX];
        text[..v.len()].copy_from_slice(v);
        Some(EntityRef::Here { text, used: v.len() as u8 })
    }

    fn write(&self, w: &mut Writer) -> Option<()> {
        match self {
            EntityRef::Here { text, used } => w.put(&text[..usize::from(*used)]),
            EntityRef::OnPhone(slot) => w.put(&[b'$', b'e', b'0' + slot, b'$']),
        }
    }
}

/// What the user asked of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    On,
    Off,
    /// A percentage: brightness (0 = off), a fan's speed, a cover's position.
    Level(u8),
    /// A temperature to heat or cool to, in tenths.
    Target(i32),
    /// Run a scene or a script; the mark Home Assistant showed before, to see that it ran.
    Ran(u32),
}

/// Bytes into a fixed buffer; `None` once full.
pub struct Writer<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> Writer<'a> {
    pub fn new(buf: &'a mut [u8]) -> Writer<'a> {
        Writer { buf, len: 0 }
    }

    pub fn put(&mut self, b: &[u8]) -> Option<()> {
        self.buf.get_mut(self.len..self.len + b.len())?.copy_from_slice(b);
        self.len += b.len();
        Some(())
    }

    pub fn len(&self) -> usize {
        self.len
    }

    fn number(&mut self, tenths: i32) -> Option<()> {
        let mut digits = [0u8; 12];
        let text = crate::state::tenths_text(tenths, &mut digits);
        self.put(text.as_bytes())
    }
}


/// Reading a device is a GET of its state, at the address `<base>/api/states/` and its entity id. The address goes
/// into `url`; how long it is.
pub fn read_request(base: &Base, e: &EntityRef, url: &mut [u8]) -> Option<usize> {
    let mut w = Writer::new(url);
    w.put(base.as_bytes())?;
    w.put(b"/api/states/")?;
    e.write(&mut w)?;
    Some(w.len())
}

/// The service call that does `want` to a device of `kind`: `POST /api/services/<domain>/<service>` with
/// `{"entity_id": ...}` and the value. Lengths of the address and the body; `None` for a sensor, or what the kind
/// can't be asked.
pub fn write_request(
    base: &Base,
    e: &EntityRef,
    kind: Kind,
    want: Want,
    url: &mut [u8],
    body: &mut [u8],
) -> Option<(usize, usize)> {
    let (service, key, value): (&'static [u8], &'static [u8], Option<i32>) = match (kind, want) {
        (Kind::Switch | Kind::Run, Want::On | Want::Ran(_)) => (b"homeassistant/turn_on", b"", None),
        (Kind::Switch, Want::Off) => (b"homeassistant/turn_off", b"", None),
        (Kind::Dimmer, Want::On) => (b"light/turn_on", b"", None),
        (Kind::Dimmer, Want::Off | Want::Level(0)) => (b"light/turn_off", b"", None),
        (Kind::Dimmer, Want::Level(p)) => (b"light/turn_on", b"brightness_pct", Some(i32::from(p.min(100)) * 10)),
        (Kind::Fan, Want::On) => (b"fan/turn_on", b"", None),
        (Kind::Fan, Want::Off | Want::Level(0)) => (b"fan/turn_off", b"", None),
        (Kind::Fan, Want::Level(p)) => (b"fan/set_percentage", b"percentage", Some(i32::from(p.min(100)) * 10)),
        (Kind::Cover, Want::On) => (b"cover/open_cover", b"", None),
        (Kind::Cover, Want::Off) => (b"cover/close_cover", b"", None),
        (Kind::Cover, Want::Level(p)) => (b"cover/set_cover_position", b"position", Some(i32::from(p.min(100)) * 10)),
        (Kind::Climate, Want::On) => (b"climate/turn_on", b"", None),
        (Kind::Climate, Want::Off) => (b"climate/turn_off", b"", None),
        (Kind::Climate, Want::Target(t)) => (b"climate/set_temperature", b"temperature", Some(t.clamp(-500, 1500))),
        _ => return None,
    };
    let mut u = Writer::new(url);
    u.put(base.as_bytes())?;
    u.put(b"/api/services/")?;
    u.put(service)?;
    let mut w = Writer::new(body);
    w.put(b"{\"entity_id\":\"")?;
    e.write(&mut w)?;
    w.put(b"\"")?;
    if let Some(number) = value {
        w.put(b",\"")?;
        w.put(key)?;
        w.put(b"\":")?;
        w.number(number)?;
    }
    w.put(b"}")?;
    Some((u.len(), w.len()))
}

/// Whether what Home Assistant says now shows that `want` happened to a device of `kind`.
pub fn confirmed(kind: Kind, want: Want, r: &Reading) -> bool {
    let on = r.is_on(kind);
    match want {
        Want::On => on,
        Want::Off => !on && !r.moving(),
        Want::Level(0) if kind != Kind::Cover => !on,
        Want::Level(p) => r.level(kind).is_some_and(|l| (i32::from(l) - i32::from(p)).abs() <= 1) && !r.moving(),
        Want::Target(t) => r.target == Some(t),
        Want::Ran(before) => r.mark != before,
    }
}

/// One device: its pick, where its entity id is, what Home Assistant said, and a change not yet confirmed.
#[derive(Clone, Copy, Debug)]
pub struct Device {
    pub pick: Pick,
    pub entity: Option<EntityRef>,
    pub reading: Option<Reading>,
    pub want: Option<Want>,
    /// The change went out; when, to give up after [`CONFIRM_MS`].
    pub sent: Option<u32>,
    /// When the last change was given up (it didn't show in time, or Home Assistant turned it down): the tile says
    /// so for [`MISSED_MS`].
    pub missed: Option<u32>,
    /// Why the last reading didn't come, until one does.
    pub unread: Option<Unread>,
}

/// Why a device couldn't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// Home Assistant has no such entity (404), or the phone has no id for it.
    NotFound,
    /// Its answer is over what the phone sends the watch (3751 bytes).
    TooBig,
}

impl Device {
    pub const fn new(pick: Pick) -> Device {
        Device { pick, entity: None, reading: None, want: None, sent: None, missed: None, unread: None }
    }

    /// The user asked for `want`: it goes out next, and the tile waits for Home Assistant.
    pub fn ask(&mut self, want: Want) {
        if self.pick.kind == Kind::Sensor || self.entity.is_none() {
            return;
        }
        self.want = Some(want);
        self.sent = None;
        self.missed = None;
    }

    /// A tap on its chip, or its tile when it has no dial: switch it, or run it.
    pub fn tap(&mut self) {
        let want = match (self.pick.kind, self.reading) {
            (Kind::Sensor, _) => return,
            (Kind::Run, r) => Want::Ran(r.map_or(0, |r| r.mark)),
            (k, Some(r)) if r.is_on(k) => Want::Off,
            _ => Want::On,
        };
        self.ask(want);
    }

    /// A new reading: kept, and the change it confirms is done.
    pub fn read(&mut self, r: Reading) {
        self.unread = None;
        if let Some(w) = self.want.filter(|_| self.sent.is_some()) {
            if confirmed(self.pick.kind, w, &r) {
                self.want = None;
                self.sent = None;
            }
        }
        self.reading = Some(r);
    }

    /// At `now`: a change that Home Assistant hasn't shown in [`CONFIRM_MS`] is dropped, and the tile says so for
    /// [`MISSED_MS`]. Whether the tile changed.
    pub fn expire(&mut self, now: u32) -> bool {
        match (self.sent, self.missed) {
            (Some(at), _) if now.wrapping_sub(at) >= CONFIRM_MS => {
                self.give_up(now);
                true
            }
            (_, Some(at)) if now.wrapping_sub(at) >= MISSED_MS => {
                self.missed = None;
                true
            }
            _ => false,
        }
    }

    /// The change is off: it didn't show, or Home Assistant turned it down.
    pub fn give_up(&mut self, now: u32) {
        self.want = None;
        self.sent = None;
        self.missed = Some(now);
    }

    /// Waiting for Home Assistant to confirm a change.
    pub fn waits(&self) -> bool {
        self.want.is_some()
    }
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;
