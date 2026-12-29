//! What the phone keeps for the watch, and what Home Assistant says about it. `settings.html` writes the same format:
//! `url` holds the address, `list1` and `list2` up to five lines each of `kind|entity_id|name`. The kind of a climate
//! device carries its temperatures: `a16-30-0.5` is 16 to 30 in steps of half a degree.

use companion_rpc::{Text, utf8_cut};

pub const KEYS: [&str; 3] = ["url", "list1", "list2"];
pub const DEVICES: usize = 10;
pub const URL_MAX: usize = 200;
pub const ID_MAX: usize = 64;
pub const NAME_MAX: usize = 24;
/// The longest kind the page writes: `a45-95-0.5`.
const KIND_MAX: usize = 10;
/// Five of the longest lines. The phone keeps up to 512 bytes under a key.
pub const LIST_MAX: usize = 5 * (KIND_MAX + 1 + ID_MAX + 1 + NAME_MAX) + 4;

const MAGIC: [u8; 2] = *b"H2";
const HEAD: usize = 8;
const ROOM: [(usize, usize); 3] =
    [(HEAD, URL_MAX), (HEAD + URL_MAX, LIST_MAX), (HEAD + URL_MAX + LIST_MAX, LIST_MAX)];
pub const BLOB: usize = HEAD + URL_MAX + 2 * LIST_MAX;

/// The three texts as the phone has them, in the form the watch saves: magic, a length each, the texts zero-filled, so
/// equal settings are equal bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub blob: [u8; BLOB],
}

impl Config {
    pub const EMPTY: Config = {
        let mut blob = [0; BLOB];
        [blob[0], blob[1]] = MAGIC;
        Config { blob }
    };

    pub fn load(&mut self, blob: &[u8]) {
        *self = Config::EMPTY;
        if blob.len() == BLOB && blob[..2] == MAGIC {
            self.blob.copy_from_slice(blob);
        }
    }

    /// A text too long for the watch is no text: the page doesn't write one.
    pub fn set(&mut self, key: usize, text: &[u8]) {
        let (at, room) = ROOM[key];
        let text = if text.len() > room { &[] } else { text };
        self.blob[2 + key * 2..4 + key * 2].copy_from_slice(&(text.len() as u16).to_le_bytes());
        self.blob[at..at + room].fill(0);
        self.blob[at..at + text.len()].copy_from_slice(text);
    }

    fn get(&self, key: usize) -> &[u8] {
        let (at, room) = ROOM[key];
        let n = u16::from_le_bytes([self.blob[2 + key * 2], self.blob[3 + key * 2]]) as usize;
        &self.blob[at..at + n.min(room)]
    }

    /// `https://host` or `https://host:port`, nothing after it: the watch adds the path.
    pub fn url(&self) -> Option<&str> {
        let host = self.get(0).strip_prefix(b"https://")?;
        let ok = !host.is_empty() && host.iter().all(|c| c.is_ascii_alphanumeric() || b".-:".contains(c));
        ok.then(|| core::str::from_utf8(self.get(0)).unwrap_or(""))
    }

