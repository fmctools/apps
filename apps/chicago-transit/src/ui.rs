//! The screens, from the watch's own LVGL parts in the Storage look (docs/ui-style.md): a [`Spec`] says what a
//! screen shows (pure, from [`App`]), [`Screen::show`] draws it, and draws again in place when only the text changed,
//! so the list keeps where the crown left it.

use crate::app::{App, Board, Focus, NEAR_STATIONS, Saving, State, Which};
use crate::cta::{self, Level, Route};
use crate::places;
use crate::text::Str;
use cmf_wp2_app::Event;
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock;

/// Font slot of the second lines; the system font is 0.
const F24: i32 = 1;
const SECONDARY: i32 = stock::GREY;
const ROW_W: i32 = 418;
const ROW_H: i32 = 112;
const BUTTON_H: i32 = 88;
const GLYPH_X: i16 = 34;
const TEXT_X: i16 = 98;
const ROWS_MAX: usize = 10;

/// Where the user is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Home,
    Saved(u8),
    Near,
    NearStation(u8),
    NearStop(u8),
    Alerts,
    Alert(u8),
}

impl View {
    pub fn back(self) -> View {
        match self {
            View::NearStation(_) | View::NearStop(_) => View::Near,
            View::Alert(_) => View::Alerts,
            _ => View::Home,
        }
    }

    pub fn focus(self) -> Focus {
        match self {
            View::Home => Focus::Home,
            View::Saved(i) => Focus::Board(Which::Saved(i)),
            View::Near => Focus::Near,
            View::NearStation(i) => Focus::Board(Which::Station(i)),
            View::NearStop(i) => Focus::Board(Which::Stop(i)),
            View::Alerts | View::Alert(_) => Focus::Alerts,
        }
    }

    /// The GPS is needed here.
    pub fn near(self) -> bool {
        matches!(self, View::Near | View::NearStation(_) | View::NearStop(_))
    }
}

