//! The rest of the components `docs/components.md` lists: titles, rows with an icon, delete and back rows, sign rows,
//! facts and notes, and the controls that carry a value (slider, progress, ring, roller), each in the look of
//! `docs/ui-style.md`.

use super::*;

/// Side of a row's icon, and where it sits; the row's text starts at [`ICON_TEXT_X`].
pub const ROW_ICON: i32 = 44;
pub const ICON_X: i32 = 34;
pub const ICON_TEXT_X: i32 = 98;
/// Height of a [`button_row`].
pub const BUTTON_H: i32 = 88;
/// Side of a [`mic_action`], as [`recording_face`] makes it.
pub const MIC: i32 = 200;
/// Height of a [`slider_row`].
pub const SLIDER_H: i32 = 192;

/// A [`list`] with a title above its cards: pass the accent on the app's first screen, [`WHITE`] on a sub-page.
/// Returns (list, bar), as `list`.
pub fn titled_list(b: &mut Batch, text: &str, color: i32) -> Result<(Obj, Obj), LvError> {
    let (page, bar, _) = titled_list_in(b, ROOT, text, color)?;
    Ok((page, bar))
}

/// A [`titled_list`] that also returns its title, for a screen whose accent changes while it shows (the Accent app):
/// recolor it with [`ink`]. Returns (list, bar, title).
pub fn titled_list_and_title(b: &mut Batch, text: &str, color: i32) -> Result<(Obj, Obj, Obj), LvError> {
    titled_list_in(b, ROOT, text, color)
}

/// A [`titled_list`] inside `parent`, a page of a [`pager`] or [`hpager`], as [`list_in`]. Returns (list, bar,
/// title); change the title with `b.text(title, ..)`.
pub fn titled_list_in(b: &mut Batch, parent: Obj, text: &str, color: i32) -> Result<(Obj, Obj, Obj), LvError> {
    let (page, bar) = list_in(b, parent)?;
    b.style(page, Prop::PadTop, 0, stock::TITLE_Y)?;
    let t = label(b, page, text, color)?;
    b.size(t, CARD_W, LINE_H)?;
    b.long_mode(t, LongMode::Dot)?;
    b.style(t, Prop::TextAlign, 0, 2)?;
    Ok((page, bar, t))
}

/// A [`sign_row`]'s mark: a rounded bar on the card's left, and where the text starts after it.
pub const MARK_X: i32 = 34;
pub const MARK_W: i32 = 10;
pub const MARK_H: i32 = 64;
pub const MARK_TEXT_X: i32 = 60;
/// A [`sign_row`]'s column for the big value, on the card's right.
pub const SIGN_W: i32 = 112;
pub const SIGN_R: i32 = 34;

/// The objects of a [`sign_row`]. `big` and `unit` are [`ROOT`] when the row was made without them.
#[derive(Clone, Copy, Debug)]
pub struct Sign {
    pub card: Obj,
    pub name: Obj,
    pub value: Obj,
    pub big: Obj,
    pub unit: Obj,
}

