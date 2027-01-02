//! What the app knows and when it asks, without `Api`: the rooms and scenes of the phone's Home, the controls of the
//! open room, the one write in flight, what to tell the user about it, and the cache blob.
//!
//! Reads (`home.rooms`, `home.scenes`, `home.controls`) are [`Call`]s that ask again on a timer and after no answer.
//! A write (`home.set`, `home.scene`) is sent once and never again by itself: no answer within [`WRITE_WAIT_MS`] or
//! `UNKNOWN` means Home may still do it, so the watch says so and leaves the next try to the user. `now` is
//! `api.now()` ms.

use companion_rpc::{self as rpc, Call, HomeControl, HomeHead, HomeRoom, HomeScene, home};
use core::fmt::Write;

pub const ROOMS_MAX: usize = 31;
pub const CONTROLS_MAX: usize = 31;
pub const SCENES_MAX: usize = 31;
/// Ask again while the phone is live (FMC Companion on its screen).
pub const LIVE_MS: u32 = 10_000;
/// Ask again while it isn't: what it has comes from earlier anyway.
pub const IDLE_MS: u32 = 60_000;
/// The open room while it is shown.
pub const ROOM_LIVE_MS: u32 = 5_000;
pub const ROOM_IDLE_MS: u32 = 30_000;
/// While the phone asks the user: look again soon, the grant may come any moment.
pub const ASK_AGAIN_MS: u32 = 10_000;
/// The phone gives Home 5 s and answers within 8 s; after this the write's outcome is unknown.
pub const WRITE_WAIT_MS: u32 = 12_000;
/// After `OPEN_PHONE`: look at the room often, the tap on the phone may come any moment.
pub const TAP_WATCH_MS: u32 = 120_000;
/// How long a notice stays up.
pub const NOTICE_MS: u32 = 8_000;
/// The outbox was full: send the write again this soon (it hasn't left the watch).
pub const RESEND_MS: u32 = 300;

const MAGIC: &[u8; 2] = b"H1";
pub const BLOB_MAX: usize = 2 + 1 + 1 + ROOMS_MAX * (1 + HomeRoom::RECORD_MAX) + 1 + SCENES_MAX * (1 + HomeScene::RECORD_MAX)
    + 2 + 1 + CONTROLS_MAX * (1 + HomeControl::RECORD_MAX);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// No answer since start.
    Waiting,
    Ok,
    /// The phone asked the user to allow Home for this app.
    Ask,
    /// The user said no, or iOS's Home access is off.
    Denied,
    /// An Android phone, or Home isn't set up.
    Unavailable,
    /// The phone has nothing loaded yet and FMC Companion isn't open.
    OpenPhone,
}

fn status(s: u8) -> Status {
    match s {
        rpc::OK => Status::Ok,
        rpc::ASK => Status::Ask,
        rpc::DENIED => Status::Denied,
        rpc::OPEN_PHONE => Status::OpenPhone,
        _ => Status::Unavailable,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Got {
    Nothing,
    /// The screen changes.
    Changed,
    /// The screen changes and the cache too: save it.
    Saved,
}

/// What a write asks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Power { id: u16, on: bool, secure: bool },
    Level { id: u16, value: i16 },
    Scene { id: u16, secure: bool },
}

impl Target {
    fn secure(&self) -> bool {
        matches!(self, Target::Power { secure: true, .. } | Target::Scene { secure: true, .. })
    }
    pub fn control(&self) -> Option<u16> {
        match *self {
            Target::Power { id, .. } | Target::Level { id, .. } => Some(id),
            Target::Scene { .. } => None,
        }
    }
}

/// What the screen tells the user about the last write, for [`NOTICE_MS`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notice {
    /// A scene ran: its index in `scenes`, if it is still there.
    SceneRan(Option<usize>),
    /// iOS refused it in the background: a notification on the phone does it.
    OpenPhone,
    /// Home didn't answer in time: it may still happen.
    Unknown,
    /// Home said it didn't happen.
    Failed,
    /// The phone no longer knows the accessory or scene.
    Gone,
    Ask { secure: bool },
    Denied { secure: bool },
    /// Nothing left the watch.
    NoPhone,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    target: Target,
    call: Call,
    /// When it left the watch; `None` while it waits for room in the outbox.
    sent: Option<u32>,
}

pub struct Model {
    pub head: HomeHead,
    pub status: Status,
    pub rooms: [HomeRoom; ROOMS_MAX],
    pub rooms_n: usize,
    pub scenes: [HomeScene; SCENES_MAX],
    pub scenes_n: usize,
    /// The room on screen, and its controls once the phone (or the cache) gave them.
    pub open: Option<u16>,
    pub controls: [HomeControl; CONTROLS_MAX],
    pub controls_n: usize,
    pub controls_fetched: bool,
    pub notice: Option<(Notice, u32)>,
    /// A level the crown set while a write was in flight: sent after its answer, once.
    later: Option<(u16, i16)>,
    write: Option<Pending>,
    /// Until when the room is watched for a tap on the phone.
    watch_until: Option<u32>,
    rooms_call: Call,
    scenes_call: Call,
    controls_call: Call,
    ids: u8,
    /// The room the open `home.controls` request is for.
    asked: Option<u16>,
    rooms_pending: [HomeRoom; ROOMS_MAX],
    rooms_ok: u32,
    scenes_pending: [HomeScene; SCENES_MAX],
    scenes_ok: u32,
    controls_pending: [HomeControl; CONTROLS_MAX],
    controls_ok: u32,
    /// What a write's `OK` brought.
    written: Option<HomeControl>,
    /// The room whose controls are in `controls` (kept after leaving it, and in the cache).
    kept: Option<u16>,
    /// The last [`Model::poll`] gave the write.
    polled_write: bool,
}

