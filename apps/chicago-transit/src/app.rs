//! Everything the app knows and asks for, without `Api`: the saved stops' arrivals, the stops near the watch, the
//! routes' alerts, which request to send to the phone next, and when to buzz. `main.rs` feeds it the time, the
//! phone's messages and GPS fixes, and draws [`crate::ui`] from it.

use crate::config::{ALERTS_KEY, BUS_KEY_KEY, Config, Key, ROUTES_MAX, SAVED_MAX, STOPS_KEY, Saved, TRAIN_KEY_KEY};
use crate::cta::{self, Arrival, Arrivals, Level, Problem, Route};
use crate::places;
use crate::text::Str;
use companion_rpc as rpc;

/// Arrivals again after this long while they're needed: Train and Bus Tracker update about every 30 s.
pub const BOARD_MS: u32 = 30_000;
/// A route's status again.
pub const STATUS_MS: u32 = 2 * 60_000;
/// After an error: no network, a server error.
const FAIL_MS: u32 = 60_000;
/// While the user has something to do on the phone: allow a host, add a key.
const USER_MS: u32 = 10_000;
/// The longest wait between tries when the phone doesn't answer.
const SILENT_MS: u32 = 30_000;
/// The phone's word that the settings page saved something (the companion's docs/miniapp-rpc.md).
const CHANGED: &[u8] = b"R1C";
/// The body an answer can carry: the head and 31 records.
pub const BODY_MAX: usize = 31 * rpc::RECORD_MAX;
/// Stops near the watch: two stations, four bus stops.
pub const NEAR_STATIONS: usize = 2;
pub const NEAR_STOPS: usize = 4;
/// How far a near stop may be.
const STATION_M: u32 = 3_000;
const STOP_M: u32 = 600;
/// A new position closer than this keeps the stops found.
const MOVED_M: u32 = 120;
/// Leave-now window: from the moment to go until half a minute late.
const LATE_S: i32 = 30;
/// Arrivals older than this don't buzz.
const STALE_MS: u32 = 3 * 60_000;

/// How the last request for something ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Waiting,
    Ok,
    /// FMC Companion asks the user to allow the host.
    Ask,
    /// The user turned the host off.
    Denied,
    NoKey,
    BadKey,
    Limit,
    /// No network, no answer in time, a server error, an answer we can't read.
    Failed,
}

impl From<Problem> for State {
    fn from(p: Problem) -> State {
        match p {
            Problem::NoKey => State::NoKey,
            Problem::BadKey => State::BadKey,
            Problem::Limit => State::Limit,
            Problem::Unreadable => State::Failed,
        }
    }
}

/// The arrivals at one stop.
#[derive(Clone, Copy, Debug)]
pub struct Board {
    pub name: Str<32>,
    pub list: Arrivals,
    /// `now()` of the answer the arrivals came in.
    pub at: u32,
    /// Arrivals came at least once.
    pub got: bool,
    pub state: State,
    due: u32,
    /// How many arrivals to ask for: fewer after a body too large for the phone.
    size: u8,
}

impl Board {
    const fn new() -> Board {
        Board { name: Str::new(), list: Arrivals { list: [EMPTY; cta::ARRIVALS_MAX], n: 0 }, at: 0, got: false, state: State::Waiting, due: 0, size: 6 }
    }

    /// Seconds until `a` comes, at `now`.
    pub fn left(&self, a: &Arrival, now: u32) -> i32 {
        a.secs - (now.wrapping_sub(self.at) / 1000) as i32
    }

    /// The arrivals still to come at `now`.
    pub fn coming(&self, now: u32) -> impl Iterator<Item = (&Arrival, i32)> {
        self.list.as_slice().iter().map(move |a| (a, self.left(a, now))).filter(|(a, l)| *l > -30 || a.flags & cta::DUE != 0 && *l > -90)
    }
}

const EMPTY: Arrival = Arrival { route: Route { line: 0, bus: Str::new() }, dest: Str::new(), secs: 0, flags: 0, vehicle: 0 };

