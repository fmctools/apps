//! Tiles: things the user switches, two to a row, each a rounded square with a round icon chip, a name and its
//! state. A tile that is on turns white with its chip in the accent, the way a lamp lights up a dark room; one that is
//! off stays the color of a card. For an app whose screen is a set of devices or toggles rather than settings.
//!
//! The icons are drawn here from a few LVGL shapes (circles, rings, bars, an arc), not from bitmaps: they recolor
//! with the tile's state, and a grid of ten tiles would pass the loader's limit of 8 images.

use super::*;

/// A tile's size: two side by side fill a card's width with a card gap between them.
pub const TILE_W: i32 = (CARD_W - CARD_GAP) / 2;
pub const TILE_H: i32 = 184;
const TILE_RADIUS: i32 = 40;
/// The round chip that holds the icon, and where it sits in the tile.
pub const CHIP: i32 = 64;
const CHIP_X: i16 = 18;
const CHIP_Y: i16 = 14;
/// The tile's name and state, from its left edge, above its bottom edge, both in [`NOTE_FONT`]. The name wraps to two
/// lines at most, ending in dots past them, and grows upward from the state, so a short one sits by its state.
const TILE_TEXT_X: i32 = 20;
const TILE_NAME_Y: i16 = -46;
const TILE_NAME_MAX: i32 = 2 * NOTE_H;
const TILE_VALUE_Y: i16 = -16;
/// A tile while pressed, when it is lit.
const LIT_PRESSED: i32 = 0xC638;
/// The second line of a lit tile.
const LIT_VALUE: i32 = 0x52AA;
/// What a tile that answers nothing is drawn at, of 255.
const INACTIVE_OPA: i32 = 96;
/// The ring around a tile that waits for its device.
const WAIT_RING: i32 = 4;

/// The icons a tile can have. The number is what an app stores (`Shape::from`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Shape {
    Bulb,
    Plug,
    Fan,
    Power,
    Sparkle,
    Thermometer,
    Blinds,
    Sensor,
    Door,
}

impl Shape {
    pub const ALL: [Shape; 9] = [
        Shape::Bulb,
        Shape::Plug,
        Shape::Fan,
        Shape::Power,
        Shape::Sparkle,
        Shape::Thermometer,
        Shape::Blinds,
        Shape::Sensor,
        Shape::Door,
    ];

    /// The shape stored as `n`, if there is one.
    pub fn from(n: u8) -> Option<Shape> {
        Shape::ALL.get(n as usize).copied()
    }
}

/// One stroke of an icon: (kind, width, height, x, y) around the chip's centre.
#[derive(Clone, Copy)]
enum Mark {
    /// A filled rounded bar or dot.
    Fill(i32, i32, i16, i16),
    /// A ring or a frame: a border of [`STROKE`] around nothing.
    Ring(i32, i32, i16, i16),
    /// The power sign's open circle: an arc of `side` px with its gap at the top.
    Arc(i32),
}

const STROKE: i32 = 4;
const MARKS: usize = 4;

fn marks(s: Shape) -> [Option<Mark>; MARKS] {
    use Mark::*;
    match s {
        Shape::Bulb => [Some(Ring(26, 26, 0, -5)), Some(Fill(12, 5, 0, 12)), Some(Fill(8, 4, 0, 18)), None],
        Shape::Plug => [Some(Fill(26, 17, 0, 2)), Some(Fill(4, 9, -6, -10)), Some(Fill(4, 9, 6, -10)), Some(Fill(4, 9, 0, 14))],
        Shape::Fan => [Some(Fill(14, 14, 0, -10)), Some(Fill(14, 14, 9, 6)), Some(Fill(14, 14, -9, 6)), None],
        Shape::Power => [Some(Arc(30)), Some(Fill(4, 15, 0, -9)), None, None],
        Shape::Sparkle => [Some(Fill(16, 16, -5, 5)), Some(Fill(9, 9, 10, -9)), Some(Fill(7, 7, 11, 11)), None],
        Shape::Thermometer => [Some(Ring(14, 28, 0, -5)), Some(Fill(16, 16, 0, 12)), None, None],
        Shape::Blinds => [Some(Fill(30, 5, 0, -11)), Some(Fill(30, 5, 0, -2)), Some(Fill(30, 5, 0, 7)), Some(Fill(4, 7, 0, 15))],
        Shape::Sensor => [Some(Fill(10, 10, 0, 0)), Some(Ring(30, 30, 0, 0)), None, None],
        Shape::Door => [Some(Ring(22, 32, 0, 0)), Some(Fill(5, 5, 4, 1)), None, None],
    }
}

