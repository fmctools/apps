//! The screens: the face (a glowing ring round the time, the mood under it) and the mood picker (cmf-look's list).
//! The face draws its own LVGL objects, as a watch face may (`custom_ui = "face"`); the picker is built from cmf-look.

use crate::body::{self, State};
use crate::model::{self, MOODS};
use cmf_look::{self as look, Align, Batch, LvError, Obj, GREY, WHITE};
use cmf_wp2_app::lv::{Class, Flag, Prop};
use cmf_wp2_app::stock;

/// The ring's glow: (side, width, opacity) from the outside in. An arc paints `width` inward from its edge, so these
/// lie edge to edge: a bright core with a soft haze on both sides.
const GLOW: [(i32, i32, i32); 5] = [(462, 6, 40), (450, 6, 105), (438, 12, 255), (414, 6, 105), (402, 6, 40)];
/// The ring with no reading: a faint grey.
const NO_READING: u32 = 0x505050;
const DOT: i32 = 22;

pub struct Face {
    root: Obj,
    glow: [Obj; 5],
    date: Obj,
    time: Obj,
    dot: Obj,
    mood: Obj,
    word: Obj,
    /// The area round the mood that opens the picker.
    pub tap: Obj,
    /// What the ring shows now: (color, dim), to skip batches that change nothing.
    ring: Option<(u32, bool)>,
    /// The mood and line shown now, for the same reason.
    shown: Option<(Option<u8>, &'static str)>,
}

/// The ring for a state and the last still level with its age (`Body::last_level`): (0xRRGGBB, dim). Moving, a
/// stale reading and no reading are dim; moving keeps the last still color.
pub fn ring(state: State, last: Option<(u8, u32)>) -> (u32, bool) {
    let stale = last.is_some_and(|(_, age)| age > body::STALE_MS);
    match state {
        State::NoReading => (NO_READING, true),
        State::Moving | State::Settling => (last.map_or(NO_READING, |(l, _)| body::ring_rgb(round(l))), true),
        State::Learning(l) | State::Level(l) => (body::ring_rgb(round(l)), stale),
    }
}

// A level in steps of 5, so a beat or two doesn't redraw the whole ring.
fn round(l: u8) -> u8 {
    (l.min(100) + 2) / 5 * 5
}

/// The line under the mood.
pub fn word(state: State, last: Option<(u8, u32)>) -> &'static str {
    match state {
        State::NoReading => "No reading",
        State::Moving if last.is_some() => "Moving",
        State::Moving => "Hold still",
        State::Settling => "Reading",
        State::Learning(l) => body::learning_word(l),
        State::Level(l) => body::level_word(l),
    }
}

fn label(b: &mut Batch, parent: Obj, font: u8, color: i32, y: i16) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.style(l, Prop::TextFont, 0, i32::from(font))?;
    if color != WHITE {
        b.style(l, Prop::TextColor, 0, color)?;
    }
    b.align(l, Align::Center, 0, y)?;
    Ok(l)
}

impl Face {
    /// The face, in three batches (`submit` is called between them).
    pub fn new(b: &mut Batch, mut submit: impl FnMut(&mut Batch) -> Result<(), LvError>) -> Result<Face, LvError> {
        look::theme(b)?;
        let root = look::layer(b)?;
        let mut glow = [root; 5];
        for (g, &(side, width, opa)) in glow.iter_mut().zip(&GLOW) {
            let o = b.create(Class::Arc, root)?;
            b.size(o, side, side)?;
            b.align(o, Align::Center, 0, 0)?;
            b.angles(o, 0, 360, 270)?;
            b.value(o, 0, false)?;
            b.style(o, Prop::ArcWidth, 0, width)?;
            b.style(o, Prop::ArcOpa, 0, opa)?;
            b.style(o, Prop::ArcColor, 0, model::rgb565(NO_READING))?;
            b.style(o, Prop::ArcOpa, stock::INDICATOR, 0)?;
            b.style(o, Prop::BgOpa, stock::KNOB, 0)?;
            b.flags(o, &[], &[Flag::Clickable])?;
            *g = o;
        }
        submit(b)?;
        let date = label(b, root, look::NOTE_FONT, GREY, -92)?;
        let time = label(b, root, look::BIG_FONT, WHITE, -36)?;
        let dot = b.create(Class::Obj, root)?;
        b.size(dot, DOT, DOT)?;
        b.style(dot, Prop::Radius, 0, DOT / 2)?;
        b.style(dot, Prop::BorderWidth, 0, 0)?;
        b.style(dot, Prop::BgOpa, 0, 255)?;
        b.align(dot, Align::Center, 0, 34)?;
        b.flags(dot, &[], &[Flag::Clickable, Flag::Scrollable])?;
        let mood = label(b, root, look::SMALL_FONT, WHITE, 72)?;
        let word = label(b, root, look::NOTE_FONT, GREY, 112)?;
        submit(b)?;
        // a see-through target over the mood and its line
        let tap = b.create(Class::Obj, root)?;
        b.size(tap, 320, 150)?;
        b.style(tap, Prop::BgOpa, 0, 0)?;
        b.style(tap, Prop::BorderWidth, 0, 0)?;
        b.align(tap, Align::Center, 0, 72)?;
        b.flags(tap, &[], &[Flag::Scrollable])?;
        look::tappable(b, tap)?;
        Ok(Face { root, glow, date, time, dot, mood, word, tap, ring: None, shown: None })
    }