/// A card read as a station's departure sign: a bar in `mark` (a transit line's color, a team's), the name, its
/// value in grey under it, and `big` in [`BIG_FONT`] on the right with a grey `unit` under it ("4" over "min").
/// Empty `big`: no column, the lines take the card's width. Empty `unit`: `big` alone, centred. Change texts with
/// `b.text`; `big` or `unit` going from empty to not is a new row. Composed: no stock screen has it.
pub fn sign_row(
    b: &mut Batch,
    parent: Obj,
    mark: i32,
    name: &str,
    value: &str,
    (big, unit): (&str, &str),
) -> Result<Sign, LvError> {
    let c = card(b, parent)?;
    let m = b.create(Class::Obj, c)?;
    b.size(m, MARK_W, MARK_H)?;
    clear_pads(b, m)?;
    b.style(m, Prop::Radius, 0, MARK_W / 2)?;
    b.style(m, Prop::BgColor, 0, mark)?;
    b.style(m, Prop::BgOpa, 0, 255)?;
    b.flags(m, &[], &[Flag::Clickable, Flag::Scrollable])?;
    b.align(m, Align::LeftMid, MARK_X as i16, 0)?;
    let right = if big.is_empty() { TEXT_X } else { SIGN_W + SIGN_R + 6 };
    let w = CARD_W - MARK_TEXT_X - right;
    let n = line(b, c, name, WHITE, (MARK_TEXT_X, NAME_DY, w))?;
    let v = line(b, c, value, GREY, (MARK_TEXT_X, VALUE_DY + (LINE_H - NOTE_H) as i16 / 2, w))?;
    b.style(v, Prop::TextFont, 0, NOTE_FONT as i32)?;
    let mut s = Sign { card: c, name: n, value: v, big: ROOT, unit: ROOT };
    if big.is_empty() {
        return Ok(s);
    }
    s.big = label(b, c, big, WHITE)?;
    b.style(s.big, Prop::TextFont, 0, BIG_FONT as i32)?;
    b.style(s.big, Prop::TextAlign, 0, 3)?;
    b.size(s.big, SIGN_W, BIG_H)?;
    b.long_mode(s.big, LongMode::Dot)?;
    b.align(s.big, Align::RightMid, -SIGN_R as i16, if unit.is_empty() { 0 } else { UNIT_DY })?;
    if !unit.is_empty() {
        s.unit = label(b, c, unit, GREY)?;
        b.style(s.unit, Prop::TextFont, 0, NOTE_FONT as i32)?;
        b.style(s.unit, Prop::TextAlign, 0, 3)?;
        b.size(s.unit, SIGN_W, NOTE_H)?;
        b.align(s.unit, Align::RightMid, -SIGN_R as i16, UNIT_BELOW)?;
    }
    Ok(s)
}

/// Line box of [`BIG_FONT`], how far `big` sits from the card's middle when a unit goes under it, and the unit's
/// middle below the card's.
const BIG_H: i32 = 60;
const UNIT_DY: i16 = -14;
const UNIT_BELOW: i16 = 30;

/// Draws a [`sign_row`]'s news in `accent` (a train that is due, a line in trouble), or back in its usual colors
/// (`None`): `big` when the row has it, else the grey value.
pub fn set_hot(b: &mut Batch, s: Sign, accent: Option<i32>) -> Result<(), LvError> {
    let (o, usual) = if s.big != ROOT { (s.big, WHITE) } else { (s.value, GREY) };
    ink(b, o, accent.map_or(usual, accent_text))
}

/// Hides a screen's `root` with its scroll `bar`, or shows it again and gives it the crown: the way to a sub-page
/// and back. Leaving a sub-page for good is `b.del(root)`, which takes the bar with it.
pub fn show(b: &mut Batch, (root, bar): (Obj, Obj), on: bool) -> Result<(), LvError> {
    for o in [root, bar] {
        if on { b.flags(o, &[], &[Flag::Hidden])? } else { b.flags(o, &[Flag::Hidden], &[])? }
    }
    if on { b.knob(root) } else { Ok(()) }
}

/// A two-line card with an icon on the left: `icon` is [`ROW_ICON`] square, drawn on [`CARD`]'s color (a
/// `bitmaps/name.png`, SDK `docs/bitmap-assets.md`). At most 8 images live at once, kit buttons' glyphs included.
/// Returns (card, name, value).
pub fn icon_row(
    b: &mut Batch,
    parent: Obj,
    icon: &'static [u16],
    name: &str,
    value: &str,
) -> Result<(Obj, Obj, Obj), LvError> {
    let c = card(b, parent)?;
    let img = b.image(c)?;
    b.set_image(img, icon, ROW_ICON as u16, ROW_ICON as u16)?;
    b.align(img, Align::LeftMid, ICON_X as i16, 0)?;
    let (n, v) = two_lines(b, c, ICON_TEXT_X, name, value, WHITE)?;
    Ok((c, n, v))
}

/// A card that deletes or resets something: its name in the accent, never a filled card; `value` says what goes.
/// Its tap opens a [`confirm`]. Returns the card.
pub fn delete_row(b: &mut Batch, parent: Obj, name: &str, value: &str, accent: i32) -> Result<Obj, LvError> {
    let c = card(b, parent)?;
    two_lines(b, c, TEXT_X, name, value, accent_text(accent))?;
    Ok(c)
}

