//! The one screen, from cmf-look's components: a ring round the edge, the caption, the big score or matchup, and
//! two small lines under it.

use crate::screen::Screen;
use cmf_look::{self as look, Align, Batch, LvError, Obj, WHITE};

const BIG_W: i32 = 380;

pub struct View {
    pub layer: Obj,
    ring: Obj,
    top: Obj,
    big: Obj,
    one: Obj,
    two: Obj,
    shown: Option<Screen>,
    accent: i32,
}

impl View {
    pub fn new(b: &mut Batch, accent: i32) -> Result<View, LvError> {
        look::theme(b)?;
        let layer = look::layer(b)?;
        let ring = look::ring(b, layer, look::SCREEN - 8, 12, 0, accent)?;
        b.align(ring, Align::Center, 0, 0)?;
        let top = look::caption(b, layer, "")?;
        b.align(top, Align::TopMid, 0, 84)?;
        let big = look::big_text(b, layer, "", BIG_W)?;
        b.align(big, Align::Center, 0, -6)?;
        let one = look::hint(b, layer, "")?;
        b.align(one, Align::Center, 0, 104)?;
        let two = look::hint(b, layer, "")?;
        b.align(two, Align::Center, 0, 140)?;
        Ok(View { layer, ring, top, big, one, two, shown: None, accent })
    }

    /// Writes what changed; `Ok(false)` when nothing did.
    pub fn update(&mut self, b: &mut Batch, s: &Screen) -> Result<bool, LvError> {
        let old = self.shown;
        if old == Some(*s) {
            return Ok(false);
        }
        let first = old.is_none();
        let old = old.unwrap_or_default();
        if first || old.top != s.top {
            b.text(self.top, s.top.as_str())?;
        }
        if first || old.hot != s.hot {
            look::ink(b, self.top, if s.hot { look::accent_text(self.accent) } else { look::GREY })?;
        }
        if first || old.big != s.big {
            b.text(self.big, s.big.as_str())?;
        }
        if first || old.one != s.one {
            b.text(self.one, s.one.as_str())?;
            look::ink(b, self.one, WHITE)?;
        }
        if first || old.two != s.two {
            b.text(self.two, s.two.as_str())?;
        }
        if first || old.ring != s.ring {
            b.value(self.ring, s.ring, false)?;
        }
        self.shown = Some(*s);
        Ok(true)
    }

    /// `RESUME`: the loader repainted an old frame; write everything again.
    pub fn forget(&mut self) {
        self.shown = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Hours, screen};
    use crate::model::{Model, Wall};
    use wp2_core::lvcmd::{self, Table};

    /// Every batch the app sends, against the loader's own checker (all four of the kit's fonts open).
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
        };
        look::font(&mut b).unwrap();
        submit(&mut b);
        let mut v = View::new(&mut b, look::ACCENT).unwrap();
        submit(&mut b);
        let m = Box::leak(Box::new(Model::new()));
        let wall = Wall { local_min: crate::date::days(2027, 1, 3) * 1440 + 14 * 60, offset_min: -360 };
        assert!(v.update(&mut b, &screen(m, 0, wall, Hours::Twelve)).unwrap());
        submit(&mut b);
        assert!(!v.update(&mut b, &screen(m, 0, wall, Hours::Twelve)).unwrap());
        for s in crate::screen::tests::samples() {
            v.update(&mut b, &s).unwrap();
            submit(&mut b);
        }
    }
}
