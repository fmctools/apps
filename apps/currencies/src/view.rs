//! The screens, from cmf-look's components: the list of sums, and the digits of the amount.

use crate::link::Status;
use crate::model::{AMOUNT_MAX, Line, MAX, Model, day_text};
use cmf_look::{self as look, Batch, Button, Digits, Fill, Glyph, LvError, Obj, dots};
use cmf_wp2_app::lv::Flag;
use core::fmt::Write;

/// Rows that go out in one batch.
const PER_BATCH: usize = 3;

pub struct View {
    pub list: Obj,
    /// (card, name, value)
    rows: [Option<(Obj, Obj, Obj)>; MAX],
}

/// The second line of the first card: how old the rates are, or what's in the way of them.
pub fn note(m: &Model, status: Status) -> Line {
    let mut l = Line::new();
    let _ = match status {
        Status::Allow | Status::Denied => l.write_str(status.text()),
        _ if m.day > 0 && (m.known() || status == Status::Ready) => write!(l, "Rates of {}", day_text(m.day).as_str()),
        _ if !m.asks() => l.write_str("Tap to change"),
        _ => l.write_str(status.text()),
    };
    l
}

impl View {
    pub fn new(
        b: &mut Batch,
        m: &Model,
        status: Status,
        accent: i32,
        submit: &mut dyn FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<View, LvError> {
        let (list, _) = look::titled_list(b, "Currencies", accent)?;
        let mut rows = [None; MAX];
        for (i, row) in rows[..m.count].iter_mut().enumerate() {
            *row = Some(look::value_row(b, list, "", "")?);
            if i % PER_BATCH == PER_BATCH - 1 {
                submit(b)?;
            }
        }
        let v = View { list, rows };
        submit(b)?;
        v.update(b, m, status)?;
        Ok(v)
    }

    pub fn update(&self, b: &mut Batch, m: &Model, status: Status) -> Result<(), LvError> {
        for (r, &(_, name, value)) in self.rows.iter().flatten().enumerate() {
            let i = m.at(r);
            b.text(name, m.money(i).as_str())?;
            b.text(value, if r == 0 { note(m, status) } else { full(m.list[i].name()) }.as_str())?;
        }
        Ok(())
    }

    /// Which card `o` is.
    pub fn row(&self, o: Obj) -> Option<usize> {
        self.rows.iter().position(|r| r.is_some_and(|r| r.0 == o))
    }

    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }
}

fn full(name: &str) -> Line {
    let mut l = Line::new();
    let _ = l.write_str(name);
    l
}

const PLACES: usize = 6;
const W: [i32; 3] = [look::pick_w(PLACES as i32, dots::PITCH), look::neighbor_w(dots::SMALL), look::neighbor_w(dots::SMALL)];

/// The picker's pixels.
pub struct Pixels {
    mid: dots::Pixels<{ look::pick_px(PLACES as i32, dots::PITCH) }>,
    above: dots::Pixels<{ look::neighbor_px(dots::SMALL) }>,
    below: dots::Pixels<{ look::neighbor_px(dots::SMALL) }>,
}

impl Pixels {
    pub const fn new() -> Pixels {
        Pixels { mid: dots::Pixels::new(), above: dots::Pixels::new(), below: dots::Pixels::new() }
    }
}

/// The amount, digit by digit: a tap picks a digit, the crown turns it.
pub struct Picker {
    layer: Obj,
    pub done: Button,
    digits: Digits,
    text: [u8; PLACES],
    at: usize,
    accent: i32,
}

impl Picker {
    pub fn new(b: &mut Batch, amount: u32, code: &str, accent: i32, px: &'static mut Pixels) -> Result<Picker, LvError> {
        let layer = look::layer(b)?;
        // takes the taps, so nothing under it gets them
        b.flags(layer, &[Flag::Clickable], &[])?;
        look::caption(b, layer, code)?;
        let digits = Digits::new(b, layer, [&mut px.mid.0, &mut px.above.0, &mut px.below.0], W)?;
        let done = look::pill(b, layer, Fill::Accent(accent), Glyph::Confirm)?;
        let mut text = [b'0'; PLACES];
        let mut n = amount.min(AMOUNT_MAX);
        for d in text.iter_mut().rev() {
            *d = b'0' + (n % 10) as u8;
            n /= 10;
        }
        let at = text.iter().position(|&d| d != b'0').unwrap_or(PLACES - 1);
        let mut p = Picker { layer, done, digits, text, at, accent };
        p.show(b)?;
        b.knob(layer)?;
        Ok(p)
    }

