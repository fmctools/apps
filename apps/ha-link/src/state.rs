//! What Home Assistant says about one device: the state object it answers for it (a JSON object with `state` and
//! `attributes`), read without allocation into the few values a tile and a dial show. Everything else in the answer
//! is skipped. The answer is untrusted: bounded nesting, bounded text, numbers capped.

use crate::home::Kind;
use cmf_look::Lit;

/// Text kept from the answer, cut at a character boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Word<const N: usize> {
    buf: [u8; N],
    len: u8,
}

impl<const N: usize> Word<N> {
    pub const EMPTY: Word<N> = Word { buf: [0; N], len: 0 };

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }

    fn is(&self, s: &str) -> bool {
        self.as_str() == s
    }

    /// Adds `s`, as much of it as fits whole characters.
    pub fn push(&mut self, s: &str) {
        for c in s.chars() {
            let mut tmp = [0; 4];
            let b = c.encode_utf8(&mut tmp).as_bytes();
            let at = self.len as usize;
            if at + b.len() > N {
                return;
            }
            self.buf[at..at + b.len()].copy_from_slice(b);
            self.len += b.len() as u8;
        }
    }

    fn byte(&mut self, c: u8) {
        if (self.len as usize) < N {
            self.buf[self.len as usize] = c;
            self.len += 1;
        }
    }
}

/// The values the watch uses. Numbers are tenths (21.5 = 215).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub state: Word<32>,
    /// A light's brightness, 0-255.
    pub brightness: Option<u8>,
    /// A thermostat's room temperature and the one it heats or cools to; its limits and step.
    pub current: Option<i32>,
    pub target: Option<i32>,
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub step: Option<i32>,
    /// A cover's position, a fan's speed: 0-100.
    pub position: Option<u8>,
    pub percentage: Option<u8>,
    /// A sensor's unit and device class, ASCII only (the watch's font has no `°`).
    pub unit: Word<8>,
    pub class: Word<16>,
    /// A hash of the state and the time a script last ran: it changes when a scene or a script runs.
    pub mark: u32,
}

impl Reading {
    const EMPTY: Reading = Reading {
        state: Word::EMPTY,
        brightness: None,
        current: None,
        target: None,
        min: None,
        max: None,
        step: None,
        position: None,
        percentage: None,
        unit: Word::EMPTY,
        class: Word::EMPTY,
        mark: FNV,
    };

    /// Home Assistant can't reach the device. A scene that never ran is `unknown` and still works.
    pub fn inactive(&self, kind: Kind) -> bool {
        self.state.is("unavailable") || (self.state.is("unknown") && kind != Kind::Run)
    }

    /// On, open, heating, running: the tile is lit.
    pub fn is_on(&self, kind: Kind) -> bool {
        match kind {
            Kind::Cover => self.state.is("open") || self.state.is("opening"),
            Kind::Climate => !self.state.is("off") && !self.inactive(kind),
            _ => self.state.is("on"),
        }
    }

    /// A cover on its way.
    pub fn moving(&self) -> bool {
        self.state.is("opening") || self.state.is("closing")
    }

    /// The percentage a dial shows: brightness, speed or position; 0 for a light or fan that is off.
    pub fn level(&self, kind: Kind) -> Option<u8> {
        match kind {
            Kind::Dimmer if !self.is_on(kind) => Some(0),
            Kind::Dimmer => self.brightness.map(|b| ((u32::from(b) * 100 + 127) / 255) as u8),
            Kind::Fan if !self.is_on(kind) => Some(0),
            Kind::Fan => self.percentage,
            Kind::Cover => self.position.or(if self.is_on(kind) { Some(100) } else { Some(0) }),
            _ => None,
        }
    }

