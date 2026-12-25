//! The screens, in the Watch 3 Pro's stock look (`cmf-look`): a page per place, swiped sideways as the stock
//! workout screen is. The places are the stops near the watch, each saved stop, and the lines' alerts. A page opens
//! on the stop's next arrivals, one card per line and direction, with the minutes large on the right, as a station's
//! sign shows them.
//!
//! A [`Spec`] says what a page shows (pure, from [`App`]); [`Screen::show`] draws it, and draws again in place when
//! only text changed, so a list keeps where the crown left it. Only the page shown and its two neighbours are built,
//! to stay within the loader's 192 objects.

use crate::app::{App, Board, Focus, Saving, State, Which};
use crate::cta::{self, Level, Route};
use crate::places;
use crate::text::Str;
use cmf_look::{self as look, Batch, Lv, LvError, Obj, ROOT};

const ROWS_MAX: usize = 12;
/// Near you, six saved stops, Alerts.
pub const PAGES_MAX: usize = 8;
/// Line cards on a stop's page.
const GROUPS_MAX: usize = 4;
/// A saved stop this close to the watch is the one the app opens on.
const CLOSE_M: u32 = 500;

/// One page of the pager.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Near,
    Saved(u8),
    Alerts,
}

impl Page {
    /// What to keep fresh first while this page is up; `near` is the nearby stop picked.
    pub fn focus(self, near: Which) -> Focus {
        match self {
            Page::Near => Focus::Board(near),
            Page::Saved(i) => Focus::Board(Which::Saved(i)),
            Page::Alerts => Focus::Alerts,
        }
    }
}

/// The pages: Near you, each saved stop, Alerts.
pub fn pages(app: &App) -> ([Page; PAGES_MAX], usize) {
    let mut p = [Page::Near; PAGES_MAX];
    let mut n = 1;
    for i in 0..app.config.saved().len().min(PAGES_MAX - 2) {
        p[n] = Page::Saved(i as u8);
        n += 1;
    }
    p[n] = Page::Alerts;
    (p, n + 1)
}

/// The page to open on: the saved stop the watch is at (within [`CLOSE_M`]); else, once the GPS found the watch,
/// the stops around it (`near_first`); else the first saved stop.
pub fn start(app: &App, pages: &[Page], near_first: bool) -> usize {
    let n = &app.near;
    let mut best: Option<(usize, u32)> = None;
    if n.at.is_some() {
        for (k, s) in app.config.saved().iter().enumerate() {
            let m = if s.bus {
                n.stops[..n.n_stops as usize].iter().find(|t| t.0 == s.id).map(|t| t.1)
            } else {
                let id = places::station_of(s.id).map_or(s.id, |st| st.id);
                n.stations[..n.n_stations as usize].iter().find(|t| places::STATIONS[t.0 as usize].id == id).map(|t| t.1)
            };
            if let Some(m) = m.filter(|m| *m <= CLOSE_M) {
                if best.is_none_or(|b| m < b.1) {
                    best = Some((k, m));
                }
            }
        }
    }
    let saved = |k: usize| pages.iter().position(|p| *p == Page::Saved(k as u8));
    if let Some(i) = best.and_then(|b| saved(b.0)) {
        return i;
    }
    if near_first && n.at.is_some() && (n.n_stations > 0 || n.n_stops > 0) {
        return 0;
    }
    saved(0).unwrap_or(0)
}