/// What a tap on a row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    None,
    Go(View),
    Back,
    Refresh,
    Save,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    None,
    Train(i32),
    Bus,
    Near,
    Alert(bool),
    Dot(i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A pill with a glyph, a title and a grey line.
    Row,
    /// A plain pill with its title centred: Back, Save.
    Button,
    /// Wrapped grey text, no pill.
    Note,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Row {
    pub kind: Kind,
    pub glyph: Glyph,
    pub title: Str<40>,
    pub line: Str<100>,
    /// On the right of a row: "3 min".
    pub right: Str<8>,
    /// The line in the accent: time to leave, trouble.
    pub accent: bool,
    pub action: Action,
}

const NO_ROW: Row = Row { kind: Kind::Note, glyph: Glyph::None, title: Str::new(), line: Str::new(), right: Str::new(), accent: false, action: Action::None };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spec {
    pub title: Str<40>,
    pub home: bool,
    pub rows: [Row; ROWS_MAX],
    pub n: u8,
}

impl Spec {
    pub const fn new() -> Spec {
        Spec { title: Str::new(), home: false, rows: [NO_ROW; ROWS_MAX], n: 0 }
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

    fn row(&mut self, glyph: Glyph, title: &str, line: &str, accent: bool, action: Action) {
        self.push(Row { kind: Kind::Row, glyph, title: Str::from(title), line: Str::from(line), right: Str::new(), accent, action });
    }

    fn note(&mut self, text: &str, accent: bool) {
        self.push(Row { line: Str::from(text), accent, ..NO_ROW });
    }

    fn button(&mut self, title: &str, action: Action) {
        self.push(Row { kind: Kind::Button, title: Str::from(title), action, ..NO_ROW });
    }
}

/// "Due", "3 min".
fn minutes(left: i32, a: &cta::Arrival) -> Str<8> {
    if left < 60 || a.flags & cta::DUE != 0 && left < 120 { Str::from("Due") } else { crate::str_of!(8, "{} min", left / 60) }
}

/// Why there's nothing to show, in a few words.
fn problem(state: State, silent: bool) -> &'static str {
    match state {
        _ if silent => "No phone",
        State::Waiting | State::Ok => "Loading...",
        State::Ask => "Allow it on your phone",
        State::Denied => "Turned off on your phone",
        State::NoKey => "Add the key on your phone",
        State::BadKey => "The key was refused",
        State::Limit => "The key's limit for today is used",
        State::Failed => "Can't load. Trying again",
    }
}

/// A board's next arrivals in one line: "Due, 7, 15 min".
fn soon(b: &Board, now: u32) -> Str<100> {
    let mut s = Str::<100>::new();
    let mut n = 0;
    for (a, left) in b.coming(now).take(3) {
        let m = minutes(left, a);
        if n > 0 {
            s.push_str(", ");
        }
        s.push_str(m.as_str().trim_end_matches(" min"));
        n += 1;
    }
    if n == 0 {
        return Str::from("No arrivals soon");
    }
    if !s.as_str().ends_with("Due") {
        s.push_str(" min");
    }
    s
}

fn summary(app: &App, b: &Board, now: u32) -> Str<100> {
    if !b.got || b.state == State::NoKey || b.state == State::BadKey || b.state == State::Ask || b.state == State::Denied {
        return Str::from(problem(b.state, app.silent()));
    }
    soon(b, now)
}

fn train_color(b: &Board, station: Option<&places::Station>) -> i32 {
    if let Some(a) = b.list.as_slice().first() {
        return a.route.color();
    }
    station.and_then(|s| (0..8).find(|l| s.lines & 1 << l != 0)).map_or(places::LINES[0].color, |l| places::LINES[l].color)
}

/// The home screen: the saved stops, Near me, Alerts.
pub fn home(app: &App, now: u32, spec: &mut Spec) {
    *spec = Spec::new();
    spec.title = Str::from("Chicago Transit");
    spec.home = true;
    if !app.have_stops {
        let t = match app.config_state() {
            _ if app.silent() => "No phone. Open FMC Companion on your phone",
            State::Ask | State::Denied | State::Failed => "Update FMC Companion on your phone",
            _ => "Loading...",
        };
        spec.note(t, false);
    } else if app.config.saved().is_empty() {
        spec.note("Add your stops in Settings for this app in FMC Companion, or save one from Near me", false);
    }
    for (i, s) in app.config.saved().iter().enumerate() {
        let b = &app.saved[i];
        let glyph = if s.bus { Glyph::Bus } else { Glyph::Train(train_color(b, places::station_of(s.id))) };
        let (line, accent) = match app.leave(i, now) {
            Some((_, lead)) if b.got && lead <= 0 => (Str::from("Leave now"), true),
            Some((_, lead)) if b.got && lead <= 15 * 60 => (crate::str_of!(100, "Leave in {} min", (lead + 59) / 60), false),
            _ => (summary(app, b, now), false),
        };
        spec.row(glyph, b.name.as_str(), line.as_str(), accent, Action::Go(View::Saved(i as u8)));
    }
    spec.row(Glyph::Near, "Near me", "Stops around you", false, Action::Go(View::Near));
    let alerts = app.alerts();
    let trouble = alerts.iter().filter(|a| a.level == Level::Trouble).count();
    let noted = alerts.iter().filter(|a| a.level != Level::Normal).count();
    let line = match (alerts.first(), noted) {
        (None, _) => Str::from("No routes picked"),
        (_, 0) if alerts.iter().any(|a| a.status.is_empty()) => Str::from(problem(alerts[0].state, app.silent())),
        (_, 0) => Str::from("Normal service"),
        (_, 1) => {
            let a = alerts.iter().find(|a| a.level != Level::Normal).unwrap();
            crate::str_of!(100, "{}: {}", short(&a.route).as_str(), a.status.as_str())
        }
        (_, n) => crate::str_of!(100, "{n} routes have alerts"),
    };
    spec.row(Glyph::Alert(trouble > 0), "Alerts", line.as_str(), trouble > 0, Action::Go(View::Alerts));
}

/// "Red", "Brown", "22": a route in few letters.
fn short(r: &Route) -> Str<16> {
    let n = r.name();
    match n.as_str().strip_suffix(" Line") {
        Some(s) => Str::from(s),
        None => Str::from(r.code()),
    }
}

/// One stop's arrivals. `near`: the stop came from Near me (`Some(saved already)`).
fn board(app: &App, b: &Board, title: &str, near: Option<bool>, now: u32, spec: &mut Spec, leave: Option<(i32, cta::Arrival)>) {
    *spec = Spec::new();
    spec.title = Str::from(title);
    if let Some((lead, a)) = leave {
        let what = crate::str_of!(40, "the {} to {}", a.route.name().as_str(), a.dest.as_str());
        if lead <= 0 {
            spec.note(crate::str_of!(100, "Leave now for {}", what.as_str()).as_str(), true);
        } else {
            spec.note(crate::str_of!(100, "Leave in {} min for {}", (lead + 59) / 60, what.as_str()).as_str(), false);
        }
    }
    let mut shown = 0;
    if b.got {
        for (a, left) in b.coming(now).take(ROWS_MAX - 4) {
            let mut line = a.route.name();
            if a.flags & cta::DELAYED != 0 {
                line.push_str(", late");
            } else if a.flags & cta::SCHEDULED != 0 {
                line.push_str(", timetable");
            }
            let dest = if a.dest.is_empty() { "Arriving" } else { a.dest.as_str() };
            spec.push(Row {
                kind: Kind::Row,
                glyph: Glyph::Dot(a.route.color()),
                title: Str::from(dest),
                line: Str::from(line.as_str()),
                right: minutes(left, a),
                accent: false,
                action: Action::Refresh,
            });
            shown += 1;
        }
        if shown == 0 {
            spec.note("No arrivals in the next half hour", false);
        }
    }
    if !b.got || b.state != State::Ok && b.state != State::Waiting {
        spec.note(problem(b.state, app.silent()), b.state != State::Waiting && b.state != State::Ok);
    }
    match (near, app.saving) {
        (Some(false), Saving::Busy) => spec.note("Saving...", false),
        (Some(false), Saving::Failed) => spec.button("Save this stop", Action::Save),
        (Some(false), _) => spec.button("Save this stop", Action::Save),
        (Some(true), _) => spec.note("Saved to your stops", false),
        _ => {}
    }
    spec.button("Back", Action::Back);
}

/// Near me: the stations and bus stops nearest the watch.
pub fn near(app: &App, gps: Gps, now: u32, spec: &mut Spec) {
    *spec = Spec::new();
    spec.title = Str::from("Near me");
    let n = &app.near;
    match (gps, n.at) {
        (Gps::Off, _) => spec.note("No GPS on this watch", true),
        (_, None) => spec.note("Finding where you are. Outdoors works best", false),
        (_, Some(_)) if n.n_stations == 0 && n.n_stops == 0 => spec.note("No L or bus stops near here", false),
        _ => {}
    }
    if n.at.is_some() {
        for i in 0..n.n_stations as usize {
            let (k, m) = n.stations[i];
            let st = &places::STATIONS[k as usize];
            let b = &n.boards[i];
            let line = crate::str_of!(100, "{}: {}", distance(m).as_str(), summary(app, b, now).as_str());
            spec.row(Glyph::Train(train_color(b, Some(st))), st.name, line.as_str(), false, Action::Go(View::NearStation(i as u8)));
        }
        for k in 0..n.n_stops as usize {
            let b = &n.boards[NEAR_STATIONS + k];
            let line = if b.got && b.list.n == 0 {
                crate::str_of!(100, "{}: no buses soon", distance(n.stops[k].1).as_str())
            } else {
                let mut s = crate::str_of!(100, "{}: ", distance(n.stops[k].1).as_str());
                if b.got {
                    if let Some(a) = b.list.as_slice().first() {
                        s.push_str(a.route.bus.as_str());
                        s.push_str(" ");
                    }
                    s.push_str(soon(b, now).as_str());
                } else {
                    s.push_str(problem(b.state, app.silent()));
                }
                s
            };
            spec.row(Glyph::Bus, b.name.as_str(), line.as_str(), false, Action::Go(View::NearStop(k as u8)));
        }
    }
    spec.button("Back", Action::Back);
}

fn distance(m: u32) -> Str<12> {
    if m < 30 {
        Str::from("Here")
    } else if m < 1000 { crate::str_of!(12, "{} m", m / 10 * 10) } else { crate::str_of!(12, "{}.{} km", m / 1000, m % 1000 / 100) }
}

/// The GPS as Near me sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gps {
    Off,
    On,
}