/// A lower card with a centred name, for Back, Cancel or More at the end of a list. Returns (card, name).
pub fn button_row(b: &mut Batch, parent: Obj, name: &str) -> Result<(Obj, Obj), LvError> {
    let c = card(b, parent)?;
    b.size(c, CARD_W, BUTTON_H)?;
    b.style(c, Prop::Radius, 0, BUTTON_H / 2)?;
    let n = label(b, c, name, WHITE)?;
    b.align(n, Align::Center, 0, 0)?;
    Ok((c, n))
}

/// A transparent block of a list for what can't be tapped.
fn plain(b: &mut Batch, parent: Obj, h: i32) -> Result<Obj, LvError> {
    let o = b.create(Class::Obj, parent)?;
    b.size(o, CARD_W, h)?;
    clear_pads(b, o)?;
    b.style(o, Prop::BgOpa, 0, 0)?;
    b.flags(o, &[], &[Flag::Clickable, Flag::Scrollable])?;
    Ok(o)
}

/// Something to read, not to tap: no card behind it. Returns the value's label.
pub fn fact(b: &mut Batch, parent: Obj, name: &str, value: &str) -> Result<Obj, LvError> {
    let o = plain(b, parent, CARD_H)?;
    Ok(two_lines(b, o, TEXT_X, name, value, WHITE)?.1)
}

/// An explanation in full sentences, grey, wrapped, as high as its text. At most 128 bytes.
pub fn note(b: &mut Batch, parent: Obj, text: &str) -> Result<Obj, LvError> {
    let o = plain(b, parent, CONTENT)?;
    let l = label(b, o, text, GREY)?;
    b.size(l, CARD_W - 2 * TEXT_X, CONTENT)?;
    b.style(l, Prop::TextFont, 0, NOTE_FONT as i32)?;
    b.align(l, Align::TopLeft, TEXT_X as i16, 0)?;
    Ok(l)
}

/// Text to read in a list, white, wrapped, as high as its text: an answer, a message's body. At most 128 bytes a
/// paragraph; a longer text is several. Black behind it, so it covers the time when it scrolls up, as cards do.
/// Returns the label.
pub fn paragraph(b: &mut Batch, parent: Obj, text: &str) -> Result<Obj, LvError> {
    let o = plain(b, parent, CONTENT)?;
    b.style(o, Prop::BgColor, 0, BLACK)?;
    b.style(o, Prop::BgOpa, 0, 255)?;
    let l = label(b, o, text, WHITE)?;
    b.size(l, CARD_W - 2 * TEXT_X, CONTENT)?;
    b.align(l, Align::TopLeft, TEXT_X as i16, 0)?;
    Ok(l)
}

/// Side of a [`message`]'s circle.
pub const MESSAGE_ICON: i32 = 96;

/// The empty state for the top of a list that has rows under it (an error with Try again and Back): a grey circle
/// with a glyph, white text centred under it. [`empty`] is the same on a layer. Returns the text's label.
pub fn message(b: &mut Batch, parent: Obj, g: Glyph, text: &str) -> Result<Obj, LvError> {
    let o = centred(b, parent)?;
    let c = b.create(Class::Obj, o)?;
    b.size(c, MESSAGE_ICON, MESSAGE_ICON)?;
    clear_pads(b, c)?;
    b.style(c, Prop::Radius, 0, stock::CIRCLE)?;
    b.style(c, Prop::BgColor, 0, RAISED)?;
    b.style(c, Prop::BgOpa, 0, 255)?;
    b.flags(c, &[], &[Flag::Clickable, Flag::Scrollable])?;
    icon(b, c, g, RAISED, ICON)?;
    centred_text(b, o, text)
}

/// The column of a [`message`] or a [`busy`]: its children centred, one under the other.
fn centred(b: &mut Batch, parent: Obj) -> Result<Obj, LvError> {
    let o = plain(b, parent, CONTENT)?;
    b.style(o, Prop::PadRow, 0, 16)?;
    b.flex(o, Flow::Column, FlexAlign::Start, FlexAlign::Center, FlexAlign::Center)?;
    Ok(o)
}

fn centred_text(b: &mut Batch, parent: Obj, text: &str) -> Result<Obj, LvError> {
    let l = label(b, parent, text, WHITE)?;
    b.size(l, ASK_W, CONTENT)?;
    b.style(l, Prop::TextAlign, 0, 2)?;
    Ok(l)
}

