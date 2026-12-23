//! What the settings page keeps on the phone (`settings.html`), the way the watch reads it with `storage.get`:
//!
//! - `stops`: one saved stop a line, `T <station or platform id> <walk minutes>` for the L or
//!   `B <stop id> <walk minutes> [route]` for a bus. Walk 0: no "time to leave" buzz.
//! - `alerts`: the routes whose service alerts to show, separated by commas or spaces (`Red, Brn, 22`). Empty: the
//!   routes of the saved stops.
//! - `keys`: which Tracker keys there are, `T <key>` for Train Tracker and `B <key>` for Bus Tracker, a line each or
//!   one line.
//!   `$` for a key FMC Companion keeps itself (`fmc.setSecret`): the watch asks with `key=$key$` and the phone fills
//!   it in, so the key never crosses the link. Else the key itself, from a companion without `setSecret`.
//!
//! Every value is untrusted (a link or an old page may have written it): what doesn't parse is skipped.

use crate::cta::Route;
use crate::text::Str;
use core::fmt::Write;

pub const STOPS_KEY: &str = "stops";
pub const ALERTS_KEY: &str = "alerts";
pub const KEYS_KEY: &str = "keys";
/// The longest Tracker key the page takes.
pub const KEY_MAX: usize = 64;

/// A Tracker key as the watch has it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Key {
    #[default]
    None,
    /// Kept on the phone: the address says `$key$`.
    Phone,
    /// The key itself.
    Own(Str<KEY_MAX>),
}

impl Key {
    /// What goes after `key=`; None without a key.
    pub fn text(&self) -> Option<&str> {
        match self {
            Key::None => None,
            Key::Phone => Some("$key$"),
            Key::Own(k) => Some(k.as_str()),
        }
    }
}

/// The two keys from a `keys` value: `T` or `B` then the key, on lines or one line (as a plain settings field in
/// FMC Companion gives it); a pair that doesn't parse is skipped.
pub fn parse_keys(v: &[u8]) -> (Key, Key) {
    let (mut train, mut bus) = (Key::None, Key::None);
    let mut w = core::str::from_utf8(v).unwrap_or("").split_ascii_whitespace();
    while let (Some(kind), Some(k)) = (w.next(), w.next()) {
        let key = if k == "$" {
            Key::Phone
        } else if (8..=KEY_MAX).contains(&k.len()) && k.bytes().all(|c| c.is_ascii_alphanumeric()) {
            Key::Own(Str::from(k))
        } else {
            continue;
        };
        match kind {
            "T" | "t" => train = key,
            "B" | "b" => bus = key,
            _ => {}
        }
    }
    (train, bus)
}
pub const SAVED_MAX: usize = 6;
pub const ROUTES_MAX: usize = 8;
/// A value of `fmc.set`.
pub const VALUE_MAX: usize = 512;
/// What the watch writes itself: six stops fit in well under this.
pub const SAVE_MAX: usize = 240;
/// The longest walk the page offers.
pub const WALK_MAX: u8 = 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Saved {
    pub bus: bool,
    /// A bus stop, an L platform (`3xxxx`) or an L station (`4xxxx`).
    pub id: u16,
    pub walk: u8,
    /// A bus stop's one route, or empty for all of them.
    pub route: Str<5>,
}

impl Saved {
    fn parse(line: &str) -> Option<Saved> {
        let mut w = line.split_ascii_whitespace();
        let bus = match w.next()? {
            "T" | "t" => false,
            "B" | "b" => true,
            _ => return None,
        };
        let id: u16 = w.next()?.parse().ok()?;
        let ok = if bus { (1..30000).contains(&id) } else { (30000..50000).contains(&id) };
        if !ok {
            return None;
        }
        let walk = w.next().map_or(Some(0), |m| m.parse::<u8>().ok())?.min(WALK_MAX);
        let route = match w.next() {
            Some(r) if bus => Route::parse(r).filter(|r| r.is_bus())?.bus,
            _ => Str::new(),
        };
        Some(Saved { bus, id, walk, route })
    }

