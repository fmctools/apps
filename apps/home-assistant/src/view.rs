//! The screens, from cmf-look's components: the list of devices, a brightness or a temperature, and a word when there is nothing
//! to control.

use crate::home::{DEVICES, Device, Kind, Want};
use crate::link::{Status, number};
use companion_rpc::Text;
use cmf_look::{self as look, Batch, Button, Fill, Glyph, Live, LvError, Obj, Switch, dots};
use cmf_wp2_app::lv::{Ev, Flag};

/// Rows that go out in one batch.
const PER_BATCH: usize = 3;
const DIGITS_W: i32 = look::pick_w(4, dots::PITCH);
/// The number in dots, for one [`Dial`] at a time.
pub type Digits = dots::Pixels<{ look::pick_px(4, dots::PITCH) }>;

#[derive(Clone, Copy)]
enum Part {
    Switch { name: Obj, switch: Switch },
    /// The second line: a reading, what a climate device does, or what a tap does.
    Line(Obj),
}

#[derive(Clone, Copy)]
struct Row {
    card: Option<Obj>,
    part: Part,
    shown: Look,
}

/// What of a device is on the screen.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    available: bool,
    on: bool,
    /// A hash of the second line: ten texts are too much for the stack.
    line: u32,
}

impl Look {
    fn of(d: &Device) -> Look {
        // FNV-1a
        let line = line(d, true).as_str().bytes().fold(0x811c_9dc5u32, |h, c| (h ^ u32::from(c)).wrapping_mul(0x0100_0193));
        Look { available: d.available, on: d.shown_on(), line }
    }
}

/// The second line of a card that has no switch.
fn line(d: &Device, known: bool) -> Text {
    let text = match (d.kind, d.want) {
        _ if !known => "...",
        _ if !d.available => "Unavailable",
        (Kind::Run, Some(Want::Run)) => "Running...",
        (Kind::Run, _) => "Tap to run",
        (Kind::Climate { .. }, Some(Want::On)) => "Turning on...",
        (Kind::Climate { .. }, Some(Want::Off)) => "Turning off...",
        (Kind::Climate { .. }, _) if !d.on => "Off",
        (Kind::Climate { .. }, want) => return climate(d, if let Some(Want::Temp(t)) = want { t } else { d.temp }),
        _ => return d.reading,
    };
    Text::new(text.as_bytes())
}

/// "Heat, 21.5". Just turned on, it still says "Off" until the next states: that's "On".
fn climate(d: &Device, temp: u16) -> Text {
    let mode = if d.reading.as_str() == "Off" { "On" } else { d.reading.as_str() };
    let (mut buf, mut n) = ([0; 64], 0);
    let mut digits = [0; 6];
    let temp = if temp == 0 { ["", ""] } else { [", ", number(temp, &mut digits)] };
    // room for the temperature after the longest mode
    for part in [companion_rpc::utf8_cut(mode.as_bytes(), 50), temp[0], temp[1]] {
        buf[n..n + part.len()].copy_from_slice(part.as_bytes());
        n += part.len();
    }
    Text::new(&buf[..n])
}

/// The list. `known`: the states have come at least once since it was built.
pub struct View {
    list: Obj,
    rows: [Option<Row>; DEVICES],
    known: bool,
}

impl View {
    pub fn new(
        b: &mut Batch,
        devices: &[Device],
        accent: i32,
        submit: &mut dyn FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<View, LvError> {
        let (list, _) = look::titled_list(b, "Home Assistant", accent)?;
        let mut rows = [None; DEVICES];
        for (i, (d, row)) in devices.iter().zip(&mut rows).enumerate() {
            let (name, shown) = (d.name.as_str(), Look::of(d));
            let line = line(d, false);
            let line = line.as_str();
            let (card, part) = match d.kind {
                Kind::Sensor => (None, Part::Line(look::fact(b, list, name, line)?)),
                Kind::Run | Kind::Climate { .. } => {
                    let (card, _, value) = look::value_row(b, list, name, line)?;
                    if d.kind != Kind::Run {
                        b.events(card, &[Ev::Pressed, Ev::Clicked, Ev::LongPressed])?;
                    }
                    (Some(card), Part::Line(value))
                }
                _ => {
                    let (card, name, switch) = look::switch_row(b, list, name, shown.on)?;
                    look::ink(b, name, ink(&shown))?;
                    if d.kind == Kind::Dimmer {
                        b.events(card, &[Ev::Pressed, Ev::Clicked, Ev::LongPressed])?;
                    }
                    (Some(card), Part::Switch { name, switch })
                }
            };
            *row = Some(Row { card, part, shown });
            if i % PER_BATCH == PER_BATCH - 1 {
                submit(b)?;
            }
        }
        submit(b)?;
        Ok(View { list, rows, known: false })
    }

    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }

