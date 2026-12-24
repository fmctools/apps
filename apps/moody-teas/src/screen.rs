//! The screens, built from the watch's own parts (`cmf_wp2_app::stock`): the stock pages that swipe sideways, the
//! stock list with its rows for the teas, a ring, labels in the stock fonts and one pill button for the timer. The
//! member card is the same labels around a picture of the QR code.
//!
//! Three pages side by side: the member card, the steep timer, and whether there is a market today. On the page next
//! to the watch face there is one part at a time and no swiping, which belongs to the face there.
//!
//! Each part is built into its page and deleted when the next one takes its place. A batch holds 2 KiB, so the tea
//! list is sent a row at a time through `send`.
//!
//! The only colours that are not the stock ones are the brand's: a mood's own colour on its tea's row, its ring, its
//! pill and its button, the sage of a "Yes", and the member card itself, which is sage, or gold for a gold card, with
//! dark type as on the phone's card.

use crate::card::Card;
use crate::line::Line;
use crate::market::{self, Today};
use time_of_day::HourFormat;
use crate::qr::{self, Grid};
use crate::steep::Phase;
use crate::tea::{BLENDS, Blend, LISTED};
use cmf_wp2_app::lv::*;
use cmf_wp2_app::{Event, stock};
use cmf_wp2_ui::Rgb;

/// The countdown and the answer: the largest stock font.
pub const FONT_CLOCK: u8 = 1;
/// Second lines: a tea's minutes, the water, what is left to a free drink.
pub const FONT_SMALL: u8 = 2;
/// Each opens in a batch of its own: a missing font file stops the batch it is in.
pub const FONTS: [(u8, StockFont); 3] = [(stock::FONT, stock::SYSTEM_FONT), (FONT_CLOCK, StockFont::F48M), (FONT_SMALL, StockFont::F24M)];

/// LVGL 8.3 `LV_EVENT_PRESSED` and `LV_EVENT_CLICKED`.
pub const PRESSED: i16 = 1;
pub const CLICKED: i16 = 7;
/// The loader's status bar (the time) has the top of the screen: nothing of the app starts above this.
const BAR: i16 = 30;
const CENTERED: i32 = 2; // LV_TEXT_ALIGN_CENTER

/// The pages, left to right.
pub const CARD: usize = 0;
pub const TIMER: usize = 1;
const MARKET: usize = 2;
const PARTS: usize = 3;

const SAGE: Rgb = Rgb(125, 152, 142);
/// The type on the sage card.
const SAGE_INK: Rgb = Rgb(33, 36, 35);
/// The gold card of the phone app and the Wallet pass, and its type.
const GOLD: Rgb = Rgb(189, 168, 122);
const GOLD_INK: Rgb = Rgb(42, 41, 39);
/// The dark track of a ring.
const TRACK: i32 = 0x2124;

/// A dark module of the code is this many pixels wide: 0.47 mm on this screen. The card of the first version had 8.
const MODULE: usize = 6;
/// The picture of the code, without its white margin: the paper behind it is the margin.
pub const CODE_SIDE: usize = qr::SIDE * MODULE;
pub const CODE_PIXELS: usize = CODE_SIDE * CODE_SIDE;
const PAPER: i32 = (qr::SIDE as i32 + 4) * MODULE as i32;

/// The member card from the top: the mark, the name, the tier, the code on its paper, the leaves, what is left.
#[cfg(test)]
const MARK_SIDE: i32 = 56;
const MARK_Y: i16 = BAR;
const NAME_Y: i16 = 82;
const STATUS_Y: i16 = 120;
const PAPER_Y: i16 = 156;
const LEAVES_Y: i16 = 322;
const TO_GO_Y: i16 = 362;
const UNDER_W: i32 = 290;
/// The two lines of a watch with no card.
const NOBODY: (i32, i32) = (340, 64);

/// A going steep from the top: the mood in its pill, the tea, the water, the ring, the button.
const MOOD_Y: i16 = BAR;
const MOOD_W: i32 = 164;
const MOOD_H: i32 = 36;
const TEA_Y: i16 = 68;
const WATER_Y: i16 = 100;
const RING: i32 = 220;
const RING_DOWN: i16 = 20;
const BUTTON_W: i32 = 190;
const BUTTON_H: i32 = 64;
const BUTTON_UP: i32 = 24;

/// The timer above the tea list: the tea last steeped, a smaller ring, its button. The first row shows under it.
const TOP_PAD: i32 = 36;
const TOP_H: i32 = 320;
const TOP_RING: i32 = 200;
const TOP_RING_Y: i16 = 44;
const TOP_BUTTON_W: i32 = 170;
const TOP_BUTTON_H: i32 = 56;
const TOP_BUTTON_Y: i16 = 256;
/// A tea's row: its name over its mood and minutes, the mood's colour at its left end.
const TEA_H: i32 = 104;
const TEA_PAD: i32 = 30;