/// What a tap on a card does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    None,
    /// Ask again for what the page shows.
    Refresh,
    /// Show this nearby stop on Near you.
    Select(Which),
    /// Add the nearby stop shown to the saved ones.
    Save,
    /// On Alerts: show or hide this line's alert.
    Open(u8),
    /// From a stop's page: Alerts, with this line's alert open.
    Alert(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The page's title and a grey note under it.
    Header,
    /// A sign row: the line's color mark, a name, a grey line, and the minutes large on the right.
    Line,
    /// A stock card: a name, a grey value under it.
    Card,
    /// A card in the accent, its name centred: the page's main action.
    Action,
    /// Wrapped grey text, no card.
    Note,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Row {
    pub kind: Kind,
    /// The line's color ([`Kind::Line`]).
    pub color: i32,
    pub title: Str<40>,
    pub line: Str<100>,
    /// The minutes, large: "4", "Due". Empty: none.
    pub right: Str<8>,
    /// Drawn in the accent: the minutes of a train that is due, a line in trouble.
    pub accent: bool,
    pub action: Action,
}

const NO_ROW: Row = Row { kind: Kind::Note, color: 0, title: Str::new(), line: Str::new(), right: Str::new(), accent: false, action: Action::None };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spec {
    pub rows: [Row; ROWS_MAX],
    pub n: u8,
}

impl Spec {
    pub const fn new() -> Spec {
        Spec { rows: [NO_ROW; ROWS_MAX], n: 0 }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows[..self.n as usize]
    }

    fn push(&mut self, r: Row) {
        if (self.n as usize) < ROWS_MAX {
            self.rows[self.n as usize] = r;
            self.n += 1;
        }
    }

    fn header(&mut self, title: &str, line: &str) {
        self.push(Row { kind: Kind::Header, title: Str::from(title), line: Str::from(line), ..NO_ROW });
    }

    fn card(&mut self, title: &str, line: &str, action: Action) {
        self.push(Row { kind: Kind::Card, title: Str::from(title), line: Str::from(line), action, ..NO_ROW });
    }

    fn action(&mut self, title: &str, action: Action) {
        self.push(Row { kind: Kind::Action, title: Str::from(title), action, ..NO_ROW });
    }
}

/// The GPS as the app sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gps {
    Off,
    On,
}

/// What the user picked on the pages: the nearby stop shown, the alert open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Picked {
    pub near: Which,
    pub alert: Option<u8>,
}

/// Why there's nothing to show: a short name and what to do, for a card.
fn problem(state: State, silent: bool) -> (&'static str, &'static str) {
    match state {
        _ if silent => ("No phone", "Open FMC Companion on your phone"),
        State::Waiting | State::Ok => ("Loading", ""),
        State::Ask => ("Allow it on your phone", "FMC Companion asks you once"),
        State::Denied => ("Turned off on your phone", "Turn it on in FMC Companion"),
        State::NoKey => ("No key yet", "Add it in FMC Companion"),
        State::BadKey => ("The key was refused", "Check it in FMC Companion"),
        State::Limit => ("Daily limit reached", "The key works again tomorrow"),
        State::Failed => ("Can't load", "Trying again"),
    }
}

/// "Red", "Brown", "#22": a route in few letters.
fn short(r: &Route) -> Str<16> {
    match places::LINES.get(r.line as usize) {
        Some(l) => Str::from(l.name.strip_suffix(" Line").unwrap_or(l.name)),
        None => crate::str_of!(16, "#{}", r.bus.as_str()),
    }
}

/// Minutes to `left` seconds, as a sign shows them: "Due" or "4".
fn minutes(left: i32, flags: u8) -> Str<8> {
    if left < 60 || flags & cta::DUE != 0 && left < 120 { Str::from("Due") } else { crate::str_of!(8, "{}", left / 60) }
}