/// A wait of unknown length: a [`message`] with a turning ring in place of its circle. Turn it with [`turn`].
/// Returns (text, ring).
pub fn busy(b: &mut Batch, parent: Obj, text: &str, accent: i32) -> Result<(Obj, Obj), LvError> {
    let o = centred(b, parent)?;
    let r = ring(b, o, MESSAGE_ICON, 10, 25, accent)?;
    Ok((centred_text(b, o, text)?, r))
}

/// One step of a [`busy`] ring: about ten a second.
pub fn turn(b: &mut Batch, ring: Obj, step: u32) -> Result<(), LvError> {
    b.angles(ring, 0, 360, (step % 12 * 30) as u16)
}

/// The new value when `e` says the user changed `o` (a slider's value, a roller's row).
pub fn changed(e: &Event, o: Obj) -> Option<i32> {
    (e.kind == LV && e.x as u16 == o.0 && e.y == VALUE_CHANGED).then_some(i32::from(e.delta))
}

const VALUE_CHANGED: i16 = 28;

/// The track of a slider, a progress bar and a ring.
fn track(b: &mut Batch, o: Obj, accent: i32) -> Result<(), LvError> {
    for (part, color) in [(0, TRACK), (stock::INDICATOR, accent)] {
        b.style(o, Prop::BgColor, part, color)?;
        b.style(o, Prop::BgOpa, part, 255)?;
        b.style(o, Prop::Radius, part, stock::CIRCLE)?;
    }
    Ok(())
}

/// A card with a slider for a value set by feel (volume, brightness), `min..=max`. Read it with [`changed`] and
/// write the number into the value's label. Returns (value, slider).
pub fn slider_row(
    b: &mut Batch,
    parent: Obj,
    name: &str,
    text: &str,
    (min, max, value): (i32, i32, i32),
    accent: i32,
) -> Result<(Obj, Obj), LvError> {
    let c = card(b, parent)?;
    b.size(c, CARD_W, SLIDER_H)?;
    // the card itself does nothing: only its slider is touched
    b.style(c, Prop::BgColor, stock::PRESSED, CARD)?;
    let (_, v) = two_lines(b, c, TEXT_X + 8, name, text, WHITE)?;
    let s = b.create(Class::Slider, c)?;
    b.size(s, CARD_W - 2 * (TEXT_X + 14), 16)?;
    b.align(s, Align::BottomMid, 0, -26)?;
    b.range(s, min, max)?;
    b.value(s, value, false)?;
    track(b, s, accent)?;
    b.style(s, Prop::BgColor, stock::KNOB, WHITE)?;
    b.style(s, Prop::BgOpa, stock::KNOB, 255)?;
    b.style(s, Prop::Radius, stock::KNOB, stock::CIRCLE)?;
    b.events(s, &[Ev::ValueChanged])?;
    Ok((v, s))
}

/// A progress bar, 0..=100, `w` px wide. Move it with `b.value(bar, percent, true)`.
pub fn progress(b: &mut Batch, parent: Obj, w: i32, percent: i32, accent: i32) -> Result<Obj, LvError> {
    let o = b.create(Class::Bar, parent)?;
    b.size(o, w, 12)?;
    track(b, o, accent)?;
    b.value(o, percent, false)?;
    Ok(o)
}

/// A ring from 12 o'clock, 0..=100, `side` px across and `width` px thick. Move it with `b.value(ring, percent,
/// false)`. It takes no touches.
pub fn ring(b: &mut Batch, parent: Obj, side: i32, width: i32, percent: i32, accent: i32) -> Result<Obj, LvError> {
    let o = b.create(Class::Arc, parent)?;
    b.size(o, side, side)?;
    b.angles(o, 0, 360, 270)?;
    stock::arc(b, o, width)?;
    b.style(o, Prop::ArcColor, 0, TRACK)?;
    b.style(o, Prop::ArcColor, stock::INDICATOR, accent)?;
    b.value(o, percent, false)?;
    b.flags(o, &[], &[Flag::Clickable])?;
    Ok(o)
}

