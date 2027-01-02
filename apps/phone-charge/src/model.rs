//! Phone battery state, without `Api`: the `phone.battery` call, the cache blob, and the labels
//! the screen and the widget card show. Russian is the default; English is a tap away.

use companion_rpc::{self as rpc, Battery, Call};

/// Ask again this often while the app or the page is on screen, so a charge can be watched.
pub const PERIOD_MS: u32 = 5_000;
/// While the phone waits for the user to allow a method (battery itself needs no grant).
pub const ASK_AGAIN_MS: u32 = 10_000;
/// Cache blob: magic, level (`0xFF` if none), plugged, English flag.
const MAGIC: &[u8; 2] = b"B2";
const MAGIC_V1: &[u8; 2] = b"B1";
pub const BLOB_MAX: usize = 5;
/// Widget title is at most 23 bytes; the value at most 39, with one `\n`.
pub const WIDGET_TITLE: &str = "Телефон";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// No answer yet since start.
    Waiting,
    Ok,
    Ask,
    Denied,
    /// UNAVAILABLE, BAD_REQUEST and anything unknown: the phone answered without a level.
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Got {
    Nothing,
    /// Status or silence: redraw.
    Changed,
    /// A new reading: redraw and store.
    Saved,
}

pub struct Model {
    /// Last known level 0–100, if any answer or cache had one.
    pub level: Option<u8>,
    /// Last known plugged-in flag (charging or full).
    pub plugged: bool,
    /// English labels. The SDK has no language call, so this starts false and a tap flips it.
    pub english: bool,
    pub status: Status,
    call: Call,
    ids: u8,
}

impl Model {
    pub const fn new() -> Self {
        Model {
            level: None,
            plugged: false,
            english: false,
            status: Status::Waiting,
            call: Call::new(PERIOD_MS),
            ids: 0,
        }
    }