/// A board's arrivals as cards, one per line and direction, soonest first: the next one large, two more in the
/// grey line. Without arrivals, a card that says why.
fn arrivals(app: &App, b: &Board, now: u32, spec: &mut Spec) {
    struct Group {
        route: Route,
        dest: Str<20>,
        left: [i32; 3],
        n: usize,
        flags: u8,
    }
    const NO: Group = Group { route: Route { line: 0, bus: Str::new() }, dest: Str::new(), left: [0; 3], n: 0, flags: 0 };
    let mut groups = [NO; GROUPS_MAX];
    let mut count = 0;
    if b.got {
        for (a, left) in b.coming(now) {
            match groups[..count].iter_mut().find(|g| g.route == a.route && g.dest == a.dest) {
                Some(g) if g.n < 3 => {
                    g.left[g.n] = left;
                    g.n += 1;
                }
                Some(_) => {}
                None if count < GROUPS_MAX => {
                    groups[count] = Group { route: a.route, dest: a.dest, left: [left, 0, 0], n: 1, flags: a.flags };
                    count += 1;
                }
                None => {}
            }
        }
    }
    for g in &groups[..count] {
        let mut line = Str::<100>::from(short(&g.route).as_str());
        if g.flags & cta::DELAYED != 0 {
            line.push_str(", late");
        } else if g.flags & cta::SCHEDULED != 0 {
            line.push_str(", timetable");
        }
        for (k, l) in g.left[1..g.n].iter().enumerate() {
            line.push_str(if k == 0 { ", then " } else { ", " });
            line.push_str(minutes(*l, 0).as_str());
        }
        let right = minutes(g.left[0], g.flags);
        spec.push(Row {
            kind: Kind::Line,
            color: g.route.color(),
            title: Str::from(if g.dest.is_empty() { "Arriving" } else { g.dest.as_str() }),
            line,
            accent: right.as_str() == "Due",
            right,
            action: Action::Refresh,
        });
    }
    if b.got && count == 0 && b.state == State::Ok {
        spec.card("Nothing soon", "None in the next half hour", Action::Refresh);
    } else if !b.got || b.state != State::Ok && b.state != State::Waiting {
        let (t, l) = problem(b.state, app.silent());
        spec.card(t, l, Action::Refresh);
    }
}

/// Whether the line `r` stops at saved stop `i`.
fn serves(app: &App, i: usize, r: &Route) -> bool {
    let s = &app.config.saved()[i];
    if app.saved[i].list.as_slice().iter().any(|a| a.route == *r) {
        return true;
    }
    if s.bus {
        return r.is_bus() && s.route.as_str() == r.bus.as_str();
    }
    places::station_of(s.id).is_some_and(|st| r.line < 8 && st.lines & 1 << r.line != 0)
}

/// A saved stop: when to leave, its arrivals, the alerts of its lines.
fn saved(app: &App, i: usize, now: u32, spec: &mut Spec) {
    let s = &app.config.saved()[i];
    let b = &app.saved[i];
    // a platform's page says which way its trains go: the station's other platform has the same name
    let mut sub = Str::<40>::from(if s.bus { "" } else { places::direction(s.id).unwrap_or("") });
    if s.walk > 0 {
        let walk = crate::str_of!(24, "{} min walk", s.walk);
        if !sub.is_empty() {
            sub.push_str(", ");
        }
        sub.push_str(walk.as_str());
    }
    let name = if b.name.is_empty() { "Your stop" } else { b.name.as_str() };
    spec.header(name, sub.as_str());
    if let Some((a, lead)) = app.leave(i, now).filter(|_| b.got) {
        if lead <= 0 {
            spec.action("Leave now", Action::Refresh);
        } else if lead <= 15 * 60 {
            let what = crate::str_of!(100, "{} to {}", short(&a.route).as_str(), a.dest.as_str());
            spec.card(crate::str_of!(40, "Leave in {} min", (lead + 59) / 60).as_str(), what.as_str(), Action::Refresh);
        }
    }
    arrivals(app, b, now, spec);
    for (k, a) in app.alerts().iter().enumerate() {
        if a.level != Level::Normal && !a.status.is_empty() && serves(app, i, &a.route) {
            spec.push(Row {
                kind: Kind::Line,
                color: a.route.color(),
                title: Str::from(a.route.name().as_str()),
                line: Str::from(a.status.as_str()),
                accent: a.level == Level::Trouble,
                action: Action::Alert(k as u8),
                ..NO_ROW
            });
        }
    }
}

