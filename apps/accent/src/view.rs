//! The screens, from cmf-look's components: a list titled in the watch's accent, a row per choice with its color, a
//! note on the phone's own color; and the empty state for a loader without the setting.

use crate::model::{Model, name, value};
use cmf_look::{self as look, Batch, Glyph, LvError, Obj};
use cmf_wp2_app::accent::{COLORS, CUSTOM, FOLLOW_FACE};

/// A disc of each palette color on the card's grey (`bitmaps/*.png`), in the order of `COLORS`.
#[cfg(target_os = "none")]
fn swatch(i: usize) -> &'static [u16] {
    use crate::bitmaps::*;
    [ORANGE, RED, AMBER, GREEN, TEAL, BLUE, VIOLET, PINK][i].px
}
#[cfg(not(target_os = "none"))]
fn swatch(_: usize) -> &'static [u16] {
    static PX: [u16; (look::ROW_ICON * look::ROW_ICON) as usize] = [0; (look::ROW_ICON * look::ROW_ICON) as usize];
    &PX
}

const NOTE: &str = "A color of your own: pick it on your phone, on Accent's page in FMC Companion.";

pub struct View {
    pub list: Obj,
    /// The title, in the accent the watch has.
    title: Obj,
    /// Each row's card, its value's label, and the choice it sets.
    cards: [(Obj, Obj, u8); crate::model::MOST],
    pub rows: usize,
}

impl View {
    /// Builds the list, `submit`ting as it goes (a batch holds about four rows). `accent` is `look::accent(api)`.
    pub fn new(
        b: &mut Batch,
        m: &Model,
        accent: i32,
        submit: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<View, LvError> {
        look::theme(b)?;
        let (list, _bar, title) = look::titled_list_and_title(b, "Accent", look::accent_text(accent))?;
        let mut cards = [(list, list, 0); crate::model::MOST];
        let mut text = [0u8; 32];
        for (i, card) in cards.iter_mut().enumerate().take(m.rows()) {
            let choice = Model::choice(i);
            let n = value(&m.now, choice, &mut text);
            let shown = core::str::from_utf8(&text[..n]).unwrap_or("");
            let (o, _, v) = match choice {
                FOLLOW_FACE | CUSTOM => look::value_row(b, list, name(choice), shown)?,
                c => look::icon_row(b, list, swatch(usize::from(c) - 1), name(c), shown)?,
            };
            *card = (o, v, choice);
            if i % 4 == 3 {
                submit(b)?;
            }
        }
        look::note(b, list, NOTE)?;
        submit(b)?;
        Ok(View { list, title, cards, rows: m.rows() })
    }

    /// The choice whose row is `card`.
    pub fn choice(&self, card: Obj) -> Option<u8> {
        self.cards[..self.rows].iter().find(|(o, ..)| *o == card).map(|&(.., c)| c)
    }

    /// Moves "On the watch" to the row the watch has now and colors the title in its `accent`, in place, so the list
    /// keeps where it was scrolled. A list with other rows (Custom came or went) is built again instead.
    pub fn update(&self, b: &mut Batch, m: &Model, accent: i32) -> Result<(), LvError> {
        look::ink(b, self.title, look::accent_text(accent))?;
        let mut text = [0u8; 32];
        for &(_, v, choice) in &self.cards[..self.rows] {
            let n = value(&m.now, choice, &mut text);
            b.text(v, core::str::from_utf8(&text[..n]).unwrap_or(""))?;
        }
        Ok(())
    }

    /// Takes the list away (with its scroll bar and images), before `new` builds it again.
    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }
}

/// An older loader: no setting to show.
pub fn older(b: &mut Batch) -> Result<(), LvError> {
    look::theme(b)?;
    let layer = look::layer(b)?;
    look::empty(b, layer, Glyph::Alert, "Update the App Loader in FMC Companion")?;
    Ok(())
}

const _: () = assert!(COLORS.len() == 8);

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_app::accent::{Setting, Source};
    use wp2_core::lvcmd::{self, Table};

    fn setting(choice: u8, custom: Option<u16>) -> Setting {
        Setting { choice, source: Source::User, rgb: 0, count: 8, model: 0, face_color: 0, face_rgb: 0, custom }
    }

    /// Every batch the app sends, in order, against the loader's own checker (all four of the kit's fonts open):
    /// the list, a tap's rebuild with Custom, and the older loader's screen.
    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut submit = |b: &mut Batch| -> Result<(), LvError> {
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        let m = Model::new(setting(5, None));
        let v = View::new(&mut b, &m, look::ACCENT, &mut submit).unwrap();
        assert_eq!(v.rows, 9);
        assert_eq!(v.choice(v.cards[0].0), Some(0));
        assert_eq!(v.choice(v.cards[5].0), Some(5));
        assert_eq!(v.choice(v.list), None);
        // a tap on Pink: the values move in place
        let m = Model::new(setting(8, None));
        v.update(&mut b, &m, 0xFBFA).unwrap();
        submit(&mut b).unwrap();
        v.close(&mut b).unwrap();
        submit(&mut b).unwrap();
        // a dark custom color: the title turns white
        let m = Model::new(setting(CUSTOM, Some(0x2004)));
        let v = View::new(&mut b, &m, 0x2004, &mut submit).unwrap();
        assert_eq!((v.rows, v.choice(v.cards[9].0)), (10, Some(CUSTOM)));
        v.update(&mut b, &m, 0x2004).unwrap();
        submit(&mut b).unwrap();
        v.close(&mut b).unwrap();
        submit(&mut b).unwrap();
        older(&mut b).unwrap();
        submit(&mut b).unwrap();
    }
}