/// The market page from the top: the question, the answer in its pill, two lines about the market.
const ASKED_Y: i16 = 70;
const ANSWER_Y: i16 = 114;
const ANSWER_W: i32 = 190;
const ANSWER_H: i32 = 92;
const FIRST_Y: i16 = 226;
const SECOND_Y: i16 = 300;
const SECOND_Y_AFTER_ONE_LINE: i16 = 274;

/// The question on the card's page when the phone sent another member's card: a line, two lines, two buttons.
const SWITCH_Y: i16 = 84;
const WHY_Y: i16 = 132;
const WHY: (i32, i32) = (340, 64);
const CHOICE: (i32, i32) = (230, 64);
const YES_Y: i16 = 218;
const NO_Y: i16 = 298;

/// What the timer page shows, with the parts a touch or a second changes.
#[derive(Clone, Copy)]
enum Steeper {
    /// The list: a row a tea, in the order of [`LISTED`], under the button that starts the tea last steeped.
    Teas { rows: [Obj; BLENDS.len()], start: Option<Obj> },
    Going { ring: Obj, clock: Obj, button: Obj },
}

/// What a touch means.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tap {
    /// This tea of [`BLENDS`], on the list.
    Tea(u8),
    /// The timer's one button: start, stop, or put a finished steep away.
    Button,
    /// The card the phone sent takes the place of the one here.
    Switch,
    /// The card here stays.
    Keep,
}

pub struct Screen {
    /// None on the page next to the watch face.
    pager: Option<stock::HPager<PARTS>>,
    parts: [Option<Obj>; PARTS],
    steeper: Option<Steeper>,
    /// The two buttons of the question about another member's card, while it is asked: switch, keep.
    asking: Option<(Obj, Obj)>,
}

fn fill(color: Rgb) -> i32 {
    i32::from(color.rgb565())
}

/// Black or white, whichever reads better on `fill`.
fn on(fill: Rgb) -> i32 {
    let light = 299 * i32::from(fill.0) + 587 * i32::from(fill.1) + 114 * i32::from(fill.2);
    if light > 90_000 { stock::BLACK } else { stock::WHITE }
}

/// A full screen that does not scroll.
fn plain(b: &mut Batch, parent: Obj) -> Result<Obj, LvError> {
    let page = b.create(Class::Obj, parent)?;
    b.size(page, stock::SCREEN, stock::SCREEN)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa] {
        b.style(page, p, 0, 0)?;
    }
    b.flags(page, &[], &[Flag::Scrollable])?;
    Ok(page)
}

/// One centered line `wide` px at most, ending in dots when the text is longer.
fn line(b: &mut Batch, parent: Obj, at: (Align, i16), wide: i32, font: u8, color: i32, text: &str) -> Result<Obj, LvError> {
    let label = b.create(Class::Label, parent)?;
    let high = match font {
        FONT_SMALL => 30,
        _ => 40,
    };
    b.size(label, wide, high)?;
    b.align(label, at.0, 0, at.1)?;
    b.style(label, Prop::TextAlign, 0, CENTERED)?;
    b.style(label, Prop::TextFont, 0, i32::from(font))?;
    b.style(label, Prop::TextColor, 0, color)?;
    b.long_mode(label, LongMode::Dot)?;
    b.text(label, text)?;
    Ok(label)
}

/// A ring that shows and takes no touch: `color` over `track`, from the top.
fn ring(b: &mut Batch, parent: Obj, side: i32, width: i32, color: Rgb, track: i32, value: i32) -> Result<Obj, LvError> {
    let ring = b.create(Class::Arc, parent)?;
    b.size(ring, side, side)?;
    b.align(ring, Align::Center, 0, 0)?;
    b.flags(ring, &[], &[Flag::Clickable])?;
    b.angles(ring, 0, 360, 270)?;
    stock::arc(b, ring, width)?;
    b.style(ring, Prop::ArcColor, 0, track)?;
    b.style(ring, Prop::ArcColor, stock::INDICATOR, fill(color))?;
    b.value(ring, value.clamp(0, 100), false)?;
    Ok(ring)
}

fn minutes(blend: &Blend) -> Line {
    let (short, long) = blend.minutes;
    let line = Line::new().number(u32::from(short));
    if short == long { line.text(" min") } else { line.text(" to ").number(u32::from(long)).text(" min") }
}

// the stock fonts have no degree sign
fn water(blend: &Blend) -> Line {
    let (cool, hot) = blend.water;
    let line = Line::new().number(u32::from(cool));
    if cool == hot { line.text(" F water") } else { line.text(" to ").number(u32::from(hot)).text(" F") }
}

/// The ring of a steep: how much of its longest time has gone.
fn gone(blend: &Blend, phase: Phase, left: u32) -> i32 {
    if phase == Phase::Done {
        return 100;
    }
    let whole = blend.longest().max(1);
    (whole.saturating_sub(left) * 100 / whole) as i32
}

