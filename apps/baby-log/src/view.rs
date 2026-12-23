//! The screens: the log with how long ago each was, today's counts, one entry of the history at a time, and clear.
//! Dots on the right edge say which one is shown.

use crate::big;
use crate::clock::{span, when};
use crate::line::Line;
use crate::model::{DIAPER, FEED, KINDS, Model, Page, SLEEP, Target};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

// the log: three rows, then Undo
const ROW_TOP: i32 = 88;
const ROW_PITCH: i32 = 92;
const ROW_X: i32 = 53;
const ROW_W: i32 = 360;
const ROW_H: i32 = 84;
const ROW_PAD: i32 = 20;
const UNDO_Y: i32 = 368;
const UNDO_HALF_W: i32 = 100;
const UNDO_H: i32 = 64;
/// Where the log says it has no time to log with.
const NO_TIME_Y: i32 = 52;

// today
const TODAY_Y: i32 = 70;
const COUNT_TOP: i32 = 132;
const COUNT_PITCH: i32 = 82;

// one entry
const KIND_Y: i32 = 92;
const WHEN_Y: i32 = 168;
const DETAIL_Y: i32 = 204;
const PLACE_Y: i32 = 392;

/// A pill button: (top, width).
type Button = (i32, i32);
const BUTTON_H: i32 = 64;
const REMOVE: Button = (262, 200);
const CLEAR: Button = (214, 240);
/// Keep sits where Clear was, so a second tap there keeps the log; Delete is well below it.
const KEEP: Button = CLEAR;
const DELETE: Button = (310, 260);
/// A tap this far around a button still hits it.
const SLOP: i32 = 10;

const DOTS_X: i32 = 446;
const DOT_R: i32 = 5;
const DOT_PITCH: i32 = 20;

fn on(b: Button, x: i32, y: i32) -> bool {
    (x - C).abs() <= b.1 / 2 + SLOP && (b.0 - SLOP..b.0 + BUTTON_H + SLOP).contains(&y)
}

/// The log's rows: each pill and half the gap around it.
fn row_at(x: i32, y: i32) -> Option<u8> {
    let on_pill = (ROW_X..ROW_X + ROW_W).contains(&x) && (ROW_TOP..ROW_TOP + 3 * ROW_PITCH).contains(&y);
    on_pill.then(|| ((y - ROW_TOP) / ROW_PITCH) as u8)
}

fn on_undo(x: i32, y: i32) -> bool {
    (x - C).abs() <= UNDO_HALF_W && (UNDO_Y..UNDO_Y + UNDO_H).contains(&y)
}

pub fn hit(m: &Model, x: i32, y: i32) -> Option<Target> {
    match m.page {
        Page::Log if on_undo(x, y) => Some(Target::Undo),
        Page::Log => row_at(x, y).map(Target::Row),
        Page::History(_) if on(REMOVE, x, y) => Some(Target::Remove),
        Page::Clear if !m.confirming && on(CLEAR, x, y) => Some(Target::Clear),
        Page::Clear if m.confirming && on(DELETE, x, y) => Some(Target::Clear),
        Page::Clear if m.confirming && on(KEEP, x, y) => Some(Target::Keep),
        _ => None,
    }
}

fn button(s: &mut impl Surface, (y, w): Button, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - w / 2, y, w, BUTTON_H, BUTTON_H / 2, fill, BLACK);
    font::centre(s, C, y + (BUTTON_H - font::HEIGHT) / 2, label, ink.rgb565());
}

/// `now` in local minutes since 2000 from the watch clock, 0 without one.
pub fn frame(s: &mut impl Surface, m: &Model, now: u32) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    match m.page {
        Page::Log => log(s, m, now),
        Page::Today => today(s, m, now / 1440),
        Page::History(n) => entry(s, m, n, now / 1440),
        Page::Clear => clear(s, m),
    }
    dots(s, m);
}

fn log(s: &mut impl Surface, m: &Model, now: u32) {
    for kind in [FEED, DIAPER, SLEEP] {
        let y = ROW_TOP + 4 + i32::from(kind) * ROW_PITCH;
        let on = kind == SLEEP && m.asleep();
        let (fill, ink, accent) = if on { (ORANGE, BLACK, BLACK) } else { (CHIP, WHITE, ORANGE) };
        draw::rrect(s, ROW_X, y, ROW_W, ROW_H, 24, fill, BLACK);
        let label = row_label(m, kind);
        let ty = y + (ROW_H - 2 * font::HEIGHT) / 2;
        big::draw(s, ROW_X + ROW_PAD, ty, label, 2, ink.rgb565());
        let mut ago = Line::<32>::new();
        match m.since(kind, now) {
            Some(minutes) if now > 0 => span(minutes, &mut ago),
            _ => {
                ago.push("-");
            }
        }
        big::draw(s, ROW_X + ROW_W - ROW_PAD - big::width(ago.as_str(), 2), ty, ago.as_str(), 2, accent.rgb565());
    }
    if m.can_undo() {
        big::centre(s, C, UNDO_Y + 10, "Undo", 2, DIM.rgb565());
    }
    if now == 0 {
        font::centre(s, C, NO_TIME_Y, "No time yet", DIM.rgb565());
    }
}