/// How a tile looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    /// The color of a card: off, closed, idle.
    Off,
    /// White, its chip in the accent: on, open, running.
    On,
    /// Faded: the device doesn't answer.
    Inactive,
}

/// A grid of tiles under a title the crown scrolls, as [`titled_list`] is for cards. Returns (grid, bar, title).
pub fn tile_grid(b: &mut Batch, text: &str, color: i32) -> Result<(Obj, Obj, Obj), LvError> {
    let (page, bar) = list(b)?;
    b.style(page, Prop::PadTop, 0, stock::TITLE_Y)?;
    b.style(page, Prop::PadColumn, 0, CARD_GAP)?;
    b.flex(page, Flow::RowWrap, FlexAlign::Start, FlexAlign::Start, FlexAlign::Start)?;
    let t = label(b, page, text, color)?;
    b.size(t, CARD_W, LINE_H)?;
    b.long_mode(t, LongMode::Dot)?;
    b.style(t, Prop::TextAlign, 0, 2)?;
    Ok((page, bar, t))
}

/// A small grey heading across the grid, over a group of tiles ("Favorites"). Returns the label.
pub fn tile_heading(b: &mut Batch, grid: Obj, text: &str) -> Result<Obj, LvError> {
    let l = label(b, grid, text, GREY)?;
    b.size(l, CARD_W, NOTE_H + 10)?;
    b.long_mode(l, LongMode::Dot)?;
    b.style(l, Prop::TextFont, 0, NOTE_FONT as i32)?;
    b.style(l, Prop::PadLeft, 0, TILE_TEXT_X)?;
    b.style(l, Prop::PadTop, 0, 8)?;
    Ok(l)
}

/// A tile: `card` and `chip` are tapped (see [`Taps`]), the rest changes with [`set_tile`] and `b.text(value, ..)`.
#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub card: Obj,
    pub chip: Obj,
    pub name: Obj,
    pub value: Obj,
    marks: [Obj; MARKS],
    shape: Shape,
}

/// A tile in `grid`, off. Light it with [`set_tile`].
pub fn tile(b: &mut Batch, grid: Obj, shape: Shape, name: &str, value: &str) -> Result<Tile, LvError> {
    let c = b.create(Class::Obj, grid)?;
    b.size(c, TILE_W, TILE_H)?;
    clear_pads(b, c)?;
    b.style(c, Prop::Radius, 0, TILE_RADIUS)?;
    b.style(c, Prop::BgOpa, 0, 255)?;
    b.style(c, Prop::OutlineOpa, 0, 255)?;
    b.flags(c, &[], &[Flag::Scrollable])?;
    tappable(b, c)?;
    let chip = b.create(Class::Obj, c)?;
    b.size(chip, CHIP, CHIP)?;
    clear_pads(b, chip)?;
    b.style(chip, Prop::Radius, 0, stock::CIRCLE)?;
    b.style(chip, Prop::BgOpa, 0, 255)?;
    b.flags(chip, &[], &[Flag::Scrollable])?;
    b.align(chip, Align::TopLeft, CHIP_X, CHIP_Y)?;
    tappable(b, chip)?;
    let mut objs = [ROOT; MARKS];
    for (o, m) in objs.iter_mut().zip(marks(shape)) {
        if let Some(m) = m {
            *o = mark(b, chip, m)?;
        }
    }
    let w = TILE_W - 2 * TILE_TEXT_X;
    let title_line = label(b, c, name, WHITE)?;
    b.style(title_line, Prop::TextFont, 0, NOTE_FONT as i32)?;
    b.size(title_line, w, cmf_wp2_app::lv::CONTENT)?;
    b.style(title_line, Prop::MaxHeight, 0, TILE_NAME_MAX)?;
    b.long_mode(title_line, LongMode::Dot)?;
    b.align(title_line, Align::BottomLeft, TILE_TEXT_X as i16, TILE_NAME_Y)?;
    let state_line = label(b, c, value, WHITE)?;
    b.style(state_line, Prop::TextFont, 0, NOTE_FONT as i32)?;
    b.size(state_line, w, NOTE_H)?;
    b.long_mode(state_line, LongMode::Dot)?;
    b.align(state_line, Align::BottomLeft, TILE_TEXT_X as i16, TILE_VALUE_Y)?;
    let t = Tile { card: c, chip, name: title_line, value: state_line, marks: objs, shape };
    set_tile(b, &t, Lit::Off, false, ACCENT)?;
    Ok(t)
}