const ROOM: HomeRoom = HomeRoom { room: 0, count: 0, on: 0, name: rpc::Text::EMPTY };
const SCENE: HomeScene = HomeScene { id: 0, flags: 0, name: rpc::Text::EMPTY };
const CONTROL: HomeControl =
    HomeControl { id: 0, kind: 0, flags: 0, level: 0, now: 0, min: 0, max: 0, step: 0, state: 0, name: rpc::Text::EMPTY };

impl Model {
    pub const fn new() -> Self {
        Model {
            head: HomeHead { live: false, fahrenheit: false, hidden: false, count: 0 },
            status: Status::Waiting,
            rooms: [ROOM; ROOMS_MAX],
            rooms_n: 0,
            scenes: [SCENE; SCENES_MAX],
            scenes_n: 0,
            open: None,
            controls: [CONTROL; CONTROLS_MAX],
            controls_n: 0,
            controls_fetched: false,
            notice: None,
            later: None,
            write: None,
            watch_until: None,
            rooms_call: Call::new(IDLE_MS),
            scenes_call: Call::new(IDLE_MS),
            controls_call: Call::new(ROOM_IDLE_MS),
            ids: 0,
            asked: None,
            rooms_pending: [ROOM; ROOMS_MAX],
            rooms_ok: 0,
            scenes_pending: [SCENE; SCENES_MAX],
            scenes_ok: 0,
            controls_pending: [CONTROL; CONTROLS_MAX],
            controls_ok: 0,
            written: None,
            kept: None,
            polled_write: false,
        }
    }

    /// Ask for everything at once (start, `RESUME`).
    pub fn ask_now(&mut self, now: u32) {
        self.rooms_call.now(now);
        self.scenes_call.now(now);
        if self.open.is_some() {
            self.controls_call.now(now);
        }
    }

    /// Shows room `room` (`None`: back to the rooms) and asks for its controls at once. The last room's controls
    /// are kept (in the cache too), so reopening it shows them before the phone answers.
    pub fn show(&mut self, room: Option<u16>, now: u32) {
        if room.is_some() && room != self.kept {
            self.controls_n = 0;
            self.controls_fetched = false;
            self.kept = room;
        }
        self.open = room;
        match room {
            Some(_) => self.controls_call.now(now),
            None => self.controls_call.stop(),
        }
    }

    /// The phone left the last request unanswered.
    pub fn silent(&self) -> bool {
        self.rooms_call.silent() || (self.open.is_some() && self.controls_call.silent())
    }

    pub fn busy(&self) -> bool {
        self.write.is_some()
    }

    /// The control a write is on its way for.
    pub fn writing(&self) -> Option<u16> {
        self.write.and_then(|w| w.target.control())
    }

    /// The power a write on its way asks of control `id`: its switch shows that until the answer.
    pub fn power_target(&self, id: u16) -> Option<bool> {
        match self.write?.target {
            Target::Power { id: c, on, .. } if c == id => Some(on),
            _ => None,
        }
    }

    pub fn control(&self, id: u16) -> Option<&HomeControl> {
        self.controls[..self.controls_n].iter().find(|c| c.id == id)
    }

    /// Starts a write; `false` while another is on its way (one at a time: replies carry no request id the phone
    /// could tie to a second one).
    pub fn start(&mut self, target: Target, now: u32) -> bool {
        if self.write.is_some() {
            if let Target::Level { id, value } = target {
                self.later = Some((id, value)); // the crown's latest, after the answer
                return true;
            }
            return false;
        }
        let mut call = Call::new(WRITE_WAIT_MS);
        call.now(now);
        self.write = Some(Pending { target, call, sent: None });
        self.notice = None;
        true
    }