    /// The tile's look and its second line.
    pub fn describe(&self, kind: Kind) -> (Lit, Word<24>) {
        let mut w = Word::EMPTY;
        if self.inactive(kind) {
            w.push("Inactive");
            return (Lit::Inactive, w);
        }
        let on = self.is_on(kind);
        let mut digits = [0u8; 12];
        match kind {
            Kind::Switch => w.push(if on { "On" } else { "Off" }),
            Kind::Dimmer | Kind::Fan => match self.level(kind).filter(|_| on) {
                Some(p) => {
                    w.push(tenths_text(i32::from(p) * 10, &mut digits));
                    w.push("%");
                }
                None => w.push(if on { "On" } else { "Off" }),
            },
            Kind::Cover => match self.state.as_str() {
                "opening" => w.push("Opening"),
                "closing" => w.push("Closing"),
                "closed" => w.push("Closed"),
                _ => match self.position.filter(|&p| p < 100) {
                    Some(p) => {
                        w.push(tenths_text(i32::from(p) * 10, &mut digits));
                        w.push("% open");
                    }
                    None => w.push("Open"),
                },
            },
            Kind::Climate => {
                if !on {
                    w.push("Off");
                }
                if let Some(c) = self.current {
                    w.push(if on { "" } else { ", " });
                    w.push(tenths_text(c, &mut digits));
                }
                if let Some(t) = self.target.filter(|_| on) {
                    w.push(if self.current.is_some() { " to " } else { "To " });
                    w.push(tenths_text(t, &mut digits));
                }
                if on && self.current.is_none() && self.target.is_none() {
                    w.push("On");
                }
            }
            Kind::Run => w.push(if on { "Running" } else { "Tap to run" }),
            Kind::Sensor => {
                if self.state.is("on") || self.state.is("off") {
                    let (yes, no) = match self.class.as_str() {
                        "door" | "window" | "garage_door" | "opening" => ("Open", "Closed"),
                        "motion" | "occupancy" | "presence" => ("Detected", "Clear"),
                        "moisture" => ("Wet", "Dry"),
                        _ => ("On", "Off"),
                    };
                    w.push(if on { yes } else { no });
                    return (if on { Lit::On } else { Lit::Off }, w);
                }
                let mut digits = [0u8; 12];
                match (decimal_tenths(self.state.as_str()), timestamp(self.state.as_str())) {
                    // HA keeps a sensor's full precision ("21.3456789"): the watch shows tenths
                    (Some(t), _) => w.push(tenths_text(t, &mut digits)),
                    (_, Some((month, day, time, utc))) => {
                        w.push(month);
                        w.push(" ");
                        w.push(day);
                        w.push(" ");
                        w.push(time);
                        // the watch doesn't know the phone's zone; a time in another zone is shown as HA wrote it
                        if utc {
                            w.push(" UTC");
                        }
                    }
                    _ => w.push(self.state.as_str()),
                }
                if !self.unit.as_str().is_empty() {
                    w.push(" ");
                    w.push(self.unit.as_str());
                }
                return (Lit::Off, w);
            }
        }
        (if on { Lit::On } else { Lit::Off }, w)
    }
}

/// A decimal number as HA writes a sensor's state ("-3.25", "1013"), in tenths, rounded half away from zero; `None`
/// for anything else and for a number past a hundred million.
pub fn decimal_tenths(s: &str) -> Option<i32> {
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let digit = |t: &str| !t.is_empty() && t.len() <= 9 && t.bytes().all(|b| b.is_ascii_digit());
    if !digit(whole) || !(frac.is_empty() || frac.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let mut v: i64 = whole.parse().ok()?;
    let f = frac.as_bytes();
    v = v * 10 + f.first().map_or(0, |b| i64::from(b - b'0'));
    if f.get(1).is_some_and(|&b| b >= b'5') {
        v += 1;
    }
    if v > 999_999_999 {
        return None;
    }
    let v = v as i32;
    Some(if neg { -v } else { v })
}

/// The month, day and time of an ISO time as HA writes a timestamp sensor's state ("2026-12-26T09:05:00+00:00"), and
/// whether it is in UTC: ("Dec", "26", "09:05", true).
pub fn timestamp(s: &str) -> Option<(&'static str, &str, &str, bool)> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let b = s.as_bytes();
    let shape = b.len() >= 16
        && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':'
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15].iter().all(|&i| b[i].is_ascii_digit());
    if !shape {
        return None;
    }
    let month: usize = s[5..7].parse().ok()?;
    let day = s[8..10].strip_prefix('0').unwrap_or(&s[8..10]);
    let utc = s.ends_with("+00:00") || s.ends_with('Z');
    Some((MONTHS.get(month.checked_sub(1)?)?, day, &s[11..16], utc))
}