/// A roller of `options` (one per line, 240 bytes at most), row `at` selected, for a [`layer`]: hours and minutes,
/// or a short list of words. Never infinite: those draw at 4-6 fps (SDK `docs/app-guide.md`). Read it with
/// [`changed`]. It takes the crown when made; of two, give it to one with `b.knob`.
pub fn roller(b: &mut Batch, parent: Obj, w: i32, options: &str, at: i32, accent: i32) -> Result<Obj, LvError> {
    let r = b.create(Class::Roller, parent)?;
    b.options(r, options, false)?;
    b.size(r, w, 250)?;
    b.value(r, at, false)?;
    for (p, v) in [
        (Prop::BgOpa, 0),
        (Prop::BorderWidth, 0),
        (Prop::TextColor, GREY),
        (Prop::TextLineSpace, 28),
        (Prop::TextAlign, 2),
    ] {
        b.style(r, p, 0, v)?;
    }
    b.style(r, Prop::BgOpa, stock::SELECTED, 0)?;
    b.style(r, Prop::TextColor, stock::SELECTED, accent_text(accent))?;
    b.style(r, Prop::TextFont, stock::SELECTED, BIG_FONT as i32)?;
    b.events(r, &[Ev::ValueChanged])?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    static ICON: [u16; (ROW_ICON * ROW_ICON) as usize] = [0; (ROW_ICON * ROW_ICON) as usize];

    /// Each component in a batch of its own on a list and on a layer, against the loader's checker, objects kept.
    #[test]
    fn every_component_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
        let mut t = Table::new();
        let mut submit = |b: &mut Batch, what: &str| {
            std::println!("{what}: {} B", b.bytes().len());
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()), "{what}");
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
        };
        let page = titled_list(&mut b, "Title", ACCENT).unwrap();
        submit(&mut b, "titled_list");
        let (other, _, title) = titled_list_and_title(&mut b, "Title", ACCENT).unwrap();
        ink(&mut b, title, WHITE).unwrap();
        b.del(other).unwrap();
        submit(&mut b, "titled_list_and_title, ink");
        let l = page.0;
        icon_row(&mut b, l, &ICON, "Apps", "239 KiB").unwrap();
        submit(&mut b, "icon_row");
        delete_row(&mut b, l, "Delete", "The app and its data", ACCENT).unwrap();
        submit(&mut b, "delete_row");
        button_row(&mut b, l, "Back").unwrap();
        submit(&mut b, "button_row");
        fact(&mut b, l, "Version", "1.2.0").unwrap();
        submit(&mut b, "fact");
        note(&mut b, l, "Open FMC Companion on your phone to allow this.").unwrap();
        submit(&mut b, "note");
        paragraph(&mut b, l, "Mount Everest is the tallest, at 8,849 meters above sea level.").unwrap();
        submit(&mut b, "paragraph");
        message(&mut b, l, Glyph::Alert, "Can't reach your phone. Open FMC Companion.").unwrap();
        submit(&mut b, "message");
        let (_, r) = busy(&mut b, l, "What is the tallest mountain?", ACCENT).unwrap();
        turn(&mut b, r, 13).unwrap();
        submit(&mut b, "busy, turn");
        let (_, s) = slider_row(&mut b, l, "Volume", "40", (0, 100, 40), ACCENT).unwrap();
        submit(&mut b, "slider_row");
        mic_action(&mut b, l, "Tap or hold to talk", ACCENT).unwrap();
        submit(&mut b, "mic_action");
        show(&mut b, page, false).unwrap();
        submit(&mut b, "hide");
        let layer = layer(&mut b).unwrap();
        progress(&mut b, layer, 300, 40, ACCENT).unwrap();
        ring(&mut b, layer, 300, 14, 40, ACCENT).unwrap();
        roller(&mut b, layer, 120, "00\n15\n30\n45", 2, ACCENT).unwrap();
        submit(&mut b, "layer, progress, ring, roller");
        show(&mut b, page, true).unwrap();
        submit(&mut b, "show");
        let p = hpager::<3>(&mut b, 3).unwrap();
        submit(&mut b, "hpager");
        let (on_page, _, title) = titled_list_in(&mut b, p.pages[1], "Belmont", ACCENT).unwrap();
        b.text(title, "Fullerton").unwrap();
        submit(&mut b, "titled_list_in");
        let sr = sign_row(&mut b, on_page, 0xF800, "Howard", "Red, then 9, 17", ("4", "min")).unwrap();
        set_hot(&mut b, sr, Some(ACCENT)).unwrap();
        submit(&mut b, "sign_row");
        let sr = sign_row(&mut b, on_page, 0x001F, "O'Hare", "Blue", ("Due", "")).unwrap();
        assert_eq!(sr.unit, ROOT);
        submit(&mut b, "sign_row, big alone");
        let sr = sign_row(&mut b, on_page, 0x07E0, "Green Line", "Normal service", ("", "")).unwrap();
        assert_eq!(sr.big, ROOT);
        set_hot(&mut b, sr, Some(ACCENT)).unwrap();
        set_hot(&mut b, sr, None).unwrap();
        submit(&mut b, "sign_row, no big");
        let (_, _) = list_in(&mut b, p.pages[2]).unwrap();
        submit(&mut b, "list_in");

        let e = Event { kind: LV, x: s.0 as i16, y: VALUE_CHANGED, delta: 55, ..Event::default() };
        assert_eq!(changed(&e, s), Some(55));
        assert_eq!(changed(&e, l), None);
    }
}