/// What the app asks the phone for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Saved(u8),
    /// A station near the watch.
    Station(u8),
    /// A bus stop near the watch. One request a stop: a request's `top` counts all its stops together, so a busy
    /// stop would crowd out the others.
    Stop(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Job {
    Stops,
    Routes,
    /// `true`: the Bus Tracker key, else Train Tracker's.
    Key(bool),
    Board(Which),
    Status(u8),
    Headline(u8, bool),
    Save,
}

/// What's on the screen: what to keep fresh first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Home,
    Board(Which),
    Alerts,
}

#[derive(Clone, Copy, Debug)]
pub struct Alert {
    pub route: Route,
    pub status: Str<24>,
    pub level: Level,
    pub headline: Str<100>,
    pub state: State,
    due: u32,
    /// A headline to look for: the status isn't normal and it changed or is old.
    head_due: Option<u32>,
    /// The sudden alerts had none: the planned ones next.
    planned_next: bool,
}

/// The stops near the watch.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    /// Looking: the screen is open and the GPS on.
    pub on: bool,
    pub at: Option<(i32, i32)>,
    pub stations: [(u8, u32); NEAR_STATIONS],
    pub n_stations: u8,
    pub stops: [(u16, u32); NEAR_STOPS],
    pub n_stops: u8,
    /// The stations', then the bus stops'.
    pub boards: [Board; NEAR_STATIONS + NEAR_STOPS],
}

/// Saving a stop the watch found to the phone's list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Saving {
    No,
    Busy,
    Done,
    Failed,
}

pub struct App {
    pub config: Config,
    /// The stops' list came from the phone: the saved boards can be asked for.
    pub have_stops: bool,
    have_routes: bool,
    /// Train Tracker's key setting was read, then Bus Tracker's.
    have_keys: [bool; 2],
    /// Train Tracker's key, then Bus Tracker's.
    pub keys: (Key, Key),
    config_state: State,
    pub saved: [Board; SAVED_MAX],
    pub near: Near,
    pub alerts: [Alert; ROUTES_MAX],
    pub n_alerts: u8,
    pub focus: Focus,
    pub saving: Saving,
    /// A buzz is due: the time to leave, or trouble on a route.
    pub buzz: bool,
    /// The screen should be drawn again.
    pub changed: bool,
    save_value: Str<{ crate::config::SAVE_MAX }>,
    call: rpc::Call,
    ids: u8,
    job: Option<Job>,
    body: [u8; BODY_MAX],
    end: usize,
    head: Option<(usize, u16)>,
    /// The message to send now: a part of a multi-part request is made again from its payload when its turn comes.
    out: Option<rpc::Msg>,
    /// A multi-part request: (id, method, payload length), the payload at the start of `body` until all parts are out.
    multi: Option<(u8, u8, u16)>,
    n_out: u8,
    sent_out: u8,
    buzzed: [(u8, u32); 8],
    n_buzzed: u8,
}

fn reached(now: u32, at: u32) -> bool {
    (now.wrapping_sub(at) as i32) >= 0
}