    /// A request to send now, if one is due: the write first. Then [`Model::sent`] with what `api.send` said.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        self.polled_write = false;
        if let Some(w) = &mut self.write {
            // once sent, `due` is never asked again: it would give the write a new id and send it twice
            if let Some(id) = w.sent.is_none().then(|| w.call.due(now, &mut self.ids)).flatten() {
                self.polled_write = true;
                return Some(match w.target {
                    Target::Power { id: c, on, secure } => rpc::home_set(id, c, rpc::HOME_POWER, on as i16, secure),
                    Target::Level { id: c, value } => rpc::home_set(id, c, rpc::HOME_LEVEL, value, false),
                    Target::Scene { id: s, secure } => rpc::home_scene(id, s, secure),
                });
            }
        }
        if let Some(id) = self.rooms_call.due(now, &mut self.ids) {
            self.rooms_ok = 0;
            return Some(rpc::home_rooms(id));
        }
        if let Some(id) = self.scenes_call.due(now, &mut self.ids) {
            self.scenes_ok = 0;
            return Some(rpc::home_scenes(id));
        }
        let room = self.open?;
        let id = self.controls_call.due(now, &mut self.ids)?;
        self.controls_ok = 0;
        self.asked = Some(room);
        Some(rpc::home_controls(id, room))
    }

    /// What `api.send` answered for the request [`Model::poll`] gave. A read is asked again by its timer; a write
    /// that didn't leave the watch is sent again only when the outbox was full (`-11`), otherwise it ends with
    /// [`Notice::NoPhone`]: nothing was sent, so nothing can have happened.
    pub fn sent(&mut self, code: i32, now: u32) -> Got {
        let Some(w) = &mut self.write else { return Got::Nothing };
        if !core::mem::take(&mut self.polled_write) || w.sent.is_some() || !w.call.open() {
            return Got::Nothing;
        }
        if code >= 0 {
            w.sent = Some(now);
            return Got::Nothing;
        }
        if code == -11 {
            w.call.now(now.wrapping_add(RESEND_MS));
            return Got::Nothing;
        }
        self.end(Notice::NoPhone, now);
        Got::Changed
    }

    fn end(&mut self, n: Notice, now: u32) {
        self.write = None;
        self.later = None;
        self.notice = Some((n, now));
    }

    /// Ms until [`Model::poll`] or [`Model::tick`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        let mut w = self.rooms_call.wait(now).min(self.scenes_call.wait(now));
        if self.open.is_some() {
            w = w.min(self.controls_call.wait(now));
        }
        if let Some(wr) = &self.write {
            w = w.min(match wr.sent {
                Some(at) => at.wrapping_add(WRITE_WAIT_MS).wrapping_sub(now).min(WRITE_WAIT_MS),
                None => wr.call.wait(now),
            });
        }
        if let Some((_, at)) = self.notice {
            w = w.min(at.wrapping_add(NOTICE_MS).wrapping_sub(now).min(NOTICE_MS));
        }
        w
    }

    /// The clock moved: a write that waited too long ends as unknown, an old notice goes. `true` if the screen
    /// changes.
    pub fn tick(&mut self, now: u32) -> bool {
        let reached = |at: u32, ms: u32| (now.wrapping_sub(at.wrapping_add(ms)) as i32) >= 0;
        let mut changed = false;
        if let Some(Pending { sent: Some(at), .. }) = self.write {
            if reached(at, WRITE_WAIT_MS) {
                self.end(Notice::Unknown, now);
                self.controls_call.now(now);
                changed = true;
            }
        }
        if let Some((_, at)) = self.notice {
            if reached(at, NOTICE_MS) {
                self.notice = None;
                changed = true;
            }
        }
        if let Some(until) = self.watch_until {
            if reached(until, 0) {
                self.watch_until = None;
            }
        }
        changed
    }

    fn room_period(&self, now: u32) -> u32 {
        let watching = self.watch_until.is_some_and(|u| (u.wrapping_sub(now) as i32) > 0);
        if self.head.live || watching { ROOM_LIVE_MS } else { ROOM_IDLE_MS }
    }

    fn period(&self) -> u32 {
        if self.head.live { LIVE_MS } else { IDLE_MS }
    }

    /// One message from the channel.
    pub fn reply(&mut self, m: &[u8], now: u32) -> Got {
        let got = self.write_reply(m, now);
        if got != Got::Nothing {
            return got;
        }
        match self.rooms_call.take(m) {
            rpc::Got::Nothing => {}
            rpc::Got::Status(s) => {
                self.status = status(s);
                self.rooms_call.after(now, if s == rpc::ASK { ASK_AGAIN_MS } else { self.period() });
                return Got::Changed;
            }
            rpc::Got::Record { index, record, last, .. } => {
                if index == 0 {
                    if let Some(h) = HomeHead::decode(record) {
                        self.head = h;
                    }
                } else if let (Some(r), true) = (HomeRoom::decode(record), (index as usize) <= ROOMS_MAX) {
                    self.rooms_pending[index as usize - 1] = r;
                    self.rooms_ok |= 1 << (index - 1);
                }
                if !last {
                    return Got::Nothing;
                }
                self.rooms_n = 0;
                for i in 0..ROOMS_MAX {
                    if self.rooms_ok & 1 << i != 0 {
                        self.rooms[self.rooms_n] = self.rooms_pending[i];
                        self.rooms_n += 1;
                    }
                }
                self.status = Status::Ok;
                self.rooms_call.after(now, self.period());
                return Got::Saved;
            }
        }
        match self.scenes_call.take(m) {
            rpc::Got::Nothing => {}
            // the rooms' answer says why
            rpc::Got::Status(s) => {
                self.scenes_call.after(now, if s == rpc::ASK { ASK_AGAIN_MS } else { self.period() });
                return Got::Nothing;
            }
            rpc::Got::Record { index, record, last, .. } => {
                if index > 0 {
                    if let (Some(s), true) = (HomeScene::decode(record), (index as usize) <= SCENES_MAX) {
                        self.scenes_pending[index as usize - 1] = s;
                        self.scenes_ok |= 1 << (index - 1);
                    }
                }
                if !last {
                    return Got::Nothing;
                }
                self.scenes_n = 0;
                for i in 0..SCENES_MAX {
                    if self.scenes_ok & 1 << i != 0 {
                        self.scenes[self.scenes_n] = self.scenes_pending[i];
                        self.scenes_n += 1;
                    }
                }
                self.scenes_call.after(now, self.period());
                return Got::Saved;
            }
        }
        let got = self.controls_call.take(m);
        let period = self.room_period(now);
        match got {
            rpc::Got::Nothing => Got::Nothing,
            rpc::Got::Status(s) => {
                if self.open.is_some() {
                    self.controls_call.after(now, if s == rpc::ASK { ASK_AGAIN_MS } else { period });
                }
                if s != rpc::OK {
                    self.status = status(s);
                }
                Got::Changed
            }
            rpc::Got::Record { index, record, last, .. } => {
                if index == 0 {
                    if let Some(h) = HomeHead::decode(record) {
                        self.head = h;
                    }
                } else if let (Some(c), true) = (HomeControl::decode(record), (index as usize) <= CONTROLS_MAX) {
                    self.controls_pending[index as usize - 1] = c;
                    self.controls_ok |= 1 << (index - 1);
                }
                if !last {
                    return Got::Nothing;
                }
                if self.asked != self.open || self.open.is_none() {
                    return Got::Nothing; // for a room that is no longer on screen
                }
                self.controls_n = 0;
                for i in 0..CONTROLS_MAX {
                    if self.controls_ok & 1 << i != 0 {
                        self.controls[self.controls_n] = self.controls_pending[i];
                        self.controls_n += 1;
                    }
                }
                self.controls_fetched = true;
                self.kept = self.open;
                self.status = Status::Ok;
                self.controls_call.after(now, self.room_period(now));
                Got::Saved
            }
        }
    }

    fn write_reply(&mut self, m: &[u8], now: u32) -> Got {
        let Some(w) = &mut self.write else { return Got::Nothing };
        let target = w.target;
        let notice = match w.call.take(m) {
            rpc::Got::Nothing => return Got::Nothing,
            rpc::Got::Record { index, record, last, .. } => {
                if index == 0 {
                    if let Some(h) = HomeHead::decode(record) {
                        self.head = h;
                    }
                } else if let Some(c) = HomeControl::decode(record) {
                    self.written = Some(c);
                }
                if !last {
                    return Got::Nothing;
                }
                None
            }
            rpc::Got::Status(rpc::OK) => None,
            rpc::Got::Status(rpc::OPEN_PHONE) => Some(Notice::OpenPhone),
            rpc::Got::Status(rpc::UNKNOWN) => Some(Notice::Unknown),
            rpc::Got::Status(rpc::BAD_REQUEST) => Some(Notice::Gone),
            rpc::Got::Status(rpc::ASK) => Some(Notice::Ask { secure: target.secure() }),
            rpc::Got::Status(rpc::DENIED) => Some(Notice::Denied { secure: target.secure() }),
            rpc::Got::Status(_) => Some(Notice::Failed),
        };
        self.write = None;
        match notice {
            None => {
                if let Some(c) = self.written.take() {
                    if let Some(k) = self.controls[..self.controls_n].iter().position(|x| x.id == c.id) {
                        self.controls[k] = c;
                    }
                }
                self.notice = match target {
                    Target::Scene { id, .. } => Some((Notice::SceneRan(self.scenes[..self.scenes_n].iter().position(|s| s.id == id)), now)),
                    _ => None,
                };
                // the crown moved on while this one was on its way
                if let Some((id, value)) = self.later.take() {
                    self.start(Target::Level { id, value }, now);
                }
            }
            Some(n) => {
                self.later = None;
                self.notice = Some((n, now));
                if n == Notice::OpenPhone {
                    self.watch_until = Some(now.wrapping_add(TAP_WATCH_MS));
                }
            }
        }
        // the room's other values and the rooms' "on" counts may have moved with it
        if self.open.is_some() {
            self.controls_call.after(now, 1_500);
        }
        self.rooms_call.after(now, 2_000);
        Got::Changed
    }

    /// The cache blob into `out` ([`BLOB_MAX`] bytes); its length, 0 if there is nothing to keep.
    pub fn save(&self, out: &mut [u8]) -> usize {
        if self.status != Status::Ok && self.rooms_n == 0 {
            return 0;
        }
        out[..2].copy_from_slice(MAGIC);
        out[2] = (self.head.fahrenheit as u8) << 1 | (self.head.hidden as u8) << 2;
        let mut at = 3;
        out[at] = self.rooms_n as u8;
        at += 1;
        for r in &self.rooms[..self.rooms_n] {
            let n = r.encode(&mut out[at + 1..]);
            out[at] = n as u8;
            at += 1 + n;
        }
        out[at] = self.scenes_n as u8;
        at += 1;
        for s in &self.scenes[..self.scenes_n] {
            let n = s.encode(&mut out[at + 1..]);
            out[at] = n as u8;
            at += 1 + n;
        }
        let (room, n) = match self.kept {
            Some(r) if self.controls_fetched => (r, self.controls_n),
            _ => (0xFFFF, 0),
        };
        out[at..at + 2].copy_from_slice(&room.to_le_bytes());
        out[at + 2] = n as u8;
        at += 3;
        for c in &self.controls[..n] {
            let k = c.encode(&mut out[at + 1..]);
            out[at] = k as u8;
            at += 1 + k;
        }
        at
    }

    /// The cache from [`Model::save`]; anything that doesn't read is left out.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() < 4 || &b[..2] != MAGIC {
            return;
        }
        self.head.fahrenheit = b[2] & 2 != 0;
        self.head.hidden = b[2] & 4 != 0;
        let mut at = 3;
        let next = |b: &[u8], at: &mut usize| -> Option<(usize, usize)> {
            let n = *b.get(*at)? as usize;
            let start = *at + 1;
            if start + n > b.len() {
                return None;
            }
            *at = start + n;
            Some((start, start + n))
        };
        let Some(&rooms) = b.get(at) else { return };
        at += 1;
        for _ in 0..rooms {
            let Some((s, e)) = next(b, &mut at) else { return };
            if let (Some(r), true) = (HomeRoom::decode(&b[s..e]), self.rooms_n < ROOMS_MAX) {
                self.rooms[self.rooms_n] = r;
                self.rooms_n += 1;
            }
        }
        let Some(&scenes) = b.get(at) else { return };
        at += 1;
        for _ in 0..scenes {
            let Some((s, e)) = next(b, &mut at) else { return };
            if let (Some(x), true) = (HomeScene::decode(&b[s..e]), self.scenes_n < SCENES_MAX) {
                self.scenes[self.scenes_n] = x;
                self.scenes_n += 1;
            }
        }
        let Some(r) = b.get(at..at + 3) else { return };
        let room = u16::from_le_bytes([r[0], r[1]]);
        let n = r[2] as usize;
        at += 3;
        let mut k = 0;
        for _ in 0..n {
            let Some((s, e)) = next(b, &mut at) else { break };
            if let (Some(c), true) = (HomeControl::decode(&b[s..e]), k < CONTROLS_MAX) {
                self.controls[k] = c;
                k += 1;
            }
        }
        if room != 0xFFFF {
            (self.kept, self.controls_n, self.controls_fetched) = (Some(room), k, true);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// text

/// A short line for the screen, built with `write!`: at most 120 bytes, under the loader's 128 B of text, cut
/// at a character so it stays valid UTF-8.
pub struct Line {
    buf: [u8; 120],
    len: usize,
}

impl Line {
    pub const fn new() -> Line {
        Line { buf: [0; 120], len: 0 }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let s = rpc::utf8_cut(s.as_bytes(), self.buf.len() - self.len);
        let n = s.len();
        self.buf[self.len..self.len + n].copy_from_slice(s.as_bytes());
        self.len += n;
        Ok(())
    }
}

pub fn kind_name(kind: u8) -> &'static str {
    match kind {
        home::LIGHT => "Light",
        home::SWITCH => "Switch",
        home::OUTLET => "Outlet",
        home::FAN => "Fan",
        home::THERMOSTAT => "Thermostat",
        home::LOCK => "Lock",
        home::GARAGE => "Garage Door",
        home::DOOR => "Door",
        home::WINDOW => "Window",
        home::BLIND => "Blind",
        home::TEMPERATURE => "Temperature",
        home::HUMIDITY => "Humidity",
        home::CONTACT => "Contact Sensor",
        home::MOTION => "Motion Sensor",
        home::LEAK => "Leak Sensor",
        home::SMOKE => "Smoke Alarm",
        _ => "Accessory",
    }
}

