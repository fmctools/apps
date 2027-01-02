//! The way to Home Assistant, without `Api`: the setup from the app's storage on the phone (`storage.get` of the
//! address, the picks and each pick's entity id), then `http.request` through FMC Companion, one at a time: a
//! change the user asked for first, then the reads that confirm it, then every device in turn, again every
//! [`POLL_MS`] while the app is shown.

use crate::home::{self, Base, Device, EntityRef, Pick, Unread, Want, PICKS};
use crate::state;
use companion_rpc as rpc;

/// Every device is read again after this, while the app is on the screen.
pub const POLL_MS: u32 = 10_000;
/// Between two reads of a sweep.
const NEXT_MS: u32 = 100;
/// Between reads of a device that waits for its change.
const CONFIRM_POLL_MS: u32 = 700;
/// While the phone waits for the user (allow, set up), and after an error.
const USER_MS: u32 = 5 * 1000;
const RETRY_MS: u32 = 15 * 1000;
/// An answer carries at most 31 records after its head; the longest body is that many records long.
pub const BODY_MAX: usize = rpc::RECORD_MAX * 31;
/// The phone's word that the user saved something on the settings page.
const CHANGED: &[u8] = b"R1C";
/// Picks as the phone page stores them: at most the phone's 512 bytes a value.
pub const PICKS_TEXT: usize = 512;

/// What stands between the watch and Home Assistant, as the screen says it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    None,
    /// No address or no picks on the phone yet.
    NotSetUp,
    /// The phone asked the user to allow the request to the host.
    Ask,
    /// The user said no on the phone.
    Denied,
    /// Home Assistant refused the token (401).
    Token,
    /// No answer from Home Assistant, or no network on the phone.
    Unreachable,
}

/// What the open call is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Job {
    Address,
    Picks,
    /// The entity id of devices[i].
    EntityRef(usize),
    Read(usize),
    Write(usize),
}

/// What to send: one message, or the parts of one request.
pub enum Out<'a> {
    One(rpc::Msg),
    Parts(rpc::Parts<'a>),
}

pub struct Link {
    pub base: Option<Base>,
    pub devices: [Device; PICKS],
    pub count: usize,
    pub trouble: Trouble,
    picks: [u8; PICKS_TEXT],
    picks_len: usize,
    /// Setup to read from the phone, from this step on; `None` once it is read.
    setup: Option<Job>,
    /// The device list changed: the screen is built again. Devices whose tile changed, a bit each.
    pub rebuilt: bool,
    pub dirty: u16,
    /// The setup read from the phone differs from what the watch had stored.
    pub save: bool,
    call: rpc::Call,
    ids: u8,
    job: Option<Job>,
    /// The next device of the sweep; `count` when it is done.
    sweep: usize,
    /// The next device to confirm, round robin.
    confirm: usize,
    head: Option<(usize, u16)>,
    end: usize,
    body: [u8; BODY_MAX],
    out: [u8; rpc::JOINED_MAX],
}

const NO_PICK: Device = Device::new(Pick::NONE);

impl Link {
    pub const fn new() -> Link {
        Link {
            base: None,
            devices: [NO_PICK; PICKS],
            count: 0,
            trouble: Trouble::None,
            picks: [0; PICKS_TEXT],
            picks_len: 0,
            setup: Some(Job::Address),
            rebuilt: true,
            dirty: 0,
            save: false,
            call: rpc::Call::new(RETRY_MS),
            ids: 0,
            job: None,
            sweep: 0,
            confirm: 0,
            head: None,
            end: 0,
            body: [0; BODY_MAX],
            out: [0; rpc::JOINED_MAX],
        }
    }

    /// Read the setup from the phone again, then every device: at start, and when the settings page saved.
    pub fn refresh(&mut self, now: u32) {
        self.setup = Some(Job::Address);
        self.call.now(now);
    }

    /// Shown again: read every device now.
    pub fn resume(&mut self, now: u32) {
        self.sweep = 0;
        self.call.now(now);
    }

    /// The phone left the last call unanswered.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// Ms until [`Link::poll`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// The user asked something of devices[i] (`Device::tap` or `Device::ask` done): send it soon.
    pub fn asked(&mut self, i: usize, now: u32) {
        self.dirty |= 1 << i;
        let idle = !self.call.open();
        if idle {
            self.call.now(now);
        }
    }