fn distance(m: u32) -> Str<12> {
    if m < 30 {
        Str::from("Here")
    } else if m < 1000 {
        crate::str_of!(12, "{} m", m / 10 * 10)
    } else {
        crate::str_of!(12, "{}.{} km", m / 1000, m % 1000 / 100)
    }
}

/// The nearby stop picked, if it is still among the ones found; else the nearest station or bus stop.
pub fn near_pick(app: &App, w: Which) -> Option<Which> {
    let n = &app.near;
    let ok = |w: Which| match w {
        Which::Station(i) => i < n.n_stations,
        Which::Stop(i) => i < n.n_stops,
        Which::Saved(_) => false,
    };
    [w, Which::Station(0), Which::Stop(0)].into_iter().find(|w| ok(*w))
}

/// A nearby stop's name and distance.
fn near_place(app: &App, w: Which) -> (Str<32>, u32) {
    let n = &app.near;
    match w {
        Which::Station(i) => {
            let (k, m) = n.stations[i as usize];
            (Str::from(places::STATIONS[k as usize].name), m)
        }
        Which::Stop(i) => (app.board(w).name, n.stops[i as usize].1),
        Which::Saved(_) => (Str::new(), 0),
    }
}

/// Near you: the stop picked (the nearest at first) with its arrivals, then the other stops around.
fn near(app: &App, gps: Gps, pick: Which, now: u32, spec: &mut Spec) {
    let n = &app.near;
    let Some(sel) = near_pick(app, pick).filter(|_| n.at.is_some()) else {
        spec.header("Near you", "");
        match (gps, n.at) {
            (Gps::Off, _) => spec.card("No GPS on this watch", "Swipe for your stops", Action::None),
            (_, None) => spec.card("Finding you", "Outdoors works best", Action::None),
            _ => spec.card("No stops close by", "None within a short walk", Action::None),
        }
        return;
    };
    let (name, m) = near_place(app, sel);
    let at = if m < 30 { Str::<32>::from("You're here") } else { crate::str_of!(32, "Near you, {}", distance(m).as_str()) };
    spec.header(name.as_str(), at.as_str());
    arrivals(app, app.board(sel), now, spec);
    let (bus, id) = match sel {
        Which::Stop(i) => (true, n.stops[i as usize].0),
        Which::Station(i) => (false, places::STATIONS[n.stations[i as usize].0 as usize].id),
        Which::Saved(_) => (false, 0),
    };
    if app.is_saved(bus, id) {
        spec.card("Saved", "It has a page of its own", Action::None);
    } else {
        match app.saving {
            Saving::Busy => spec.card("Saving", "", Action::None),
            Saving::Failed => spec.action("Save again", Action::Save),
            _ => spec.action("Save this stop", Action::Save),
        }
    }
    let others = (0..n.n_stations).map(Which::Station).chain((0..n.n_stops).map(Which::Stop));
    for w in others.filter(|w| *w != sel) {
        let (name, m) = near_place(app, w);
        let mut line = Str::<100>::from(distance(m).as_str());
        match w {
            Which::Station(i) => {
                let st = &places::STATIONS[n.stations[i as usize].0 as usize];
                for (l, of) in places::LINES.iter().enumerate() {
                    if st.lines & 1 << l != 0 {
                        line.push_str(", ");
                        line.push_str(of.name.strip_suffix(" Line").unwrap_or(of.name));
                    }
                }
            }
            _ => {
                if let Some(a) = app.board(w).list.as_slice().first() {
                    line.push_str(", ");
                    line.push_str(short(&a.route).as_str());
                }
            }
        }
        spec.card(name.as_str(), line.as_str(), Action::Select(w));
    }
}

