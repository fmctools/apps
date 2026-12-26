//! The screens, from cmf-look's components: a grid of tiles (favorites first), a dial for a device with a value set
//! by feel, and an empty state while nothing is set up. What a tile says is decided here, without LVGL, and tested.

use crate::home::{Device, Kind, Unread, Want, PICKS};
use crate::link::{Link, Trouble};
use crate::state::{tenths_text, Word};
use cmf_look::{self as look, Batch, Dial, Glyph, Lit, LvError, Obj, Shape, Tile};

/// Where batches go: the loader on the watch, its checker in the tests.
pub trait Sink {
    fn send(&mut self, b: &mut Batch) -> Result<(), LvError>;
}

impl Sink for look::Lv {
    fn send(&mut self, b: &mut Batch) -> Result<(), LvError> {
        b.submit(self)
    }
}

/// A tile's look, whether it waits for Home Assistant, and its second line.
pub fn tile_state(d: &Device) -> (Lit, bool, Word<24>) {
    let mut w = Word::EMPTY;
    let lit = d.reading.map_or(Lit::Off, |r| r.describe(d.pick.kind).0);
    let lit = if lit == Lit::Inactive { Lit::Off } else { lit };
    let mut digits = [0u8; 12];
    if d.entity.is_none() {
        w.push("Not set");
        return (Lit::Off, false, w);
    }
    if let Some(want) = d.want {
        let kind = d.pick.kind;
        match (kind, want) {
            (Kind::Cover, Want::On) => w.push("Opening"),
            (Kind::Cover, Want::Off) => w.push("Closing"),
            (Kind::Cover, Want::Level(p)) => {
                w.push("Moving to ");
                w.push(tenths_text(i32::from(p) * 10, &mut digits));
                w.push("%");
            }
            (_, Want::On) => w.push("Turning on"),
            (_, Want::Off | Want::Level(0)) => w.push("Turning off"),
            (_, Want::Level(p)) => {
                w.push("Setting ");
                w.push(tenths_text(i32::from(p) * 10, &mut digits));
                w.push("%");
            }
            (_, Want::Target(t)) => {
                w.push("Setting ");
                w.push(tenths_text(t, &mut digits));
            }
            (_, Want::Ran(_)) => w.push("Running"),
        }
        return (lit, true, w);
    }
    match d.unread {
        Some(Unread::NotFound) => {
            w.push("Not found");
            return (Lit::Inactive, false, w);
        }
        Some(Unread::TooBig) => {
            w.push("Too big to read");
            return (Lit::Inactive, false, w);
        }
        None => {}
    }
    let Some(r) = d.reading else {
        w.push("Checking");
        return (Lit::Off, false, w);
    };
    if d.missed.is_some() {
        w.push("Didn't change");
        return (lit, false, w);
    }
    let (lit, text) = r.describe(d.pick.kind);
    (lit, false, text)
}

/// The grid's title: the app's name, or what is wrong.
pub fn title(trouble: Trouble, silent: bool) -> &'static str {
    match trouble {
        _ if silent => "Phone not answering",
        Trouble::None => "HA Link",
        Trouble::NotSetUp => "Set up on your phone",
        Trouble::Ask => "Allow on your phone",
        Trouble::Denied => "Turned off on phone",
        Trouble::Token => "Token refused",
        Trouble::Unreachable => "Can't reach home",
    }
}

/// A dial's value: a percentage, or a temperature in tenths between the device's limits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Value {
    pub kind: Kind,
    pub now: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
}

impl Value {
    /// What the dial of `d` starts at; `None` for a device without one or not read yet.
    pub fn of(d: &Device) -> Option<Value> {
        let kind = d.pick.kind;
        let r = d.reading?;
        if kind == Kind::Climate {
            let (min, max) = (r.min.unwrap_or(70), r.max.unwrap_or(300));
            let (min, max) = if min < max { (min, max) } else { (70, 300) };
            let now = r.target.or(r.current).unwrap_or((min + max) / 2).clamp(min, max);
            return Some(Value { kind, now, min, max, step: r.step.unwrap_or(5).clamp(1, 50) });
        }
        let level = r.level(kind)?;
        Some(Value { kind, now: i32::from(level), min: 0, max: 100, step: 5 })
    }