/// A room's name, or "Room 3" when names stay on the phone.
pub fn room_name(m: &Model, i: usize) -> Line {
    let mut l = Line::new();
    let r = &m.rooms[i];
    if r.name.is_empty() {
        let _ = write!(l, "Room {}", i + 1);
    } else {
        let _ = l.write_str(r.name.as_str());
    }
    l
}

/// A control's name, or its kind and a number within the room ("Light 2").
pub fn control_name(m: &Model, i: usize) -> Line {
    let mut l = Line::new();
    let c = &m.controls[i];
    if c.name.is_empty() {
        let n = m.controls[..i].iter().filter(|x| x.kind == c.kind).count() + 1;
        let _ = write!(l, "{} {}", kind_name(c.kind), n);
    } else {
        let _ = l.write_str(c.name.as_str());
    }
    l
}

pub fn scene_name(m: &Model, i: usize) -> Line {
    let mut l = Line::new();
    let s = &m.scenes[i];
    if s.name.is_empty() {
        let _ = write!(l, "Scene {}", i + 1);
    } else {
        let _ = l.write_str(s.name.as_str());
    }
    l
}

/// A temperature in 0.1 °C as the phone shows it, a plain number: "21.5" or "71". The watch's fonts have no
/// degree sign (it draws as a blank).
pub fn temp(tenths_c: i16, fahrenheit: bool, out: &mut Line) {
    let t = tenths_c as i32;
    if fahrenheit {
        let f = 9 * t + 1600; // °F × 50
        let f = (f + if f >= 0 { 25 } else { -25 }) / 50; // whole °F, rounded
        let _ = write!(out, "{f}");
    } else if t % 10 == 0 {
        let _ = write!(out, "{}", t / 10);
    } else {
        let _ = write!(out, "{}{}.{}", if t < 0 { "-" } else { "" }, (t / 10).abs(), (t % 10).abs());
    }
}

