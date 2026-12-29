//! The words on the screen and the widget card, from the model and the clock. Pure: the host tests read them.

use crate::date::{self, MONTHS, WEEKDAYS};
use crate::espn::{Phase, State};
use crate::model::{Game, Model, Phone, Wall};
use crate::teams;
use core::fmt::Write;

/// How long the word for a score ("Touchdown") stays up.
pub const SCORED_MS: u32 = 45_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Line {
    buf: [u8; 48],
    len: usize,
}

impl Line {
    pub const fn new() -> Line {
        Line { buf: [0; 48], len: 0 }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Default for Line {
    fn default() -> Line {
        Line::new()
    }
}

impl core::fmt::Debug for Line {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for ch in s.chars() {
            let mut tmp = [0; 4];
            let b = ch.encode_utf8(&mut tmp).as_bytes();
            if self.len + b.len() > self.buf.len() {
                return Ok(()); // cut, at a char boundary
            }
            self.buf[self.len..self.len + b.len()].copy_from_slice(b);
            self.len += b.len();
        }
        Ok(())
    }
}

macro_rules! line {
    ($($t:tt)*) => {{
        let mut l = Line::new();
        let _ = write!(l, $($t)*);
        l
    }};
}

/// One screen: a grey (or accent) line at the top, the big middle, two small lines under it, the ring around.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Screen {
    pub top: Line,
    /// the top line is news (a score, kickoff): drawn in the accent
    pub hot: bool,
    pub big: Line,
    pub one: Line,
    pub two: Line,
    /// 0..=100: the game's time played, or the last week counted down to kickoff
    pub ring: i32,
}

/// The watch's clock setting: 12 or 24 hours.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hours {
    Twelve,
    TwentyFour,
}

pub fn clock(l: &mut Line, minute_of_day: i64, h: Hours) {
    let (hh, mm) = (minute_of_day.div_euclid(60).rem_euclid(24), minute_of_day.rem_euclid(60));
    match h {
        Hours::TwentyFour => {
            let _ = write!(l, "{hh:02}:{mm:02}");
        }
        Hours::Twelve => {
            let h12 = if hh % 12 == 0 { 12 } else { hh % 12 };
            let _ = write!(l, "{h12}:{mm:02} {}", if hh < 12 { "AM" } else { "PM" });
        }
    }
}

fn record(l: &mut Line, r: Option<(u8, u8, u8)>) {
    match r {
        Some((w, lo, 0)) => {
            let _ = write!(l, "{w}-{lo}");
        }
        Some((w, lo, t)) => {
            let _ = write!(l, "{w}-{lo}-{t}");
        }
        None => {}
    }
}

/// "vs DET" at home, "at GB" away.
fn versus(l: &mut Line, g: &Game) {
    match g.who {
        Some(w) => {
            let _ = write!(l, "{} {}", if w.home { "vs" } else { "at" }, teams::code(w.opponent));
        }
        None => {
            let _ = l.write_str("Next game");
        }
    }
}

/// "CHI 21\nGB 17"
fn scoreboard(l: &mut Line, team: u8, g: &Game) {
    let opp = g.who.map_or("OPP", |w| teams::code(w.opponent));
    let n = |v: Option<u16>, l: &mut Line| {
        let _ = match v {
            Some(v) => write!(l, "{v}"),
            None => write!(l, "-"),
        };
    };
    let _ = write!(l, "{} ", teams::code(team));
    n(g.ours, l);
    let _ = write!(l, "\n{opp} ");
    n(g.theirs, l);
}

fn quarter(l: &mut Line, period: u8) {
    let _ = match period {
        1..=4 => write!(l, "Q{period}"),
        5 => write!(l, "OT"),
        _ => write!(l, "{}OT", period - 4),
    };
}

/// When kickoff is, local: "Sun 3:25 PM", "Sat Jan 10" while the time is TBD; and minutes to go, if known.
fn when(l: &mut Line, g: &Game, wall: Wall, h: Hours) -> Option<i64> {
    let k = g.status?.kick;
    let today = wall.today();
    match k.utc_min(today) {
        Some(utc) => {
            let local = utc + i64::from(wall.offset_min);
            let day = local.div_euclid(date::MIN_PER_DAY);
            let wd = WEEKDAYS[date::weekday(day) as usize];
            if day == today {
                let _ = l.write_str("Today ");
            } else if day == today + 1 {
                let _ = l.write_str("Tomorrow ");
            } else if day - today < 7 {
                let _ = write!(l, "{wd} ");
            } else {
                let (_, m, d) = date::civil(day);
                let _ = write!(l, "{wd} {} {d} ", MONTHS[(m - 1) as usize]);
            }
            clock(l, local.rem_euclid(date::MIN_PER_DAY), h);
            Some(utc - wall.utc_min())
        }
        None => {
            let day = k.day_on_or_after(today)?;
            let (_, m, d) = date::civil(day);
            let _ = write!(l, "{} {} {d}, time TBD", WEEKDAYS[date::weekday(day) as usize], MONTHS[(m - 1) as usize]);
            None
        }
    }
}

/// "in 4d 6h", "in 2h 05m", "in 12 min"
fn countdown(l: &mut Line, mins: i64) {
    let _ = if mins <= 0 {
        write!(l, "Kickoff")
    } else if mins < 60 {
        write!(l, "In {mins} min")
    } else if mins < 24 * 60 {
        write!(l, "In {}h {:02}m", mins / 60, mins % 60)
    } else {
        write!(l, "In {}d {}h", mins / 1440, (mins % 1440) / 60)
    };
}