    /// One crown detent.
    pub fn turn(&mut self, delta: i16) {
        self.now = (self.now + i32::from(delta.signum()) * self.step).clamp(self.min, self.max);
    }

    pub fn percent(&self) -> i32 {
        (self.now - self.min) * 100 / (self.max - self.min).max(1)
    }

    pub fn want(&self) -> Want {
        match self.kind {
            Kind::Climate => Want::Target(self.now),
            _ => Want::Level(self.now as u8),
        }
    }

    /// The dial's number: "40%", "Off", "21.5".
    pub fn text(&self) -> Word<24> {
        let mut w = Word::EMPTY;
        let mut digits = [0u8; 12];
        match self.kind {
            Kind::Climate => w.push(tenths_text(self.now, &mut digits)),
            Kind::Cover if self.now == 0 => w.push("Closed"),
            _ if self.now == 0 => w.push("Off"),
            _ => {
                w.push(tenths_text(self.now * 10, &mut digits));
                w.push("%");
            }
        }
        w
    }
}

/// The dial's caption: the name, and for a thermostat the room's temperature.
pub fn dial_caption(d: &Device) -> Word<40> {
    let mut w = Word::EMPTY;
    w.push(d.pick.name.as_str());
    if let Some(c) = d.reading.and_then(|r| r.current).filter(|_| d.pick.kind == Kind::Climate) {
        let mut digits = [0u8; 12];
        w.push(", now ");
        w.push(tenths_text(c, &mut digits));
    }
    w
}

/// An open dial, for devices[device].
pub struct Open {
    pub dial: Dial,
    pub device: usize,
    pub value: Value,
    /// When the crown last turned it; its value goes to Home Assistant once the crown rests.
    pub turned: Option<u32>,
}

pub struct Screen {
    /// The grid (with its scroll bar and title), or the empty state's layer.
    root: Obj,
    bar: Option<Obj>,
    title: Option<Obj>,
    pub tiles: [Option<Tile>; PICKS],
    pub dial: Option<Open>,
    accent: i32,
}

impl Screen {
    pub const fn new() -> Screen {
        Screen { root: look::ROOT, bar: None, title: None, tiles: [None; PICKS], dial: None, accent: look::ACCENT }
    }

    /// The whole screen again, for `link`'s devices: favorites first, only them on the page beside the watch face.
    pub fn build(&mut self, b: &mut Batch, sink: &mut dyn Sink, link: &Link, on_page: bool, accent: i32) -> Result<(), LvError> {
        self.accent = accent;
        if let Some(o) = self.dial.take() {
            b.del(o.dial.layer)?;
        }
        let old = self.root;
        if old != look::ROOT {
            b.del(old)?;
        }
        self.tiles = [None; PICKS];
        (self.bar, self.title) = (None, None);
        look::theme(b)?;
        let devices = &link.devices[..link.count];
        let mut picks = [crate::home::Pick::NONE; PICKS];
        for (p, d) in picks.iter_mut().zip(devices) {
            *p = d.pick;
        }
        let mut order = [0usize; PICKS];
        let n = crate::home::order(&picks[..link.count], on_page, &mut order);
        if n == 0 {
            let layer = look::layer(b)?;
            let text = if on_page && link.count > 0 { "Mark favorites in FMC Companion" } else { "Pick devices in FMC Companion" };
            look::empty(b, layer, Glyph::Plus, text)?;
            self.root = layer;
            return sink.send(b);
        }
        let (grid, bar, t) = look::tile_grid(b, title(link.trouble, link.silent()), accent)?;
        (self.root, self.bar, self.title) = (grid, Some(bar), Some(t));
        let favorites = order[..n].iter().filter(|&&i| devices[i].pick.starred).count();
        let headings = !on_page && favorites > 0 && favorites < n;
        sink.send(b)?;
        for (k, &i) in order[..n].iter().enumerate() {
            if headings && (k == 0 || k == favorites) {
                look::tile_heading(b, grid, if k == 0 { "Favorites" } else { "Everything else" })?;
            }
            let d = &devices[i];
            let (lit, waits, text) = tile_state(d);
            let shape = Shape::from(d.pick.shape).unwrap_or(Shape::Bulb);
            let t = look::tile(b, grid, shape, d.pick.name.as_str(), text.as_str())?;
            look::set_tile(b, &t, lit, waits, accent)?;
            self.tiles[i] = Some(t);
            sink.send(b)?;
        }
        Ok(())
    }