pub fn alerts(app: &App, spec: &mut Spec) {
    *spec = Spec::new();
    spec.title = Str::from("Alerts");
    if app.alerts().is_empty() {
        spec.note("Save stops or pick routes in Settings for this app in FMC Companion", false);
    }
    for (i, a) in app.alerts().iter().enumerate() {
        let line = if a.status.is_empty() { Str::<100>::from(problem(a.state, app.silent())) } else { Str::from(a.status.as_str()) };
        spec.row(Glyph::Dot(a.route.color()), a.route.name().as_str(), line.as_str(), a.level == Level::Trouble, Action::Go(View::Alert(i as u8)));
    }
    spec.button("Back", Action::Back);
}

pub fn alert(app: &App, i: usize, spec: &mut Spec) {
    *spec = Spec::new();
    let Some(a) = app.alerts().get(i) else { return alerts(app, spec) };
    spec.title = Str::from(a.route.name().as_str());
    let status = if a.status.is_empty() { problem(a.state, app.silent()) } else { a.status.as_str() };
    spec.note(status, a.level == Level::Trouble);
    if !a.headline.is_empty() {
        spec.note(a.headline.as_str(), false);
    } else if a.level != Level::Normal {
        spec.note("Details on transitchicago.com", false);
    }
    spec.button("Back", Action::Back);
}

