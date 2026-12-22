//! Stock-look LVGL UI for Disconnect Alert: accent-aware title, rounded settings cards,
//! stock 0..1 toggle switch, and test-vibration action card.

use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock::{self, CIRCLE, GREY, INDICATOR, LETTER_BG, PRESSED, ROW_PRESSED, ROW_W};

pub const F24: u8 = 1;
const BUF: usize = 2048;
const GROUP: usize = 512;

#[derive(Clone, Copy)]
pub struct Screen {
    pub title: Obj,
    pub toggle_card: Obj,
    pub dot: Obj,
    pub state_label: Obj,
    pub switch: Obj,
    pub test_card: Obj,
}

fn room(b: &mut Batch, flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>) -> Result<(), LvError> {
    if b.bytes().len() + GROUP > BUF {
        flush(b)
    } else {
        Ok(())
    }
}

/// Opens system font (32 px) and secondary font (24 px) in a dedicated batch.
pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24, StockFont::F24M)
}

/// Builds the full BLE Alert screen in the stock look using the user's accent colour.
pub fn build(
    b: &mut Batch,
    enabled: bool,
    accent: i32,
    flush: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
) -> Result<Screen, LvError> {
    stock::theme(b)?;
    let (page, _bar) = stock::page(b)?;

    // Header title in the user's accent colour
    let title = stock::title(b, page, "Disconnect Alert")?;
    b.style(title, Prop::TextColor, 0, accent)?;

    room(b, flush)?;
    // Card 1: Disconnect Alert toggle card
    let toggle_card = stock::card(b, page, 124)?;
    b.style(toggle_card, Prop::BgColor, PRESSED, ROW_PRESSED)?;
    b.events(toggle_card, &[Ev::Clicked])?;

    let dot = b.create(Class::Obj, toggle_card)?;
    b.size(dot, 16, 16)?;
    b.align(dot, Align::LeftMid, 28, -16)?;
    b.style(dot, Prop::Radius, 0, CIRCLE)?;
    b.style(dot, Prop::BgColor, 0, if enabled { accent } else { LETTER_BG })?;
    b.style(dot, Prop::BgOpa, 0, 255)?;
    b.style(dot, Prop::BorderWidth, 0, 0)?;
    b.flags(dot, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let name = b.create(Class::Label, toggle_card)?;
    b.text(name, "Alert")?;
    b.align(name, Align::LeftMid, 56, -16)?;
    b.flags(name, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let state_label = b.create(Class::Label, toggle_card)?;
    b.style(state_label, Prop::TextFont, 0, F24 as i32)?;
    b.style(state_label, Prop::TextColor, 0, GREY)?;
    b.text(state_label, if enabled { "On" } else { "Off" })?;
    b.align(state_label, Align::LeftMid, 56, 20)?;
    b.flags(state_label, &[], &[Flag::Clickable, Flag::Scrollable])?;

    // Stock 0..1 slider switch
    let switch = b.create(Class::Slider, toggle_card)?;
    b.size(switch, 84, 44)?;
    b.align(switch, Align::RightMid, -28, 0)?;
    b.range(switch, 0, 1)?;
    b.value(switch, enabled as i32, false)?;
    stock::slider(b, switch)?;
    b.style(switch, Prop::BgColor, INDICATOR, accent)?;
    b.events(switch, &[Ev::ValueChanged])?;

    room(b, flush)?;
    // Card 2: Test vibration button card
    let test_card = stock::card(b, page, 96)?;
    b.style(test_card, Prop::BgColor, PRESSED, ROW_PRESSED)?;
    b.events(test_card, &[Ev::Clicked])?;

    let test_lbl = b.create(Class::Label, test_card)?;
    b.text(test_lbl, "Test buzz")?;
    b.align(test_lbl, Align::LeftMid, 32, 0)?;
    b.flags(test_lbl, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let test_hint = b.create(Class::Label, test_card)?;
    b.style(test_hint, Prop::TextFont, 0, F24 as i32)?;
    b.style(test_hint, Prop::TextColor, 0, GREY)?;
    b.text(test_hint, "2x pulse")?;
    b.align(test_hint, Align::RightMid, -32, 0)?;
    b.flags(test_hint, &[], &[Flag::Clickable, Flag::Scrollable])?;
    if !enabled {
        b.flags(test_card, &[Flag::Hidden], &[])?;
    }

    room(b, flush)?;
    // Footer hint
    let hint = b.create(Class::Label, page)?;
    b.size(hint, ROW_W - 48, CONTENT)?;
    b.style(hint, Prop::TextFont, 0, F24 as i32)?;
    b.style(hint, Prop::TextColor, 0, GREY)?;
    b.style(hint, Prop::TextAlign, 0, 2)?; // center
    b.style(hint, Prop::PadTop, 0, 10)?;
    b.text(hint, "Buzzes on phone disconnect.\nMuted during Do Not Disturb.")?;

    Ok(Screen { title, toggle_card, dot, state_label, switch, test_card })
}

/// Updates the toggle state and accent colour in place without rebuilding the screen.
pub fn sync(b: &mut Batch, s: &Screen, enabled: bool, accent: i32, animate: bool) -> Result<(), LvError> {
    b.style(s.title, Prop::TextColor, 0, accent)?;
    b.style(s.dot, Prop::BgColor, 0, if enabled { accent } else { LETTER_BG })?;
    b.style(s.switch, Prop::BgColor, INDICATOR, accent)?;
    b.text(s.state_label, if enabled { "On" } else { "Off" })?;
    if enabled {
        b.flags(s.test_card, &[], &[Flag::Hidden])?;
    } else {
        b.flags(s.test_card, &[Flag::Hidden], &[])?;
    }
    b.value(s.switch, enabled as i32, animate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    #[test]
    fn screen_batches_validate_for_both_states() {
        for enabled in [false, true] {
            let mut f = Batch::with_buf(Box::leak(Box::new([0; BUF])));
            fonts(&mut f).unwrap();
            assert_eq!(lvcmd::validate(f.bytes(), &Table::new(), 0), Ok(()));

            let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
            let mut table = Table::new();
            let mut flush = |b: &mut Batch| {
                if b.bytes().is_empty() {
                    return Ok(());
                }
                assert_eq!(lvcmd::validate(b.bytes(), &table, 0b11), Ok(()));
                for r in lvcmd::records(b.bytes()) {
                    lvcmd::apply(&mut table, &r.unwrap());
                }
                b.clear();
                Ok(())
            };

            let s = build(&mut b, enabled, stock::ACCENT, &mut flush).unwrap();
            flush(&mut b).unwrap();

            sync(&mut b, &s, !enabled, 0x3D5F, true).unwrap();
            flush(&mut b).unwrap();

            let live = (1..=192u16).filter(|&h| table.class(h).is_some()).count();
            assert!(live > 0 && live < 32, "unexpected live LVGL objects: {live}");
        }
    }
}