/// Centered lines `wide` px at most, wrapped into the `high` px they have.
fn lines(b: &mut Batch, parent: Obj, at: (Align, i16), (wide, high): (i32, i32), font: u8, color: i32, text: &str) -> Result<Obj, LvError> {
    let label = b.create(Class::Label, parent)?;
    b.size(label, wide, high)?;
    b.align(label, at.0, 0, at.1)?;
    b.style(label, Prop::TextAlign, 0, CENTERED)?;
    b.style(label, Prop::TextFont, 0, i32::from(font))?;
    b.style(label, Prop::TextColor, 0, color)?;
    b.long_mode(label, LongMode::Wrap)?;
    b.text(label, text)?;
    Ok(label)
}

/// A pill in `color` with `text` on it in `font`. It takes no touch until it is given events.
fn pill(b: &mut Batch, parent: Obj, at: (Align, i16), (wide, high): (i32, i32), color: i32, ink: i32, font: u8, text: &str) -> Result<Obj, LvError> {
    let pill = b.create(Class::Obj, parent)?;
    b.size(pill, wide, high)?;
    b.align(pill, at.0, 0, at.1)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth] {
        b.style(pill, p, 0, 0)?;
    }
    b.style(pill, Prop::Radius, 0, high / 2)?;
    b.style(pill, Prop::BgColor, 0, color)?;
    b.style(pill, Prop::BgOpa, 0, 255)?;
    b.flags(pill, &[], &[Flag::Scrollable, Flag::Clickable])?;
    let label = b.create(Class::Label, pill)?;
    b.align(label, Align::Center, 0, 0)?;
    b.style(label, Prop::TextFont, 0, i32::from(font))?;
    b.style(label, Prop::TextColor, 0, ink)?;
    b.text(label, text)?;
    Ok(pill)
}

/// A button: a pill in `color` that tells of its press and its click.
fn button(b: &mut Batch, parent: Obj, at: (Align, i16), size: (i32, i32), color: Rgb, text: &str) -> Result<Obj, LvError> {
    let button = pill(b, parent, at, size, fill(color), on(color), stock::FONT, text)?;
    b.style(button, Prop::BgColor, stock::PRESSED, fill(color.scale(820)))?;
    b.flags(button, &[Flag::Clickable], &[])?;
    b.events(button, TOUCHES)?;
    Ok(button)
}

/// What a part that can be tapped tells the app: the press, so that a click counts only for the part the finger
/// went down on, with nothing between (`main.rs`, `click`). The watch itself sends no click for a finger that has
/// started a swipe or a scroll.
const TOUCHES: &[Ev] = &[Ev::Pressed, Ev::Clicked];

/// Paints the code's modules into `pixels`, [`CODE_SIDE`] a side, black on white.
pub fn code(grid: &Grid, pixels: &mut [u16; CODE_PIXELS]) {
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (i % CODE_SIDE / MODULE, i / CODE_SIDE / MODULE);
        *pixel = if grid[y] >> x & 1 == 1 { 0x0000 } else { 0xFFFF };
    }
}

impl Screen {
    /// The three pages, still empty.
    pub fn pages(b: &mut Batch) -> Result<Screen, LvError> {
        Ok(Screen { pager: Some(stock::hpager::<PARTS>(b, PARTS)?), parts: [None; PARTS], steeper: None, asking: None })
    }

    /// For the page next to the watch face: one part at a time.
    pub fn single() -> Screen {
        Screen { pager: None, parts: [None; PARTS], steeper: None, asking: None }
    }

    /// Makes room for `part`: what it showed goes, and without pages every other part goes too. Gives where it is
    /// built.
    fn room(&mut self, b: &mut Batch, part: usize) -> Result<Obj, LvError> {
        for other in 0..PARTS {
            if other != part && self.pager.is_some() {
                continue;
            }
            if let Some(old) = self.parts[other].take() {
                if other == TIMER {
                    self.steeper = None;
                }
                if other == CARD {
                    self.asking = None;
                }
                b.del(old)?;
            }
        }
        Ok(self.pager.map_or(ROOT, |pager| pager.pages[part]))
    }

