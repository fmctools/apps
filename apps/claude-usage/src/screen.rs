//! The one screen, the same in the menu app and on the page, from the watch's own LVGL parts and system font: a row per
//! limit (a ring, its name, the time left, the percent) and a line under them. [`View`] is everything it shows: build
//! it again when it changes.

use crate::link::{Link, State};
use crate::usage::{self, Clock, Line};
use cmf_wp2_app::lv::*;
use cmf_wp2_app::stock::{self, CIRCLE, GREY, INDICATOR, LETTER_BG, PRESSED, ROW_BG, ROW_PRESSED, SCREEN};

/// Font slot of the second lines; the system font is 0.
const F24: u8 = 1;
/// A limit's ring, and once [`HIGH`] percent of it is used.
const CALM: i32 = 0x8DF9; // #88BCCC
const RUNNING_OUT: i32 = 0xFC64; // #FF8C24
const HIGH: u8 = 75;

// the stock pill row (the SDK's docs/ui-style.md, "Rows")
const ROW_W: i32 = 418;
const ROW_H: i32 = 112;
const ROW_GAP: i32 = 12;
const RING: i32 = 72;
const RING_X: i32 = 20;
const TEXT_X: i32 = RING_X + RING + 16;
/// Name and time, centred as a block; the time ends before the percent.
const NAME_Y: i32 = 23;
const TIME_Y: i32 = 65;
const PERCENT_X: i32 = 26;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    /// Both limits (percent, time line) and the line under them, in orange when the user has to do something.
    Limits { session: (Option<u8>, Line), weekly: (Option<u8>, Line), status: Line, alert: bool },
    /// Nothing to show yet: what to do about it.
    Help(&'static str),
}

pub fn view(l: &Link, clock: Option<Clock>) -> View {
    let Some(u) = l.usage else {
        return View::Help(match l.state {
            _ if l.silent() => "No phone. Open FMC Companion on your phone",
            State::Waiting | State::Ok => "Loading...",
            State::NoAddress => "Set it up in FMC Companion on your phone",
            State::Ask => "Allow it in FMC Companion on your phone",
            State::Denied => "Turned off in FMC Companion on your phone",
            State::Expired => "Sign-in expired. Sign in again in Settings on your phone",
            State::Refused => "This sign-in can't read usage. Check Settings on your phone",
            State::NotFound => "Nothing at this address. Check it in Settings on your phone",
            State::NotUsage => "No usage there. Check the address in Settings on your phone",
            State::Failed => "Can't load. Trying again soon",
        });
    };
    let note = match l.state {
        _ if l.silent() => "No phone",
        State::Waiting | State::Ok => "",
        State::NoAddress => "No address",
        State::Ask => "Allow on phone",
        State::Denied => "Off in Companion",
        State::Expired => "Sign-in expired",
        State::Refused => "Sign-in refused",
        State::NotFound => "Address not found",
        State::NotUsage => "No usage there",
        State::Failed => "Can't load",
    };
    let status = if note.is_empty() { usage::age(&u, clock) } else { Line::new(format_args!("{note}")) };
    let alert = !l.silent() && !matches!(l.state, State::Waiting | State::Ok | State::Failed);
    View::Limits { session: usage::shown(u.five_hour, clock), weekly: usage::shown(u.seven_day, clock), status, alert }
}

pub fn fonts(b: &mut Batch) -> Result<(), LvError> {
    stock::font(b)?;
    b.font(F24, StockFont::F24M)
}

fn label(b: &mut Batch, parent: Obj, text: &str, small: bool) -> Result<Obj, LvError> {
    let l = b.create(Class::Label, parent)?;
    b.text(l, text)?;
    if small {
        b.style(l, Prop::TextFont, 0, F24 as i32)?;
        b.style(l, Prop::TextColor, 0, GREY)?;
    }
    Ok(l)
}

