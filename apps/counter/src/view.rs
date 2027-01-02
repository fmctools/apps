use crate::model::Model;
use cmf_look::{self as look, Batch, Button, Glyph, LvError};
use cmf_wp2_app::lv::Obj;

pub struct View {
    pub layer: Obj,
    pub number: Obj,
    pub minus: Button,
    pub plus: Button,
}

impl View {
    pub fn new(
        b: &mut Batch,
        m: &Model,
        accent: i32,
    ) -> Result<View, LvError> {
        look::theme(b)?;

        let layer = look::layer(b)?;
        let number = look::big_text(b, layer, "0", 180)?;

        let minus = look::round(
            b, layer, look::ROUND_LEFT,
            look::Fill::Grey, Glyph::Minus,
        )?;

        let plus = look::round(
            b, layer, look::ROUND_RIGHT,
            look::Fill::Accent(accent), Glyph::Plus,
        )?;

        let mut view = View {
            layer,
            number,
            minus,
            plus,
        };

        view.update(b, m, accent)?;
        Ok(view)
    }

    pub fn update(
        &mut self,
        b: &mut Batch,
        m: &Model,
        _accent: i32,
    ) -> Result<(), LvError> {
        let mut buf = [0u8; 4];
        let mut n = m.count;
        let mut i = 4;

        if n == 0 {
            i = 3;
            buf[3] = b'0';
        } else {
            while n > 0 {
                i -= 1;
                buf[i] = b'0' + (n % 10) as u8;
                n /= 10;
            }
        }

        let text = core::str::from_utf8(&buf[i..]).unwrap_or("0");
        b.text(self.number, text)
    }
}