/// Alerts: the lines' service, with the alert open under the line tapped.
fn alerts(app: &App, open: Option<u8>, spec: &mut Spec) {
    spec.header("Alerts", "Your lines");
    if app.alerts().is_empty() {
        spec.card("No lines yet", "Save stops or pick lines", Action::None);
    }
    for (i, a) in app.alerts().iter().enumerate() {
        let line = if a.status.is_empty() { Str::<100>::from(problem(a.state, app.silent()).0) } else { Str::from(a.status.as_str()) };
        spec.push(Row {
            kind: Kind::Line,
            color: a.route.color(),
            title: Str::from(a.route.name().as_str()),
            line,
            accent: a.level == Level::Trouble,
            action: Action::Open(i as u8),
            ..NO_ROW
        });
        if open == Some(i as u8) && a.level != Level::Normal {
            let text = if a.headline.is_empty() { "Details on transitchicago.com" } else { a.headline.as_str() };
            spec.push(Row { line: Str::from(text), ..NO_ROW });
        }
    }
}

/// The spec of `page`.
pub fn spec(app: &App, page: Page, gps: Gps, picked: Picked, now: u32, spec: &mut Spec) {
    *spec = Spec::new();
    match page {
        Page::Near => near(app, gps, picked.near, now, spec),
        Page::Saved(i) if (i as usize) < app.config.saved().len() => saved(app, i as usize, now, spec),
        Page::Saved(_) => spec.header("", ""),
        Page::Alerts => alerts(app, picked.alert, spec),
    }
    if page != Page::Near {
        return;
    }
    if !app.have_stops {
        let (t, l) = match app.config_state() {
            _ if app.silent() => problem(State::Ok, true),
            State::Ask | State::Denied | State::Failed => ("Update FMC Companion", "on your phone"),
            _ => ("Loading your stops", ""),
        };
        spec.card(t, l, Action::None);
    } else if app.config.saved().is_empty() {
        spec.push(Row { line: Str::from("Save a stop here, or add stops in Settings for this app in FMC Companion"), ..NO_ROW });
    }
}

/// The widget card: the stop and its next trains as clock times, which stay right after the app closes. `hour` and
/// `minute`: the watch's time now.
pub fn widget(app: &App, i: usize, now: u32, hour: u8, minute: u8) -> Option<(Str<24>, Str<40>)> {
    let b = app.saved.get(i).filter(|b| b.got && i < app.config.saved().len())?;
    let mut value = Str::<40>::new();
    let mut lines = 0;
    let mut last: Option<Route> = None;
    let mut times = 0;
    for (a, left) in b.coming(now) {
        if last != Some(a.route) {
            if lines == 2 {
                break;
            }
            if lines == 1 {
                value.push(b'\n');
            }
            value.push_str(short(&a.route).as_str());
            (last, times) = (Some(a.route), 0);
            lines += 1;
        }
        if times == 2 {
            continue;
        }
        let at = (hour as i32 * 60 + minute as i32 + left.max(0) / 60) % (24 * 60);
        let h = match at / 60 % 12 {
            0 => 12,
            h => h,
        };
        value.push_str(crate::str_of!(8, " {}:{:02}", h, at % 60).as_str());
        times += 1;
    }
    if lines == 0 {
        return None;
    }
    Some((Str::from(b.name.as_str()), value))
}

// ----------------------------------------------------------------------------------------------------------------
// drawing

/// FNV-1a: tells a changed text from the same one without keeping a copy of the screen.
fn hash(parts: &[&[u8]]) -> u32 {
    let mut h = 0x811C_9DC5u32;
    for p in parts {
        for &c in p.iter().chain([&0xFF]) {
            h = (h ^ c as u32).wrapping_mul(0x0100_0193);
        }
    }
    h
}

/// One drawn row: its objects, what a tap does, and the hashes of what it shows.
#[derive(Clone, Copy)]
struct Drawn {
    obj: Obj,
    title: Obj,
    line: Obj,
    right: Obj,
    /// A `sign_row`: its news can be drawn in the accent.
    sign: bool,
    action: Action,
    shape: u32,
    texts: [u32; 3],
    accent: bool,
}