fn mark(b: &mut Batch, chip: Obj, m: Mark) -> Result<Obj, LvError> {
    let o = match m {
        Mark::Fill(w, h, x, y) | Mark::Ring(w, h, x, y) => {
            let o = b.create(Class::Obj, chip)?;
            b.size(o, w, h)?;
            clear_pads(b, o)?;
            b.style(o, Prop::Radius, 0, w.min(h) / 2)?;
            if let Mark::Ring(..) = m {
                b.style(o, Prop::BgOpa, 0, 0)?;
                b.style(o, Prop::BorderWidth, 0, STROKE)?;
            } else {
                b.style(o, Prop::BgOpa, 0, 255)?;
            }
            b.align(o, Align::Center, x, y)?;
            o
        }
        Mark::Arc(side) => {
            let o = b.create(Class::Arc, chip)?;
            b.size(o, side, side)?;
            clear_pads(b, o)?;
            // the open circle is the background arc: from 1 o'clock round to 11, its gap at 12
            b.angles(o, 300, 240, 0)?;
            b.style(o, Prop::BgOpa, 0, 0)?;
            b.style(o, Prop::ArcWidth, 0, STROKE)?;
            b.style(o, Prop::ArcRounded, 0, 1)?;
            b.style(o, Prop::ArcOpa, stock::INDICATOR, 0)?;
            b.style(o, Prop::BgOpa, stock::KNOB, 0)?;
            b.style(o, Prop::PadTop, stock::KNOB, 0)?;
            b.style(o, Prop::PadBottom, stock::KNOB, 0)?;
            b.style(o, Prop::PadLeft, stock::KNOB, 0)?;
            b.style(o, Prop::PadRight, stock::KNOB, 0)?;
            b.align(o, Align::Center, 0, 2)?;
            o
        }
    };
    b.flags(o, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(o)
}

/// Colors a tile for `lit`, with the accent ring around it while it `waits` for its device to answer.
pub fn set_tile(b: &mut Batch, t: &Tile, lit: Lit, waits: bool, accent: i32) -> Result<(), LvError> {
    let on = lit == Lit::On;
    let (fill, press, name, value) =
        if on { (WHITE, LIT_PRESSED, BLACK, LIT_VALUE) } else { (CARD, CARD_PRESSED, WHITE, GREY) };
    let (chip, ink) = if on { (accent, on_accent(accent)) } else { (RAISED, ICON) };
    b.style(t.card, Prop::BgColor, 0, fill)?;
    b.style(t.card, Prop::BgColor, stock::PRESSED, press)?;
    b.style(t.card, Prop::Opa, 0, if lit == Lit::Inactive { INACTIVE_OPA } else { 255 })?;
    b.style(t.card, Prop::OutlineWidth, 0, if waits { WAIT_RING } else { 0 })?;
    b.style(t.card, Prop::OutlineColor, 0, accent)?;
    b.style(t.chip, Prop::BgColor, 0, chip)?;
    b.style(t.chip, Prop::BgColor, stock::PRESSED, pressed(chip))?;
    b.style(t.name, Prop::TextColor, 0, name)?;
    b.style(t.value, Prop::TextColor, 0, value)?;
    for (o, m) in t.marks.iter().zip(marks(t.shape)) {
        match m {
            Some(Mark::Fill(..)) => b.style(*o, Prop::BgColor, 0, ink)?,
            Some(Mark::Ring(..)) => b.style(*o, Prop::BorderColor, 0, ink)?,
            Some(Mark::Arc(_)) => b.style(*o, Prop::ArcColor, 0, ink)?,
            None => {}
        }
    }
    Ok(())
}

/// A tile's own page for one value set by feel: a ring the crown turns, the value big in its middle, what it is above,
/// and a back pill. Brightness, a fan's speed, a blind's position, a temperature to heat to.
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    /// The screen: give it the crown with `b.knob(dial.layer)`; turns come as `CROWN` events.
    pub layer: Obj,
    pub caption: Obj,
    pub back: Button,
    ring: Obj,
    number: Obj,
}

/// The ring's size and where its middle sits: clear of the caption above and the pill below.
const DIAL_RING: i32 = 240;
const DIAL_WIDTH: i32 = 18;
const DIAL_Y: i16 = 222 - (SCREEN / 2) as i16;
const DIAL_NUMBER_W: i32 = DIAL_RING - 2 * DIAL_WIDTH - 16;