/// What the control's row says about it now.
pub fn detail(m: &Model, c: &HomeControl, out: &mut Line) {
    if c.has(HomeControl::UNREACHABLE) {
        let _ = out.write_str("No Response");
        return;
    }
    if c.has(HomeControl::UNKNOWN) {
        let _ = out.write_str("Not known yet");
        return;
    }
    let f = m.head.fahrenheit;
    let level = c.has(HomeControl::LEVEL);
    let _ = match c.kind {
        home::LIGHT | home::FAN if c.on() && level => write!(out, "On, {}%", c.level),
        home::LIGHT | home::SWITCH | home::FAN => out.write_str(if c.on() { "On" } else { "Off" }),
        home::OUTLET if c.on() && c.state == 1 => out.write_str("On, in use"),
        home::OUTLET => out.write_str(if c.on() { "On" } else { "Off" }),
        home::THERMOSTAT => {
            let _ = out.write_str(match c.state {
                1 => "Heating to ",
                2 => "Cooling to ",
                _ => "Set to ",
            });
            temp(c.level, f, out);
            Ok(())
        }
        home::LOCK => out.write_str(match c.state {
            0 => "Unlocked",
            1 => "Locked",
            2 => "Jammed",
            _ => "Unknown",
        }),
        home::GARAGE => out.write_str(match c.state {
            0 => "Open",
            1 => "Closed",
            2 => "Opening",
            3 => "Closing",
            _ => "Stopped",
        }),
        home::DOOR | home::WINDOW | home::BLIND => match (c.state, c.now) {
            (0, _) if level && c.now != c.level => out.write_str("Closing"),
            (1, _) if level && c.now != c.level => out.write_str("Opening"),
            (_, 0) => out.write_str("Closed"),
            (_, 100) => out.write_str("Open"),
            (_, p) => write!(out, "{p}% Open"),
        },
        home::TEMPERATURE => {
            temp(c.now, f, out);
            out.write_str(" degrees")
        }
        home::HUMIDITY => write!(out, "{}%", c.now),
        home::CONTACT => out.write_str(if c.on() { "Open" } else { "Closed" }),
        home::MOTION => out.write_str(if c.on() { "Motion" } else { "No Motion" }),
        home::LEAK => out.write_str(if c.on() { "Leak Detected" } else { "No Leak" }),
        home::SMOKE => out.write_str(if c.on() { "Smoke Detected" } else { "No Smoke" }),
        _ => Ok(()),
    };
}

/// A tap on the row does something.
pub fn tappable(c: &HomeControl) -> bool {
    !c.has(HomeControl::UNREACHABLE) && (c.has(HomeControl::SWITCHABLE) || c.kind == home::THERMOSTAT && c.has(HomeControl::LEVEL))
}

/// A press and hold (or a tap on a thermostat) opens the level screen.
pub fn has_level(c: &HomeControl) -> bool {
    c.has(HomeControl::LEVEL) && !c.has(HomeControl::SECURE) && !c.has(HomeControl::UNREACHABLE)
}

/// Lit on the row: power on, unlocked, open, detecting.
pub fn active(c: &HomeControl) -> bool {
    match c.kind {
        home::LOCK => c.state != 1,
        home::THERMOSTAT => c.state != 0,
        home::TEMPERATURE | home::HUMIDITY => false,
        _ => c.on(),
    }
}