    /// Fills `out` in the user's order and returns how many there are. Lines that aren't a device are left out.
    pub fn devices(&self, out: &mut [Device; DEVICES]) -> usize {
        let mut n = 0;
        for line in [1, 2].into_iter().flat_map(|k| self.get(k).split(|&c| c == b'\n')) {
            if let (Some(d), true) = (Device::parse(line), n < DEVICES) {
                out[n] = d;
                n += 1;
            }
        }
        n
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// On and off: a light, a switch, a plug, a fan.
    Switch,
    /// A light with a brightness.
    Dimmer,
    /// Blinds, a curtain: on is open.
    Cover,
    /// An air conditioner, a thermostat: on and off, and a temperature between these, in whole degrees, in steps of
    /// `step` tenths.
    Climate { min: u8, max: u8, step: u8 },
    /// Something to run: a scene, a script, a button.
    Run,
    /// Something to read.
    Sensor,
}

/// What the user asked of a device and Home Assistant hasn't answered yet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    On,
    Off,
    /// A brightness, 1-100 percent.
    Level(u8),
    /// A temperature in tenths of a degree.
    Temp(u16),
    Run,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Device {
    pub kind: Kind,
    pub id: Text,
    pub name: Text,
    /// Home Assistant has a state for it; false until the first answer.
    pub available: bool,
    pub on: bool,
    /// Percent; 0 for a light that is off.
    pub level: u8,
    /// The temperature a climate device is set to, in tenths; 0 when it has none, or two.
    pub temp: u16,
    /// A sensor's reading, or what a climate device does: "Heat".
    pub reading: Text,
    pub want: Option<Want>,
}

/// `domain.object`, lowercase letters, digits and `_`: it goes into a template and into JSON as it is.
fn id_ok(id: &[u8]) -> bool {
    let part = |p: &[u8]| !p.is_empty() && p.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_');
    let mut parts = id.split(|&c| c == b'.');
    id.len() <= ID_MAX && parts.next().is_some_and(part) && parts.next().is_some_and(part) && parts.next().is_none()
}

impl Device {
    pub const NONE: Device = Device {
        kind: Kind::Sensor,
        id: Text::EMPTY,
        name: Text::EMPTY,
        available: false,
        on: false,
        level: 0,
        temp: 0,
        reading: Text::EMPTY,
        want: None,
    };

    fn parse(line: &[u8]) -> Option<Device> {
        let mut f = line.splitn(3, |&c| c == b'|');
        let kind = match f.next()? {
            b"t" => Kind::Switch,
            b"d" => Kind::Dimmer,
            b"c" => Kind::Cover,
            b"r" => Kind::Run,
            b"s" => Kind::Sensor,
            k => climate(k.strip_prefix(b"a")?)?,
        };
        let id = f.next().filter(|id| id_ok(id))?;
        let name = utf8_cut(f.next()?, NAME_MAX).as_bytes();
        let name = if name.is_empty() { id } else { name };
        Some(Device { kind, id: Text::new(id), name: Text::new(name), ..Device::NONE })
    }

    /// One line of [`crate::link`]'s template: `level|state`.
    fn read(&mut self, line: &[u8]) -> bool {
        let Some(cut) = line.iter().position(|&c| c == b'|') else { return false };
        let (value, state) = (&line[..cut], line[cut + 1..].trim_ascii());
        // a page or JSON, from something that isn't the template
        if value.first().is_none_or(|c| b"<{[".contains(c)) {
            return false;
        }
        // "None" when there is neither a brightness nor a temperature
        let value = tenths(value).unwrap_or(0);
        let climate = matches!(self.kind, Kind::Climate { .. });
        let unknown = state == b"unknown" || state.is_empty();
        // a scene nobody has run yet is "unknown" and can be run
        self.available = state != b"unavailable" && (!unknown || self.kind == Kind::Run);
        self.on = self.available && if climate { state != b"off" } else { [&b"on"[..], b"open", b"opening"].contains(&state) };
        self.temp = if climate { value } else { 0 };
        // a light at its lowest is 0 percent of 255 and still on
        self.level = if self.on { ((value + 5) / 10).clamp(1, 100) as u8 } else { 0 };
        self.reading = if self.available { drawable(state) } else { Text::EMPTY };
        true
    }

    /// What the watch shows: the wish until Home Assistant has answered it.
    pub fn shown_on(&self) -> bool {
        match self.want {
            Some(Want::On | Want::Level(_) | Want::Temp(_)) => true,
            Some(Want::Off) => false,
            _ => self.on,
        }
    }

    /// What a tap asks for.
    pub fn tap(&self) -> Option<Want> {
        match self.kind {
            _ if !self.available => None,
            Kind::Sensor => None,
            Kind::Run => Some(Want::Run),
            _ if self.shown_on() => Some(Want::Off),
            _ => Some(Want::On),
        }
    }