impl App {
    pub const fn new() -> App {
        const B: Board = Board::new();
        const A: Alert = Alert {
            route: Route { line: 0, bus: Str::new() },
            status: Str::new(),
            level: Level::Normal,
            headline: Str::new(),
            state: State::Waiting,
            due: 0,
            head_due: None,
            planned_next: false,
        };
        App {
            config: Config {
                saved: [Saved { bus: false, id: 0, walk: 0, route: Str::new() }; SAVED_MAX],
                n_saved: 0,
                routes: [Route { line: 0, bus: Str::new() }; ROUTES_MAX],
                n_routes: 0,
            },
            have_stops: false,
            have_routes: false,
            have_keys: [false; 2],
            keys: (Key::None, Key::None),
            config_state: State::Waiting,
            saved: [B; SAVED_MAX],
            near: Near { on: false, at: None, stations: [(0, 0); 2], n_stations: 0, stops: [(0, 0); 4], n_stops: 0, boards: [B; 6] },
            alerts: [A; ROUTES_MAX],
            n_alerts: 0,
            focus: Focus::Home,
            saving: Saving::No,
            buzz: false,
            changed: true,
            save_value: Str::new(),
            call: rpc::Call::new(SILENT_MS),
            ids: 0,
            job: None,
            body: [0; BODY_MAX],
            end: 0,
            head: None,
            out: None,
            multi: None,
            n_out: 0,
            sent_out: 0,
            // no stop has index 0xFF: an empty slot matches nothing
            buzzed: [(0xFF, 0); 8],
            n_buzzed: 0,
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // what is known

    pub fn board(&self, w: Which) -> &Board {
        match w {
            Which::Saved(i) => &self.saved[i as usize],
            Which::Station(i) => &self.near.boards[i as usize],
            Which::Stop(i) => &self.near.boards[NEAR_STATIONS + i as usize],
        }
    }

    fn board_mut(&mut self, w: Which) -> &mut Board {
        match w {
            Which::Saved(i) => &mut self.saved[i as usize],
            Which::Station(i) => &mut self.near.boards[i as usize],
            Which::Stop(i) => &mut self.near.boards[NEAR_STATIONS + i as usize],
        }
    }

    pub fn alerts(&self) -> &[Alert] {
        &self.alerts[..self.n_alerts as usize]
    }

    /// The phone left the last request unanswered.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// Why the stops' list can't be read: the phone's answer to `storage.get`.
    pub fn config_state(&self) -> State {
        self.config_state
    }

    /// For a saved stop with a walk time: the first arrival still catchable at `now` and the seconds until it's time
    /// to leave for it (0 or less: now).
    pub fn leave(&self, i: usize, now: u32) -> Option<(&Arrival, i32)> {
        let s = self.config.saved().get(i)?;
        if s.walk == 0 {
            return None;
        }
        let b = &self.saved[i];
        b.coming(now).map(|(a, l)| (a, l - s.walk as i32 * 60)).find(|(_, lead)| *lead >= -LATE_S)
    }

    /// The routes whose alerts to show: the settings', or else the saved stops'.
    fn wanted_routes(&self) -> ([Route; ROUTES_MAX], usize) {
        let mut c = Config::default();
        if self.config.n_routes > 0 {
            c.set_routes(b"");
            for r in self.config.routes() {
                c.add_route(*r);
            }
        } else {
            for (i, s) in self.config.saved().iter().enumerate() {
                if !s.bus {
                    let lines = places::station_of(s.id).map_or(0, |st| st.lines);
                    // a platform's own line, if the answers told: else all of the station's
                    let seen = self.saved[i].list.as_slice().iter().fold(0u8, |m, a| m | 1 << a.route.line);
                    let lines = if seen != 0 && s.id < 40000 { seen } else { lines };
                    (0..8).filter(|l| lines & 1 << l != 0).for_each(|l| c.add_route(Route::l(l)));
                } else if !s.route.is_empty() {
                    c.add_route(Route::bus(s.route.as_str()));
                } else {
                    self.saved[i].list.as_slice().iter().for_each(|a| c.add_route(a.route));
                }
            }
        }
        (c.routes, c.n_routes as usize)
    }

    /// Keeps [`App::alerts`] to the wanted routes, keeping what's known of each.
    fn sync_alerts(&mut self, now: u32) {
        let (routes, n) = self.wanted_routes();
        let old = self.alerts;
        let n_old = self.n_alerts as usize;
        if old[..n_old].iter().map(|a| a.route).eq(routes[..n].iter().copied()) {
            return;
        }
        for (i, r) in routes[..n].iter().enumerate() {
            self.alerts[i] = old[..n_old].iter().find(|a| a.route == *r).copied().unwrap_or(Alert {
                route: *r,
                status: Str::new(),
                level: Level::Normal,
                headline: Str::new(),
                state: State::Waiting,
                due: now,
                head_due: None,
                planned_next: false,
            });
        }
        self.n_alerts = n as u8;
        self.changed = true;
    }

    // ------------------------------------------------------------------------------------------------------------
    // what happens

    /// Start, `RESUME`, a tap: ask for everything on the screen now.
    pub fn refresh(&mut self, now: u32) {
        if !self.have_stops {
            self.config_state = State::Waiting;
        }
        match self.focus {
            Focus::Board(w) => self.board_mut(w).due = now,
            Focus::Home => self.saved.iter_mut().for_each(|b| b.due = now),
            Focus::Alerts => self.alerts.iter_mut().for_each(|a| {
                a.due = now;
                if a.level != Level::Normal {
                    a.head_due = Some(now);
                }
            }),
        }
        if self.call.silent() {
            self.call.now(now); // and the open request again at once
        }
    }

    /// The settings may have changed on the phone: read them again.
    pub fn reload(&mut self, now: u32) {
        self.have_stops = false;
        self.have_routes = false;
        self.have_keys = [false; 2];
        self.refresh(now);
    }

    /// Shown again after `PAUSE`: arrivals that are old get asked for now.
    pub fn resume(&mut self, now: u32) {
        for b in self.saved.iter_mut().chain(self.near.boards.iter_mut()) {
            if b.state != State::Ok || !reached(b.due, now) {
                b.due = now;
            }
        }
        self.call.now(now);
        self.job = None;
        self.changed = true;
    }

    /// The Near screen opened (`true`) or closed. Its stops are found again on the next fix.
    pub fn near_on(&mut self, on: bool) {
        self.near.on = on;
        if on {
            self.near.at = None;
            self.near.n_stations = 0;
            self.near.n_stops = 0;
        }
        self.changed = true;
    }

    /// A GPS fix, in 1e-5 degrees: finds the stops near it, if it moved.
    pub fn position(&mut self, lat: i32, lon: i32, now: u32) {
        if !self.near.on {
            return;
        }
        if let Some((la, lo)) = self.near.at {
            if places::metres(la, lo, lat, lon) < MOVED_M {
                return;
            }
        }
        self.near.at = Some((lat, lon));
        let n = &mut self.near;
        let mut st = [(0u8, 0u32); NEAR_STATIONS];
        let k = places::nearest_stations(lat, lon, &mut st);
        let k = st[..k].iter().take_while(|s| s.1 <= STATION_M).count();
        let mut stops = [(0u16, 0u32); NEAR_STOPS];
        let m = places::nearest_bus_stops(lat, lon, STOP_M, &mut stops);
        let same = n.stations[..n.n_stations as usize].iter().map(|s| s.0).eq(st[..k].iter().map(|s| s.0))
            && n.stops[..n.n_stops as usize].iter().map(|s| s.0).eq(stops[..m].iter().map(|s| s.0));
        n.stations = st;
        n.n_stations = k as u8;
        n.stops = stops;
        n.n_stops = m as u8;
        if !same {
            for (i, b) in n.boards.iter_mut().enumerate() {
                *b = Board::new();
                b.due = now;
                if let Some(s) = st[..k].get(i) {
                    b.name = Str::from(places::STATIONS[s.0 as usize].name);
                } else if i >= NEAR_STATIONS && i - NEAR_STATIONS < m {
                    b.name = crate::str_of!(32, "Stop {}", stops[i - NEAR_STATIONS].0);
                }
            }
        }
        self.changed = true;
    }

    /// The stops' list changed: the saved boards start over, keeping the ones still there.
    fn set_stops(&mut self, v: &[u8], now: u32) {
        let old = (self.config, self.saved);
        self.config.set_stops(v);
        for (i, s) in self.config.saved().iter().enumerate() {
            let kept = old.0.saved().iter().position(|x| x.bus == s.bus && x.id == s.id && x.route == s.route);
            self.saved[i] = kept.map_or_else(Board::new, |k| old.1[k]);
            let b = &mut self.saved[i];
            if b.name.is_empty() {
                b.name = if s.bus {
                    crate::str_of!(32, "Stop {}", s.id)
                } else {
                    Str::from(places::station_of(s.id).map_or("L station", |st| st.name))
                };
            }
            if kept.is_none() {
                b.due = now;
            }
        }
        self.have_stops = true;
        self.changed = true;
    }

    /// A stop near the watch to add to the saved ones: `w` is a near station or bus stop.
    pub fn save_near(&mut self, w: Which, now: u32) {
        let s = match w {
            Which::Station(i) => {
                let Some(st) = self.near.stations[..self.near.n_stations as usize].get(i as usize) else { return };
                Saved { bus: false, id: places::STATIONS[st.0 as usize].id, walk: 0, route: Str::new() }
            }
            Which::Stop(i) => {
                let Some(st) = self.near.stops[..self.near.n_stops as usize].get(i as usize) else { return };
                Saved { bus: true, id: st.0, walk: 0, route: Str::new() }
            }
            Which::Saved(_) => return,
        };
        match self.config.with(s) {
            Some(v) => {
                self.save_value = v;
                self.saving = Saving::Busy;
                if self.job.is_none() {
                    self.call.now(now);
                }
            }
            None => self.saving = Saving::Done,
        }
        self.changed = true;
    }

    /// Whether a near stop is saved already.
    pub fn is_saved(&self, bus: bool, id: u16) -> bool {
        self.config.saved().iter().any(|s| s.bus == bus && s.id == id)
    }

    /// Looks at the clock: a buzz when it's time to leave for a saved stop. Call it every loop.
    pub fn tick(&mut self, now: u32) {
        for i in 0..self.config.saved().len() {
            let b = &self.saved[i];
            if !b.got || now.wrapping_sub(b.at) > STALE_MS {
                continue;
            }
            let Some((a, lead)) = self.leave(i, now) else { continue };
            let key = (i as u8, a.vehicle);
            if lead <= 0 && !self.buzzed.contains(&key) {
                // a ring: the oldest goes first
                self.buzzed[self.n_buzzed as usize % self.buzzed.len()] = key;
                self.n_buzzed = self.n_buzzed.wrapping_add(1);
                self.buzz = true;
                self.changed = true;
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // the phone

    /// What to ask next, in order: the settings, what's on screen, the saved stops (for the buzz), the alerts.
    fn next_job(&self, now: u32) -> Option<(Job, u32)> {
        let saved = self.config.saved().len();
        let board = |w: Which| (Job::Board(w), self.board(w).due);
        let mut best: Option<(Job, u32)> = None;
        let mut consider = |j: (Job, u32)| {
            if best.is_none_or(|b| (j.1.wrapping_sub(now) as i32) < (b.1.wrapping_sub(now) as i32)) {
                best = Some(j);
            }
        };
        if self.saving == Saving::Busy {
            return Some((Job::Save, now));
        }
        if !self.have_stops {
            return Some((Job::Stops, now));
        }
        if !self.have_routes {
            return Some((Job::Routes, now));
        }
        if let Some(bus) = self.have_keys.iter().position(|h| !h) {
            return Some((Job::Key(bus == 1), now));
        }
        // first what's shown, when due
        let shown: Option<(Job, u32)> = match self.focus {
            Focus::Board(w) => Some(board(w)),
            _ => None,
        };
        if let Some(j) = shown.filter(|j| reached(now, j.1)) {
            return Some(j);
        }
        if self.near.on && self.near.at.is_some() {
            for i in 0..self.near.n_stations {
                consider(board(Which::Station(i)));
            }
            for i in 0..self.near.n_stops {
                consider(board(Which::Stop(i)));
            }
        }
        for i in 0..saved {
            consider(board(Which::Saved(i as u8)));
        }
        for (i, a) in self.alerts().iter().enumerate() {
            consider((Job::Status(i as u8), a.due));
            if let Some(h) = a.head_due {
                consider((Job::Headline(i as u8, !a.planned_next), h));
            }
        }
        best
    }

    /// Ms until [`App::poll`] may have something to send.
    pub fn wait(&self, now: u32) -> u32 {
        if self.n_out > self.sent_out {
            return 50;
        }
        if self.job.is_some() {
            return self.call.wait(now);
        }
        self.next_job(now).map_or(u32::MAX, |(_, at)| (at.wrapping_sub(now) as i32).max(0) as u32)
    }

    /// The next message to send now, if any: take it with [`App::sent`] once `api.send` took it.
    pub fn poll(&mut self, now: u32) -> Option<&[u8]> {
        if self.n_out == self.sent_out {
            if self.job.is_none() {
                let (j, at) = self.next_job(now)?;
                if !reached(now, at) {
                    return None;
                }
                if let Job::Board(w) = j {
                    if self.key_of(w) == Key::None {
                        // nothing to ask with: the settings page has no key for it yet
                        let b = self.board_mut(w);
                        b.state = State::NoKey;
                        b.due = now.wrapping_add(USER_MS);
                        self.changed = true;
                        return None;
                    }
                }
                self.job = Some(j);
                self.call.now(now);
            }
            let id = self.call.due(now, &mut self.ids)?;
            (self.end, self.head) = (0, None);
            self.build(id, self.job?);
        }
        if self.n_out <= self.sent_out {
            return None;
        }
        if let Some((id, method, n)) = self.multi {
            self.out = rpc::parts(id, method, &self.body[..n as usize])?.nth(self.sent_out as usize);
        }
        self.out.as_ref().map(|m| m.as_bytes())
    }

    /// The message [`App::poll`] gave went out.
    pub fn sent(&mut self) {
        self.sent_out = (self.sent_out + 1).min(self.n_out);
    }

    /// The key for a board's host: Train Tracker's or Bus Tracker's.
    fn key_of(&self, w: Which) -> Key {
        let bus = match w {
            Which::Saved(i) => self.config.saved[i as usize].bus,
            Which::Station(_) => false,
            Which::Stop(_) => true,
        };
        if bus { self.keys.1 } else { self.keys.0 }
    }

    fn build(&mut self, id: u8, job: Job) {
        let url = match job {
            Job::Stops | Job::Routes | Job::Key(_) => {
                let key = match job {
                    Job::Stops => STOPS_KEY,
                    Job::Routes => ALERTS_KEY,
                    Job::Key(true) => BUS_KEY_KEY,
                    _ => TRAIN_KEY_KEY,
                };
                self.one(rpc::storage_get(id, key));
                return;
            }
            Job::Status(i) => cta::status_url(&self.alerts[i as usize].route),
            Job::Headline(i, unplanned) => cta::alerts_url(&self.alerts[i as usize].route, unplanned),
            Job::Board(w) => {
                let size = self.board(w).size;
                let key = self.key_of(w);
                let key = key.text().unwrap_or("");
                match w {
                    Which::Saved(i) => {
                        let s = self.config.saved[i as usize];
                        if s.bus { cta::bus_url(&[s.id], s.route.as_str(), size, key) } else { cta::train_url(s.id, size, key) }
                    }
                    Which::Station(i) => cta::train_url(places::STATIONS[self.near.stations[i as usize].0 as usize].id, size, key),
                    Which::Stop(i) => cta::bus_url(&[self.near.stops[i as usize].0], "", size, key),
                }
            }
            Job::Save => {
                let value = self.save_value;
                // the body's buffer joins the parts: nothing comes into it until they're all out
                let joined: &mut [u8; rpc::JOINED_MAX] = (&mut self.body[..rpc::JOINED_MAX]).try_into().unwrap();
                let parts = rpc::storage_put(id, STOPS_KEY, value.as_str().as_bytes(), joined).map(|p| p.total());
                self.several(id, rpc::method::STORAGE_PUT, 1 + STOPS_KEY.len() + value.len(), parts);
                return;
            }
        };
        if url.len() <= cta::URL_MAX {
            self.one(rpc::http_get(id, url.as_str()));
        } else {
            // the key itself makes the address too long for one message
            let joined: &mut [u8; rpc::JOINED_MAX] = (&mut self.body[..rpc::JOINED_MAX]).try_into().unwrap();
            let parts = rpc::http_request(id, rpc::http::GET, url.as_str(), &[], joined).map(|p| p.total());
            self.several(id, rpc::method::HTTP_REQUEST, 2 + url.len(), parts);
        }
    }

    /// A request of one message.
    fn one(&mut self, m: Option<rpc::Msg>) {
        (self.out, self.multi, self.sent_out) = (m, None, 0);
        self.n_out = self.out.is_some() as u8;
    }

    /// A multi-part request whose payload the builder joined at the start of `body`; `total` its parts.
    fn several(&mut self, id: u8, method: u8, n: usize, total: Option<u8>) {
        (self.out, self.multi, self.sent_out) = (None, Some((id, method, n as u16)), 0);
        self.n_out = total.unwrap_or(0);
    }

    /// One message from `api.recv`.
    pub fn reply(&mut self, m: &[u8], now: u32) {
        if m == CHANGED {
            self.reload(now);
            return;
        }
        let Some(job) = self.job else { return };
        let status = match self.call.take(m) {
            rpc::Got::Nothing => return,
            rpc::Got::Status(s) => Some(s),
            rpc::Got::Record { index, record, last, .. } => {
                self.put(job, index, record);
                if !last {
                    return;
                }
                None
            }
        };
        self.job = None;
        self.n_out = 0;
        self.sent_out = 0;
        self.answered(job, status, now);
        self.changed = true;
    }

    /// Record 0 is the head, the body follows in chunks of [`rpc::RECORD_MAX`], in any order.
    fn put(&mut self, job: Job, index: u8, record: &[u8]) {
        if index == 0 {
            self.head = if matches!(job, Job::Stops | Job::Routes | Job::Key(_)) {
                rpc::storage_length(record).map(|n| (n as usize, 200))
            } else {
                rpc::HttpHead::decode(record).map(|h| (h.length as usize, h.code))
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

    /// The body when all of it came, and the HTTP code.
    fn whole(&self) -> Option<(&[u8], u16)> {
        let (n, code) = self.head?;
        (n == self.end || n == 0).then(|| self.body.get(..n).map(|b| (b, code)))?
    }

    /// The state an answer with an error status means.
    fn status_state(s: u8) -> State {
        match s {
            rpc::ASK => State::Ask,
            rpc::DENIED => State::Denied,
            _ => State::Failed,
        }
    }

    fn answered(&mut self, job: Job, status: Option<u8>, now: u32) {
        let wait = |s: State| match s {
            State::Ok => BOARD_MS,
            State::Ask | State::Denied | State::NoKey | State::BadKey => USER_MS,
            State::Limit => 10 * 60_000,
            _ => FAIL_MS,
        };
        match job {
            Job::Save => {
                self.saving = if status == Some(rpc::OK) { Saving::Done } else { Saving::Failed };
                if self.saving == Saving::Done {
                    let v = self.save_value;
                    self.set_stops(v.as_str().as_bytes(), now);
                    self.sync_alerts(now);
                }
            }
            Job::Key(bus) => {
                let v: &[u8] = if status.is_none() || status == Some(rpc::OK) { self.whole().map_or(b"", |(b, _)| b) } else { b"" };
                let key = crate::config::parse_key(v);
                if bus { self.keys.1 = key } else { self.keys.0 = key }
                self.have_keys[bus as usize] = true;
                // boards that had no key ask again now
                for b in self.saved.iter_mut().chain(self.near.boards.iter_mut()) {
                    if b.state == State::NoKey {
                        b.due = now;
                    }
                }
            }
            Job::Stops | Job::Routes => {
                if let Some(s) = status.filter(|s| *s != rpc::OK) {
                    // the store always answers; anything else is an old companion
                    self.config_state = Self::status_state(s);
                    if job == Job::Stops {
                        self.call.after(now, USER_MS);
                        self.job = Some(job);
                    } else {
                        self.have_routes = true; // the saved stops' routes, then
                        self.sync_alerts(now);
                    }
                    return;
                }
                self.config_state = State::Ok;
                let v: &[u8] = self.whole().map_or(b"", |(b, _)| b);
                let mut copy = [0u8; crate::config::VALUE_MAX];
                let n = v.len().min(copy.len());
                copy[..n].copy_from_slice(&v[..n]);
                if job == Job::Stops {
                    self.set_stops(&copy[..n], now);
                } else {
                    self.config.set_routes(&copy[..n]);
                    self.have_routes = true;
                }
                self.sync_alerts(now);
            }
            Job::Board(w) => {
                let state = match (status, self.whole()) {
                    (Some(rpc::TOO_LARGE), _) => {
                        let b = self.board_mut(w);
                        b.size = (b.size / 2).max(1);
                        b.due = now;
                        return;
                    }
                    (Some(s), _) => Self::status_state(s),
                    (None, Some((_, 200))) => self.read_board(w, now),
                    (None, _) => State::Failed,
                };
                let b = self.board_mut(w);
                b.state = state;
                b.due = now.wrapping_add(wait(state));
                if matches!(w, Which::Saved(_)) && self.config.n_routes == 0 {
                    self.sync_alerts(now);
                }
            }
            Job::Status(i) => {
                let mut st = Str::new();
                let state = match (status, self.whole()) {
                    (Some(s), _) => Self::status_state(s),
                    (None, Some((b, 200))) => cta::parse_status(b, &mut st).map_or_else(State::from, |_| State::Ok),
                    (None, _) => State::Failed,
                };
                let a = &mut self.alerts[i as usize];
                a.state = state;
                a.due = now.wrapping_add(if state == State::Ok { STATUS_MS } else { wait(state) });
                if state == State::Ok {
                    let level = cta::level(st.as_str());
                    let was = (a.status, a.level);
                    a.status = st;
                    a.level = level;
                    if level == Level::Normal {
                        a.headline.clear();
                        a.head_due = None;
                    } else if was.0 != st || a.head_due.is_none() && a.headline.is_empty() {
                        a.head_due = Some(now);
                        a.planned_next = false;
                    }
                    // a buzz when a route goes into trouble while the app is open, not for the first look
                    if level == Level::Trouble && was.1 != Level::Trouble && !was.0.is_empty() {
                        self.buzz = true;
                    }
                }
            }
            Job::Headline(i, unplanned) => {
                let mut h = Str::new();
                let ok = match (status, self.whole()) {
                    (None, Some((b, 200))) => cta::parse_headline(b, &mut h).is_ok(),
                    _ => false,
                };
                let a = &mut self.alerts[i as usize];
                if ok && !h.is_empty() {
                    a.headline = h;
                    a.planned_next = false;
                    a.head_due = Some(now.wrapping_add(5 * 60_000));
                } else if unplanned && (ok || status == Some(rpc::TOO_LARGE)) {
                    // nothing sudden: the planned ones next (they may be too large for the phone: then the status
                    // alone)
                    a.planned_next = true;
                    a.head_due = Some(now);
                } else {
                    a.planned_next = false;
                    a.head_due = Some(now.wrapping_add(if ok { 5 * 60_000 } else { FAIL_MS }));
                }
            }
        }
    }

    /// Reads a board's arrivals out of the body; the state it ends in.
    fn read_board(&mut self, w: Which, now: u32) -> State {
        let Some((body, _)) = self.whole() else { return State::Failed };
        let bus = match w {
            Which::Saved(i) => self.config.saved[i as usize].bus,
            Which::Station(_) => false,
            Which::Stop(_) => true,
        };
        let mut name = Str::new();
        let mut list = Arrivals::default();
        let r = if bus {
            let id = match w {
                Which::Saved(i) => self.config.saved[i as usize].id,
                Which::Stop(i) => self.near.stops[i as usize].0,
                Which::Station(_) => 0,
            };
            cta::parse_bus_stop(body, id, &mut name, &mut list)
        } else {
            cta::parse_train(body, &mut name, &mut list)
        };
        if let Err(p) = r {
            return p.into();
        }
        let b = self.board_mut(w);
        b.list = list;
        // a train station's name the table has already, with no direction; the answer's is the same
        if !name.is_empty() && (bus || b.name.is_empty()) {
            b.name = name;
        }
        b.at = now;
        b.got = true;
        State::Ok
    }
}