/// The spec of `view`.
pub fn spec(app: &App, view: View, gps: Gps, now: u32, spec: &mut Spec) {
    match view {
        View::Home => home(app, now, spec),
        View::Saved(i) => {
            let b = &app.saved[i as usize];
            let leave = app.leave(i as usize, now).filter(|_| b.got).map(|(a, lead)| (lead, *a));
            board(app, b, b.name.as_str(), None, now, spec, leave)
        }
        View::Near => near(app, gps, now, spec),
        View::NearStation(i) => {
            let b = &app.near.boards[i as usize];
            let id = places::STATIONS[app.near.stations[i as usize].0 as usize].id;
            board(app, b, b.name.as_str(), Some(app.is_saved(false, id)), now, spec, None)
        }
        View::NearStop(k) => {
            let b = &app.near.boards[NEAR_STATIONS + k as usize];
            let id = app.near.stops[k as usize].0;
            board(app, b, b.name.as_str(), Some(app.is_saved(true, id)), now, spec, None)
        }
        View::Alerts => alerts(app, spec),
        View::Alert(i) => alert(app, i as usize, spec),
    }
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
    action: Action,
    shape: u32,
    texts: [u32; 3],
    accent: bool,
}

const NONE: Drawn = Drawn { obj: ROOT, title: ROOT, line: ROOT, right: ROOT, action: Action::None, shape: 0, texts: [0; 3], accent: false };

fn shape_of(r: &Row) -> u32 {
    let g = match r.glyph {
        Glyph::None => [0, 0],
        Glyph::Train(c) => [1, c as u16],
        Glyph::Bus => [2, 0],
        Glyph::Near => [3, 0],
        Glyph::Alert(t) => [4, t as u16],
        Glyph::Dot(c) => [5, c as u16],
    };
    let k = [r.kind as u8, r.right.is_empty() as u8, (g[0]) as u8, (g[1] >> 8) as u8, g[1] as u8];
    hash(&[&k])
}

