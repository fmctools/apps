//! The big price screen, from `cmf-look`'s native components: time and ticker on top, huge dot-matrix price in the
//! middle, change in green or red, phone status and a short hint below. On the watch face's always-on display it
//! keeps the time, ticker, price and change in grey and hides the status and hint. Drawn whole on a reply, a crown
//! turn, a tap or a minute change.

use crate::model::{self, Buf, Model};
use cmf_look::{self as look, Readout, dots};
use cmf_wp2_app::lv::{Align, Batch, Flag, LvError, Obj};

/// Width of the dot readout's pixel buffer: at pitch 9 even "9999.99" fits (360 px); common prices use pitch 10.
pub const BIG_W: i32 = 364;
/// Largest dot pitch (50 x 70 px digits, bigger than the stock timer's 35 x 49).
pub const MAX_PITCH: i32 = 10;
pub const BIG_PX: usize = dots::room((BIG_W * dots::height(MAX_PITCH)) as usize);

/// Status green and red, as `apps/markets` uses them (rgb565(60, 220, 110) / rgb565(255, 80, 40)).
pub const UP: i32 = 0x3E0D;
pub const DOWN: i32 = 0xF885;

const SYMBOL_Y: i16 = 52;
const PRICE_Y: i16 = 132;
const CHANGE_Y: i16 = 232;
const STATUS_Y: i16 = 312;
const HINT_Y: i16 = 366;
const LABEL_W: i32 = 418;

pub struct Screen {
    layer: Obj,
    time: Obj,
    symbol: Obj,
    price: Readout,
    change: Obj,
    status: Obj,
    hint: Obj,
    ambient: bool,
}

impl Screen {
    pub fn new(b: &mut Batch, px: &'static mut [u16]) -> Result<Screen, LvError> {
        look::theme(b)?;
        let layer = look::layer(b)?;
        let time = look::clock_label(b, layer)?;
        let symbol = look::big_text(b, layer, "", LABEL_W)?;
        b.align(symbol, Align::TopMid, 0, SYMBOL_Y)?;
        let price = Readout::new(b, layer, px, BIG_W)?;
        let change = look::big_text(b, layer, "", LABEL_W)?;
        b.align(change, Align::TopMid, 0, CHANGE_Y)?;
        let status = look::small_caption(b, layer, "")?;
        b.align(status, Align::TopMid, 0, STATUS_Y)?;
        let hint = look::small_caption(b, layer, "Tap: refresh  Crown: ticker")?;
        b.align(hint, Align::TopMid, 0, HINT_Y)?;
        Ok(Screen { layer, time, symbol, price, change, status, hint, ambient: false })
    }

    pub fn layer(&self) -> Obj {
        self.layer
    }

    fn show_mode(&mut self, b: &mut Batch) -> Result<(), LvError> {
        if self.ambient {
            b.flags(self.status, &[Flag::Hidden], &[])?;
            b.flags(self.hint, &[Flag::Hidden], &[])?;
        } else {
            b.flags(self.status, &[], &[Flag::Hidden])?;
            b.flags(self.hint, &[], &[Flag::Hidden])?;
        }
        Ok(())
    }