pub fn word(points: u16) -> &'static str {
    match points {
        6..=8 => "Touchdown!",
        3 => "Field goal!",
        2 => "Two points!",
        1 => "Extra point!",
        _ => "Score!",
    }
}

pub fn screen(m: &Model, now: u32, wall: Wall, h: Hours) -> Screen {
    let mut s = Screen::default();
    let g = &m.games[0];
    let fresh_score = m.scored.filter(|sc| now.wrapping_sub(sc.at) < SCORED_MS);
    match g.status.filter(|_| g.id != 0) {
        _ if m.none => {
            s.top = line!("{}", teams::code(m.team));
            s.big = line!("No games");
            if m.record.is_some() {
                s.one = line!("Record ");
                record(&mut s.one, m.record);
            }
        }
        None => {
            s.top = line!("{}", teams::code(m.team));
            s.big = line!("{}", teams::code(m.team));
            s.one = line!("Loading");
        }
        Some(st) => match st.state {
            State::Pre => {
                s.top = line!("Next game");
                versus(&mut s.big, g);
                let to_go = when(&mut s.one, g, wall, h);
                if let Some(mins) = to_go {
                    countdown(&mut s.two, mins);
                    s.ring = (100 - mins * 100 / (7 * 24 * 60)).clamp(0, 100) as i32;
                    if mins <= 0 {
                        s.hot = true;
                        s.top = line!("Kickoff");
                    }
                    if m.record.is_some() {
                        let _ = s.two.write_str(", ");
                        record(&mut s.two, m.record);
                    }
                } else {
                    record(&mut s.two, m.record);
                }
                if st.phase == Phase::Postponed {
                    s.top = line!("Postponed");
                }
            }
            State::In => {
                scoreboard(&mut s.big, m.team, g);
                match st.phase {
                    Phase::Halftime => s.top = line!("Halftime"),
                    Phase::EndOfQuarter => {
                        s.top = line!("End of ");
                        quarter(&mut s.top, st.period);
                    }
                    Phase::Delayed => s.top = line!("Delayed"),
                    _ => {
                        quarter(&mut s.top, st.period);
                        let _ = write!(s.top, " {}:{:02}", st.clock / 60, st.clock % 60);
                    }
                }
                let played = (u32::from(st.period.clamp(1, 4)) - 1) * 900 + 900 - u32::from(st.clock.min(900));
                s.ring = if st.period > 4 { 100 } else { (played * 100 / 3600) as i32 };
                s.two = line!("");
                record(&mut s.two, m.record);
            }
            State::Post => {
                s.top = line!("Final");
                if st.period > 4 {
                    let _ = s.top.write_str(" (OT)");
                }
                scoreboard(&mut s.big, m.team, g);
                s.ring = 100;
                s.one = match (g.who.and_then(|w| w.won), g.ours, g.theirs) {
                    (Some(true), ..) => line!("Won"),
                    (Some(false), ..) => line!("Lost"),
                    (None, Some(a), Some(b)) if a == b => line!("Tie"),
                    _ => line!(""),
                };
                if m.record.is_some() {
                    let _ = s.one.write_str(if s.one.len > 0 { ", " } else { "" });
                    record(&mut s.one, m.record);
                }
                let next = &m.games[1];
                if next.id != 0 && next.status.is_some() {
                    s.two = line!("Next ");
                    match next.who {
                        Some(w) => {
                            let _ = write!(s.two, "{} {} ", if w.home { "vs" } else { "at" }, teams::code(w.opponent));
                        }
                        None => {
                            let _ = s.two.write_str("game ");
                        }
                    }
                    let mut w = Line::new();
                    let _ = when(&mut w, next, wall, h);
                    // the day only: the line is short
                    let _ = s.two.write_str(w.as_str().split(' ').next().unwrap_or(""));
                }
            }
        },
    }
    if let Some(sc) = fresh_score {
        s.top = line!("{}", word(sc.points));
        s.hot = true;
    }
    match m.phone {
        Phone::Ask => {
            s.two = line!("Allow on your phone");
        }
        Phone::Denied => {
            s.two = line!("Turn on in FMC Companion");
        }
        Phone::Silent if g.status.is_none() => {
            s.one = line!("Waiting for phone");
        }
        _ => {}
    }
    s
}

/// The widget card: (title ≤ 23 bytes, value ≤ 39 bytes, one `\n`).
pub fn card(s: &Screen) -> (Line, Line) {
    let mut title = Line::new();
    let mut value = Line::new();
    let big = s.big.as_str().replace_newline();
    let _ = write!(title, "{}", big.as_str());
    let _ = write!(value, "{}", s.top.as_str());
    if s.one.len > 0 {
        let _ = write!(value, "\n{}", s.one.as_str());
    } else if s.two.len > 0 {
        let _ = write!(value, "\n{}", s.two.as_str());
    }
    (cut(title, 23), cut(value, 39))
}

trait Flat {
    fn replace_newline(&self) -> Line;
}

impl Flat for str {
    fn replace_newline(&self) -> Line {
        let mut l = Line::new();
        for part in self.split('\n') {
            if l.len > 0 {
                let _ = l.write_str("  ");
            }
            let _ = l.write_str(part);
        }
        l
    }
}

fn cut(mut l: Line, max: usize) -> Line {
    while l.len > max {
        l.len -= 1;
        while l.len > 0 && l.buf[l.len] & 0xC0 == 0x80 {
            l.len -= 1;
        }
    }
    l
}

#[cfg(test)]
#[path = "screen_tests.rs"]
pub(crate) mod tests;