/// The confirm's question and button for a secure control: ("Unlock?", "Unlock").
pub fn secure_action(c: &HomeControl) -> (&'static str, &'static str) {
    match (c.kind, c.on()) {
        (home::LOCK, true) => ("Unlock?", "Unlock"),
        (home::LOCK, false) => ("Lock?", "Lock"),
        (_, true) => ("Close?", "Close"),
        (_, false) => ("Open?", "Open"),
    }
}

/// The level screen's number, in the stock dot digits (which have no percent or degree sign): "80", "21.5".
pub fn level_text(m: &Model, c: &HomeControl, value: i16, out: &mut Line) {
    if c.kind == home::THERMOSTAT {
        temp(value, m.head.fahrenheit, out);
    } else {
        let _ = write!(out, "{value}");
    }
}

/// What the level screen's number is, under the control's name: "Brightness, percent".
pub fn level_caption(c: &HomeControl) -> &'static str {
    match c.kind {
        home::THERMOSTAT => "Target temperature",
        home::FAN => "Speed, percent",
        home::LIGHT => "Brightness, percent",
        _ => "Open, percent",
    }
}

/// The confirm's question: "Unlock Front Door?", or for a scene that locks or opens something, "Run Good Night?
/// It locks, unlocks or opens something".
pub fn confirm_text(m: &Model, target: Target, i: usize) -> Line {
    let mut l = Line::new();
    let _ = match target {
        Target::Scene { .. } => write!(l, "Run {}? It locks, unlocks or opens something", scene_name(m, i).as_str()),
        _ => {
            let (_, verb) = secure_action(&m.controls[i]);
            write!(l, "{verb} {}?", control_name(m, i).as_str())
        }
    };
    l
}

/// The level one crown detent away from `value`: 5 % for brightness, speed and position; one step of the
/// thermostat's (whole degrees in °F).
pub fn crown_level(m: &Model, c: &HomeControl, value: i16, delta: i16) -> i16 {
    let step = if c.kind == home::THERMOSTAT {
        if m.head.fahrenheit { 5 } else { (c.step as i16).max(5) } // 0.5 °C, or about 1 °F
    } else {
        5
    };
    let v = value as i32 + delta as i32 * step as i32;
    let v = if c.kind == home::THERMOSTAT || step == 0 { v } else { v / step as i32 * step as i32 };
    v.clamp(c.min as i32, c.max.max(c.min) as i32) as i16
}

pub fn notice_text(m: &Model, n: Notice) -> Line {
    let mut l = Line::new();
    let _ = match n {
        Notice::SceneRan(Some(i)) => write!(l, "{} ran", scene_name(m, i).as_str()),
        Notice::SceneRan(None) => l.write_str("Scene ran"),
        Notice::OpenPhone => l.write_str("Tap the notification on your phone to finish"),
        Notice::Unknown => l.write_str("Home didn't answer. Check before you try again"),
        Notice::Failed => l.write_str("Home couldn't do that. The accessory may be off or out of range"),
        Notice::Gone => l.write_str("Home has changed. Try again"),
        Notice::Ask { secure: false } => l.write_str("Allow Home in FMC Companion on your phone"),
        Notice::Ask { secure: true } => l.write_str("Allow locks and doors in FMC Companion on your phone"),
        Notice::Denied { secure: false } => l.write_str("Home is off for this app. Turn it on in FMC Companion"),
        Notice::Denied { secure: true } => l.write_str("Locks and doors are off. Turn them on in FMC Companion"),
        Notice::NoPhone => l.write_str("Phone not reachable. Nothing was sent"),
    };
    l
}

/// What to say instead of a list that is empty.
pub fn empty_text(m: &Model) -> &'static str {
    match m.status {
        Status::Ask => "Allow Home in FMC Companion on your phone",
        Status::Denied => "Home is off for this app. Turn it on in FMC Companion: Apps, Home",
        Status::Unavailable => "Home needs an iPhone with the Home app set up",
        Status::OpenPhone => "Open FMC Companion on your phone once to load your Home",
        _ if m.silent() => "Phone not reachable",
        Status::Waiting => "Asking your phone...",
        Status::Ok => "No accessories in Home",
    }
}

/// A line over a list from the cache, when the phone isn't giving a fresh one: what to do about it.
pub fn note(m: &Model) -> Option<&'static str> {
    match m.status {
        Status::Ask => Some("Allow Home in FMC Companion on your phone"),
        Status::Denied => Some("Home is off for this app in FMC Companion"),
        Status::Unavailable => Some("Home needs an iPhone with Home set up"),
        Status::OpenPhone => Some("Open FMC Companion on your phone"),
        _ if m.silent() => Some("Phone not reachable"),
        _ => None,
    }
}