    /// The time and date; `ambient`: the always-on frame, the time in grey and nothing else lit.
    pub fn clock(&self, b: &mut Batch, time: &str, date: &str, ambient: bool) -> Result<(), LvError> {
        b.text(self.time, time)?;
        b.style(self.time, Prop::TextColor, 0, if ambient { GREY } else { WHITE })?;
        if !ambient {
            b.text(self.date, date)?;
        }
        Ok(())
    }

    /// Hides everything but the time (the always-on frame), or brings it back.
    pub fn ambient(&mut self, b: &mut Batch, on: bool) -> Result<(), LvError> {
        for o in self.glow.into_iter().chain([self.date, self.dot, self.mood, self.word, self.tap]) {
            if on { b.flags(o, &[Flag::Hidden], &[])? } else { b.flags(o, &[], &[Flag::Hidden])? }
        }
        self.shown = None; // the dot's own hidden flag comes back with the next mood()
        Ok(())
    }

    /// The mood (an index into [`MOODS`]) or the question, and the body's line.
    pub fn mood(&mut self, b: &mut Batch, mood: Option<u8>, line: &'static str) -> Result<(), LvError> {
        if self.shown == Some((mood, line)) {
            return Ok(());
        }
        self.shown = Some((mood, line));
        match mood.and_then(|m| MOODS.get(usize::from(m))) {
            Some(&(name, rgb)) => {
                b.text(self.mood, name)?;
                b.style(self.mood, Prop::TextColor, 0, WHITE)?;
                b.style(self.dot, Prop::BgColor, 0, model::rgb565(rgb))?;
                b.flags(self.dot, &[], &[Flag::Hidden])?;
            }
            None => {
                b.text(self.mood, "How do you feel?")?;
                b.style(self.mood, Prop::TextColor, 0, GREY)?;
                b.flags(self.dot, &[Flag::Hidden], &[])?;
            }
        }
        b.text(self.word, line)
    }

    /// The ring's color; returns whether anything changed.
    pub fn ring(&mut self, b: &mut Batch, (rgb, dim): (u32, bool)) -> Result<bool, LvError> {
        if self.ring == Some((rgb, dim)) {
            return Ok(false);
        }
        for (o, &(_, _, opa)) in self.glow.iter().zip(&GLOW) {
            b.style(*o, Prop::ArcColor, 0, model::rgb565(rgb))?;
            b.style(*o, Prop::ArcOpa, 0, if dim { opa * 2 / 5 } else { opa })?;
        }
        self.ring = Some((rgb, dim));
        Ok(true)
    }

    pub fn show(&self, b: &mut Batch, on: bool) -> Result<(), LvError> {
        if on { b.flags(self.root, &[], &[Flag::Hidden]) } else { b.flags(self.root, &[Flag::Hidden], &[]) }
    }
}

/// The mood picker: a list of the eight Moods with their colors, and Back.
pub struct Picker {
    list: Obj,
    rows: [Obj; 8],
    pub back: Obj,
}