/// A dial over everything, `caption` above `number`, the ring at `percent`. Color it with [`set_dial`].
pub fn dial(b: &mut Batch, caption_text: &str, number: &str, percent: i32, accent: i32) -> Result<Dial, LvError> {
    let layer = layer(b)?;
    // takes the taps that miss the pill, so nothing under it gets them
    b.flags(layer, &[Flag::Clickable], &[])?;
    let cap = caption(b, layer, caption_text)?;
    b.size(cap, ASK_W, LINE_H)?;
    b.long_mode(cap, LongMode::Dot)?;
    b.style(cap, Prop::TextAlign, 0, 2)?;
    let ring = ring(b, layer, DIAL_RING, DIAL_WIDTH, percent, accent)?;
    b.align(ring, Align::Center, 0, DIAL_Y)?;
    let n = big_text(b, layer, number, DIAL_NUMBER_W)?;
    b.align(n, Align::Center, 0, DIAL_Y)?;
    let back = pill(b, layer, Fill::Grey, Glyph::Back)?;
    b.knob(layer)?;
    Ok(Dial { layer, caption: cap, back, ring, number: n })
}

/// Shows `number` and the ring at `percent`: white and in the accent once the value is the device's own, grey while
/// it `waits` (turned on the watch, not confirmed yet).
pub fn set_dial(b: &mut Batch, d: &Dial, number: &str, percent: i32, waits: bool, accent: i32) -> Result<(), LvError> {
    b.text(d.number, number)?;
    b.style(d.number, Prop::TextColor, 0, if waits { GREY } else { WHITE })?;
    b.value(d.ring, percent.clamp(0, 100), false)?;
    b.style(d.ring, Prop::ArcColor, stock::INDICATOR, if waits { GREY } else { accent })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    #[test]
    fn a_grid_of_ten_tiles_in_every_shape_and_look_validates() {
        let mut t = Table::new();
        let buf: &'static mut [u8; BUF] = Box::leak(Box::new([0; BUF]));
        let mut b = Batch::with_buf(buf);
        let submit = |b: &mut Batch, t: &mut Table| {
            assert_eq!(lvcmd::validate(b.bytes(), t, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(t, &r.unwrap());
            }
            b.clear();
        };
        stock::theme(&mut b).unwrap();
        let (grid, _, title) = tile_grid(&mut b, "Home", ACCENT).unwrap();
        tile_heading(&mut b, grid, "Favorites").unwrap();
        submit(&mut b, &mut t);
        let mut tiles = std::vec::Vec::new();
        for i in 0..10 {
            let shape = Shape::ALL[i % Shape::ALL.len()];
            tiles.push(tile(&mut b, grid, shape, "A name far too long for a tile", "On").unwrap());
            std::println!("{shape:?} tile: {} B", b.bytes().len());
            submit(&mut b, &mut t);
        }
        submit(&mut b, &mut t);
        for (i, tl) in tiles.iter().enumerate() {
            let lit = [Lit::Off, Lit::On, Lit::Inactive][i % 3];
            set_tile(&mut b, tl, lit, i % 2 == 0, 0x07E0).unwrap();
            std::println!("set_tile: {} B", b.bytes().len());
            submit(&mut b, &mut t);
        }
        b.text(title, "Phone not answering").unwrap();
        submit(&mut b, &mut t);
    }

    #[test]
    fn shapes_are_numbered_in_order() {
        for (i, s) in Shape::ALL.iter().enumerate() {
            assert_eq!(Shape::from(i as u8), Some(*s));
            assert_eq!(*s as u8, i as u8);
        }
        assert_eq!(Shape::from(9), None);
    }

    #[test]
    fn two_tiles_and_a_gap_are_a_card_wide() {
        assert_eq!(2 * TILE_W + CARD_GAP, CARD_W);
    }

    #[test]
    fn the_dial_validates_over_a_grid() {
        let mut t = Table::new();
        let buf: &'static mut [u8; BUF] = Box::leak(Box::new([0; BUF]));
        let mut b = Batch::with_buf(buf);
        stock::theme(&mut b).unwrap();
        tile_grid(&mut b, "Home", ACCENT).unwrap();
        let d = dial(&mut b, "A caption far too long to fit in one line", "100%", 40, ACCENT).unwrap();
        std::println!("dial: {} B", b.bytes().len());
        assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
        for r in lvcmd::records(b.bytes()) {
            lvcmd::apply(&mut t, &r.unwrap());
        }
        b.clear();
        set_dial(&mut b, &d, "55%", 55, true, ACCENT).unwrap();
        set_dial(&mut b, &d, "21.5", 130, false, ACCENT).unwrap();
        b.del(d.layer).unwrap();
        assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
    }
}