    fn write(&self, out: &mut Str<SAVE_MAX>) {
        let _ = write!(out, "{} {} {}", if self.bus { "B" } else { "T" }, self.id, self.walk);
        if !self.route.is_empty() {
            let _ = write!(out, " {}", self.route.as_str());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Config {
    pub saved: [Saved; SAVED_MAX],
    pub n_saved: u8,
    pub routes: [Route; ROUTES_MAX],
    pub n_routes: u8,
}

impl Config {
    pub fn saved(&self) -> &[Saved] {
        &self.saved[..self.n_saved as usize]
    }

    pub fn routes(&self) -> &[Route] {
        &self.routes[..self.n_routes as usize]
    }

    pub fn set_stops(&mut self, v: &[u8]) {
        self.n_saved = 0;
        let text = core::str::from_utf8(v).unwrap_or("");
        for s in text.lines().filter_map(Saved::parse) {
            if (self.n_saved as usize) < SAVED_MAX && !self.saved().iter().any(|x| x.bus == s.bus && x.id == s.id) {
                self.saved[self.n_saved as usize] = s;
                self.n_saved += 1;
            }
        }
    }

    pub fn set_routes(&mut self, v: &[u8]) {
        self.n_routes = 0;
        let text = core::str::from_utf8(v).unwrap_or("");
        for r in text.split(|c: char| c == ',' || c.is_ascii_whitespace()).filter_map(Route::parse) {
            self.add_route(r);
        }
    }

    pub fn add_route(&mut self, r: Route) {
        if (self.n_routes as usize) < ROUTES_MAX && !self.routes().contains(&r) {
            self.routes[self.n_routes as usize] = r;
            self.n_routes += 1;
        }
    }

    /// The `stops` value with `s` added at the end; `None` when it's there already or the list is full.
    pub fn with(&self, s: Saved) -> Option<Str<SAVE_MAX>> {
        if self.saved().iter().any(|x| x.bus == s.bus && x.id == s.id) || self.saved().len() >= SAVED_MAX {
            return None;
        }
        let mut out = Str::new();
        for x in self.saved().iter().chain([&s]) {
            if !out.is_empty() {
                out.push(b'\n');
            }
            x.write(&mut out);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let (t, b) = parse_keys(b"T $\nB abcdefgh12345678\n");
        assert_eq!(t, Key::Phone);
        assert_eq!(b.text(), Some("abcdefgh12345678"));
        assert_eq!(t.text(), Some("$key$"));
        assert_eq!(parse_keys(b""), (Key::None, Key::None));
        // too short, not letters and digits, an unknown kind
        assert_eq!(parse_keys(b"T short\nB a-b-c-d-e-f\nX $"), (Key::None, Key::None));
        // one line, as a plain settings field gives it
        let (t, b) = parse_keys(b"t abcdefgh12345678 B zyxwvuts87654321");
        assert_eq!((t.text(), b.text()), (Some("abcdefgh12345678"), Some("zyxwvuts87654321")));
    }

    #[test]
    fn stops_from_the_page() {
        let mut c = Config::default();
        c.set_stops(b"T 30256 5\nB 1820 4 22\nx\nB 0 3\nT 1820 2\nB 1874\nT 30256 9\nB 1820 4 notaroute\n");
        let s = c.saved();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], Saved { bus: false, id: 30256, walk: 5, route: Str::new() });
        assert_eq!((s[1].bus, s[1].id, s[1].walk, s[1].route.as_str()), (true, 1820, 4, "22"));
        assert_eq!((s[2].id, s[2].walk), (1874, 0));
    }

    #[test]
    fn at_most_six() {
        let mut c = Config::default();
        let v: String = (1..=9).map(|i| format!("B {i} 1\n")).collect();
        c.set_stops(v.as_bytes());
        assert_eq!(c.saved().len(), SAVED_MAX);
        assert_eq!(c.with(Saved { bus: true, id: 99, walk: 0, route: Str::new() }), None);
    }

    #[test]
    fn saving_one_from_the_watch() {
        let mut c = Config::default();
        c.set_stops(b"T 40360 5\nB 1820 4 22");
        assert_eq!(c.with(Saved { bus: true, id: 1820, ..Default::default() }), None);
        let v = c.with(Saved { bus: true, id: 1874, walk: 0, route: Str::new() }).unwrap();
        assert_eq!(v.as_str(), "T 40360 5\nB 1820 4 22\nB 1874 0");
        let mut d = Config::default();
        d.set_stops(v.as_str().as_bytes());
        assert_eq!(d.saved().len(), 3);
    }

    #[test]
    fn alert_routes() {
        let mut c = Config::default();
        c.set_routes(b"Red, brn  22,red,nonsense!,X9");
        let r: Vec<_> = c.routes().iter().map(|r| r.code()).collect();
        assert_eq!(r, ["Red", "Brn", "22", "X9"]);
    }
}