/// Sleep says Asleep while it goes on and Awake after one ended; before any sleep it is plain Sleep.
fn row_label(m: &Model, kind: u8) -> &'static str {
    match kind {
        SLEEP if m.asleep() => "Asleep",
        SLEEP if m.since(SLEEP, 0).is_some() => "Awake",
        _ => KINDS[usize::from(kind)],
    }
}

fn today(s: &mut impl Surface, m: &Model, day: u32) {
    big::centre(s, C, TODAY_Y, "Today", 2, WHITE.rgb565());
    const NAMES: [(&str, &str); 3] = [("feed", "feeds"), ("diaper", "diapers"), ("sleep", "sleeps")];
    for (i, n) in m.counts(day).into_iter().enumerate() {
        let y = COUNT_TOP + i as i32 * COUNT_PITCH;
        let mut num = Line::<8>::new();
        num.num(n);
        let name = if n == 1 { NAMES[i].0 } else { NAMES[i].1 };
        let gap = 14;
        let w = big::width(num.as_str(), 3) + gap + big::width(name, 2);
        let x = big::draw(s, C - w / 2, y, num.as_str(), 3, ORANGE.rgb565());
        big::draw(s, x + gap, y + font::HEIGHT, name, 2, WHITE.rgb565());
    }
}

fn entry(s: &mut impl Surface, m: &Model, n: usize, today: u32) {
    let Some(e) = m.newest(n) else { return };
    big::centre(s, C, KIND_Y, KINDS[usize::from(e.kind)], 2, WHITE.rgb565());
    let mut at = Line::<32>::new();
    when(e.start, today, m.hours(), &mut at);
    font::centre(s, C, WHEN_Y, at.as_str(), WHITE.rgb565());
    if e.kind == SLEEP {
        let mut detail = Line::<32>::new();
        if e.asleep() {
            detail.push("Still asleep");
        } else {
            detail.push("For ");
            span(e.end - e.start, &mut detail);
        }
        font::centre(s, C, DETAIL_Y, detail.as_str(), DIM.rgb565());
    }
    button(s, REMOVE, "Remove", CHIP, WHITE);
    let mut place = Line::<16>::new();
    place.num(n as u32 + 1).push(" of ").num(m.history_len() as u32);
    font::centre(s, C, PLACE_Y, place.as_str(), DIM.rgb565());
}

fn clear(s: &mut impl Surface, m: &Model) {
    let n = m.entries().len() as u32;
    let mut count = Line::<24>::new();
    count.num(n).push(if n == 1 { " entry" } else { " entries" });
    font::centre(s, C, CLEAR.0 - 56, count.as_str(), DIM.rgb565());
    if m.confirming {
        button(s, KEEP, "Keep it", CHIP, WHITE);
        button(s, DELETE, "Delete everything", ORANGE, BLACK);
    } else {
        button(s, CLEAR, "Clear the log", CHIP, WHITE);
    }
}