    /// Changes that Home Assistant didn't show in time are given up; their tiles say so.
    pub fn tick(&mut self, now: u32) {
        for (i, d) in self.devices[..self.count].iter_mut().enumerate() {
            if d.expire(now) {
                self.dirty |= 1 << i;
            }
        }
    }

    /// What to send the phone now, when something is due.
    pub fn poll(&mut self, now: u32) -> Option<Out<'_>> {
        let call_id = self.call.due(now, &mut self.ids)?;
        (self.head, self.end) = (None, 0);
        let Some(job) = self.next_job() else {
            self.call.stop();
            return None;
        };
        self.job = Some(job);
        let base = self.base;
        let mut address = [0; 255];
        let mut payload = [0; 200];
        match job {
            Job::Address => rpc::storage_get(call_id, home::URL_KEY).map(Out::One),
            Job::Picks => rpc::storage_get(call_id, home::PICKS_KEY).map(Out::One),
            Job::EntityRef(i) => {
                let key = [b'e', b'0' + self.devices[i].pick.slot];
                rpc::storage_get(call_id, core::str::from_utf8(&key).unwrap_or("e0")).map(Out::One)
            }
            Job::Read(i) => {
                let length = home::read_request(&base?, &self.devices[i].entity?, &mut address)?;
                let target = core::str::from_utf8(address.get(..length)?).ok()?;
                rpc::http_request(call_id, rpc::http::GET, target, &[], &mut self.out).map(Out::Parts)
            }
            Job::Write(i) => {
                let d = &self.devices[i];
                let (length, size) = home::write_request(&base?, &d.entity?, d.pick.kind, d.want?, &mut address, &mut payload)?;
                let target = core::str::from_utf8(address.get(..length)?).ok()?;
                rpc::http_request(call_id, rpc::http::POST, target, &payload[..size], &mut self.out).map(Out::Parts)
            }
        }
    }

    fn next_job(&mut self) -> Option<Job> {
        if let Some(step) = self.setup {
            return Some(step);
        }
        let devices = &self.devices[..self.count];
        if let Some(i) = devices.iter().position(|d| d.want.is_some() && d.sent.is_none() && d.entity.is_some()) {
            return Some(Job::Write(i));
        }
        let n = self.count.max(1);
        for k in 0..n {
            let i = (self.confirm + k) % n;
            if devices.get(i).is_some_and(|d| d.sent.is_some()) {
                self.confirm = i + 1;
                return Some(Job::Read(i));
            }
        }
        if self.sweep >= self.count {
            self.sweep = 0;
        }
        // a device without an entity id is shown as not set, never asked for
        while self.sweep < self.count && self.devices[self.sweep].entity.is_none() {
            self.sweep += 1;
        }
        (self.sweep < self.count && self.base.is_some()).then_some(Job::Read(self.sweep))
    }

    /// One message from `api.recv`, at `now`.
    pub fn reply(&mut self, m: &[u8], now: u32) {
        if m == CHANGED {
            self.refresh(now);
            return;
        }
        let Some(job) = self.job else { return };
        match self.call.take(m) {
            rpc::Got::Nothing => {}
            rpc::Got::Status(s) => {
                self.status(job, s, now);
                self.schedule(now);
            }
            rpc::Got::Record { index, record, last, .. } => {
                self.put(job, index, record);
                if last {
                    self.done(job, now);
                    self.schedule(now);
                }
            }
        }
    }

    /// An answer without records: empty storage, or a status.
    fn status(&mut self, job: Job, s: u8, now: u32) {
        match (s, job) {
            (rpc::OK, _) => self.stored(job, &[]),
            (rpc::ASK, _) => self.trouble = Trouble::Ask,
            (rpc::DENIED, _) => self.trouble = Trouble::Denied,
            (rpc::UNAVAILABLE, _) => self.trouble = Trouble::Unreachable,
            (rpc::TOO_LARGE, Job::Read(i)) => self.unread(i, Unread::TooBig),
            // the change went out and its answer was too big, or no word came back: the reads tell
            (rpc::TOO_LARGE | UNKNOWN, Job::Write(i)) => self.devices[i].sent = Some(now),
            (_, Job::Write(i)) => self.refused(i, now),
            (_, Job::Read(i)) => self.unread(i, Unread::NotFound),
            _ => {}
        }
    }

    fn unread(&mut self, i: usize, why: Unread) {
        self.devices[i].unread = Some(why);
        self.devices[i].reading = None;
        self.dirty |= 1 << i;
        self.swept(i);
    }

    fn refused(&mut self, i: usize, now: u32) {
        self.devices[i].give_up(now);
        self.dirty |= 1 << i;
    }

    fn swept(&mut self, i: usize) {
        if i == self.sweep {
            self.sweep += 1;
        }
    }

    /// Record 0 is the head (the HTTP code and length, or the stored value's length); the body follows in chunks
    /// of [`rpc::RECORD_MAX`], in any order.
    fn put(&mut self, job: Job, index: u8, record: &[u8]) {
        if index == 0 {
            self.head = match job {
                Job::Read(_) | Job::Write(_) => rpc::HttpHead::decode(record).map(|h| (h.length as usize, h.code)),
                _ => rpc::storage_length(record).map(|n| (n as usize, 200)),
            };
            return;
        }
        let at = (index as usize - 1) * rpc::RECORD_MAX;
        let to = at + record.len();
        if let Some(b) = self.body.get_mut(at..to) {
            b.copy_from_slice(record);
        }
        self.end = self.end.max(to);
    }

    fn done(&mut self, job: Job, now: u32) {
        let Some((n, code)) = self.head else { return };
        let whole = (n == self.end || n == 0) && n <= BODY_MAX;
        match job {
            Job::Address | Job::Picks | Job::EntityRef(_) => {
                let mut v = [0u8; PICKS_TEXT];
                let n = if whole { n.min(PICKS_TEXT) } else { 0 };
                v[..n].copy_from_slice(&self.body[..n]);
                self.stored(job, &v[..n]);
            }
            Job::Read(i) => {
                self.swept(i);
                match code {
                    200 => match state::read(&self.body[..n]).filter(|_| whole) {
                        Some(r) => {
                            self.trouble = Trouble::None;
                            self.devices[i].read(r);
                            self.dirty |= 1 << i;
                        }
                        None => self.unread(i, Unread::NotFound),
                    },
                    404 => {
                        self.trouble = Trouble::None;
                        self.unread(i, Unread::NotFound);
                    }
                    401 | 403 => self.trouble = Trouble::Token,
                    _ => self.trouble = Trouble::Unreachable,
                }
            }
            Job::Write(i) => match code {
                200..=299 => {
                    self.trouble = Trouble::None;
                    self.devices[i].sent = Some(now);
                    self.dirty |= 1 << i;
                }
                401 | 403 => {
                    self.trouble = Trouble::Token;
                    self.refused(i, now);
                }
                _ => self.refused(i, now),
            },
        }
    }

    /// A storage value of the setup came (empty: not stored).
    fn stored(&mut self, job: Job, v: &[u8]) {
        self.setup = match job {
            Job::Address => {
                let base = Base::parse(v);
                if base != self.base {
                    self.save = true;
                }
                self.base = base;
                Some(Job::Picks)
            }
            Job::Picks => {
                if v != &self.picks[..self.picks_len] {
                    self.set_picks(v);
                    self.save = true;
                }
                (self.count > 0).then_some(Job::EntityRef(0))
            }
            Job::EntityRef(i) => {
                let e = EntityRef::from_storage(self.devices[i].pick.slot, v);
                if e != self.devices[i].entity {
                    self.devices[i].entity = e;
                    self.save = true;
                    self.dirty |= 1 << i;
                }
                (i + 1 < self.count).then_some(Job::EntityRef(i + 1))
            }
            _ => None,
        };
        if self.setup.is_none() {
            self.trouble = if self.base.is_none() || self.count == 0 { Trouble::NotSetUp } else { Trouble::None };
            self.sweep = 0;
        }
    }

    /// New picks: devices kept by slot when the same kind (their readings and changes with them).
    pub fn set_picks(&mut self, v: &[u8]) {
        let kept = v.len().min(PICKS_TEXT);
        self.picks[..kept].copy_from_slice(&v[..kept]);
        self.picks_len = kept;
        let mut picks = [Pick::NONE; PICKS];
        let count = home::parse_picks(&self.picks[..kept], &mut picks);
        let old = self.devices;
        for (i, p) in picks[..count].iter().enumerate() {
            let kept = old[..self.count].iter().find(|d| d.pick.slot == p.slot && d.pick.kind == p.kind);
            self.devices[i] = match kept {
                Some(d) => Device { pick: *p, ..*d },
                None => Device::new(*p),
            };
        }
        self.count = count;
        self.rebuilt = true;
    }

    /// After an answer: a change to send at once, a waiting device to read soon, the rest of the sweep, or a pause.
    fn schedule(&mut self, now: u32) {
        let devices = &self.devices[..self.count];
        let wait = if self.setup.is_some() {
            0
        } else if matches!(self.trouble, Trouble::Ask | Trouble::Denied | Trouble::NotSetUp) {
            USER_MS
        } else if devices.iter().any(|d| d.want.is_some() && d.sent.is_none() && d.entity.is_some()) {
            0
        } else if devices.iter().any(|d| d.sent.is_some()) {
            CONFIRM_POLL_MS
        } else if matches!(self.trouble, Trouble::Token | Trouble::Unreachable) {
            RETRY_MS
        } else if self.sweep < self.count {
            NEXT_MS
        } else {
            POLL_MS
        };
        self.call.after(now, wait);
    }

    /// The watch's own copy of the setup (`api.save`), so the tiles show at once next time: the address, the picks,
    /// and the ids that came over Bluetooth. Its length.
    pub fn save_blob(&self, out: &mut [u8; BLOB]) -> usize {
        let mut w = home::Writer::new(out);
        let base = self.base.as_ref().map_or(&[][..], Base::as_bytes);
        let mut put = || -> Option<()> {
            w.put(MAGIC)?;
            w.put(&[base.len() as u8])?;
            w.put(base)?;
            w.put(&(self.picks_len as u16).to_le_bytes())?;
            w.put(&self.picks[..self.picks_len])?;
            for d in &self.devices[..self.count] {
                match d.entity {
                    Some(EntityRef::Here { text, used }) => {
                        w.put(&[used])?;
                        w.put(&text[..usize::from(used)])?;
                    }
                    _ => w.put(&[0])?,
                }
            }
            Some(())
        };
        if put().is_none() {
            return 0;
        }
        w.len()
    }

    /// The copy [`Link::save_blob`] made; anything else is ignored.
    pub fn load_blob(&mut self, b: &[u8]) {
        let Some(mut b) = b.strip_prefix(MAGIC) else { return };
        let mut take = |n: usize| -> Option<&[u8]> {
            let (a, rest) = (b.get(..n)?, b.get(n..)?);
            b = rest;
            Some(a)
        };
        let Some(n) = take(1).map(|n| n[0] as usize) else { return };
        let Some(base) = take(n) else { return };
        let Some(len) = take(2).map(|l| u16::from_le_bytes([l[0], l[1]]) as usize) else { return };
        let Some(picks) = take(len).filter(|p| p.len() <= PICKS_TEXT) else { return };
        let base = Base::parse(base);
        let mut text = [0u8; PICKS_TEXT];
        text[..picks.len()].copy_from_slice(picks);
        let mut ids = [(0usize, [0u8; home::ENTITY_MAX]); PICKS];
        for id in ids.iter_mut() {
            let Some(n) = take(1).map(|n| n[0] as usize) else { break };
            let Some(v) = take(n) else { return };
            if n <= home::ENTITY_MAX {
                id.0 = n;
                id.1[..n].copy_from_slice(v);
            }
        }
        self.base = base;
        self.set_picks(&text[..len]);
        for (d, (n, v)) in self.devices[..self.count].iter_mut().zip(ids) {
            d.entity = EntityRef::from_storage(d.pick.slot, &v[..n]);
        }
    }

    /// Asks devices[i] for `want` (a dial's value).
    pub fn ask(&mut self, i: usize, want: Want, now: u32) {
        if i < self.count {
            self.devices[i].ask(want);
            self.asked(i, now);
        }
    }

    /// A tap on devices[i]'s switch.
    pub fn tap(&mut self, i: usize, now: u32) {
        if i < self.count {
            self.devices[i].tap();
            self.asked(i, now);
        }
    }
}

/// Status 7 of the companion's spec: a write went out and no word came back in time.
const UNKNOWN: u8 = 7;
/// The start of the watch's copy of the setup, and its version.
const MAGIC: &[u8] = b"HL1";
/// The longest copy: the magic, the address, the picks and ten ids.
pub const BLOB: usize = 3 + 1 + home::BASE_MAX + 2 + PICKS_TEXT + PICKS * (1 + home::ENTITY_MAX);

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