/// One limit in the stock pill, `y` from the top of the screen. It sends CLICKED.
fn row(b: &mut Batch, root: Obj, y: i32, name: &str, (used, time): &(Option<u8>, Line)) -> Result<(), LvError> {
    let row = b.create(Class::Obj, root)?;
    b.size(row, ROW_W, ROW_H)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth] {
        b.style(row, p, 0, 0)?;
    }
    b.style(row, Prop::BgColor, 0, ROW_BG)?;
    b.style(row, Prop::BgColor, PRESSED, ROW_PRESSED)?;
    b.style(row, Prop::BgOpa, 0, 255)?;
    b.style(row, Prop::Radius, 0, CIRCLE)?;
    b.flags(row, &[Flag::Clickable], &[Flag::Scrollable])?;
    b.events(row, &[Ev::Clicked])?;
    b.align(row, Align::TopMid, 0, y as i16)?;

    let used = *used;
    let ring = b.create(Class::Arc, row)?;
    b.size(ring, RING, RING)?;
    b.align(ring, Align::LeftMid, RING_X as i16, 0)?;
    stock::arc(b, ring, 8)?;
    b.style(ring, Prop::ArcColor, 0, LETTER_BG)?;
    b.style(ring, Prop::ArcColor, INDICATOR, if used.is_some_and(|u| u >= HIGH) { RUNNING_OUT } else { CALM })?;
    if used.unwrap_or(0) == 0 {
        b.style(ring, Prop::ArcOpa, INDICATOR, 0)?; // round ends would leave a dot
    }
    b.angles(ring, 0, 360, 270)?;
    b.value(ring, used.unwrap_or(0) as i32, false)?;
    b.flags(ring, &[], &[Flag::Clickable, Flag::Scrollable])?;

    let l = label(b, row, name, false)?;
    b.align(l, Align::TopLeft, TEXT_X as i16, NAME_Y as i16)?;
    let l = label(b, row, time.as_str(), true)?;
    b.align(l, Align::TopLeft, TEXT_X as i16, TIME_Y as i16)?;
    let percent = used.map_or(Line::new(format_args!("--")), |u| Line::new(format_args!("{u}%")));
    let l = label(b, row, percent.as_str(), false)?;
    b.align(l, Align::RightMid, -PERCENT_X as i16, 0)
}

/// `v` in place of the screen under `old` ([`ROOT`]: none yet), all in one batch; its root.
pub fn frame(b: &mut Batch, old: Obj, v: &View) -> Result<Obj, LvError> {
    if old != ROOT {
        b.del(old)?;
    }
    stock::theme(b)?;
    b.style(ROOT, Prop::BgColor, 0, stock::BLACK)?;
    let root = b.create(Class::Obj, ROOT)?;
    b.size(root, SCREEN, SCREEN)?;
    for p in [Prop::PadTop, Prop::PadBottom, Prop::PadLeft, Prop::PadRight, Prop::BorderWidth, Prop::BgOpa, Prop::Radius] {
        b.style(root, p, 0, 0)?;
    }
    b.flags(root, &[], &[Flag::Scrollable])?;
    let t = stock::title(b, root, "Claude Usage")?;
    b.align(t, Align::TopMid, 0, stock::TITLE_Y as i16)?;
    match v {
        View::Limits { session, weekly, status, alert } => {
            row(b, root, stock::TOP, "Session", session)?;
            row(b, root, stock::TOP + ROW_H + ROW_GAP, "Weekly", weekly)?;
            let l = label(b, root, status.as_str(), true)?;
            if *alert {
                b.style(l, Prop::TextColor, 0, RUNNING_OUT)?;
            }
            b.align(l, Align::TopMid, 0, (stock::TOP + 2 * ROW_H + ROW_GAP + 18) as i16)?;
        }
        View::Help(t) => {
            let l = label(b, root, t, false)?;
            b.size(l, 340, CONTENT)?;
            b.style(l, Prop::TextAlign, 0, 2)?;
            b.align(l, Align::Center, 0, 10)?;
        }
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use usage::{Usage, Window};
    use wp2_core::lvcmd::{self, Table};

    const STATES: [State; 10] = [State::Waiting, State::Ok, State::NoAddress, State::Ask, State::Denied, State::Expired, State::Refused,
        State::NotFound, State::NotUsage, State::Failed];

    /// Every state after every other one: one batch each, which the loader's own checker takes, and nothing piles up.
    #[test]
    fn every_screen_is_one_valid_batch() {
        let now = Clock { unix: 1_766_400_000 };
        let full = Some(Window { used: 100, resets: 1_766_900_000 });
        let usages = [None, Some(Usage { at: 1_766_000_000, five_hour: full, seven_day: full }),
            Some(Usage { at: 1_766_400_000, five_hour: Some(Window { used: 0, resets: 1 }), seven_day: None })];
        let mut t = Table::new();
        let mut b = Batch::with_buf(std::boxed::Box::leak(std::boxed::Box::new([0; BUF])));
        let mut root = ROOT;
        for (u, state) in STATES.iter().flat_map(|s| usages.map(|u| (u, *s))) {
            let mut l = Link::new(u);
            l.state = state;
            root = frame(&mut b, root, &view(&l, Some(now))).unwrap();
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b11), Ok(()), "{state:?}");
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            assert!((0..lvcmd::MAX_OBJS as u16).filter(|&h| t.class(h).is_some()).count() <= 14);
        }
    }
}