impl Picker {
    pub fn new(b: &mut Batch, mut submit: impl FnMut(&mut Batch) -> Result<(), LvError>) -> Result<Picker, LvError> {
        let (list, _bar) = look::titled_list(b, "How do you feel?", WHITE)?;
        let mut rows = [list; 8];
        for (i, (r, &(name, rgb))) in rows.iter_mut().zip(&MOODS).enumerate() {
            let (card, _) = look::row(b, list, name)?;
            let dot = b.create(Class::Obj, card)?;
            b.size(dot, DOT + 6, DOT + 6)?;
            b.style(dot, Prop::Radius, 0, (DOT + 6) / 2)?;
            b.style(dot, Prop::BorderWidth, 0, 0)?;
            b.style(dot, Prop::BgColor, 0, model::rgb565(rgb))?;
            b.style(dot, Prop::BgOpa, 0, 255)?;
            b.align(dot, Align::RightMid, -(look::TEXT_X as i16), 0)?;
            b.flags(dot, &[], &[Flag::Clickable, Flag::Scrollable])?;
            *r = card;
            if i % 3 == 2 {
                submit(b)?;
            }
        }
        let (back, _) = look::button_row(b, list, "Back")?;
        Ok(Picker { list, rows, back })
    }

    /// The mood a tap on `o` picks.
    pub fn mood(&self, o: Obj) -> Option<u8> {
        self.rows.iter().position(|&r| r == o).map(|i| i as u8)
    }

    pub fn list(&self) -> Obj {
        self.list
    }

    /// Takes the picker away (its scroll bar goes with it).
    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    /// Every batch the app sends, in order, against the loader's own checker (all four of the kit's fonts open).
    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let t = std::cell::RefCell::new(Table::new());
        let submit = |b: &mut Batch| -> Result<(), LvError> {
            assert!(b.bytes().len() <= 2048);
            assert_eq!(lvcmd::validate(b.bytes(), &t.borrow(), 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t.borrow_mut(), &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut f = Face::new(&mut b, submit).unwrap();
        submit(&mut b).unwrap();
        f.clock(&mut b, "12:59 PM", "Tue Dec 29", false).unwrap();
        f.mood(&mut b, None, "No reading").unwrap();
        assert!(f.ring(&mut b, ring(State::NoReading, None)).unwrap());
        submit(&mut b).unwrap();
        assert!(!f.ring(&mut b, ring(State::NoReading, None)).unwrap(), "the same ring twice is no batch");
        for l in (0..=100).step_by(10) {
            f.ring(&mut b, ring(State::Level(l), Some((l, 0)))).unwrap();
            f.mood(&mut b, Some(l / 13), word(State::Level(l), Some((l, 0)))).unwrap();
            submit(&mut b).unwrap();
        }
        f.ambient(&mut b, true).unwrap();
        f.clock(&mut b, "23:59", "", true).unwrap();
        submit(&mut b).unwrap();
        f.ambient(&mut b, false).unwrap();
        submit(&mut b).unwrap();
        f.show(&mut b, false).unwrap();
        let p = Picker::new(&mut b, submit).unwrap();
        submit(&mut b).unwrap();
        assert_eq!(p.mood(p.rows[7]), Some(7));
        assert_eq!(p.mood(p.back), None);
        b.knob(p.list()).unwrap();
        p.close(&mut b).unwrap();
        f.show(&mut b, true).unwrap();
        submit(&mut b).unwrap();
    }

    #[test]
    fn ring_states() {
        assert_eq!(ring(State::NoReading, None), (NO_READING, true));
        assert_eq!(ring(State::Level(0), Some((0, 0))), (body::ring_rgb(0), false));
        assert_eq!(ring(State::Level(1), Some((1, 0))), ring(State::Level(2), Some((2, 0))), "small changes keep the ring");
        assert!(ring(State::Level(50), Some((50, body::STALE_MS + 1))).1, "a stale reading is dim");
        assert_eq!(ring(State::Moving, Some((100, 0))), (body::ring_rgb(100), true), "moving keeps the last color");
        assert_eq!(ring(State::Moving, None), (NO_READING, true));
        assert_eq!(word(State::Moving, None), "Hold still");
        assert_eq!(word(State::Settling, None), "Reading");
        assert_eq!(word(State::Learning(50), None), "Lifted, learning");
        assert_eq!(word(State::Level(80), Some((80, 0))), "Wound up");
        // never a mood's name: the tap says which mood
        for l in 0..=100 {
            assert!(MOODS.iter().all(|m| m.0 != body::level_word(l) && !body::learning_word(l).contains(m.0)));
        }
    }
}