fn texts_of(r: &Row) -> [u32; 3] {
    [hash(&[r.title.as_str().as_bytes()]), hash(&[r.line.as_str().as_bytes()]), hash(&[r.right.as_str().as_bytes()])]
}

pub struct Screen {
    root: Obj,
    title: u32,
    n: u8,
    drawn: [Drawn; ROWS_MAX],
    accent: i32,
}

impl Screen {
    pub const fn new() -> Screen {
        Screen { root: ROOT, title: 0, n: 0, drawn: [NONE; ROWS_MAX], accent: stock::ACCENT }
    }

    /// The action of a tap event, if it hit a row of this screen.
    pub fn action(&self, e: &Event) -> Action {
        if e.kind != cmf_wp2_app::LV || e.y != 7 {
            return Action::None;
        }
        self.drawn[..self.n as usize].iter().find(|d| d.obj != ROOT && d.obj.0 == e.x as u16).map_or(Action::None, |d| d.action)
    }

    /// Forget what's drawn: the next `show` builds anew (another view).
    pub fn clear(&mut self, b: &mut Batch, lv: &Lv) -> Result<(), LvError> {
        if self.root != ROOT {
            b.del(self.root)?;
            b.submit(lv)?;
        }
        self.root = ROOT;
        self.n = 0;
        Ok(())
    }

    /// Draws `spec`: in place when only text changed, else anew. `accent`: the user's accent color.
    pub fn show(&mut self, b: &mut Batch, lv: &Lv, spec: &Spec, accent: i32) -> Result<(), LvError> {
        let title = hash(&[spec.title.as_str().as_bytes(), &[spec.home as u8]]);
        let same = self.root != ROOT
            && accent == self.accent
            && title == self.title
            && self.n == spec.n
            && spec.rows().iter().zip(&self.drawn).all(|(r, d)| shape_of(r) == d.shape);
        if same {
            for (r, d) in spec.rows().iter().zip(self.drawn.iter_mut()) {
                let t = texts_of(r);
                if t == d.texts && r.accent == d.accent && r.action == d.action {
                    continue;
                }
                if t[0] != d.texts[0] && d.title != ROOT {
                    b.text(d.title, r.title.as_str())?;
                }
                if t[1] != d.texts[1] && d.line != ROOT {
                    b.text(d.line, r.line.as_str())?;
                }
                if r.accent != d.accent && d.line != ROOT {
                    b.style(d.line, Prop::TextColor, 0, if r.accent { accent } else { SECONDARY })?;
                }
                if t[2] != d.texts[2] && d.right != ROOT {
                    b.text(d.right, r.right.as_str())?;
                }
                (d.texts, d.accent, d.action) = (t, r.accent, r.action);
                b.submit(lv)?;
            }
            return Ok(());
        }
        self.clear(b, lv)?;
        self.accent = accent;
        self.title = title;
        self.root = start(b, lv, spec, accent)?;
        for (i, r) in spec.rows().iter().enumerate() {
            let mut d = match r.kind {
                Kind::Row => row(b, lv, self.root, r, accent)?,
                Kind::Button => button(b, lv, self.root, r)?,
                Kind::Note => note(b, lv, self.root, r, accent)?,
            };
            (d.action, d.shape, d.texts, d.accent) = (r.action, shape_of(r), texts_of(r), r.accent);
            self.drawn[i] = d;
            self.n = i as u8 + 1;
        }
        Ok(())
    }
}

pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24 as u8, StockFont::F24M)
}

