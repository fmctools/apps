//! The CTA's three public APIs as the watch uses them: the addresses to ask (with `key=$key$`, which FMC Companion
//! fills in on the phone, or with the key itself from an older companion: `config::Key`) and what comes back, read into [`Arrival`]s, a route's status and an alert's
//! headline.

use crate::json;
use crate::places;
use crate::text::Str;
use core::fmt::Write;

pub const TRAIN_HOST: &str = "lapi.transitchicago.com";
pub const BUS_HOST: &str = "www.ctabustracker.com";
pub const ALERT_HOST: &str = "www.transitchicago.com";

/// The longest address `http.get` takes: a longer one goes by `http.request`.
pub const URL_MAX: usize = 123;
/// The longest address the app builds: a status address, or arrivals with the longest key.
pub const URL_LONG: usize = 200;
pub type Url = Str<URL_LONG>;

pub const ARRIVALS_MAX: usize = 6;

/// Flags of an arrival.
pub const DUE: u8 = 1;
pub const DELAYED: u8 = 2;
/// From the timetable, not a tracked train.
pub const SCHEDULED: u8 = 4;

/// A route: an L line (index into [`places::LINES`]) or a bus route's number.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Route {
    /// `0xFF`: a bus.
    pub line: u8,
    pub bus: Str<5>,
}

pub const BUS: u8 = 0xFF;

impl Route {
    pub fn l(line: u8) -> Route {
        Route { line, bus: Str::new() }
    }

    pub fn bus(number: &str) -> Route {
        Route { line: BUS, bus: Str::from(number) }
    }

    /// From a settings word: an L line's code or name, or a bus route of 1-4 letters and digits.
    pub fn parse(word: &str) -> Option<Route> {
        if let Some(l) = places::line(word) {
            return Some(Route::l(l));
        }
        (1..=4).contains(&word.len()).then_some(())?;
        word.bytes().all(|c| c.is_ascii_alphanumeric()).then(|| Route::bus(word))
    }

    pub fn is_bus(&self) -> bool {
        self.line == BUS
    }

    pub fn color(&self) -> i32 {
        places::LINES.get(self.line as usize).map_or(places::BUS_COLOR, |l| l.color)
    }

    /// The alerts API's route id: `Red`, `Brn`, `22`.
    pub fn code(&self) -> &str {
        places::LINES.get(self.line as usize).map_or(self.bus.as_str(), |l| l.code)
    }