/// `tenths` as the watch writes it: "21.5", "22", "-3.5".
pub fn tenths_text(tenths: i32, buf: &mut [u8; 12]) -> &str {
    let neg = tenths < 0;
    let mut v = tenths.unsigned_abs();
    let frac = v % 10;
    v /= 10;
    let mut at = buf.len();
    if frac != 0 {
        at -= 2;
        buf[at] = b'.';
        buf[at + 1] = b'0' + frac as u8;
    }
    loop {
        at -= 1;
        buf[at] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    if neg {
        at -= 1;
        buf[at] = b'-';
    }
    core::str::from_utf8(&buf[at..]).unwrap_or("")
}

const FNV: u32 = 0x811C_9DC5;

fn fnv(h: u32, c: u8) -> u32 {
    (h ^ u32::from(c)).wrapping_mul(0x0100_0193)
}

/// The deepest nesting the reader walks through.
const DEPTH: usize = 32;
const KEY_MAX: usize = 24;

struct Json<'a> {
    b: &'a [u8],
    at: usize,
}

impl Json<'_> {
    fn space(&mut self) {
        while self.b.get(self.at).is_some_and(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.space();
        self.b.get(self.at).copied()
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.at += 1)
    }

    /// A string, each decoded byte to `out`; an escape of a character beyond ASCII becomes `?`.
    fn string(&mut self, out: &mut impl FnMut(u8)) -> Option<()> {
        self.eat(b'"')?;
        loop {
            let c = *self.b.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return Some(()),
                b'\\' => {
                    let e = *self.b.get(self.at)?;
                    self.at += 1;
                    match e {
                        b'"' | b'\\' | b'/' => out(e),
                        b'b' | b'f' | b'n' | b'r' | b't' => out(b' '),
                        b'u' => {
                            let hex = self.b.get(self.at..self.at + 4)?;
                            self.at += 4;
                            let s = core::str::from_utf8(hex).ok()?;
                            let v = u16::from_str_radix(s, 16).ok()?;
                            out(if (0x20..0x7F).contains(&v) { v as u8 } else { b'?' });
                        }
                        _ => return None,
                    }
                }
                0..=0x1F => return None,
                _ => out(c),
            }
        }
    }

    /// A number in tenths, rounded; `None` for `null` or anything else (consumed).
    fn number(&mut self) -> Option<Option<i32>> {
        if self.peek()? != b'-' && !self.peek()?.is_ascii_digit() {
            self.skip()?;
            return Some(None);
        }
        let neg = self.b[self.at] == b'-';
        if neg {
            self.at += 1;
        }
        let (mut whole, mut frac, mut places, mut digits) = (0i64, 0i64, 0, 0);
        let mut dot = false;
        while let Some(&c) = self.b.get(self.at) {
            match c {
                b'0'..=b'9' if digits < 12 => {
                    digits += 1;
                    if dot {
                        if places < 2 {
                            frac = frac * 10 + i64::from(c - b'0');
                            places += 1;
                        }
                    } else {
                        whole = whole * 10 + i64::from(c - b'0');
                    }
                }
                b'0'..=b'9' => return None,
                b'.' if !dot => dot = true,
                b'e' | b'E' | b'+' => return None,
                b'-' if !dot => return None,
                _ => break,
            }
            self.at += 1;
        }
        if digits == 0 {
            return None;
        }
        let hundredths = whole * 100 + if places == 1 { frac * 10 } else { frac };
        let t = (hundredths + 5) / 10;
        let t = if neg { -t } else { t };
        Some(i32::try_from(t).ok())
    }

    /// Any value.
    fn skip(&mut self) -> Option<()> {
        match self.peek()? {
            b'"' => self.string(&mut |_| ()),
            b'[' | b'{' => {
                let mut depth = 0usize;
                loop {
                    match self.peek()? {
                        b'"' => self.string(&mut |_| ())?,
                        b'[' | b'{' => {
                            depth += 1;
                            if depth > DEPTH {
                                return None;
                            }
                            self.at += 1;
                        }
                        b'}' | b']' => {
                            depth -= 1;
                            self.at += 1;
                            if depth == 0 {
                                return Some(());
                            }
                        }
                        _ => self.at += 1,
                    }
                }
            }
            _ => {
                let start = self.at;
                while self.b.get(self.at).is_some_and(|c| !matches!(c, b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t')) {
                    self.at += 1;
                }
                (self.at > start).then_some(())
            }
        }
    }

    /// Each member of an object: `f` gets the key (cut to [`KEY_MAX`]; a longer one matches nothing) and reads or
    /// skips the value.
    fn members(&mut self, f: &mut dyn FnMut(&mut Self, &[u8]) -> Option<()>) -> Option<()> {
        self.eat(b'{')?;
        if self.eat(b'}').is_some() {
            return Some(());
        }
        loop {
            let mut key = [0u8; KEY_MAX + 1];
            let mut n = 0;
            self.string(&mut |c| {
                if n < key.len() {
                    key[n] = c;
                    n += 1;
                }
            })?;
            self.eat(b':')?;
            f(self, &key[..n])?;
            if self.eat(b',').is_none() {
                return self.eat(b'}');
            }
        }
    }
}

