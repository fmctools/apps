//! The screen: the stock LVGL look. A grey title, the 20-second ring in the stock arc colours with the seconds in
//! the largest stock font, the phase word under them, and the day's count at the bottom. The whole screen is one
//! tap target.
//!
//! Layout on the 466x466 round screen (visible half-width at `y` is `isqrt(233² - (y-233)²)`):
//!
//! ```text
//!   y  48.. 84   title "Hand wash"     system font, grey
//!   y 103..363   ring, 260 px          seconds 48 px white, phase word 24 px grey under them
//!   y 378..412   "Today 3"             system font, white
//! ```

use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock;

pub const FONT_UI: u8 = stock::FONT;
/// The seconds: the largest stock font.
pub const FONT_TIME: u8 = 1;
/// The phase word.
pub const FONT_SMALL: u8 = 2;
pub const FONTS: [(u8, StockFont); 3] =
    [(FONT_UI, stock::SYSTEM_FONT), (FONT_TIME, StockFont::F48M), (FONT_SMALL, StockFont::F24M)];

pub const TITLE_Y: i32 = 48;
pub const TITLE_W: i32 = 260;
pub const RING_D: i32 = 260;
pub const RING_W: i32 = 16;
pub const COUNT_Y: i32 = 378;
pub const COUNT_W: i32 = 220;
pub const ROW_H: i32 = 36;

pub struct Screen {
    pub page: Obj,
    pub ring: Obj,
    pub time: Obj,
    pub phase: Obj,
    pub count: Obj,
}

fn label(b: &mut Batch, parent: Obj, w: i32, h: i32) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.size(l, w, h)?;
    b.style(l, Prop::TextAlign, 0, 2)?; // LV_TEXT_ALIGN_CENTER
    Ok(l)
}

/// The whole screen, in the batch the caller submits after it.
pub fn build(b: &mut Batch) -> Result<Screen, LvError> {
    stock::theme(b)?;

    let page = b.create(Class::Obj, ROOT)?;
    b.size(page, stock::SCREEN, stock::SCREEN)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa] {
        b.style(page, p, 0, 0)?;
    }
    b.flags(page, &[Flag::Clickable], &[Flag::Scrollable])?;
    b.events(page, &[Ev::Clicked])?;

    let title = label(b, page, TITLE_W, ROW_H)?;
    b.align(title, Align::TopMid, 0, TITLE_Y as i16)?;
    b.style(title, Prop::TextColor, 0, stock::GREY)?;
    b.text(title, "Hand wash")?;

    let ring = b.create(Class::Arc, page)?;
    b.size(ring, RING_D, RING_D)?;
    b.align(ring, Align::Center, 0, 0)?;
    b.flags(ring, &[], &[Flag::Clickable])?; // display only: the tap goes to the page
    stock::arc(b, ring, RING_W)?;
    b.value(ring, 100, false)?;

    let time = b.create(Class::Label, ring)?;
    b.align(time, Align::Center, 0, -14)?;
    b.style(time, Prop::TextFont, 0, FONT_TIME as i32)?;
    b.text(time, "20")?;

    let phase = label(b, ring, 180, 30)?;
    b.align(phase, Align::Center, 0, 40)?;
    b.style(phase, Prop::TextFont, 0, FONT_SMALL as i32)?;
    b.style(phase, Prop::TextColor, 0, stock::GREY)?;
    b.text(phase, "Ready")?;

    let count = label(b, page, COUNT_W, ROW_H)?;
    b.align(count, Align::TopMid, 0, COUNT_Y as i16)?;
    b.text(count, "Today 0")?;

    Ok(Screen { page, ring, time, phase, count })
}

/// Everything that changes: seconds, ring, phase word, count.
pub fn draw(b: &mut Batch, s: &Screen, time: &str, ring: i32, phase: &str, count: &str) -> Result<(), LvError> {
    b.text(s.time, time)?;
    b.value(s.ring, ring.clamp(0, 100), false)?;
    b.text(s.phase, phase)?;
    b.text(s.count, count)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    fn launch() -> (Batch, Screen, Table) {
        let mut t = Table::new();
        let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
        let mut mask = 0u8;
        for (slot, font) in FONTS {
            b.font(slot, font).unwrap();
            assert_eq!(lvcmd::validate(b.bytes(), &t, mask), Ok(()), "font {slot}");
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            mask |= 1 << slot;
        }
        let s = build(&mut b).unwrap();
        assert_eq!(lvcmd::validate(b.bytes(), &t, mask), Ok(()));
        for r in lvcmd::records(b.bytes()) {
            lvcmd::apply(&mut t, &r.unwrap());
        }
        (b, s, t)
    }

    #[test]
    fn the_screen_and_its_updates_validate() {
        let (mut b, s, t) = launch();
        b.clear();
        for (time, ring, phase, count) in [("20", 100, "Ready", "Today 0"), ("0", 0, "Done", "Today 999")] {
            draw(&mut b, &s, time, ring, phase, count).unwrap();
        }
        assert_eq!(lvcmd::validate(b.bytes(), &t, 0b111), Ok(()));
    }

    #[test]
    fn every_row_fits_the_round_screen() {
        fn half(y0: i32, y1: i32) -> i32 {
            let d = (y0 - 233).abs().max((y1 - 233).abs());
            ((233 * 233 - d * d).max(0) as f64).sqrt() as i32 - 6
        }
        assert!(TITLE_W / 2 <= half(TITLE_Y, TITLE_Y + ROW_H), "title");
        assert!(COUNT_W / 2 <= half(COUNT_Y, COUNT_Y + ROW_H), "count");
        assert!(TITLE_Y + ROW_H <= 233 - RING_D / 2, "title clear of the ring");
        assert!(COUNT_Y >= 233 + RING_D / 2, "count clear of the ring");
        assert!(TITLE_Y >= 32, "clear of the status bar");
    }
}