    /// "Red Line", "Bus 22".
    pub fn name(&self) -> Str<16> {
        match places::LINES.get(self.line as usize) {
            Some(l) => Str::from(l.name),
            None => crate::str_of!(16, "Bus {}", self.bus.as_str()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Arrival {
    pub route: Route,
    /// Where it goes: "Howard", "Harlem".
    pub dest: Str<20>,
    /// Seconds from the answer's time to the arrival.
    pub secs: i32,
    pub flags: u8,
    /// The train's run or the bus's vehicle number: the leave buzz comes once per vehicle.
    pub vehicle: u32,
}

/// Why an answer has no arrivals.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// No key on the phone: the phone sent the request without one.
    NoKey,
    BadKey,
    /// The key's 100,000 requests for the day are used up.
    Limit,
    /// Not the answer we know.
    Unreadable,
}

/// Arrivals read from an answer, soonest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Arrivals {
    pub list: [Arrival; ARRIVALS_MAX],
    pub n: u8,
}

impl Arrivals {
    pub fn as_slice(&self) -> &[Arrival] {
        &self.list[..self.n as usize]
    }

    /// Adds `a` in time order, keeping the soonest.
    pub fn add(&mut self, a: Arrival) {
        let mut at = self.n as usize;
        while at > 0 && self.list[at - 1].secs > a.secs {
            at -= 1;
        }
        if at >= ARRIVALS_MAX {
            return;
        }
        let end = (self.n as usize).min(ARRIVALS_MAX - 1);
        for j in (at..end).rev() {
            self.list[j + 1] = self.list[j];
        }
        self.list[at] = a;
        self.n = (self.n + 1).min(ARRIVALS_MAX as u8);
    }
}

/// Train Tracker arrivals for a station (`4xxxx`: both directions) or a platform (`3xxxx`: one direction).
pub fn train_url(stop: u16, max: u8, key: &str) -> Url {
    let what = if stop >= 40000 { "mapid" } else { "stpid" };
    crate::str_of!(200, "https://{TRAIN_HOST}/api/1.0/ttarrivals.aspx?{what}={stop}&max={max}&outputType=JSON&key={key}")
}

/// Bus Tracker predictions for up to 10 stops, optionally one route.
pub fn bus_url(stops: &[u16], route: &str, top: u8, key: &str) -> Url {
    let mut u = crate::str_of!(200, "https://{BUS_HOST}/bustime/api/v3/getpredictions?stpid=");
    for (i, s) in stops.iter().take(10).enumerate() {
        let _ = write!(u, "{}{s}", if i > 0 { "," } else { "" });
    }
    if !route.is_empty() {
        let _ = write!(u, "&rt={route}");
    }
    let _ = write!(u, "&top={top}&format=json&key={key}");
    u
}

pub fn status_url(r: &Route) -> Url {
    crate::str_of!(200, "https://{ALERT_HOST}/api/1.0/routes.aspx?routeid={}&outputType=JSON", r.code())
}

/// Active alerts on a route; `unplanned`: only the sudden ones (short enough to fit), else all but the elevator
/// ones. Both don't fit in 123 bytes: [`parse_headline`] skips elevator alerts itself.
pub fn alerts_url(r: &Route, unplanned: bool) -> Url {
    crate::str_of!(
        200,
        "https://{ALERT_HOST}/api/1.0/alerts.aspx?routeid={}&activeonly=true&{}&outputType=JSON",
        r.code(),
        if unplanned { "planned=false" } else { "accessibility=false" }
    )
}

/// Seconds since midnight of `2026-12-22T15:54:58` or `20261222 15:54:58`.
fn day_secs(t: &[u8]) -> Option<i32> {
    let t = t.get(t.len().checked_sub(8)?..)?;
    let n = |a: usize| -> Option<i32> {
        let (x, y) = (t[a].wrapping_sub(b'0'), t[a + 1].wrapping_sub(b'0'));
        (x < 10 && y < 10).then_some((x * 10 + y) as i32)
    };
    Some(n(0)? * 3600 + n(3)? * 60 + n(6)?)
}

/// What a Train Tracker answer says: the station's name and the arrivals.
pub fn parse_train(b: &[u8], name: &mut Str<32>, out: &mut Arrivals) -> Result<(), Problem> {
    let Some(code) = json::number(b, "errCd") else { return Err(Problem::Unreadable) };
    match code {
        0 => {}
        100 => return Err(Problem::NoKey),
        101 => return Err(Problem::BadKey),
        102 => return Err(Problem::Limit),
        _ => return Err(Problem::Unreadable),
    }
    let now = json::field(b, "tmst").and_then(day_secs).ok_or(Problem::Unreadable)?;
    *out = Arrivals::default();
    for o in json::objects(b, "eta") {
        let Some(at) = json::field(o, "arrT").and_then(day_secs) else { continue };
        let mut secs = at - now;
        if secs < -12 * 3600 {
            secs += 24 * 3600;
        }
        if name.is_empty() {
            name.push_json(json::field(o, "staNm").unwrap_or(b""));
        }
        let mut dest = Str::new();
        dest.push_json(json::field(o, "destNm").unwrap_or(b""));
        let line = json::field(o, "rt").and_then(|r| core::str::from_utf8(r).ok()).and_then(places::line).unwrap_or(0);
        let flags = (json::flag(o, "isApp") as u8) * DUE
            | (json::flag(o, "isDly") as u8) * DELAYED
            | (json::flag(o, "isSch") as u8) * SCHEDULED;
        let vehicle = json::number(o, "rn").unwrap_or(0) as u32;
        out.add(Arrival { route: Route::l(line), dest, secs: secs.max(0), flags, vehicle });
    }
    Ok(())
}

/// Bus Tracker's error words that mean no key, a wrong one, or none left today. Other errors ("No service
/// scheduled", "No arrival times") just mean no buses.
fn bus_problem(b: &[u8]) -> Option<Problem> {
    for o in json::objects(b, "error") {
        let m = json::field(o, "msg").unwrap_or(b"");
        let has = |w: &[u8]| m.windows(w.len()).any(|x| x == w);
        if has(b"No API access key") {
            return Some(Problem::NoKey);
        }
        if has(b"Invalid API access key") {
            return Some(Problem::BadKey);
        }
        if has(b"Transaction limit") {
            return Some(Problem::Limit);
        }
    }
    None
}

/// Each prediction of a Bus Tracker answer, with its stop id and stop name, to `each`.
pub fn parse_bus(b: &[u8], mut each: impl FnMut(u16, &[u8], Arrival)) -> Result<(), Problem> {
    if let Some(p) = bus_problem(b) {
        return Err(p);
    }
    if json::field(b, "bustime-response").is_none() {
        return Err(Problem::Unreadable);
    }
    for o in json::objects(b, "prd") {
        let Some(stop) = json::number(o, "stpid") else { continue };
        let left = json::field(o, "prdctdn").unwrap_or(b"");
        let mut flags = if json::flag(o, "dly") { DELAYED } else { 0 };
        let mins = match left {
            b"DUE" => {
                flags |= DUE;
                0
            }
            b"DLY" => {
                flags |= DELAYED;
                0
            }
            m => core::str::from_utf8(m).ok().and_then(|m| m.trim_ascii().parse::<i32>().ok()).unwrap_or(0),
        };
        let mut dest = Str::new();
        dest.push_json(json::field(o, "des").unwrap_or(b""));
        let mut route = Str::<5>::new();
        route.push_json(json::field(o, "rt").unwrap_or(b""));
        let vehicle = json::number(o, "vid").unwrap_or(0) as u32;
        let a = Arrival { route: Route { line: BUS, bus: route }, dest, secs: mins * 60, flags, vehicle };
        each(stop as u16, json::field(o, "stpnm").unwrap_or(b""), a);
    }
    Ok(())
}

/// Bus arrivals for one stop out of a Bus Tracker answer.
pub fn parse_bus_stop(b: &[u8], stop: u16, name: &mut Str<32>, out: &mut Arrivals) -> Result<(), Problem> {
    *out = Arrivals::default();
    parse_bus(b, |s, n, a| {
        if s == stop {
            if name.is_empty() {
                name.push_json(n);
            }
            out.add(a);
        }
    })
}

/// How a route runs now: the status ("Normal Service", "Minor Delays") and how much it matters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Normal,
    /// Planned work, a stop moved: worth showing, not worth a buzz.
    Note,
    /// Delays, a disruption: buzz.
    Trouble,
}

pub fn level(status: &str) -> Level {
    let has = |w: &str| status.as_bytes().windows(w.len()).any(|x| x.eq_ignore_ascii_case(w.as_bytes()));
    if status.is_empty() || has("normal") {
        Level::Normal
    } else if !has("planned") && (has("delay") || has("disrupt") || has("suspend") || has("reroute") || has("major")) {
        Level::Trouble
    } else {
        Level::Note
    }
}

pub fn parse_status(b: &[u8], status: &mut Str<24>) -> Result<(), Problem> {
    let o = json::objects(b, "RouteInfo").next().ok_or(Problem::Unreadable)?;
    let s = json::field(o, "RouteStatus").ok_or(Problem::Unreadable)?;
    status.clear();
    status.push_json(s);
    Ok(())
}

/// The first alert's headline, elevators left out; empty when there's no other alert.
pub fn parse_headline(b: &[u8], headline: &mut Str<100>) -> Result<(), Problem> {
    if json::field(b, "CTAAlerts").is_none() {
        return Err(Problem::Unreadable);
    }
    headline.clear();
    if let Some(o) = json::objects(b, "Alert").find(|o| json::field(o, "Impact") != Some(b"Elevator Status")) {
        headline.push_json(json::field(o, "Headline").unwrap_or(b""));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRAIN: &[u8] = include_bytes!("fixtures/train.json");
    const BUS_ANSWER: &[u8] = include_bytes!("fixtures/bus.json");

    #[test]
    fn addresses_fit_http_get() {
        // with the placeholder every address fits one http.get; the key itself may not
        assert!(train_url(40360, 6, "$key$").len() <= URL_MAX);
        let u = bus_url(&[18000, 18001, 18002, 18003], "X9", 8, "$key$");
        assert_eq!(
            u.as_str(),
            "https://www.ctabustracker.com/bustime/api/v3/getpredictions?stpid=18000,18001,18002,18003&rt=X9&top=8&format=json&key=$key$"
        );
        assert!(u.len() <= URL_MAX);
        assert!(bus_url(&[18000], "X9", 8, "$key$").len() <= URL_MAX);
        assert!(alerts_url(&Route::bus("X9"), true).len() <= URL_MAX);
        assert!(alerts_url(&Route::bus("X9"), false).len() <= URL_MAX);
        assert_eq!(
            train_url(30173, 6, "$key$").as_str(),
            "https://lapi.transitchicago.com/api/1.0/ttarrivals.aspx?stpid=30173&max=6&outputType=JSON&key=$key$"
        );
        let long = [b'a'; crate::config::KEY_MAX];
        let long = core::str::from_utf8(&long).unwrap();
        assert!(train_url(40360, 6, long).as_str().ends_with(long));
        assert!(bus_url(&[18000], "X9", 8, long).as_str().ends_with(long));
    }

    #[test]
    fn train_tracker() {
        let (mut name, mut a) = (Str::new(), Arrivals::default());
        parse_train(TRAIN, &mut name, &mut a).unwrap();
        assert_eq!(name.as_str(), "Belmont");
        let l = a.as_slice();
        assert_eq!(l.len(), 4);
        assert_eq!((l[0].dest.as_str(), l[0].secs, l[0].flags, l[0].vehicle), ("Howard", 62, DUE, 812));
        assert_eq!(l[1].route.code(), "Brn");
        assert!(l.windows(2).all(|w| w[0].secs <= w[1].secs));
        assert_eq!(l[3].flags & SCHEDULED, SCHEDULED);
        // past midnight
        let late = br#"{"ctatt":{"tmst":"2026-12-22T23:58:00","errCd":"0","eta":{"arrT":"2026-12-23T00:03:00","rt":"Blue","destNm":"O'Hare","rn":"101"}}}"#;
        parse_train(late, &mut name, &mut a).unwrap();
        assert_eq!((a.n, a.list[0].secs), (1, 300));
    }

    #[test]
    fn train_tracker_errors() {
        let (mut name, mut a) = (Str::new(), Arrivals::default());
        let e = |c: &str| format!(r#"{{"ctatt":{{"tmst":"2026-12-22T15:54:58","errCd":"{c}","errNm":"x"}}}}"#);
        assert_eq!(parse_train(e("100").as_bytes(), &mut name, &mut a), Err(Problem::NoKey));
        assert_eq!(parse_train(e("101").as_bytes(), &mut name, &mut a), Err(Problem::BadKey));
        assert_eq!(parse_train(e("102").as_bytes(), &mut name, &mut a), Err(Problem::Limit));
        assert_eq!(parse_train(b"<html>", &mut name, &mut a), Err(Problem::Unreadable));
    }

    #[test]
    fn bus_tracker() {
        let (mut name, mut a) = (Str::new(), Arrivals::default());
        parse_bus_stop(BUS_ANSWER, 1820, &mut name, &mut a).unwrap();
        assert_eq!(name.as_str(), "Clark & Belmont");
        let l = a.as_slice();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].route.bus.as_str(), l[0].dest.as_str(), l[0].secs, l[0].flags), ("22", "Howard", 0, DUE));
        assert_eq!((l[1].secs, l[1].vehicle), (9 * 60, 1893));
        let mut stops = Vec::new();
        parse_bus(BUS_ANSWER, |s, _, _| stops.push(s)).unwrap();
        assert_eq!(stops, [1820, 1820, 1874]);
        let none = br#"{"bustime-response": {"error": [ {"stpid": "1820", "msg": "No service scheduled"} ] }}"#;
        assert_eq!(parse_bus_stop(none, 1820, &mut name, &mut a), Ok(()));
        assert_eq!(a.n, 0);
        let nokey = b"{\"bustime-response\": {\"error\": [ {\n    \"msg\": \"No API access key supplied\"\n} ] }}";
        assert_eq!(parse_bus_stop(nokey, 1820, &mut name, &mut a), Err(Problem::NoKey));
    }

    #[test]
    fn alerts() {
        let mut s = Str::new();
        parse_status(include_bytes!("fixtures/status.json"), &mut s).unwrap();
        assert_eq!(s.as_str(), "Minor Delays");
        assert_eq!(level(s.as_str()), Level::Trouble);
        assert_eq!(level("Normal Service"), Level::Normal);
        assert_eq!(level("Planned Reroute"), Level::Note);
        assert_eq!(level("Bus Stop Note"), Level::Note);
        let mut h = Str::new();
        parse_headline(include_bytes!("fixtures/alerts.json"), &mut h).unwrap();
        assert_eq!(h.as_str(), "Red Line Trains Operating with Residual Delays");
        parse_headline(br#"{"CTAAlerts":{"TimeStamp":"x","ErrorCode":"0","ErrorMessage":null}}"#, &mut h).unwrap();
        assert!(h.is_empty());
    }

    #[test]
    fn routes_from_settings_words() {
        assert_eq!(Route::parse("brn"), Some(Route::l(2)));
        assert_eq!(Route::parse("X9").map(|r| r.is_bus()), Some(true));
        assert_eq!(Route::parse("toolong"), None);
        assert_eq!(Route::bus("22").name().as_str(), "Bus 22");
    }
}