fn start(b: &mut Batch, lv: &Lv, spec: &Spec, accent: i32) -> Result<Obj, LvError> {
    stock::theme(b)?;
    b.style(ROOT, Prop::BgColor, 0, stock::BLACK)?;
    let (root, _bar) = stock::page(b)?;
    b.style(root, Prop::PadLeft, 0, 24)?;
    b.style(root, Prop::PadRight, 0, 24)?;
    b.style(root, Prop::PadRow, 0, 10)?;
    b.style(root, Prop::PadBottom, 0, (466 - ROW_H) / 2)?;
    b.flex(root, Flow::Column, FlexAlign::Start, FlexAlign::Start, FlexAlign::Start)?;
    let t = b.create(Class::Label, root)?;
    b.size(t, ROW_W, 42)?;
    b.text(t, spec.title.as_str())?;
    b.style(t, Prop::TextAlign, 0, 2)?;
    b.style(t, Prop::TextColor, 0, if spec.home { accent } else { stock::WHITE })?;
    b.long_mode(t, LongMode::Dot)?;
    b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;
    b.submit(lv)?;
    Ok(root)
}

fn label(b: &mut Batch, p: Obj, text: &str, x: i16, y: i16, w: i32, small: bool, color: i32) -> Result<Obj, LvError> {
    let o = b.create(Class::Label, p)?;
    b.size(o, w, if small { 32 } else { 40 })?;
    b.align(o, Align::TopLeft, x, y)?;
    b.text(o, text)?;
    if small {
        b.style(o, Prop::TextFont, 0, F24)?;
    }
    b.style(o, Prop::TextColor, 0, color)?;
    b.long_mode(o, LongMode::Dot)?;
    b.flags(o, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(o)
}

fn pill(b: &mut Batch, p: Obj, h: i32) -> Result<Obj, LvError> {
    let o = b.create(Class::Obj, p)?;
    b.size(o, ROW_W, h)?;
    for prop in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth] {
        b.style(o, prop, 0, 0)?;
    }
    b.style(o, Prop::BgColor, 0, stock::ROW_BG)?;
    b.style(o, Prop::BgColor, stock::PRESSED, stock::ROW_PRESSED)?;
    b.style(o, Prop::BgOpa, 0, 255)?;
    b.style(o, Prop::Radius, 0, h / 2)?;
    b.flags(o, &[Flag::Clickable], &[Flag::Scrollable])?;
    b.events(o, &[Ev::Clicked])?;
    Ok(o)
}

fn row(b: &mut Batch, lv: &Lv, p: Obj, r: &Row, accent: i32) -> Result<Drawn, LvError> {
    let o = pill(b, p, ROW_H)?;
    b.submit(lv)?;
    glyph(b, o, r.glyph, accent)?;
    b.submit(lv)?;
    let w = if r.right.is_empty() { ROW_W - TEXT_X as i32 - 40 } else { ROW_W - TEXT_X as i32 - 130 };
    let title = label(b, o, r.title.as_str(), TEXT_X, 20, w, false, stock::WHITE)?;
    let line = label(b, o, r.line.as_str(), TEXT_X, 62, ROW_W - TEXT_X as i32 - 40, true, if r.accent { accent } else { SECONDARY })?;
    let mut right = ROOT;
    if !r.right.is_empty() {
        right = b.create(Class::Label, o)?;
        b.size(right, 110, 40)?;
        b.text(right, r.right.as_str())?;
        b.style(right, Prop::TextAlign, 0, 3)?; // right
        b.align(right, Align::TopRight, -30, 20)?;
        b.flags(right, &[], &[Flag::Clickable, Flag::Scrollable])?;
    }
    b.submit(lv)?;
    Ok(Drawn { obj: o, title, line, right, ..NONE })
}

fn button(b: &mut Batch, lv: &Lv, p: Obj, r: &Row) -> Result<Drawn, LvError> {
    let o = pill(b, p, BUTTON_H)?;
    let t = b.create(Class::Label, o)?;
    b.size(t, ROW_W, 40)?;
    b.text(t, r.title.as_str())?;
    b.style(t, Prop::TextAlign, 0, 2)?;
    b.align(t, Align::LeftMid, 0, 0)?;
    b.flags(t, &[], &[Flag::Clickable, Flag::Scrollable])?;
    b.submit(lv)?;
    Ok(Drawn { obj: o, title: t, ..NONE })
}