/// One dot per screen kind there is: log, today, history, clear.
fn dots(s: &mut impl Surface, m: &Model) {
    let has = !m.entries().is_empty();
    let n = if has { 4 } else { 2 };
    let at = match m.page {
        Page::Log => 0,
        Page::Today => 1,
        Page::History(_) => 2,
        Page::Clear => 3,
    };
    let top = C - (n - 1) * DOT_PITCH / 2;
    for i in 0..n {
        let c = if i == at { WHITE } else { CHIP };
        draw::disc(s, DOTS_X, top + i * DOT_PITCH, DOT_R, c, BLACK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CAP, Tap};
    use cmf_wp2_ui::{Fb, geom};

    const DAY: u32 = 9850;
    const NOON: u32 = DAY * 1440 + 720;

    fn stays_on_screen(m: &Model, now: u32) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, m, now);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let lit = fb.at(x, y) != 0;
                assert!(!lit || geom::inside(x, y), "{:?} outside at {x},{y}", m.page);
                assert!(!lit || y > 32, "{:?} under the status bar at {x},{y}", m.page);
            }
        }
    }

    fn every_page(m: &mut Model, now: u32) {
        m.page = Page::Log;
        for _ in 0..40 {
            stays_on_screen(m, now);
            if m.page == Page::Clear {
                m.tap(Some(Target::Clear), now);
                stays_on_screen(m, now);
                m.tap(Some(Target::Keep), now);
                break;
            }
            m.turn(1);
        }
    }

    #[test]
    fn every_page_stays_on_the_round_screen() {
        let mut m = Model::new();
        every_page(&mut m, NOON);
        every_page(&mut m, 0);
        // the widest texts: days ago, two-digit counts, a long sleep, hundreds of entries
        for i in 0..CAP as u32 {
            m.page = Page::Log;
            m.tap(Some(Target::Row((i % 2) as u8)), NOON - 4 * 1440 + i);
        }
        m.page = Page::Log;
        m.tap(Some(Target::Row(SLEEP)), NOON - 3 * 1440);
        m.tap(Some(Target::Row(SLEEP)), NOON - 2 * 1440 + 1439);
        every_page(&mut m, NOON + 1439 * 3);
        m.page = Page::Log;
        m.tap(Some(Target::Row(SLEEP)), NOON);
        every_page(&mut m, NOON + 23 * 60 + 59);
    }

    #[test]
    fn taps_hit_what_is_drawn() {
        let mut m = Model::new();
        assert_eq!(hit(&m, C, ROW_TOP + 40), Some(Target::Row(FEED)));
        assert_eq!(hit(&m, C, ROW_TOP + ROW_PITCH + 40), Some(Target::Row(DIAPER)));
        assert_eq!(hit(&m, C, ROW_TOP + 2 * ROW_PITCH + 40), Some(Target::Row(SLEEP)));
        assert_eq!(hit(&m, ROW_X + 2, ROW_TOP + 40), Some(Target::Row(FEED)));
        assert_eq!(hit(&m, ROW_X + ROW_W - 2, ROW_TOP + 2 * ROW_PITCH + 40), Some(Target::Row(SLEEP)));
        assert_eq!(hit(&m, C, UNDO_Y + 20), Some(Target::Undo));
        assert_eq!(hit(&m, C, 60), None);
        assert_eq!(m.tap(hit(&m, C, 150), NOON), Tap::Logged);
        m.page = Page::History(0);
        assert_eq!(hit(&m, C, REMOVE.0 + 30), Some(Target::Remove));
        assert_eq!(hit(&m, C, KIND_Y), None);
        m.page = Page::Clear;
        assert_eq!(hit(&m, C, CLEAR.0 + 30), Some(Target::Clear));
        m.confirming = true;
        assert_eq!(hit(&m, C, DELETE.0 + 30), Some(Target::Clear));
        assert_eq!(hit(&m, C, KEEP.0 + 30), Some(Target::Keep));
        assert!(KEEP.0 + BUTTON_H + SLOP < DELETE.0 - SLOP, "the two buttons do not overlap");
    }

    #[test]
    fn only_the_row_pills_log() {
        let m = Model::new();
        // beside the pills, on the black either side
        for y in [ROW_TOP + 40, ROW_TOP + ROW_PITCH + 40, ROW_TOP + 2 * ROW_PITCH + 40] {
            assert_eq!(hit(&m, ROW_X - 5, y), None);
            assert_eq!(hit(&m, ROW_X + ROW_W + 5, y), None);
            assert_eq!(hit(&m, 10, y), None);
            assert_eq!(hit(&m, 456, y), None);
        }
        // beside Undo, and below it
        assert_eq!(hit(&m, C - UNDO_HALF_W - 10, UNDO_Y + 20), None);
        assert_eq!(hit(&m, C + UNDO_HALF_W + 10, UNDO_Y + 20), None);
        assert_eq!(hit(&m, C, UNDO_Y + UNDO_H + 5), None);
    }

    #[test]
    fn a_second_tap_on_clear_keeps_the_log() {
        let mut m = Model::new();
        m.tap(Some(Target::Row(FEED)), NOON);
        m.page = Page::Clear;
        // every point that was Clear the log, tapped twice
        for y in (CLEAR.0 - SLOP..CLEAR.0 + BUTTON_H + SLOP).step_by(4) {
            for x in (C - CLEAR.1 / 2 - SLOP..=C + CLEAR.1 / 2 + SLOP).step_by(8) {
                assert_eq!(m.tap(hit(&m, x, y), NOON), Tap::Asked, "{x},{y} is Clear the log");
                assert_eq!(m.tap(hit(&m, x, y), NOON), Tap::Kept, "{x},{y} keeps the log the second time");
                assert_eq!(m.entries().len(), 1);
            }
        }
    }

    #[test]
    fn sleep_reads_sleep_until_one_is_logged() {
        let mut m = Model::new();
        assert_eq!(row_label(&m, SLEEP), "Sleep");
        m.tap(Some(Target::Row(SLEEP)), NOON);
        assert_eq!(row_label(&m, SLEEP), "Asleep");
        m.tap(Some(Target::Row(SLEEP)), NOON + 60);
        assert_eq!(row_label(&m, SLEEP), "Awake");
        assert_eq!(row_label(&m, FEED), "Feed");
    }

    #[test]
    fn no_clock_says_so_on_the_log() {
        let lit = |now: u32| {
            let m = Model::new();
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut fb = Fb::new(&mut px);
            frame(&mut fb, &m, now);
            (NO_TIME_Y..NO_TIME_Y + font::HEIGHT).any(|y| (0..SIZE).any(|x| fb.at(x, y) != 0))
        };
        assert!(lit(0), "No time yet is shown");
        assert!(!lit(NOON), "nothing there with a clock");
    }
}