const NONE: Drawn =
    Drawn { obj: ROOT, title: ROOT, line: ROOT, right: ROOT, sign: false, action: Action::None, shape: 0, texts: [0; 3], accent: false };

fn shape_of(r: &Row) -> u32 {
    let c = r.color.to_le_bytes();
    // drawn differently: a card with minutes or without, with "min" under them or "Due", with a grey line or not
    let k = [r.kind as u8, r.right.is_empty() as u8, (r.right.as_str() == "Due") as u8, c[0], c[1], r.line.is_empty() as u8];
    hash(&[&k])
}

fn texts_of(r: &Row) -> [u32; 3] {
    [hash(&[r.title.as_str().as_bytes()]), hash(&[r.line.as_str().as_bytes()]), hash(&[r.right.as_str().as_bytes()])]
}

/// A page with its content built: its place in the pager, its list.
#[derive(Clone, Copy)]
struct Built {
    at: usize,
    list: Obj,
    n: u8,
    drawn: [Drawn; ROWS_MAX],
}

pub struct Screen {
    pager: Option<look::HPager<PAGES_MAX>>,
    /// The page next to the face: one page on a layer of its own, no pager.
    single: bool,
    layer: Obj,
    pages: [Page; PAGES_MAX],
    n_pages: usize,
    /// The page shown and its two neighbours.
    built: [Option<Built>; 3],
    accent: i32,
    /// A fresh clock (it shows only on a Watch 3 Pro), and the one of each page.
    clock: Option<look::Clock>,
    clocks: [Option<look::Clock>; PAGES_MAX],
}

impl Screen {
    pub const fn new() -> Screen {
        Screen {
            pager: None,
            single: false,
            layer: ROOT,
            pages: [Page::Near; PAGES_MAX],
            n_pages: 0,
            built: [None; 3],
            accent: look::ACCENT,
            clock: None,
            clocks: [None; PAGES_MAX],
        }
    }

    /// `single`: the page next to the face, one page and no pager. `clock`: `look::Clock::new(api)`.
    pub fn setup(&mut self, single: bool, clock: look::Clock) {
        (self.single, self.clock) = (single, Some(clock));
    }

    /// The pager's page `e` settled on, if it is its page event.
    pub fn settled(&mut self, e: &cmf_wp2_app::Event) -> Option<usize> {
        self.pager.as_mut()?.event(e)
    }

    /// The action of a tap on `obj`.
    pub fn action(&self, obj: Obj) -> Action {
        self.built.iter().flatten().flat_map(|p| p.drawn[..p.n as usize].iter()).find(|d| d.obj == obj).map_or(Action::None, |d| d.action)
    }

    /// What page `i` is drawn on: a page of the pager, or the layer of the one page.
    fn parent(&self, i: usize) -> Obj {
        self.pager.as_ref().map_or(self.layer, |p| p.pages[i])
    }

    /// Lays the pages out: a new pager when they changed, on page `at`, with a clock on each. Gives whether it built
    /// anew.
    pub fn layout(&mut self, b: &mut Batch, lv: &Lv, pages: &[Page], at: usize) -> Result<bool, LvError> {
        let shown = if self.single { &pages[at..=at] } else { pages };
        if self.n_pages == shown.len() && self.pages[..shown.len()] == *shown {
            return Ok(false);
        }
        self.clear(b, lv)?;
        self.pages[..shown.len()].copy_from_slice(shown);
        self.n_pages = shown.len();
        if self.single {
            self.layer = look::layer(b)?;
        } else {
            let mut p = look::hpager::<PAGES_MAX>(b, shown.len())?;
            p.jump(b, at)?;
            self.pager = Some(p);
        }
        b.submit(lv)?;
        // before the lists, which scroll over it as the stock lists do
        for k in 0..shown.len() {
            if let Some(mut c) = self.clock {
                c.add(b, self.parent(k))?;
                self.clocks[k] = Some(c);
            }
        }
        b.submit(lv)?;
        Ok(true)
    }