    /// Gives the crown back to the list after another screen had it.
    pub fn front(&self, b: &mut Batch) -> Result<(), LvError> {
        b.knob(self.list)
    }

    /// The device whose card `o` is.
    pub fn device(&self, o: Obj) -> Option<usize> {
        self.rows.iter().position(|r| r.is_some_and(|r| r.card == Some(o)))
    }

    /// Draws what changed since the last time.
    pub fn update(&mut self, b: &mut Batch, devices: &[Device], known: bool) -> Result<(), LvError> {
        let first = known && !self.known;
        self.known |= known;
        for (d, row) in devices.iter().zip(self.rows.iter_mut().flatten()) {
            let (old, new) = (row.shown, Look::of(d));
            if old == new && !first {
                continue;
            }
            match row.part {
                Part::Line(o) => b.text(o, line(d, self.known).as_str())?,
                Part::Switch { name, switch } => {
                    if old.available != new.available {
                        look::ink(b, name, ink(&new))?;
                    }
                    if old.on != new.on {
                        look::set_switch(b, switch, new.on)?;
                    }
                }
            }
            row.shown = new;
        }
        Ok(())
    }
}

/// A device without a state has its name in grey.
fn ink(l: &Look) -> i32 {
    if l.available { look::WHITE } else { look::GREY }
}

/// Covers the list with `status`. Returns the layer.
pub fn message(b: &mut Batch, status: Status) -> Result<Obj, LvError> {
    let layer = look::layer(b)?;
    // takes the taps, so nothing under it gets them
    b.flags(layer, &[Flag::Clickable], &[])?;
    if status == Status::Connecting {
        look::big_text(b, layer, status.text(), look::ASK_W)?;
    } else {
        look::empty(b, layer, Glyph::Alert, status.text())?;
    }
    Ok(layer)
}

/// A light's brightness or a climate device's temperature, turned with the crown. All in tenths.
pub struct Dial {
    pub device: usize,
    pub value: u16,
    pub done: Button,
    range: (u16, u16, u16),
    temp: bool,
    live: Live,
}

impl Dial {
    /// Lowest, highest, what a detent of the crown is worth, and where `d` is now. None when there's nothing to turn;
    /// a climate device that is off has nothing either: some turn on when they're given a temperature.
    fn of(d: &Device) -> Option<((u16, u16, u16), u16)> {
        match d.kind {
            _ if !d.available => None,
            Kind::Dimmer => Some(((0, 1000, 50), u16::from(d.level) * 10)),
            Kind::Climate { min, max, step } if d.shown_on() && d.temp > 0 => {
                Some(((u16::from(min) * 10, u16::from(max) * 10, u16::from(step)), d.temp))
            }
            _ => None,
        }
    }

    pub fn has(d: &Device) -> bool {
        Dial::of(d).is_some()
    }

    /// For a device that [`Dial::has`] one.
    pub fn new(b: &mut Batch, device: usize, d: &Device, accent: i32, px: &'static mut Digits) -> Result<Dial, LvError> {
        let (range, value) = Dial::of(d).ok_or(LvError::Code(-22))?;
        let mut live = Live::new(b, d.name.as_str(), &mut px.0, DIGITS_W)?;
        b.flags(live.layer, &[Flag::Clickable], &[])?;
        let done = look::pill(b, live.layer, Fill::Accent(accent), Glyph::Confirm)?;
        live.show(b, number(value, &mut [0; 6]), look::WHITE)?;
        b.knob(live.layer)?;
        Ok(Dial { device, value, done, range, temp: d.kind != Kind::Dimmer, live })
    }

    /// One detent: to the next multiple of the step.
    pub fn turn(&mut self, b: &mut Batch, delta: i16) -> Result<(), LvError> {
        let (min, max, step) = self.range;
        let to = if delta > 0 { (self.value / step + 1) * step } else { self.value.saturating_sub(1) / step * step };
        self.value = to.clamp(min, max);
        self.live.show(b, number(self.value, &mut [0; 6]), look::WHITE)
    }

    /// How long the crown has to be still before the value is sent. An air conditioner beeps at each.
    pub fn rest_ms(&self) -> u32 {
        if self.temp { 1000 } else { 400 }
    }