    /// The tiles whose devices changed (a bit each), the title, and an open dial.
    pub fn update(&mut self, b: &mut Batch, link: &Link, dirty: u16) -> Result<(), LvError> {
        if let Some(t) = self.title {
            b.text(t, title(link.trouble, link.silent()))?;
        }
        for (i, d) in link.devices[..link.count].iter().enumerate() {
            let Some(t) = self.tiles[i].filter(|_| dirty & (1 << i) != 0) else { continue };
            let (lit, waits, text) = tile_state(d);
            b.text(t.value, text.as_str())?;
            look::set_tile(b, &t, lit, waits, self.accent)?;
        }
        if let Some(o) = self.dial.as_mut().filter(|o| dirty & (1 << o.device) != 0 && o.turned.is_none()) {
            let d = &link.devices[o.device];
            if let Some(settled) = Value::of(d).filter(|_| !d.waits()) {
                o.value = settled;
            }
            let w = o.value.text();
            look::set_dial(b, &o.dial, w.as_str(), o.value.percent(), d.waits(), self.accent)?;
            b.text(o.dial.caption, dial_caption(d).as_str())?;
        }
        Ok(())
    }

    /// Whether `o` is a tile's chip, and which device's tile it belongs to.
    pub fn hit(&self, o: Obj) -> Option<(bool, usize)> {
        self.tiles.iter().enumerate().find_map(|(i, t)| {
            let t = t.as_ref()?;
            (o == t.card || o == t.chip).then_some((o == t.chip, i))
        })
    }

    /// Opens the dial of devices[i] over the grid.
    pub fn open(&mut self, b: &mut Batch, link: &Link, i: usize) -> Result<bool, LvError> {
        let d = &link.devices[i];
        let Some(value) = Value::of(d) else { return Ok(false) };
        if let Some(bar) = self.bar {
            look::show(b, (self.root, bar), false)?;
        }
        let w = value.text();
        let dial = look::dial(b, dial_caption(d).as_str(), w.as_str(), value.percent(), self.accent)?;
        look::set_dial(b, &dial, w.as_str(), value.percent(), d.waits(), self.accent)?;
        self.dial = Some(Open { dial, device: i, value, turned: None });
        Ok(true)
    }

    /// A crown detent on the open dial, at `now`: the number moves at once, grey until Home Assistant has it.
    pub fn turn(&mut self, b: &mut Batch, delta: i16, now: u32) -> Result<(), LvError> {
        let Some(o) = self.dial.as_mut() else { return Ok(()) };
        o.value.turn(delta);
        o.turned = Some(now);
        let w = o.value.text();
        look::set_dial(b, &o.dial, w.as_str(), o.value.percent(), true, self.accent)
    }

    /// Closes the dial and gives the crown back to the grid.
    pub fn close(&mut self, b: &mut Batch) -> Result<(), LvError> {
        if let Some(o) = self.dial.take() {
            b.del(o.dial.layer)?;
        }
        match self.bar {
            Some(bar) => look::show(b, (self.root, bar), true),
            None => Ok(()),
        }
    }

    /// The grid, to give the crown back to.
    pub fn grid(&self) -> Option<Obj> {
        self.bar.map(|_| self.root)
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