    /// Shows page `i` at once.
    pub fn go(&mut self, b: &mut Batch, lv: &Lv, i: usize) -> Result<(), LvError> {
        if let Some(p) = &mut self.pager {
            p.jump(b, i)?;
            b.submit(lv)?;
        }
        Ok(())
    }

    /// Everything goes: the next `layout` builds anew.
    pub fn clear(&mut self, b: &mut Batch, lv: &Lv) -> Result<(), LvError> {
        if let Some(p) = self.pager.take() {
            b.del(p.obj)?;
        }
        if self.layer != ROOT {
            b.del(self.layer)?;
            self.layer = ROOT;
        }
        b.submit(lv)?;
        self.built = [None; 3];
        self.clocks = [None; PAGES_MAX];
        self.n_pages = 0;
        Ok(())
    }

    /// Drops the content of page `i`: built again from the top on the next `show`.
    pub fn reset_page(&mut self, b: &mut Batch, lv: &Lv, i: usize) -> Result<(), LvError> {
        if let Some(p) = self.built.iter_mut().find(|p| p.is_some_and(|p| p.at == i)).and_then(Option::take) {
            b.del(p.list)?;
            b.submit(lv)?;
        }
        Ok(())
    }

    /// Drops the pages more than one away from `at`.
    pub fn keep_near(&mut self, b: &mut Batch, lv: &Lv, at: usize) -> Result<(), LvError> {
        for p in self.built {
            if let Some(p) = p.filter(|p| p.at.abs_diff(at) > 1) {
                self.reset_page(b, lv, p.at)?;
            }
        }
        Ok(())
    }

    /// The time on every page, when the minute changed.
    pub fn tick(&mut self, b: &mut Batch, lv: &Lv, api: &cmf_wp2_app::Api) -> Result<(), LvError> {
        let mut changed = false;
        for c in self.clocks.iter_mut().flatten() {
            changed |= c.tick(b, api)?;
        }
        if changed { b.submit(lv) } else { Ok(()) }
    }

    /// Draws `spec` on page `i`: in place when only text changed, else anew. `accent`: the user's accent.
    pub fn show(&mut self, b: &mut Batch, lv: &Lv, i: usize, spec: &Spec, accent: i32) -> Result<(), LvError> {
        if accent != self.accent {
            self.accent = accent;
            for p in self.built.into_iter().flatten() {
                self.reset_page(b, lv, p.at)?;
            }
        }
        if let Some(p) = self.built.iter_mut().flatten().find(|p| p.at == i) {
            let same = p.n == spec.n && spec.rows().iter().zip(&p.drawn).all(|(r, d)| shape_of(r) == d.shape);
            if same {
                return update(b, lv, p, spec, accent);
            }
            self.reset_page(b, lv, i)?;
        }
        let parent = self.parent(i);
        let mut p = Built { at: i, list: ROOT, n: 0, drawn: [NONE; ROWS_MAX] };
        // every page starts with its title, and a note under it
        let rows = spec.rows();
        let head = rows.first().filter(|r| r.kind == Kind::Header);
        let title = match head {
            Some(r) => {
                let (list, _, title) = look::titled_list_in(b, parent, r.title.as_str(), look::accent_text(accent))?;
                p.list = list;
                title
            }
            None => {
                p.list = look::list_in(b, parent)?.0;
                ROOT
            }
        };
        b.submit(lv)?;
        for (k, r) in rows.iter().enumerate() {
            let mut d = match head {
                Some(r) if k == 0 => {
                    let line = if r.line.is_empty() { ROOT } else { look::note(b, p.list, r.line.as_str())? };
                    Drawn { title, line, ..NONE }
                }
                _ => row(b, p.list, r, accent)?,
            };
            b.submit(lv)?;
            (d.action, d.shape, d.texts, d.accent) = (r.action, shape_of(r), texts_of(r), r.accent);
            p.drawn[k] = d;
            p.n = k as u8 + 1;
        }
        // the list was dropped above, or this page is new: a slot is free once `keep_near` ran
        match self.built.iter_mut().find(|p| p.is_none()) {
            Some(slot) => *slot = Some(p),
            None => return Err(LvError::Code(-22)),
        }
        Ok(())
    }