    /// Zero percent is off.
    pub fn want(&self) -> Want {
        match self.value {
            v if self.temp => Want::Temp(v),
            0 => Want::Off,
            v => Want::Level((v / 10) as u8),
        }
    }

    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.live.layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{read_states, tests::config};
    use wp2_core::lvcmd::{self, Table};

    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut submit = |b: &mut Batch| {
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        look::theme(&mut b).unwrap();
        let name = "W".repeat(24);
        // the rows that take the most, in every batch
        let list = ["d|light.a|", "a16-30-0.5|climate.b|", "t|switch.c|", "s|sensor.d|", "r|scene.e|"].map(|l| format!("{l}{name}")).join("\n");
        let mut d = [Device::NONE; DEVICES];
        let c = config(b"https://ha.example", list.as_bytes(), list.as_bytes());
        assert_eq!(c.devices(&mut d), DEVICES);
        let mut v = View::new(&mut b, &d, look::ACCENT, &mut submit).unwrap();
        let reading = "9".repeat(40);
        let states = format!("50|on\n21.5|heat_cool\n0|on\n0|{reading}\n0|unknown\n").repeat(2);
        assert!(read_states(&mut d, states.trim_end().as_bytes()));
        v.update(&mut b, &d, true).unwrap();
        assert!(b.bytes().len() > 100);
        submit(&mut b).unwrap();
        v.update(&mut b, &d, true).unwrap();
        assert!(b.bytes().is_empty(), "nothing changed");

        let m = message(&mut b, Status::Connecting).unwrap();
        submit(&mut b).unwrap();
        b.del(m).unwrap();
        message(&mut b, Status::Offline).unwrap();
        submit(&mut b).unwrap();

        let px = Box::leak(Box::new(Digits::new()));
        let mut s = Dial::new(&mut b, 0, &d[0], look::ACCENT, px).unwrap();
        submit(&mut b).unwrap();
        s.turn(&mut b, 1).unwrap();
        submit(&mut b).unwrap();
        s.close(&mut b).unwrap();
        v.front(&mut b).unwrap();
        submit(&mut b).unwrap();
        v.close(&mut b).unwrap();
        submit(&mut b).unwrap();
    }

    #[test]
    fn the_crown_stops_at_round_numbers() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        look::theme(&mut b).unwrap();
        let px = Box::leak(Box::new(Digits::new()));
        let light = Device { kind: Kind::Dimmer, available: true, level: 43, ..Device::NONE };
        let mut s = Dial::new(&mut b, 0, &light, look::ACCENT, px).unwrap();
        let mut to = |from: u16, delta| {
            b.clear();
            s.value = from * 10;
            s.turn(&mut b, delta).unwrap();
            (s.value / 10, s.want())
        };
        assert_eq!(to(43, 1).0, 45);
        assert_eq!(to(45, 1).0, 50);
        assert_eq!(to(43, -1).0, 40);
        assert_eq!(to(40, -1).0, 35);
        assert_eq!(to(98, 1), (100, Want::Level(100)));
        assert_eq!(to(100, 1).0, 100);
        assert_eq!(to(3, -1), (0, Want::Off));
        assert_eq!(to(0, -1).0, 0);
    }

    #[test]
    fn a_temperature_stays_in_its_range() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        look::theme(&mut b).unwrap();
        let kind = Kind::Climate { min: 16, max: 30, step: 5 };
        let ac = Device { kind, available: true, on: true, temp: 213, ..Device::NONE };
        let mut s = Dial::new(&mut b, 0, &ac, look::ACCENT, Box::leak(Box::new(Digits::new()))).unwrap();
        for (from, delta, to) in [(213, 1, 215), (213, -1, 210), (215, 1, 220), (300, 1, 300), (160, -1, 160), (50, -1, 160)] {
            b.clear();
            s.value = from;
            s.turn(&mut b, delta).unwrap();
            assert_eq!((s.value, s.want()), (to, Want::Temp(to)), "{from} {delta}");
        }
        // off, away, or with two temperatures: nothing to turn. A lamp that is off can be turned up
        assert!(!Dial::has(&Device { on: false, ..ac }) && !Dial::has(&Device { available: false, ..ac }) && !Dial::has(&Device { temp: 0, ..ac }));
        assert!(Dial::has(&Device { kind: Kind::Dimmer, on: false, ..ac }) && !Dial::has(&Device { kind: Kind::Switch, ..ac }));
    }

    #[test]
    fn what_a_climate_device_says() {
        let kind = Kind::Climate { min: 16, max: 30, step: 5 };
        let ac = Device { kind, available: true, on: true, temp: 215, reading: Text::new(b"Heat"), ..Device::NONE };
        for (d, says) in [
            (ac, "Heat, 21.5"),
            (Device { temp: 0, ..ac }, "Heat"),
            (Device { want: Some(Want::Temp(220)), ..ac }, "Heat, 22"),
            (Device { want: Some(Want::Off), ..ac }, "Turning off..."),
            (Device { on: false, ..ac }, "Off"),
            (Device { reading: Text::new(b"Off"), ..ac }, "On, 21.5"),
            (Device { available: false, ..ac }, "Unavailable"),
        ] {
            assert_eq!(line(&d, true).as_str(), says);
        }
        let long = Device { reading: Text::new(&[b'w'; 64]), ..ac };
        assert_eq!(line(&long, true).as_str().len(), 56);
    }
}