/// Circular text action. Subscribe to press and release on the returned button for a hold gesture.
pub fn round_action(b: &mut Batch, parent: Obj, name: &str, accent: i32) -> Result<(Obj, Obj), LvError> {
    let (button, label) = action_row(b, parent, name, accent)?;
    b.size(button, 164, 164)?;
    b.style(button, Prop::Radius, 0, 82)?;
    Ok((button, label))
}

/// Replace a round action's label with a microphone without replacing the pressed object.
/// Consumes the label. Call once on entry to recording and realign the enlarged 200 px button.
pub fn recording_face(b: &mut Batch, parent: Obj, label: Obj, accent: i32) -> Result<(), LvError> {
    b.del(label)?;
    b.size(parent, 200, 200)?;
    b.style(parent, Prop::Radius, 0, 100)?;
    let color = on_accent(accent);
    for (w, h, y) in [(32, 54, -14), (8, 18, 29), (38, 7, 38)] {
        let part = b.create(Class::Obj, parent)?;
        b.size(part, w, h)?;
        b.align(part, Align::Center, 0, y)?;
        b.style(part, Prop::Radius, 0, w.min(h) / 2)?;
        b.style(part, Prop::BgColor, 0, color)?;
        b.style(part, Prop::BgOpa, 0, 255)?;
        b.style(part, Prop::BorderWidth, 0, 0)?;
        b.flags(part, &[], &[Flag::Clickable, Flag::Scrollable])?;
    }
    let cradle = ring(b, parent, 60, 7, 100, color)?;
    b.angles(cradle, 0, 180, 0)?;
    b.style(cradle, Prop::ArcColor, 0, color)?;
    b.align(cradle, Align::Center, 0, -5)
}

/// The big round microphone of a voice app's first screen: a [`round_action`] with its [`recording_face`], centred in
/// a row of a list, `text` in grey under it (`""` for none). Subscribe the returned button to press and release for
/// a hold gesture.
pub fn mic_action(b: &mut Batch, parent: Obj, text: &str, accent: i32) -> Result<Obj, LvError> {
    let row = plain(b, parent, MIC + if text.is_empty() { CARD_GAP } else { 2 * CARD_GAP + LINE_H })?;
    let (button, label) = round_action(b, row, "", accent)?;
    recording_face(b, button, label, accent)?;
    b.align(button, Align::TopMid, 0, 0)?;
    if !text.is_empty() {
        let l = hint(b, row, text)?;
        b.align(l, Align::BottomMid, 0, 0)?;
    }
    Ok(button)
}

/// A compact button for a fixed bottom action, or one of a pair. Position it with `align`.
pub fn footer_button(b: &mut Batch, parent: Obj, name: &str, paired: bool) -> Result<(Obj, Obj), LvError> {
    let (button, label) = button_row(b, parent, name)?;
    b.size(button, if paired { 146 } else { 200 }, 66)?;
    b.style(button, Prop::Radius, 0, 33)?;
    if paired {
        b.style(label, Prop::TextFont, 0, SMALL_FONT as i32)?;
    }
    Ok((button, label))
}

/// Short secondary instruction in the note font. Position it with `align`.
pub fn hint(b: &mut Batch, parent: Obj, text: &str) -> Result<Obj, LvError> {
    let l = caption(b, parent, text)?;
    b.style(l, Prop::TextFont, 0, NOTE_FONT as i32)?;
    Ok(l)
}