    /// The member card, in the brand's sage or in gold for a gold card: the mark, the name (a gold member's picked
    /// title), the tier, the code to scan as small as it stays easy to read, the leaves, and a ring that fills
    /// toward the next free drink once the phone has said how many leaves one takes. `pixels` holds the code's
    /// picture (see [`code`]), `mark` the brand's mark with its side. Without a card: what to tap on the phone to
    /// put one here, in the words of the phone app's own button.
    pub fn card(&mut self, b: &mut Batch, card: Option<&Card>, pixels: Option<&'static [u16]>, mark: Option<(&'static [u16], u16)>) -> Result<(), LvError> {
        let parent = self.room(b, CARD)?;
        let page = plain(b, parent)?;
        self.parts[CARD] = Some(page);
        let Some(card) = card else {
            line(b, page, (Align::Center, -50), 360, stock::FONT, stock::WHITE, "Moody Teas")?;
            lines(b, page, (Align::Center, 24), NOBODY, FONT_SMALL, stock::GREY, "On your phone, tap\nAdd to my CMF watch")?;
            return Ok(());
        };
        let (paint, ink) = if card.gold { (GOLD, GOLD_INK) } else { (SAGE, SAGE_INK) };
        b.style(page, Prop::BgColor, 0, fill(paint))?;
        b.style(page, Prop::BgOpa, 0, 255)?;
        let way = match (card.ready(), card.leaves_to_go(), card.goal) {
            (Some(_), ..) => 100,
            (None, Some(to_go), Some(goal)) if goal > 0 => (u64::from(goal - to_go.min(goal)) * 100 / u64::from(goal)) as i32,
            _ => 0,
        };
        ring(b, page, stock::SCREEN - 8, 8, ink, fill(paint.scale(800)), way)?;
        if let Some((pixels, side)) = mark {
            let picture = b.image(page)?;
            b.set_image(picture, pixels, side, side)?;
            b.align(picture, Align::TopMid, 0, MARK_Y)?;
        }
        let name = card.name.as_str();
        line(b, page, (Align::TopMid, NAME_Y), 270, stock::FONT, fill(ink), if name.is_empty() { "Moody Teas" } else { name })?;
        let status = card.status.as_str();
        if !status.is_empty() {
            line(b, page, (Align::TopMid, STATUS_Y), 300, FONT_SMALL, fill(ink), status)?;
        }
        let paper = b.create(Class::Obj, page)?;
        b.size(paper, PAPER, PAPER)?;
        b.align(paper, Align::TopMid, 0, PAPER_Y)?;
        for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth] {
            b.style(paper, p, 0, 0)?;
        }
        b.style(paper, Prop::Radius, 0, 14)?;
        b.style(paper, Prop::BgColor, 0, stock::WHITE)?;
        b.style(paper, Prop::BgOpa, 0, 255)?;
        b.flags(paper, &[], &[Flag::Scrollable, Flag::Clickable])?;
        if let Some(pixels) = pixels {
            let picture = b.image(paper)?;
            b.set_image(picture, pixels, CODE_SIDE as u16, CODE_SIDE as u16)?;
            b.align(picture, Align::Center, 0, 0)?;
        }
        if let Some(n) = card.leaves {
            let leaves = Line::new().number(n).text(if n == 1 { " leaf" } else { " leaves" });
            line(b, page, (Align::TopMid, LEAVES_Y), 270, stock::FONT, fill(ink), leaves.as_str())?;
        }
        let under = match (card.ready(), card.leaves_to_go()) {
            (Some(1), _) => Some(Line::new().text("Free drink ready")),
            (Some(drinks), _) => Some(Line::new().number(drinks).text(" free drinks ready")),
            (None, Some(to_go)) => Some(Line::new().number(to_go).text(" to a free drink")),
            (None, None) => None,
        };
        if let Some(under) = under {
            line(b, page, (Align::TopMid, TO_GO_Y), UNDER_W, FONT_SMALL, fill(ink), under.as_str())?;
        }
        Ok(())
    }

    /// On the card's page while the phone has sent another member's card: whether that one takes the place of the
    /// card here. Nothing of either card shows.
    pub fn ask(&mut self, b: &mut Batch) -> Result<(), LvError> {
        let parent = self.room(b, CARD)?;
        let page = plain(b, parent)?;
        self.parts[CARD] = Some(page);
        line(b, page, (Align::TopMid, SWITCH_Y), 300, stock::FONT, stock::WHITE, "Switch card?")?;
        lines(b, page, (Align::TopMid, WHY_Y), WHY, FONT_SMALL, stock::GREY, "Your phone has another member's card")?;
        let switch = button(b, page, (Align::TopMid, YES_Y), CHOICE, SAGE, "Switch")?;
        let keep = button(b, page, (Align::TopMid, NO_Y), CHOICE, Rgb(0x29, 0x2D, 0x31), "Keep this one")?;
        self.asking = Some((switch, keep));
        Ok(())
    }

    /// The timer with no steep going: the tea last steeped with a button to start it again, and under it every tea
    /// by name, each with its mood and minutes. A touch on a tea starts its steep. `send` takes each finished part
    /// to the watch.
    pub fn teas(&mut self, b: &mut Batch, picked: Option<u8>, send: &mut impl FnMut(&mut Batch) -> Result<(), LvError>) -> Result<(), LvError> {
        let parent = self.room(b, TIMER)?;
        // the stock list page, in a page of the pager
        let page = b.create(Class::Obj, parent)?;
        self.parts[TIMER] = Some(page);
        b.size(page, stock::SCREEN, stock::SCREEN)?;
        for p in [Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::Radius, Prop::BgOpa] {
            b.style(page, p, 0, 0)?;
        }
        b.style(page, Prop::PadTop, 0, TOP_PAD)?;
        b.style(page, Prop::PadBottom, 0, stock::SCREEN - stock::TITLE_Y - stock::ROW_H)?;
        b.style(page, Prop::PadRow, 0, stock::ROW_GAP)?;
        b.flex(page, Flow::Column, FlexAlign::Start, FlexAlign::Center, FlexAlign::Start)?;
        b.scroll_bar(page)?;
        b.knob(page)?;
        let top = b.create(Class::Obj, page)?;
        b.size(top, stock::ROW_W, TOP_H)?;
        for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa] {
            b.style(top, p, 0, 0)?;
        }
        b.flags(top, &[], &[Flag::Scrollable])?;
        let tea = picked.and_then(|blend| BLENDS.get(usize::from(blend)));
        line(b, top, (Align::TopMid, 6), 250, FONT_SMALL, stock::WHITE, tea.map_or("Steep timer", |tea| tea.name))?;
        let round = ring(b, top, TOP_RING, 10, tea.map_or(Rgb(0x21, 0x24, 0x21), |tea| tea.mood.fill()), TRACK, 0)?;
        b.align(round, Align::TopMid, 0, TOP_RING_Y)?;
        let clock = b.create(Class::Label, round)?;
        b.align(clock, Align::Center, 0, -12)?;
        b.style(clock, Prop::TextFont, 0, i32::from(FONT_CLOCK))?;
        b.text(clock, Line::new().clock(tea.map_or(0, Blend::longest)).as_str())?;
        let word = tea.map_or(Line::new().text("Pick a tea"), minutes);
        line(b, round, (Align::Center, 36), 150, FONT_SMALL, stock::GREY, word.as_str())?;
        let start = match tea {
            Some(tea) => Some(button(b, top, (Align::TopMid, TOP_BUTTON_Y), (TOP_BUTTON_W, TOP_BUTTON_H), tea.mood.fill(), "Start")?),
            None => None,
        };
        send(b)?;
        let mut rows = [page; BLENDS.len()];
        for (row, &blend) in rows.iter_mut().zip(&LISTED) {
            let tea = &BLENDS[usize::from(blend)];
            *row = stock::card(b, page, TEA_H)?;
            for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight] {
                b.style(*row, p, 0, 0)?;
            }
            b.style(*row, Prop::BgColor, stock::PRESSED, stock::ROW_PRESSED)?;
            b.events(*row, TOUCHES)?;
            let mood = b.create(Class::Obj, *row)?;
            b.size(mood, 8, 56)?;
            b.align(mood, Align::LeftMid, 24, 0)?;
            b.style(mood, Prop::BorderWidth, 0, 0)?;
            b.style(mood, Prop::Radius, 0, 4)?;
            b.style(mood, Prop::BgColor, 0, fill(tea.mood.fill()))?;
            b.style(mood, Prop::BgOpa, 0, 255)?;
            let wide = stock::ROW_W - 2 * TEA_PAD;
            let name = line(b, *row, (Align::TopMid, 14), wide, stock::FONT, stock::WHITE, tea.name)?;
            let about = Line::new().text(tea.mood.name()).text(", ").text(minutes(tea).as_str());
            let time = line(b, *row, (Align::BottomMid, -12), wide, FONT_SMALL, stock::GREY, about.as_str())?;
            // a touch on what is in the row is a touch on the row
            for inside in [mood, name, time] {
                b.flags(inside, &[], &[Flag::Clickable, Flag::Scrollable])?;
            }
            send(b)?;
        }
        self.steeper = Some(Steeper::Teas { rows, start });
        Ok(())
    }

    /// A steep that is going or done: the mood in its colour, the tea, the water, and the ring and the button in the
    /// mood's colour.
    pub fn going(&mut self, b: &mut Batch, blend: &Blend, phase: Phase, left: u32) -> Result<(), LvError> {
        let parent = self.room(b, TIMER)?;
        let page = plain(b, parent)?;
        self.parts[TIMER] = Some(page);
        let color = blend.mood.fill();
        let (word, action) = match phase {
            Phase::Steeping => ("Steeping", "Stop"),
            Phase::Ready => ("Ready", "Stop"),
            Phase::Done => ("Done", "OK"),
        };
        pill(b, page, (Align::TopMid, MOOD_Y), (MOOD_W, MOOD_H), fill(color), on(color), FONT_SMALL, blend.mood.name())?;
        line(b, page, (Align::TopMid, TEA_Y), 270, FONT_SMALL, stock::WHITE, blend.name)?;
        line(b, page, (Align::TopMid, WATER_Y), 300, FONT_SMALL, stock::GREY, water(blend).as_str())?;
        let ring = ring(b, page, RING, 12, color, TRACK, gone(blend, phase, left))?;
        b.align(ring, Align::Center, 0, RING_DOWN)?;
        let clock = b.create(Class::Label, ring)?;
        b.align(clock, Align::Center, 0, -12)?;
        b.style(clock, Prop::TextFont, 0, i32::from(FONT_CLOCK))?;
        b.text(clock, Line::new().clock(left).as_str())?;
        line(b, ring, (Align::Center, 38), 170, FONT_SMALL, stock::WHITE, word)?;
        let button = button(b, page, (Align::BottomMid, -(BUTTON_UP as i16)), (BUTTON_W, BUTTON_H), color, action)?;
        self.steeper = Some(Steeper::Going { ring, clock, button });
        Ok(())
    }

    /// A second of a steep went by: the clock and the ring.
    pub fn second(&self, b: &mut Batch, blend: &Blend, phase: Phase, left: u32) -> Result<(), LvError> {
        let Some(Steeper::Going { ring, clock, .. }) = self.steeper else { return Ok(()) };
        b.text(clock, Line::new().clock(left).as_str())?;
        b.value(ring, gone(blend, phase, left), false)
    }

    /// Whether Moody Teas is at a market today: yes with the market and its hours, no with the next one, or that
    /// the phone has to say first.
    pub fn market(&mut self, b: &mut Batch, today: Today, format: HourFormat) -> Result<(), LvError> {
        let parent = self.room(b, MARKET)?;
        let page = plain(b, parent)?;
        self.parts[MARKET] = Some(page);
        if today == Today::Unknown {
            line(b, page, (Align::Center, -34), 360, stock::FONT, stock::WHITE, "Markets")?;
            line(b, page, (Align::Center, 22), 380, FONT_SMALL, stock::GREY, "Open Moody Teas on your phone")?;
            return Ok(());
        }
        line(b, page, (Align::TopMid, ASKED_Y), 300, FONT_SMALL, stock::GREY, "At a market today?")?;
        let answer = (Align::TopMid, ANSWER_Y);
        match today {
            Today::Yes(stop) => {
                pill(b, page, answer, (ANSWER_W, ANSWER_H), fill(SAGE), fill(SAGE_INK), FONT_CLOCK, "Yes")?;
                lines(b, page, (Align::TopMid, FIRST_Y), (330, 64), FONT_SMALL, stock::WHITE, stop.name.as_str())?;
                if let Some(hours) = market::hours(stop, format) {
                    line(b, page, (Align::TopMid, SECOND_Y), 340, stock::FONT, stock::WHITE, hours.as_str())?;
                }
            }
            Today::No(next) => {
                pill(b, page, answer, (ANSWER_W, ANSWER_H), stock::ROW_BG, stock::WHITE, FONT_CLOCK, "No")?;
                if let Some(stop) = next {
                    let when = Line::new().text("Next: ").text(market::when(stop.day).as_str());
                    line(b, page, (Align::TopMid, FIRST_Y), 340, stock::FONT, stock::WHITE, when.as_str())?;
                    lines(b, page, (Align::TopMid, SECOND_Y_AFTER_ONE_LINE), (330, 64), FONT_SMALL, stock::GREY, stop.name.as_str())?;
                }
            }
            Today::Unknown => {}
        }
        Ok(())
    }

    /// What a click on the part with this handle means.
    pub fn tap(&self, handle: i16) -> Option<Tap> {
        let is = |obj: Obj| i32::from(obj.0) == i32::from(handle);
        if let Some((switch, keep)) = self.asking {
            if is(switch) || is(keep) {
                return Some(if is(switch) { Tap::Switch } else { Tap::Keep });
            }
        }
        match self.steeper? {
            Steeper::Teas { start, .. } if start.is_some_and(is) => Some(Tap::Button),
            Steeper::Teas { rows, .. } => rows.iter().position(|&row| is(row)).map(|place| Tap::Tea(LISTED[place])),
            Steeper::Going { button, .. } => is(button).then_some(Tap::Button),
        }
    }

    /// For every event: the page the swiping settled on, if this says so.
    pub fn settled(&mut self, event: &Event) -> Option<usize> {
        self.pager.as_mut()?.event(event)
    }

    /// Brings `page` up: gliding, or at once.
    pub fn show(&mut self, b: &mut Batch, page: usize, glide: bool) -> Result<(), LvError> {
        match &mut self.pager {
            Some(pager) if glide => pager.go(b, page),
            Some(pager) => pager.jump(b, page),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::card::tests::test;
    use crate::tea::MOODS;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    /// The watch's side of the batches: every one is checked as the loader checks it, then taken.
    struct Watch {
        table: Table,
        fonts: u8,
        most: usize,
    }

    impl Watch {
        /// As the app starts: the three fonts, each in its own batch, then the theme.
        fn started() -> (Batch, Watch) {
            let mut b = Batch::with_buf(Box::leak(Box::new([0; BUF])));
            let mut watch = Watch { table: Table::new(), fonts: 0, most: 0 };
            for (slot, font) in FONTS {
                b.font(slot, font).unwrap();
                watch.take(&mut b).unwrap();
                watch.fonts |= 1 << slot;
            }
            stock::theme(&mut b).unwrap();
            watch.take(&mut b).unwrap();
            (b, watch)
        }

        fn take(&mut self, b: &mut Batch) -> Result<(), LvError> {
            assert_eq!(lvcmd::validate(b.bytes(), &self.table, self.fonts), Ok(()));
            for record in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut self.table, &record.unwrap());
            }
            self.most = self.most.max(b.bytes().len());
            b.clear();
            Ok(())
        }
    }

    #[test]
    fn every_part_is_one_the_loader_takes_and_each_follows_any_other() {
        let (mut b, mut watch) = Watch::started();
        let jordan = test(Some(245), Some(100), "Jordan");
        static PIXELS: [u16; CODE_PIXELS] = [0; CODE_PIXELS];
        static MARK: [u16; (MARK_SIDE * MARK_SIDE) as usize] = [0; (MARK_SIDE * MARK_SIDE) as usize];
        let markets = crate::market::tests::sent();
        let from = crate::market::tests::day(2026, 12, 18);
        for paged in [true, false] {
            let mut screen = if paged { Screen::pages(&mut b).unwrap() } else { Screen::single() };
            for round in 0..3 {
                let send = &mut |b: &mut Batch| watch.take(b);
                let gold = crate::card::tests::member(245, 100, "Tea Princess", "Legend", round == 1);
                screen.card(&mut b, Some(&gold), Some(&PIXELS), Some((&MARK, MARK_SIDE as u16))).unwrap();
                send(&mut b).unwrap();
                screen.card(&mut b, Some(&jordan), None, None).unwrap();
                send(&mut b).unwrap();
                screen.card(&mut b, None, None, None).unwrap();
                send(&mut b).unwrap();
                // the question about another member's card, with the timer's part there or not
                screen.ask(&mut b).unwrap();
                send(&mut b).unwrap();
                let (switch, keep) = screen.asking.unwrap();
                assert_eq!((screen.tap(switch.0 as i16), screen.tap(keep.0 as i16)), (Some(Tap::Switch), Some(Tap::Keep)));
                for whole in [100, 300] {
                    screen.card(&mut b, Some(&test(Some(whole), Some(100), "Jordan")), Some(&PIXELS), None).unwrap();
                    send(&mut b).unwrap();
                }
                assert_eq!((screen.asking, screen.tap(switch.0 as i16) == Some(Tap::Switch)), (None, false), "the card took the question's place");
                for picked in [None, Some(4), Some(200)] {
                    screen.teas(&mut b, picked, send).unwrap();
                    send(&mut b).unwrap();
                    let Some(Steeper::Teas { rows, start }) = screen.steeper else { panic!() };
                    assert_eq!(start.is_some(), picked == Some(4));
                    assert_eq!(screen.tap(rows[0].0 as i16), Some(Tap::Tea(18)), "AmmuniTea is first by name");
                    assert_eq!(screen.tap(rows[22].0 as i16), Some(Tap::Tea(5)));
                    assert_eq!(start.and_then(|start| screen.tap(start.0 as i16)), start.map(|_| Tap::Button));
                    assert_eq!(screen.tap(0), None);
                }
                for (phase, left) in [(Phase::Steeping, 100), (Phase::Ready, 40), (Phase::Done, 0)] {
                    screen.going(&mut b, &BLENDS[4], phase, left).unwrap();
                    send(&mut b).unwrap();
                    screen.second(&mut b, &BLENDS[4], phase, left).unwrap();
                    send(&mut b).unwrap();
                    let Some(Steeper::Going { ring, button, .. }) = screen.steeper else { panic!() };
                    assert_eq!((screen.tap(button.0 as i16), screen.tap(ring.0 as i16)), (Some(Tap::Button), None));
                }
                for day in [from - 1, from, from + 2, from + 3] {
                    for format in [HourFormat::Twelve, HourFormat::TwentyFour] {
                        screen.market(&mut b, markets.today(day), format).unwrap();
                        send(&mut b).unwrap();
                    }
                }
                for (page, glide) in [(TIMER, true), (MARKET, false), (CARD, false)] {
                    screen.show(&mut b, page, glide).unwrap();
                    send(&mut b).unwrap();
                }
                // with pages every part stays; without, the last one built is alone
                assert_eq!(screen.parts.iter().flatten().count(), if paged { PARTS } else { 1 });
                assert_eq!(screen.steeper.is_some(), paged);
            }
            // room for the next way of showing: the pager goes with all its pages
            match screen.pager {
                Some(pager) => b.del(pager.obj).unwrap(),
                None => b.del(screen.parts[MARKET].unwrap()).unwrap(),
            }
            watch.take(&mut b).unwrap();
        }
        std::println!("largest batch {} B of {BUF}", watch.most);
    }

    #[test]
    fn the_ring_fills_as_the_steep_goes() {
        let tea = &BLENDS[0];
        let whole = tea.longest();
        assert_eq!(gone(tea, Phase::Steeping, whole), 0);
        assert_eq!(gone(tea, Phase::Steeping, whole / 2), 50);
        assert_eq!(gone(tea, Phase::Ready, 1), 99);
        assert_eq!(gone(tea, Phase::Done, 0), 100);
    }

    #[test]
    fn the_code_is_painted_module_by_module() {
        let grid = qr::encode(crate::card::tests::TEST).unwrap();
        let mut pixels = Box::new([0u16; CODE_PIXELS]);
        code(&grid, &mut pixels);
        for (y, row) in grid.iter().enumerate() {
            for x in 0..qr::SIDE {
                let dark = row >> x & 1 == 1;
                for (dx, dy) in [(0, 0), (MODULE - 1, MODULE - 1)] {
                    assert_eq!(pixels[(y * MODULE + dy) * CODE_SIDE + x * MODULE + dx] == 0, dark, "module {x},{y}");
                }
            }
        }
    }

    #[test]
    fn what_is_written_fits_where_it_goes() {
        // widths in the stock fonts are the watch's to say; these keep the longest words inside the lines' room
        assert!(BLENDS.iter().all(|blend| blend.name.len() <= 24), "a tea's name on its row");
        assert!(MOODS.iter().all(|mood| mood.name().len() <= 10), "a mood in its pill");
        // the round screen at the lines' heights: half its width there, less a margin
        fn half(top: i32, bottom: i32) -> i32 {
            let far = (top - 233).abs().max((bottom - 233).abs());
            ((233 * 233 - far * far).max(0) as f64).sqrt() as i32 - 6
        }
        let line = |y: i16, high: i32| half(i32::from(y), i32::from(y) + high);
        assert!(MARK_SIDE / 2 <= line(MARK_Y, MARK_SIDE) && 270 / 2 <= line(NAME_Y, 40) && 300 / 2 <= line(STATUS_Y, 30), "the card's top");
        assert!(270 / 2 <= line(LEAVES_Y, 40) && UNDER_W / 2 <= line(TO_GO_Y, 30), "the card's leaves");
        // the status bar's 30 px at the top are the loader's
        for top in [MARK_Y, MOOD_Y, SWITCH_Y, ASKED_Y, TOP_PAD as i16] {
            assert!(top >= BAR, "{top}");
        }
        // a watch with no card, and the question about another member's card
        assert!(NOBODY.0 / 2 <= half(233 + 24 - NOBODY.1 / 2, 233 + 24 + NOBODY.1 / 2) && 233 - 50 + 20 <= 233 + 24 - NOBODY.1 / 2, "what to tap on the phone");
        assert!(300 / 2 <= line(SWITCH_Y, 40) && WHY.0 / 2 <= line(WHY_Y, WHY.1) && CHOICE.0 / 2 <= line(YES_Y, CHOICE.1) && CHOICE.0 / 2 <= line(NO_Y, CHOICE.1), "the question");
        assert!(i32::from(SWITCH_Y) + 40 <= i32::from(WHY_Y) && i32::from(WHY_Y) + WHY.1 <= i32::from(YES_Y) && i32::from(YES_Y) + CHOICE.1 < i32::from(NO_Y), "nothing over another");
        let paper = i32::from(PAPER_Y);
        assert!(i32::from(STATUS_Y) + 30 <= paper && paper + PAPER <= i32::from(LEAVES_Y), "the code between the tier and the leaves");
        assert!(i32::from(MARK_Y) + MARK_SIDE <= i32::from(NAME_Y) + 4 && i32::from(LEAVES_Y) + 40 <= i32::from(TO_GO_Y) + 2, "nothing over another");
        // a going steep
        assert!(MOOD_W / 2 <= line(MOOD_Y, MOOD_H) && 270 / 2 <= line(TEA_Y, 30) && 300 / 2 <= line(WATER_Y, 30), "the mood, the tea and the water");
        let ring_top = 233 + i32::from(RING_DOWN) - RING / 2;
        assert!(i32::from(MOOD_Y) + MOOD_H <= i32::from(TEA_Y) && i32::from(TEA_Y) + 30 <= i32::from(WATER_Y) + 2 && i32::from(WATER_Y) + 30 <= ring_top, "nothing over another");
        assert!(BUTTON_W / 2 <= half(466 - BUTTON_UP - BUTTON_H, 466 - BUTTON_UP), "the button");
        assert!(ring_top + RING < 466 - BUTTON_UP - BUTTON_H, "the button under the ring");
        // the timer over the list
        let top = |y: i16, high: i32| half(TOP_PAD + i32::from(y), TOP_PAD + i32::from(y) + high);
        assert!(250 / 2 <= top(6, 30) && TOP_BUTTON_W / 2 <= top(TOP_BUTTON_Y, TOP_BUTTON_H), "the tea and the button");
        assert!(36 <= i32::from(TOP_RING_Y) && i32::from(TOP_RING_Y) + TOP_RING <= i32::from(TOP_BUTTON_Y) && i32::from(TOP_BUTTON_Y) + TOP_BUTTON_H <= TOP_H, "nothing over another");
        assert!(TOP_PAD + TOP_H + stock::ROW_GAP + 54 <= 466, "the first tea's name shows under the timer");
        // the market
        assert!(300 / 2 <= line(ASKED_Y, 30) && ANSWER_W / 2 <= line(ANSWER_Y, ANSWER_H), "the question and the answer");
        assert!(330 / 2 <= line(FIRST_Y, 64) && 340 / 2 <= line(SECOND_Y, 40) && 330 / 2 <= line(SECOND_Y_AFTER_ONE_LINE, 64), "the market's lines");
        assert!(i32::from(ASKED_Y) + 30 <= i32::from(ANSWER_Y) && i32::from(ANSWER_Y) + ANSWER_H <= i32::from(FIRST_Y), "nothing over another");
        assert!(i32::from(FIRST_Y) + 64 <= i32::from(SECOND_Y) && i32::from(FIRST_Y) + 40 <= i32::from(SECOND_Y_AFTER_ONE_LINE), "nor the lines");
    }
}