    /// Draws the full screen, or the dimmed time, ticker, price and change on the always-on display.
    pub fn update(
        &mut self,
        b: &mut Batch,
        m: &Model,
        wall: i32,
        time: Option<(u8, u8)>,
        ambient: bool,
    ) -> Result<(), LvError> {
        if ambient != self.ambient {
            self.ambient = ambient;
            self.show_mode(b)?;
        }
        let neutral = if ambient { look::GREY } else { look::WHITE };
        look::ink(b, self.time, neutral)?;
        look::ink(b, self.symbol, neutral)?;
        if let Some((hour, minute)) = time {
            let text = look::clock_text(hour, minute);
            b.text(self.time, core::str::from_utf8(&text).unwrap_or(""))?;
        }
        let mut title = Buf::<24>::new();
        title.str(m.settings.symbol(m.settings.active));
        title.str(" USD");
        b.text(self.symbol, title.as_str())?;

        let q = m.active_quote();
        let mut text = Buf::<16>::new();
        match q {
            Some(q) => model::price_text(q.price, &mut text),
            None => text.str("--.--"),
        }
        let pitch = [MAX_PITCH, 9, 8, 7, 6]
            .into_iter()
            .find(|&p| dots::width(text.as_str(), p) <= BIG_W)
            .unwrap_or(6);
        let ink = if ambient {
            look::GREY
        } else {
            match q.and_then(|q| q.pct) {
                Some(p) if p > 0 => UP,
                Some(p) if p < 0 => DOWN,
                _ => look::WHITE,
            }
        };
        self.price.show(b, text.as_str(), pitch, ink, None)?;
        let y = PRICE_Y + ((dots::height(MAX_PITCH) - dots::height(pitch)) / 2) as i16;
        b.align(self.price.img, Align::TopMid, 0, y)?;

        if let Some(q) = q {
            let mut c = Buf::<32>::new();
            model::change_text(q, &mut c);
            let c_ink = if ambient {
                look::GREY
            } else {
                match q.pct.or(q.change.map(|_| 1)) {
                    Some(p) if p > 0 => UP,
                    Some(p) if p < 0 => DOWN,
                    _ => look::WHITE,
                }
            };
            b.text(self.change, c.as_str())?;
            look::ink(b, self.change, c_ink)?;
        } else {
            b.text(self.change, "")?;
        }
        if ambient {
            b.text(self.status, "")
        } else {
            let mut s = Buf::<64>::new();
            m.status_line(wall, &mut s);
            b.text(self.status, s.as_str())
        }
    }

    /// The layer takes taps to refresh, even on the empty space between labels.
    pub fn tappable(b: &mut Batch, layer: Obj) -> Result<(), LvError> {
        b.flags(layer, &[Flag::Clickable], &[])?;
        look::tappable(b, layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Quote, Settings};
    use cmf_wp2_app::lv::Batch;
    use wp2_core::lvcmd::{self, Table};

    /// Every batch the app sends, in order, against the loader's own checker (all four of the kit's fonts open).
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
        assert!(look::font(&mut b).is_ok());
        submit(&mut b);
        let px: &'static mut [u16] = Box::leak(Box::new([0u16; BIG_PX]));
        let mut s = Screen::new(&mut b, px).unwrap();
        submit(&mut b);
        let mut m = Model::new();
        s.update(&mut b, &m, 1000, Some((10, 42)), false).unwrap();
        submit(&mut b);
        m.quotes[0] = Some(Quote { price: 34_567, change: Some(310), pct: Some(95), at: 1000, exchange_min: Some(960) });
        s.update(&mut b, &m, 1005, Some((10, 42)), false).unwrap();
        submit(&mut b);
        // Always-on display: dimmed grey time, ticker, price and change; quotes refresh there too.
        s.update(&mut b, &m, 1005, Some((10, 43)), true).unwrap();
        submit(&mut b);
        m.quotes[0] = Some(Quote { price: 35_000, change: Some(-120), pct: Some(-34), at: 1005, exchange_min: Some(960) });
        s.update(&mut b, &m, 1005, Some((10, 43)), true).unwrap();
        submit(&mut b);
        s.update(&mut b, &m, 1006, Some((10, 44)), true).unwrap();
        submit(&mut b);
        s.update(&mut b, &m, 1006, Some((10, 44)), false).unwrap();
        submit(&mut b);
        m.quotes[0] = Some(Quote { price: 1_234_567, change: Some(-310), pct: Some(-95), at: 1000, exchange_min: None });
        s.update(&mut b, &m, 1005, Some((10, 44)), false).unwrap();
        submit(&mut b);
        let _ = Settings::default_settings();
    }

    #[test]
    fn big_prices_fit_the_readout() {
        assert!(dots::width("9999.99", 9) <= BIG_W);
        assert!(dots::width("345.67", MAX_PITCH) <= BIG_W);
        assert_eq!(dots::height(MAX_PITCH), 70);
    }
}