    fn show(&mut self, b: &mut Batch) -> Result<(), LvError> {
        let text = core::str::from_utf8(&self.text).unwrap_or("");
        self.digits.show(b, text, self.at, dots::PITCH, dots::SMALL, self.accent)
    }

    /// One detent.
    pub fn turn(&mut self, b: &mut Batch, delta: i16) -> Result<(), LvError> {
        let d = &mut self.text[self.at];
        *d = b'0' + (*d - b'0' + if delta > 0 { 1 } else { 9 }) % 10;
        self.show(b)
    }

    /// A finger down at (`x`, `y`).
    pub fn touch(&mut self, b: &mut Batch, x: i32, y: i32) -> Result<(), LvError> {
        let text = core::str::from_utf8(&self.text).unwrap_or("");
        match look::Digits::column(text, dots::PITCH, x) {
            Some(i) if i != self.at && y < look::PILL_TOP => {
                self.at = i;
                self.show(b)
            }
            _ => Ok(()),
        }
    }

    pub fn amount(&self) -> u32 {
        self.text.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0'))
    }

    /// Takes the picker away and gives the crown back to the list.
    pub fn close(self, b: &mut Batch, list: Obj) -> Result<(), LvError> {
        b.del(self.layer)?;
        b.knob(list)
    }
}

/// The widget card: the amount, and it in the next two currencies.
pub fn widget(m: &Model) -> Option<(Line<23>, Line<39>)> {
    if !m.known() {
        return None;
    }
    let (mut title, mut value) = (Line::new(), Line::new());
    let _ = title.write_str(m.money(m.from).as_str());
    for r in 1..m.count.min(3) {
        let _ = write!(value, "{}{}", if r == 1 { "" } else { "\n" }, m.money(m.at(r)).as_str());
    }
    Some((title, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    fn model() -> Model {
        let mut m = Model::EMPTY;
        let list: String = (0..MAX).map(|i| format!("AAA{}|{}\n", (b'A' + i as u8) as char, "W".repeat(24))).collect();
        m.set_list(list.as_bytes());
        m.amount = AMOUNT_MAX;
        m
    }

    /// Every batch the app sends, with as many currencies, names and sums as long as they get, against the loader's
    /// checker.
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
        let mut m = model();
        look::theme(&mut b).unwrap();
        let v = View::new(&mut b, &m, Status::Offline, look::ACCENT, &mut submit).unwrap();
        submit(&mut b).unwrap();
        for (i, c) in m.list.iter_mut().enumerate() {
            c.rate = if i == 0 { 1 } else { u64::MAX };
        }
        v.update(&mut b, &m, Status::Ready).unwrap();
        submit(&mut b).unwrap();
        let mut p = Picker::new(&mut b, 100, "USD", look::ACCENT, Box::leak(Box::new(Pixels::new()))).unwrap();
        submit(&mut b).unwrap();
        // from the hundreds: up, down past zero, then the last digit
        p.turn(&mut b, 1).unwrap();
        assert_eq!(p.amount(), 200);
        p.turn(&mut b, -1).unwrap();
        p.turn(&mut b, -1).unwrap();
        p.turn(&mut b, -1).unwrap();
        assert_eq!(p.amount(), 900);
        submit(&mut b).unwrap();
        p.touch(&mut b, 340, 200).unwrap();
        p.turn(&mut b, 1).unwrap();
        assert_eq!(p.amount(), 901);
        p.touch(&mut b, 120, 400).unwrap(); // on the pill
        assert_eq!(p.at, 5);
        submit(&mut b).unwrap();
        p.close(&mut b, v.list).unwrap();
        v.close(&mut b).unwrap();
        submit(&mut b).unwrap();
    }

    #[test]
    fn the_card_and_the_note() {
        let mut m = Model::EMPTY;
        m.load(b"");
        assert!(widget(&m).is_none());
        assert_eq!(note(&m, Status::Loading).as_str(), "Getting the rates...");
        m.read(br#"[{"date":"2026-12-29","quote":"EUR","rate":0.93679},{"date":"2026-12-29","quote":"GBP","rate":0.78227},{"date":"2026-12-28","quote":"JPY","rate":156.2}]"#);
        let (title, value) = widget(&m).unwrap();
        assert_eq!((title.as_str(), value.as_str()), ("100 USD", "93.68 EUR\n78.23 GBP"));
        assert_eq!(note(&m, Status::Offline).as_str(), "Rates of 29 Dec");
        assert_eq!(note(&m, Status::Allow).as_str(), "Allow in FMC Companion");
    }
}