    /// A request to send now, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        Some(rpc::phone_battery(id))
    }

    /// Ms until [`Model::poll`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// Ask at once (start, RESUME), with a fresh back-off.
    pub fn ask_now(&mut self, now: u32) {
        self.call.now(now);
    }

    /// The last request went unanswered.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// One message from the channel. Replies to anything but the latest request are dropped.
    pub fn reply(&mut self, m: &[u8], now: u32) -> Got {
        match self.call.take(m) {
            rpc::Got::Nothing => Got::Nothing,
            rpc::Got::Status(s) => {
                self.status = match s {
                    rpc::OK => Status::Ok,
                    rpc::ASK => Status::Ask,
                    rpc::DENIED => Status::Denied,
                    _ => Status::Unavailable,
                };
                self.call.after(now, if self.status == Status::Ask { ASK_AGAIN_MS } else { PERIOD_MS });
                Got::Changed
            }
            rpc::Got::Record { record, last, .. } => {
                if let Some(b) = Battery::decode(record) {
                    self.level = Some(b.level.min(100));
                    self.plugged = b.plugged;
                }
                if !last {
                    return Got::Nothing;
                }
                if self.level.is_some() {
                    self.status = Status::Ok;
                    self.call.after(now, PERIOD_MS);
                    Got::Saved
                } else {
                    self.status = Status::Unavailable;
                    self.call.after(now, PERIOD_MS);
                    Got::Changed
                }
            }
        }
    }

    /// The cache blob into `out`; its length, 0 if `out` is too small.
    pub fn save(&self, out: &mut [u8]) -> usize {
        if out.len() < BLOB_MAX {
            return 0;
        }
        out[..2].copy_from_slice(MAGIC);
        out[2] = self.level.map(|n| n.min(100)).unwrap_or(0xFF);
        out[3] = self.plugged as u8;
        out[4] = self.english as u8;
        BLOB_MAX
    }

    /// Restores a cache blob; anything it cannot read leaves the model empty.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() >= 4 && &b[..2] == MAGIC_V1 && b[2] <= 100 && b[3] <= 1 {
            self.level = Some(b[2]);
            self.plugged = b[3] == 1;
            return;
        }
        if b.len() < BLOB_MAX || &b[..2] != MAGIC || b[3] > 1 || b[4] > 1 {
            return;
        }
        if b[2] <= 100 {
            self.level = Some(b[2]);
            self.plugged = b[3] == 1;
        }
        self.english = b[4] == 1;
    }

    pub fn toggle_language(&mut self) {
        self.english = !self.english;
    }

    pub fn title(&self) -> &'static str {
        if self.english { "Phone" } else { WIDGET_TITLE }
    }

    pub fn widget_title(&self) -> &'static str {
        self.title()
    }

    /// Shown when there is no more urgent hint: the SDK cannot read the watch language.
    pub fn switch_hint(&self) -> &'static str {
        if self.english { "Tap for Russian" } else { "Нажать: English" }
    }

    /// Charging line under the percent.
    pub fn charge_label(&self) -> &'static str {
        match (self.level, self.english) {
            (None, _) => "",
            (Some(100), true) if self.plugged => "Charged",
            (Some(_), true) if self.plugged => "Charging",
            (Some(_), true) => "Not charging",
            (Some(100), false) if self.plugged => "Заряжен",
            (Some(_), false) if self.plugged => "Заряжается",
            (Some(_), false) => "Не заряжается",
        }
    }

    /// Secondary line: waiting, stale cache, or why the phone did not answer.
    pub fn hint(&self) -> &'static str {
        if self.silent() {
            return if self.level.is_some() {
                if self.english { "No link" } else { "Нет связи" }
            } else if self.english {
                "Waiting for phone"
            } else {
                "Ждем телефон"
            };
        }
        match (self.status, self.english) {
            (Status::Waiting, true) if self.level.is_none() => "Waiting for phone",
            (Status::Waiting, false) if self.level.is_none() => "Ждем телефон",
            (Status::Waiting, true) => "Updating",
            (Status::Waiting, false) => "Обновление",
            (Status::Ask, true) => "Allow on the phone",
            (Status::Ask, false) => "Разрешите на телефоне",
            (Status::Denied, true) => "Turn on in Companion",
            (Status::Denied, false) => "Включите в Companion",
            (Status::Unavailable, true) => "No data",
            (Status::Unavailable, false) => "Нет данных",
            (Status::Ok, _) => "",
        }
    }

    /// Percent for the big readout: `"87%"` or `"--%"`.
    pub fn percent_text<'a>(&self, buf: &'a mut [u8; 5]) -> &'a str {
        match self.level {
            None => {
                buf[..3].copy_from_slice(b"--%");
                "--%"
            }
            Some(n) => percent(n, buf),
        }
    }

    /// Short second line for the widget (value ≤ 39 bytes).
    fn widget_line(&self) -> &'static str {
        if self.level.is_some() {
            return self.charge_label();
        }
        if self.silent() || self.status == Status::Waiting {
            return if self.english { "Waiting" } else { "Ждем телефон" };
        }
        match (self.status, self.english) {
            (Status::Ask, true) => "Allow",
            (Status::Ask, false) => "Разрешите",
            (Status::Denied, _) => "Companion",
            (_, true) => "No data",
            _ => "Нет данных",
        }
    }

    /// Widget card value, two lines, at most 39 bytes.
    pub fn widget_value<'a>(&self, buf: &'a mut [u8; 40]) -> &'a str {
        let line2 = self.widget_line();
        let mut pct_buf = [0; 5];
        let pct = self.percent_text(&mut pct_buf);
        let mut n = 0;
        for &c in pct.as_bytes() {
            buf[n] = c;
            n += 1;
        }
        buf[n] = b'\n';
        n += 1;
        n += put_utf8(&mut buf[n..39], line2);
        core::str::from_utf8(&buf[..n]).unwrap_or("?\n?")
    }
}

/// Copies `s` into `out` without splitting a UTF-8 character; returns bytes written.
fn put_utf8(out: &mut [u8], s: &str) -> usize {
    let mut n = 0;
    for c in s.chars() {
        let mut tmp = [0u8; 4];
        let b = c.encode_utf8(&mut tmp).as_bytes();
        if n + b.len() > out.len() {
            break;
        }
        out[n..n + b.len()].copy_from_slice(b);
        n += b.len();
    }
    n
}

