//! Native cmf-look UI for Disconnect Alert: accent-aware title, stock switch card,
//! accent test-buzz action card (hidden while Off), and explanatory note.

use cmf_look::{self as look, Batch, LvError, Obj, Switch};
use cmf_wp2_app::lv::Flag;

const BUF: usize = 2048;
const GROUP: usize = 512;

#[derive(Clone, Copy)]
pub struct Screen {
    pub list: Obj,
    pub title: Obj,
    pub toggle_card: Obj,
    pub switch: Switch,
    pub test_card: Obj,
    pub test_label: Obj,
}

fn room(b: &mut Batch, flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF {
        flush(b)
    } else {
        Ok(())
    }
}

/// Builds the Disconnect Alert screen from cmf-look components using the user's accent color.
pub fn build(
    b: &mut Batch,
    enabled: bool,
    accent: i32,
    flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
) -> Result<Screen, LvError> {
    look::theme(b)?;
    let (list, _bar, title) = look::titled_list_and_title(b, "Disconnect Alert", accent)?;

    room(b, flush)?;
    let (toggle_card, _, switch) = look::switch_row(b, list, "Alert", enabled)?;

    room(b, flush)?;
    let (test_card, test_label) = look::action_row(b, list, "Test buzz", accent)?;
    if !enabled {
        b.flags(test_card, &[Flag::Hidden], &[])?;
    }

    room(b, flush)?;
    look::note(b, list, "Buzzes on phone disconnect. Muted during Do Not Disturb.")?;

    Ok(Screen { list, title, toggle_card, switch, test_card, test_label })
}

/// Updates the switch state, test button visibility, and accent color in place.
pub fn sync(b: &mut Batch, s: &Screen, enabled: bool, accent: i32) -> Result<(), LvError> {
    look::ink(b, s.title, accent)?;
    look::set_switch(b, s.switch, enabled)?;
    look::set_action(b, s.test_card, s.test_label, Some(accent))?;
    if enabled {
        b.flags(s.test_card, &[], &[Flag::Hidden])
    } else {
        b.flags(s.test_card, &[Flag::Hidden], &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    #[test]
    fn screen_batches_validate_for_both_states() {
        for enabled in [false, true] {
            let mut f = Batch::with_buf(Box::leak(Box::new([0; BUF])));
            look::font(&mut f).unwrap();
            assert_eq!(lvcmd::validate(f.bytes(), &Table::new(), 0), Ok(()));

            let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
            let mut table = Table::new();
            let mut flush = |b: &mut Batch| {
                if b.bytes().is_empty() {
                    return Ok(());
                }
                assert_eq!(lvcmd::validate(b.bytes(), &table, 0b1111), Ok(()));
                for r in lvcmd::records(b.bytes()) {
                    lvcmd::apply(&mut table, &r.unwrap());
                }
                b.clear();
                Ok(())
            };

            let s = build(&mut b, enabled, look::ACCENT, &mut flush).unwrap();
            flush(&mut b).unwrap();

            sync(&mut b, &s, !enabled, 0x3D5F).unwrap();
            flush(&mut b).unwrap();

            let live = (1..=192u16).filter(|&h| table.class(h).is_some()).count();
            assert!(live > 0 && live < 32, "unexpected live LVGL objects: {live}");
        }
    }
}