    /// Home Assistant did what was asked; the next states say it too.
    pub fn done(&mut self, want: Want) {
        match want {
            Want::On => self.on = true,
            Want::Off => (self.on, self.level) = (false, 0),
            Want::Level(v) => (self.on, self.level) = (true, v),
            Want::Temp(t) => self.temp = t,
            Want::Run => {}
        }
    }
}

/// `16-30-0.5`: the lowest and the highest temperature and the step.
fn climate(range: &[u8]) -> Option<Kind> {
    let mut f = range.split(|&c| c == b'-');
    let mut next = || tenths(f.next()?);
    let (min, max, step) = (next()? / 10, next()? / 10, next()?);
    let ok = min < max && max <= u16::from(u8::MAX) && (1..=50).contains(&step);
    ok.then_some(Kind::Climate { min: min as u8, max: max as u8, step: step as u8 })
}

/// A decimal number in tenths, cut after the first decimal: "21.55" is 215.
fn tenths(text: &[u8]) -> Option<u16> {
    let mut f = text.splitn(2, |&c| c == b'.');
    let (whole, rest) = (f.next()?, f.next().unwrap_or(b"0"));
    if whole.is_empty() || whole.len() > 3 || rest.is_empty() || !whole.iter().chain(rest).all(u8::is_ascii_digit) {
        return None;
    }
    Some(whole.iter().chain(&rest[..1]).fold(0, |n, d| n * 10 + u16::from(d - b'0')))
}

/// `state` in the letters the watch's font has, the first one large: "21.5 °C" is "21.5 C", "fan_only"
/// is "Fan only".
fn drawable(state: &[u8]) -> Text {
    let (mut buf, mut n) = ([0u8; 64], 0);
    for c in utf8_cut(state, usize::MAX).chars().filter(|c| matches!(c, ' '..='~' | 'А'..='я' | 'Ё' | 'ё')) {
        let c = if n == 0 { c.to_ascii_uppercase() } else if c == '_' { ' ' } else { c };
        if n + c.len_utf8() > buf.len() {
            break;
        }
        n += c.encode_utf8(&mut buf[n..]).len();
    }
    Text::new(&buf[..n])
}

/// The answer to the template: a line for each device, in order. False when it isn't that.
pub fn read_states(devices: &mut [Device], body: &[u8]) -> bool {
    let mut lines = body.split(|&c| c == b'\n');
    devices.iter_mut().all(|d| lines.next().is_some_and(|l| d.read(l))) && lines.next().is_none()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn config(url: &[u8], list1: &[u8], list2: &[u8]) -> Config {
        let mut c = Config::EMPTY;
        [url, list1, list2].iter().enumerate().for_each(|(k, t)| c.set(k, t));
        c
    }

    fn device(line: &str) -> Device {
        Device::parse(line.as_bytes()).unwrap()
    }

    #[test]
    fn settings_survive_a_save() {
        let c = config(b"https://ha.example:8123", b"t|switch.fan|Fan\nd|light.desk|\xd0\xa1\xd1\x82\xd0\xbe\xd0\xbb", b"s|sensor.t|");
        let mut back = Config::EMPTY;
        back.load(&c.blob);
        assert!(back == c);
        assert_eq!(back.url(), Some("https://ha.example:8123"));
        let mut d = [Device::NONE; DEVICES];
        assert_eq!(back.devices(&mut d), 3);
        assert_eq!((d[1].kind, d[1].id.as_str(), d[1].name.as_str()), (Kind::Dimmer, "light.desk", "Стол"));
        assert_eq!(d[2].name.as_str(), "sensor.t");
        back.load(b"something else");
        assert!(back == Config::EMPTY && back.url().is_none());
    }

    #[test]
    fn a_shorter_text_leaves_nothing_behind() {
        let mut c = config(b"https://long.example", b"", b"");
        c.set(0, b"https://a.b");
        assert!(c == config(b"https://a.b", b"", b""));
        c.set(0, &[b'x'; URL_MAX + 1]);
        assert_eq!(c.url(), None);
    }

    #[test]
    fn what_could_break_out_of_the_request_is_refused() {
        for url in ["http://ha.example", "https://", "https://a.b/path", "https://a.b\"", "https://u@a.b"] {
            assert_eq!(config(url.as_bytes(), b"", b"").url(), None, "{url}");
        }
        for line in ["", "t|light", "t|light.a", "x|light.a|A", "t|light.a'|A", "t|light.a\"|A", "t|Light.a|A", "t|a.b.c|A", "t|.a|A"] {
            assert_eq!(Device::parse(line.as_bytes()), None, "{line}");
        }
        assert!(Device::parse(format!("t|light.{}|A", "a".repeat(ID_MAX)).as_bytes()).is_none());
        assert_eq!(device("t|light.a|A|B").name.as_str(), "A|B");
    }

    #[test]
    fn ten_devices_at_most() {
        let five = "t|light.a|A\n".repeat(6);
        let mut d = [Device::NONE; DEVICES];
        assert_eq!(config(b"", five.as_bytes(), five.as_bytes()).devices(&mut d), DEVICES);
    }

    #[test]
    fn states() {
        let mut d = [
            device("d|light.a|A"),
            device("t|switch.b|B"),
            device("s|sensor.c|C"),
            device("r|scene.d|D"),
            device("c|cover.e|E"),
            device("t|switch.f|F"),
        ];
        assert!(read_states(&mut d, "0|on\n0|unavailable\n0|21.5 °C\n0|unknown\n0|opening\n0|unknown".as_bytes()));
        assert_eq!((d[0].on, d[0].level), (true, 1));
        assert!(!d[1].available && d[1].tap().is_none());
        assert_eq!((d[2].reading.as_str(), d[2].tap()), ("21.5 C", None));
        assert_eq!(d[3].tap(), Some(Want::Run));
        assert_eq!(d[4].tap(), Some(Want::Off));
        assert!(!d[5].available);
        // a brightness of 1 in 255, one in the middle, and an attribute that isn't one
        for (line, level) in [("0.39215686274509803|on", 1), ("49.80392156862745|on", 50), ("100.0|on", 100), ("None|on", 1), ("1e-05|on", 1)] {
            assert!(d[0].read(line.as_bytes()));
            assert_eq!(d[0].level, level, "{line}");
        }
        // a wrong number of lines, or something else altogether
        assert!(!read_states(&mut d[..2], b"0|on"));
        assert!(!read_states(&mut d[..1], b"0|on\n0|off"));
        assert!(!read_states(&mut d[..1], b"<html>|"));
    }

    #[test]
    fn climate_devices() {
        let mut d = device("a16-30-0.5|climate.a|A");
        assert_eq!(d.kind, Kind::Climate { min: 16, max: 30, step: 5 });
        assert_eq!(device("a100-120-0.5|climate.a|A").kind, Kind::Climate { min: 100, max: 120, step: 5 });
        for kind in ["a", "a16", "a16-30", "a30-16-1", "a16-30-0", "a16-300-1", "a16-30-9", "a-5-30-1", "ax-30-1", "b16-30-1"] {
            assert_eq!(Device::parse(format!("{kind}|climate.a|A").as_bytes()), None, "{kind}");
        }
        assert!(d.read(b"21.5|heat_cool"));
        assert_eq!((d.on, d.temp, d.reading.as_str(), d.tap()), (true, 215, "Heat cool", Some(Want::Off)));
        // off keeps its temperature; one with two temperatures, or none, has nothing to set
        assert!(d.read(b"30|off"));
        assert_eq!((d.on, d.temp, d.tap()), (false, 300, Some(Want::On)));
        assert!(d.read(b"None|cool"));
        assert_eq!((d.on, d.temp), (true, 0));
        assert!(d.read(b"None|unavailable"));
        assert_eq!((d.available, d.tap()), (false, None));
        d.read(b"21|cool");
        d.done(Want::Temp(225));
        assert_eq!((d.on, d.temp), (true, 225));
    }

    #[test]
    fn a_wish_shows_until_it_is_answered() {
        let mut d = device("d|light.a|A");
        d.read(b"40|on");
        d.want = d.tap();
        assert_eq!((d.want, d.shown_on(), d.tap()), (Some(Want::Off), false, Some(Want::On)));
        d.want = None; // it failed
        assert!(d.shown_on());
        d.done(Want::Level(70));
        assert_eq!(d.level, 70);
    }
}