fn percent(n: u8, buf: &mut [u8; 5]) -> &str {
    let n = n.min(100);
    if n >= 100 {
        buf[..4].copy_from_slice(b"100%");
        "100%"
    } else if n >= 10 {
        buf[0] = b'0' + n / 10;
        buf[1] = b'0' + n % 10;
        buf[2] = b'%';
        core::str::from_utf8(&buf[..3]).unwrap_or("?")
    } else {
        buf[0] = b'0' + n;
        buf[1] = b'%';
        core::str::from_utf8(&buf[..2]).unwrap_or("?")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_rpc::RETRY_MS;

    fn msg(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
        let mut m = vec![b'R', b'1', b'A', id, status, index, total];
        m.extend(record);
        m
    }

    #[test]
    fn asks_for_phone_battery() {
        let mut m = Model::new();
        m.ask_now(0);
        let req = m.poll(0).expect("due");
        assert_eq!(&req.as_bytes()[..3], b"R1Q");
        assert_eq!(req.as_bytes()[4], rpc::method::PHONE_BATTERY);
        assert!(m.poll(1).is_none());
    }

    #[test]
    fn reads_level_and_plugged() {
        let mut m = Model::new();
        m.ask_now(0);
        let id = m.poll(0).unwrap().as_bytes()[3];
        assert_eq!(m.reply(&msg(id, rpc::OK, 0, 1, &[87, 1]), 10), Got::Saved);
        assert_eq!(m.level, Some(87));
        assert!(m.plugged);
        assert_eq!(m.charge_label(), "Заряжается");
        assert_eq!(m.percent_text(&mut [0; 5]), "87%");
        let mut w = [0; 40];
        assert_eq!(m.widget_value(&mut w), "87%\nЗаряжается");
        assert!(m.widget_value(&mut w).len() <= 39);
        assert!(WIDGET_TITLE.len() <= 23);
        m.toggle_language();
        assert_eq!(m.charge_label(), "Charging");
        assert_eq!(m.title(), "Phone");
        assert_eq!(m.widget_value(&mut w), "87%\nCharging");
        assert!(m.widget_title().len() <= 23);
        assert!(m.widget_value(&mut w).len() <= 39);
    }

    #[test]
    fn full_on_the_cable() {
        let mut m = Model::new();
        m.ask_now(0);
        let id = m.poll(0).unwrap().as_bytes()[3];
        m.reply(&msg(id, rpc::OK, 0, 1, &[100, 1]), 10);
        assert_eq!(m.charge_label(), "Заряжен");
        let mut w = [0; 40];
        assert_eq!(m.widget_value(&mut w), "100%\nЗаряжен");
    }

    #[test]
    fn unplugged() {
        let mut m = Model::new();
        m.ask_now(0);
        let id = m.poll(0).unwrap().as_bytes()[3];
        m.reply(&msg(id, rpc::OK, 0, 1, &[12, 0]), 10);
        assert!(!m.plugged);
        assert_eq!(m.charge_label(), "Не заряжается");
        let mut w = [0; 40];
        assert_eq!(m.widget_value(&mut w), "12%\nНе заряжается");
        assert!(m.widget_value(&mut w).len() <= 39);
        m.english = true;
        assert_eq!(m.charge_label(), "Not charging");
        assert_eq!(m.widget_value(&mut w), "12%\nNot charging");
    }

    #[test]
    fn ignores_another_id() {
        let mut m = Model::new();
        m.ask_now(0);
        let id = m.poll(0).unwrap().as_bytes()[3];
        assert_eq!(m.reply(&msg(id.wrapping_add(1), rpc::OK, 0, 1, &[50, 1]), 10), Got::Nothing);
        assert_eq!(m.level, None);
    }

    #[test]
    fn cache_round_trip() {
        let mut m = Model::new();
        m.level = Some(64);
        m.plugged = true;
        let mut blob = [0; BLOB_MAX];
        assert_eq!(m.save(&mut blob), 5);
        let mut n = Model::new();
        n.load(&blob);
        assert_eq!(n.level, Some(64));
        assert!(n.plugged);
        n.load(b"xx");
        assert_eq!(n.level, Some(64));
        n.load(b"B1\xff\x01");
        assert_eq!(n.level, Some(64));
        n.english = true;
        assert_eq!(n.charge_label(), "Charging");
        assert_eq!(n.title(), "Phone");
        let mut blob = [0; BLOB_MAX];
        n.save(&mut blob);
        let mut e = Model::new();
        e.load(&blob);
        assert!(e.english);
        assert_eq!(e.level, Some(64));
        e.toggle_language();
        e.save(&mut blob);
        let mut r = Model::new();
        r.load(&blob);
        assert!(!r.english);
    }

    #[test]
    fn silent_keeps_the_cache() {
        let mut m = Model::new();
        m.level = Some(40);
        m.ask_now(0);
        let _ = m.poll(0);
        assert!(m.poll(RETRY_MS).is_some());
        assert!(m.silent());
        assert_eq!(m.hint(), "Нет связи");
        assert_eq!(m.percent_text(&mut [0; 5]), "40%");
    }

    #[test]
    fn unavailable_without_cache() {
        let mut m = Model::new();
        m.ask_now(0);
        let id = m.poll(0).unwrap().as_bytes()[3];
        assert_eq!(m.reply(&msg(id, rpc::UNAVAILABLE, 0, 0, &[]), 10), Got::Changed);
        assert_eq!(m.status, Status::Unavailable);
        assert_eq!(m.hint(), "Нет данных");
        assert_eq!(m.percent_text(&mut [0; 5]), "--%");
    }
}