/// A line under a list when the values are the phone's last ones, not read now.
pub fn live_note(m: &Model) -> Option<&'static str> {
    (m.status == Status::Ok && !m.silent() && !m.head.live).then_some("Open FMC Companion for live values")
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    /// An answer of `status` with `records`, as the phone sends it: one message per record.
    fn answer(id: u8, status: u8, records: &[&[u8]]) -> Vec<Vec<u8>> {
        if records.is_empty() {
            return std::vec![std::vec![b'R', b'1', b'A', id, status, 0, 0]];
        }
        let n = records.len() as u8;
        records.iter().enumerate().map(|(i, r)| {
            let mut m = std::vec![b'R', b'1', b'A', id, status, i as u8, n];
            m.extend_from_slice(r);
            m
        }).collect()
    }

    fn feed(m: &mut Model, msgs: Vec<Vec<u8>>, now: u32) -> Got {
        let mut got = Got::Nothing;
        for x in msgs {
            let g = m.reply(&x, now);
            if g != Got::Nothing {
                got = g;
            }
        }
        got
    }

    fn control(id: u16, kind: u8, flags: u8, level: i16) -> HomeControl {
        HomeControl { id, kind, flags, level, now: 0, min: 0, max: 100, step: 1, state: 0, name: rpc::Text::EMPTY }
    }

    fn rec(c: &HomeControl) -> Vec<u8> {
        let mut out = [0u8; HomeControl::RECORD_MAX];
        let n = c.encode(&mut out);
        out[..n].to_vec()
    }

    /// The model with room 5 open and its controls from the phone; returns the next id.
    fn with_room() -> (Model, u8) {
        let mut m = Model::new();
        m.ask_now(0);
        let rooms = m.poll(0).unwrap();
        assert_eq!(rooms[4], rpc::method::HOME_ROOMS);
        m.sent(0, 0);
        let room = HomeRoom { room: 5, count: 2, on: 1, name: rpc::Text::new(b"Den") };
        let mut r = [0u8; HomeRoom::RECORD_MAX];
        let n = room.encode(&mut r);
        assert_eq!(feed(&mut m, answer(rooms[3], rpc::OK, &[&[1, 1], &r[..n]]), 10), Got::Saved);
        assert!(m.head.live && m.rooms_n == 1);
        let scenes = m.poll(10).unwrap();
        feed(&mut m, answer(scenes[3], rpc::OK, &[&[1, 0]]), 20);
        m.show(Some(5), 30);
        let q = m.poll(30).unwrap();
        assert_eq!(&q[4..], &[rpc::method::HOME_CONTROLS, 5, 0]);
        let lamp = control(12, home::LIGHT, HomeControl::ON | HomeControl::SWITCHABLE | HomeControl::LEVEL, 80);
        let lock = control(15, home::LOCK, HomeControl::SECURE | HomeControl::SWITCHABLE | HomeControl::ON, 0);
        assert_eq!(feed(&mut m, answer(q[3], rpc::OK, &[&[1, 2], &rec(&lamp), &rec(&lock)]), 40), Got::Saved);
        assert_eq!(m.controls_n, 2);
        (m, q[3])
    }

    #[test]
    fn a_write_goes_once_and_its_answer_updates_the_row() {
        let (mut m, _) = with_room();
        assert!(m.start(Target::Power { id: 12, on: false, secure: false }, 100));
        let w = m.poll(100).unwrap();
        assert_eq!(&w[4..], &[rpc::method::HOME_SET, 12, 0, rpc::HOME_POWER, 0, 0, 0]);
        m.sent(0, 100);
        assert_eq!(m.writing(), Some(12));
        // a second change while it is on its way is refused, a level is kept for after
        assert!(!m.start(Target::Power { id: 15, on: false, secure: true }, 110));
        // 3 s and more without an answer: never sent again
        for t in [3_100, 6_100, 11_000] {
            let again = m.poll(t);
            assert!(again.is_none_or(|q| q[4] != rpc::method::HOME_SET), "resent at {t}");
        }
        let off = control(12, home::LIGHT, HomeControl::SWITCHABLE | HomeControl::LEVEL, 80);
        assert_eq!(feed(&mut m, answer(w[3], rpc::OK, &[&[1, 1], &rec(&off)]), 11_500), Got::Changed);
        assert!(!m.busy() && !m.control(12).unwrap().on() && m.notice.is_none());
    }

    #[test]
    fn no_answer_ends_as_unknown_and_is_not_sent_again() {
        let (mut m, _) = with_room();
        m.start(Target::Power { id: 12, on: false, secure: false }, 100);
        let w = m.poll(100).unwrap();
        m.sent(0, 100);
        assert!(!m.tick(100 + WRITE_WAIT_MS - 1));
        assert!(m.tick(100 + WRITE_WAIT_MS));
        assert_eq!(m.notice.map(|n| n.0), Some(Notice::Unknown));
        assert!(!m.busy());
        // a late answer changes nothing
        assert_eq!(feed(&mut m, answer(w[3], rpc::OK, &[&[1, 0]]), 20_000), Got::Nothing);
        for t in (20_000..80_000).step_by(1_000) {
            assert!(m.poll(t).is_none_or(|q| q[4] != rpc::method::HOME_SET));
        }
    }

    #[test]
    fn the_phones_refusals_become_notices() {
        for (status, notice) in [
            (rpc::OPEN_PHONE, Notice::OpenPhone),
            (rpc::UNKNOWN, Notice::Unknown),
            (rpc::UNAVAILABLE, Notice::Failed),
            (rpc::BAD_REQUEST, Notice::Gone),
            (rpc::ASK, Notice::Ask { secure: true }),
            (rpc::DENIED, Notice::Denied { secure: true }),
        ] {
            let (mut m, _) = with_room();
            m.start(Target::Power { id: 15, on: false, secure: true }, 100);
            let w = m.poll(100).unwrap();
            assert_eq!(&w[4..], &[rpc::method::HOME_SET, 15, 0, rpc::HOME_POWER, 0, 0, 1]);
            m.sent(0, 100);
            feed(&mut m, answer(w[3], status, &[]), 200);
            assert_eq!(m.notice.map(|n| n.0), Some(notice));
            assert!(!m.busy());
            assert!(m.poll(5_000).is_none_or(|q| q[4] != rpc::method::HOME_SET));
            if notice == Notice::OpenPhone {
                // the room is watched closely for the tap on the phone
                assert_eq!(m.room_period(1_000), ROOM_LIVE_MS);
            }
        }
    }

    #[test]
    fn a_full_outbox_sends_it_again_no_phone_ends_it() {
        let (mut m, _) = with_room();
        m.start(Target::Scene { id: 40, secure: false }, 100);
        let w = m.poll(100).unwrap();
        assert_eq!(&w[4..], &[rpc::method::HOME_SCENE, 40, 0, 0]);
        assert_eq!(m.sent(-11, 100), Got::Nothing);
        assert!(m.poll(100 + RESEND_MS - 1).is_none_or(|q| q[4] != rpc::method::HOME_SCENE));
        let again = m.poll(100 + RESEND_MS).unwrap();
        assert_eq!(again[4], rpc::method::HOME_SCENE);
        assert_eq!(m.sent(-107, 500), Got::Changed);
        assert_eq!(m.notice.map(|n| n.0), Some(Notice::NoPhone));
        assert!(!m.busy());
    }

    #[test]
    fn a_read_sent_while_a_write_waits_does_not_count_as_the_write() {
        let (mut m, _) = with_room();
        m.start(Target::Scene { id: 40, secure: false }, 100);
        m.poll(100).unwrap();
        m.sent(-11, 100); // waits RESEND_MS
        m.ask_now(150);
        let r = m.poll(150).unwrap();
        assert_eq!(r[4], rpc::method::HOME_ROOMS);
        m.sent(0, 150);
        assert!(m.write.is_some_and(|w| w.sent.is_none()));
    }

    #[test]
    fn the_crowns_latest_level_goes_after_the_answer() {
        let (mut m, _) = with_room();
        m.start(Target::Level { id: 12, value: 50 }, 100);
        let w = m.poll(100).unwrap();
        m.sent(0, 100);
        assert!(m.start(Target::Level { id: 12, value: 30 }, 200));
        assert!(m.start(Target::Level { id: 12, value: 20 }, 300));
        feed(&mut m, answer(w[3], rpc::OK, &[&[1, 1], &rec(&control(12, home::LIGHT, 41, 50))]), 400);
        let next = m.poll(400).unwrap();
        assert_eq!(&next[4..], &[rpc::method::HOME_SET, 12, 0, rpc::HOME_LEVEL, 20, 0, 0]);
    }

    #[test]
    fn a_scene_that_ran_says_so() {
        let (mut m, _) = with_room();
        m.scenes[0] = HomeScene { id: 40, flags: 0, name: rpc::Text::new(b"Movie") };
        m.scenes_n = 1;
        m.start(Target::Scene { id: 40, secure: false }, 100);
        let w = m.poll(100).unwrap();
        m.sent(0, 100);
        feed(&mut m, answer(w[3], rpc::OK, &[&[1, 0]]), 200);
        assert_eq!(notice_text(&m, m.notice.unwrap().0).as_str(), "Movie ran");
        assert!(!m.tick(200 + NOTICE_MS - 1));
        assert!(m.tick(200 + NOTICE_MS) && m.notice.is_none());
    }

    #[test]
    fn the_cache_brings_back_rooms_scenes_and_the_last_room() {
        let (mut m, _) = with_room();
        m.scenes[0] = HomeScene { id: 40, flags: HomeControl::SECURE, name: rpc::Text::EMPTY };
        m.scenes_n = 1;
        m.show(None, 500);
        let mut blob = [0u8; BLOB_MAX];
        let n = m.save(&mut blob);
        let mut k = Model::new();
        k.load(&blob[..n]);
        assert_eq!((k.rooms_n, k.scenes_n, k.controls_n), (1, 1, 2));
        assert_eq!(k.rooms[0].name.as_str(), "Den");
        k.show(Some(5), 0);
        assert_eq!(k.controls_n, 2); // shown before the phone answers
        k.show(Some(6), 0);
        assert_eq!(k.controls_n, 0);
        // the largest model fits
        let mut big = Model::new();
        big.status = Status::Ok;
        let name = rpc::Text::new("Ж".repeat(16).as_bytes());
        big.rooms = [HomeRoom { room: 1, count: 1, on: 1, name }; ROOMS_MAX];
        big.rooms_n = ROOMS_MAX;
        big.scenes = [HomeScene { id: 1, flags: 0, name }; SCENES_MAX];
        big.scenes_n = SCENES_MAX;
        big.controls = [HomeControl { name, ..control(1, 1, 0, 0) }; CONTROLS_MAX];
        big.controls_n = CONTROLS_MAX;
        (big.kept, big.controls_fetched) = (Some(1), true);
        assert!(big.save(&mut blob) <= BLOB_MAX);
        assert!(BLOB_MAX <= 4096);
        k.load(&blob[..2]); // short: ignored
    }

    #[test]
    fn texts() {
        let mut m = Model::new();
        let mut l = Line::new();
        temp(215, false, &mut l);
        assert_eq!(l.as_str(), "21.5");
        let mut l = Line::new();
        temp(215, true, &mut l);
        assert_eq!(l.as_str(), "71");
        let mut l = Line::new();
        temp(-35, false, &mut l);
        assert_eq!(l.as_str(), "-3.5");
        let mut l = Line::new();
        temp(-200, true, &mut l);
        assert_eq!(l.as_str(), "-4");
        m.controls[0] = control(1, home::LIGHT, HomeControl::ON | HomeControl::LEVEL, 80);
        m.controls[1] = control(2, home::LIGHT, 0, 0);
        m.controls[2] = control(3, home::LOCK, HomeControl::SECURE, 0);
        m.controls_n = 3;
        assert_eq!(control_name(&m, 1).as_str(), "Light 2");
        let mut d = Line::new();
        detail(&m, &m.controls[0], &mut d);
        assert_eq!(d.as_str(), "On, 80%");
        assert_eq!(secure_action(&m.controls[2]), ("Lock?", "Lock"));
        let t = HomeControl { kind: home::THERMOSTAT, min: 100, max: 380, step: 5, level: 215, ..control(9, 0, HomeControl::LEVEL, 0) };
        assert_eq!(crown_level(&m, &t, 215, 1), 220);
        assert_eq!(crown_level(&m, &t, 375, 3), 380);
        assert_eq!(crown_level(&m, &m.controls[0], 83, 1), 85);
        assert_eq!(crown_level(&m, &m.controls[0], 3, -1), 0);
    }
}