    /// The pages to draw, by their place in the pager, with `at` there: `at` and its neighbours, or on the page next
    /// to the face the one page.
    pub fn shown(&self, pages: &[Page], at: usize) -> ([Option<Page>; PAGES_MAX], usize) {
        let mut out = [None; PAGES_MAX];
        if self.single {
            out[0] = pages.get(at).copied();
            return (out, 0);
        }
        for (i, p) in pages.iter().enumerate().filter(|(i, _)| i.abs_diff(at) <= 1) {
            out[i] = Some(*p);
        }
        (out, at)
    }
}

fn update(b: &mut Batch, lv: &Lv, p: &mut Built, spec: &Spec, accent: i32) -> Result<(), LvError> {
    for (r, d) in spec.rows().iter().zip(p.drawn.iter_mut()) {
        let t = texts_of(r);
        d.action = r.action;
        if t == d.texts && r.accent == d.accent {
            continue;
        }
        if t[0] != d.texts[0] && d.title != ROOT {
            b.text(d.title, r.title.as_str())?;
        }
        if t[1] != d.texts[1] && d.line != ROOT {
            b.text(d.line, r.line.as_str())?;
        }
        if t[2] != d.texts[2] && d.right != ROOT {
            b.text(d.right, r.right.as_str())?;
        }
        if r.accent != d.accent {
            hot(b, d, r, accent)?;
        }
        (d.texts, d.accent) = (t, r.accent);
        b.submit(lv)?;
    }
    Ok(())
}

/// The minutes of a train that is due, or the grey line of a line in trouble, in the accent.
fn hot(b: &mut Batch, d: &Drawn, r: &Row, accent: i32) -> Result<(), LvError> {
    if !d.sign {
        return Ok(());
    }
    let s = look::Sign { card: d.obj, name: d.title, value: d.line, big: d.right, unit: ROOT };
    look::set_hot(b, s, r.accent.then_some(accent))
}

/// A row below the title, from the kit.
fn row(b: &mut Batch, list: Obj, r: &Row, accent: i32) -> Result<Drawn, LvError> {
    Ok(match r.kind {
        // a line's next train, as a station's sign shows it: the minutes large on the right, "min" under them
        Kind::Line => {
            let unit = if r.right.is_empty() || r.right.as_str() == "Due" { "" } else { "min" };
            let s = look::sign_row(b, list, r.color, r.title.as_str(), r.line.as_str(), (r.right.as_str(), unit))?;
            let d = Drawn { obj: s.card, title: s.name, line: s.value, right: s.big, sign: true, ..NONE };
            if r.accent {
                hot(b, &d, r, accent)?;
            }
            d
        }
        Kind::Action => {
            let (obj, title) = look::action_row(b, list, r.title.as_str(), accent)?;
            Drawn { obj, title, ..NONE }
        }
        Kind::Note => Drawn { line: look::note(b, list, r.line.as_str())?, ..NONE },
        // a title below the first row is a card with its name only
        Kind::Card | Kind::Header if r.line.is_empty() || r.kind == Kind::Header => {
            let (obj, title) = look::row(b, list, r.title.as_str())?;
            Drawn { obj, title, ..NONE }
        }
        Kind::Card | Kind::Header => {
            let (obj, title, line) = look::value_row(b, list, r.title.as_str(), r.line.as_str())?;
            Drawn { obj, title, line, ..NONE }
        }
    })
}

/// The fonts: the system font, the clock's smaller one, the big one for the minutes. A batch of their own.
pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    look::font(b)
}

/// The first batch of the screen.
pub fn theme(b: &mut Batch) -> Result<(), LvError> {
    look::theme(b)
}