fn percent(v: Option<i32>) -> Option<u8> {
    v.map(|t| ((t + 5) / 10).clamp(0, 100) as u8)
}

/// Reads Home Assistant's answer for one entity; `None` when it isn't one.
pub fn read(body: &[u8]) -> Option<Reading> {
    let mut r = Reading::EMPTY;
    let mut has_state = false;
    let mut p = Json { b: body, at: 0 };
    p.members(&mut |p, key| {
        match key {
            b"state" => {
                has_state = true;
                let (mut word, mut mark) = (Word::EMPTY, r.mark);
                p.string(&mut |c| {
                    word.byte(c);
                    mark = fnv(mark, c);
                })?;
                r.state = cut(word);
                r.mark = fnv(mark, 0);
            }
            b"attributes" if p.peek() == Some(b'{') => p.members(&mut |p, key| {
                match key {
                    b"brightness" => r.brightness = p.number()?.map(|t| ((t + 5) / 10).clamp(0, 255) as u8),
                    b"current_temperature" => r.current = p.number()?,
                    b"temperature" => r.target = p.number()?,
                    b"min_temp" => r.min = p.number()?,
                    b"max_temp" => r.max = p.number()?,
                    b"target_temp_step" => r.step = p.number()?.filter(|&s| s > 0),
                    b"current_position" => r.position = percent(p.number()?),
                    b"percentage" => r.percentage = percent(p.number()?),
                    b"unit_of_measurement" if p.peek() == Some(b'"') => {
                        let mut u = Word::EMPTY;
                        p.string(&mut |c| {
                            // `°` and the `?` an escaped one becomes: the watch has no glyph for it
                            if (c.is_ascii_graphic() && c != b'?') || c == b' ' {
                                u.byte(c)
                            }
                        })?;
                        r.unit = u;
                    }
                    b"device_class" if p.peek() == Some(b'"') => {
                        let mut d = Word::EMPTY;
                        p.string(&mut |c| d.byte(c))?;
                        r.class = d;
                    }
                    b"last_triggered" if p.peek() == Some(b'"') => {
                        let mut mark = r.mark;
                        p.string(&mut |c| mark = fnv(mark, c))?;
                        r.mark = mark;
                    }
                    _ => p.skip()?,
                }
                Some(())
            })?,
            _ => p.skip()?,
        }
        Some(())
    })?;
    has_state.then_some(r)
}

/// A state cut mid-character by [`Word::byte`] loses the broken end.
fn cut<const N: usize>(w: Word<N>) -> Word<N> {
    let b = &w.buf[..w.len as usize];
    let ok = match core::str::from_utf8(b) {
        Ok(_) => b.len(),
        Err(e) => e.valid_up_to(),
    };
    let mut out = Word::EMPTY;
    out.buf[..ok].copy_from_slice(&b[..ok]);
    out.len = ok as u8;
    out
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