/// Wrapped grey text at x 40, 338 wide; its block's height from its length (font24M: ~26 characters a line).
fn note(b: &mut Batch, lv: &Lv, p: Obj, r: &Row, accent: i32) -> Result<Drawn, LvError> {
    let lines = r.line.len().div_ceil(24).max(1) as i32;
    let o = b.create(Class::Obj, p)?;
    b.size(o, ROW_W, lines * 32 + 16)?;
    for prop in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa] {
        b.style(o, prop, 0, 0)?;
    }
    b.flags(o, &[], &[Flag::Clickable, Flag::Scrollable])?;
    let l = b.create(Class::Label, o)?;
    b.size(l, 338, lines * 32 + 8)?;
    b.align(l, Align::TopLeft, 40, 4)?;
    b.text(l, r.line.as_str())?;
    b.style(l, Prop::TextFont, 0, F24)?;
    b.style(l, Prop::TextColor, 0, if r.accent { accent } else { SECONDARY })?;
    b.long_mode(l, LongMode::Wrap)?;
    b.flags(l, &[], &[Flag::Clickable, Flag::Scrollable])?;
    b.submit(lv)?;
    Ok(Drawn { line: l, ..NONE })
}

fn shape(b: &mut Batch, p: Obj, x: i16, y: i16, w: i32, h: i32, color: i32, radius: i32) -> Result<Obj, LvError> {
    let o = b.create(Class::Obj, p)?;
    b.size(o, w, h)?;
    b.align(o, Align::TopLeft, GLYPH_X + x, (ROW_H as i16 - 44) / 2 + y)?;
    for prop in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth] {
        b.style(o, prop, 0, 0)?;
    }
    b.style(o, Prop::BgColor, 0, color)?;
    b.style(o, Prop::BgOpa, 0, 255)?;
    b.style(o, Prop::Radius, 0, radius)?;
    b.flags(o, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(o)
}

/// 44 px pictograms of rounded shapes, in the stock Settings style.
fn glyph(b: &mut Batch, p: Obj, g: Glyph, accent: i32) -> Result<(), LvError> {
    let (w, bg, grey) = (stock::WHITE, stock::ROW_BG, SECONDARY);
    match g {
        Glyph::None => {}
        Glyph::Train(c) => {
            shape(b, p, 7, 0, 30, 37, c, 9)?;
            shape(b, p, 12, 6, 20, 12, bg, 3)?;
            shape(b, p, 12, 25, 6, 6, w, 3)?;
            shape(b, p, 26, 25, 6, 6, w, 3)?;
            shape(b, p, 4, 40, 36, 4, grey, 2)?;
        }
        Glyph::Bus => {
            shape(b, p, 4, 1, 36, 35, w, 7)?;
            shape(b, p, 8, 7, 28, 12, bg, 3)?;
            shape(b, p, 8, 35, 9, 9, grey, 5)?;
            shape(b, p, 27, 35, 9, 9, grey, 5)?;
        }
        Glyph::Near => {
            shape(b, p, 0, 0, 44, 44, w, 22)?;
            shape(b, p, 7, 7, 30, 30, bg, 15)?;
            shape(b, p, 15, 15, 14, 14, w, 7)?;
        }
        Glyph::Alert(trouble) => {
            shape(b, p, 0, 0, 44, 44, if trouble { accent } else { w }, 22)?;
            shape(b, p, 19, 8, 6, 18, bg, 3)?;
            shape(b, p, 19, 30, 6, 6, bg, 3)?;
        }
        Glyph::Dot(c) => {
            shape(b, p, 8, 8, 28, 28, c, 14)?;
        }
    }
    Ok(())
}
