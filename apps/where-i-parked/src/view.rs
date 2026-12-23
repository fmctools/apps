//! What the screen shows, worked out first (`Screen`, so the app redraws only when it changes), then drawn.

use crate::clock::{Date, Line, short_date, stamp, time_of_day};
use crate::model::{Model, level_name};
use crate::nav::{HERE_CM, Pos, bearing, compass, distance_cm, distance_text};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::motion::{cos, sin};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

/// The Park here disc on the empty screen.
const DISC_R: i32 = 112;
/// The Park here button under a saved spot.
const BUTTON_Y: i32 = 362;
const BUTTON_W: i32 = 200;
const BUTTON_H: i32 = 56;

const HEAD_Y: i32 = 62;
const AGO_Y: i32 = 92;
const ARROW_Y: i32 = 190;
const ARROW_R: i32 = 48;
const DIST_Y: i32 = 272;
const LEVEL_Y: i32 = 328;
/// "No position saved", between the big time and how long ago.
const NO_POS_Y: i32 = 236;

/// What the GPS gives right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gps {
    /// No GPS this app can use: the spot is the time only.
    Off,
    Searching,
    Fix(Pos),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Centre {
    /// The arrow, turned by `rel` (1/256 turns, 0 straight ahead), and the distance.
    Arrow(u8, Line<16>),
    /// A compass point while the way you walk is not known, and the distance.
    Compass(&'static str, Line<16>),
    Here,
    /// The car has a position; where you are is not known yet.
    Finding,
    /// The spot was just saved without a fix and waits for one: the app has to stay open for it.
    Saving,
    /// No position: the time, big, and that no position was saved.
    Time(Line<16>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Empty { status: &'static str },
    Saved { head: Line<32>, ago: Line<32>, centre: Centre, level: Line<16>, asking: bool },
}

/// "35 min ago", "2 h 5 min ago", "3 days ago".
fn ago(minutes: i64, out: &mut Line<32>) {
    if minutes < 1 {
        out.push("Just now");
    } else if minutes < 60 {
        out.num(minutes as u32).push(" min ago");
    } else if minutes < 24 * 60 {
        out.num((minutes / 60) as u32).push(" h");
        if minutes % 60 > 0 {
            out.push(" ").num((minutes % 60) as u32).push(" min");
        }
        out.push(" ago");
    } else {
        let days = (minutes / 1440).min(999) as u32;
        out.num(days).push(if days == 1 { " day ago" } else { " days ago" });
    }
}

/// The screen for the model, the time now, the GPS and the way you are walking (a compass bearing).
pub fn screen(m: &Model, today: Date, minute: u16, gps: Gps, course: Option<u16>) -> Screen {
    let Some(spot) = m.spot else {
        let status = match gps {
            Gps::Off => "",
            Gps::Searching => "Finding GPS",
            Gps::Fix(_) => "GPS ready",
        };
        return Screen::Empty { status };
    };
    let mut time = Line::new();
    time_of_day(spot.minute, m.hours(), &mut time);
    let mut head = Line::new();
    head.push("Parked");
    let mut since = Line::new();
    if !today.is_none() {
        ago(stamp(today, minute) - stamp(spot.date, spot.minute), &mut since);
    }
    let centre = match (spot.pos, gps) {
        (Some(car), Gps::Fix(me)) => {
            let cm = distance_cm(me, car);
            if cm < HERE_CM {
                Centre::Here
            } else {
                let to_car = bearing(me, car);
                let mut dist = Line::new();
                distance_text(cm, &mut dist);
                match course {
                    Some(c) => Centre::Arrow((to_car.wrapping_sub(c).wrapping_add(128) >> 8) as u8, dist),
                    None => Centre::Compass(compass(to_car), dist),
                }
            }
        }
        (None, _) if m.waiting => Centre::Saving,
        (Some(_), _) => Centre::Finding,
        (None, _) => Centre::Time(time),
    };
    if !matches!(centre, Centre::Time(_)) {
        head.push(" ");
        if spot.date != today {
            let mut d = Line::<32>::new();
            short_date(spot.date, &mut d);
            head.push(d.as_str()).push(", ");
        }
        head.push(time.as_str());
    } else if spot.date != today {
        head.push(" ");
        let mut d = Line::<32>::new();
        short_date(spot.date, &mut d);
        head.push(d.as_str());
    }
    let mut level = Line::new();
    level.push("Level ");
    match spot.level {
        Some(l) => level_name(l, &mut level),
        None => {
            level.push("-");
        }
    }
    Screen::Saved { head, ago: since, centre, level, asking: m.asking }
}

/// Whether a tap at (x, y) is on the Park here button of `s`.
pub fn on_button(s: &Screen, x: i32, y: i32) -> bool {
    match s {
        Screen::Empty { .. } => (x - C) * (x - C) + (y - C) * (y - C) <= DISC_R * DISC_R,
        Screen::Saved { .. } => y >= BUTTON_Y - 10,
    }
}

fn arrow(s: &mut impl Surface, rel: u8) {
    // straight ahead is up on the screen
    let a = (u16::from(rel) << 8).wrapping_add(49_152);
    let at = |r: i32, a: u16| (C + ((r * cos(a)) >> 14), ARROW_Y + ((r * sin(a)) >> 14));
    let (tx, ty) = at(ARROW_R, a);
    let (bx, by) = at(-ARROW_R, a);
    draw::line(s, bx, by, tx, ty, 9, ORANGE, BLACK);
    for side in [-7_000i32, 7_000] {
        let (hx, hy) = at(32, a.wrapping_add(32_768).wrapping_add(side as u16));
        draw::line(s, tx, ty, tx + hx - C, ty + hy - ARROW_Y, 9, ORANGE, BLACK);
    }
    draw::disc(s, tx, ty, 4, ORANGE, BLACK);
}

pub fn frame(s: &mut impl Surface, scr: &Screen) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    match scr {
        Screen::Empty { status } => {
            draw::disc(s, C, C, DISC_R, CHIP, BLACK);
            font::centre(s, C, C - font::HEIGHT / 2, "Park here", WHITE.rgb565());
            font::centre(s, C, 376, status, DIM.rgb565());
        }
        Screen::Saved { head, ago, centre, level, asking } => {
            font::centre(s, C, HEAD_Y, head.as_str(), WHITE.rgb565());
            match centre {
                Centre::Arrow(rel, dist) => {
                    draw::ring(s, C, ARROW_Y, ARROW_R + 13, ARROW_R + 15, CHIP, BLACK);
                    arrow(s, *rel);
                    text::dots_centre(s, C, DIST_Y, dist.as_str(), 5, 4, WHITE.rgb565());
                }
                Centre::Compass(word, dist) => {
                    text::dots_centre(s, C, ARROW_Y - 36, word, 9, 8, ORANGE.rgb565());
                    text::dots_centre(s, C, DIST_Y, dist.as_str(), 5, 4, WHITE.rgb565());
                }
                Centre::Here => text::dots_centre(s, C, ARROW_Y - 36, "Here", 9, 8, ORANGE.rgb565()),
                Centre::Finding => font::centre(s, C, ARROW_Y - font::HEIGHT / 2, "Finding GPS", DIM.rgb565()),
                Centre::Saving => {
                    font::centre(s, C, ARROW_Y - font::HEIGHT - 4, "Finding GPS", WHITE.rgb565());
                    font::centre(s, C, ARROW_Y + 4, "Keep the app open", DIM.rgb565());
                }
                Centre::Time(t) => {
                    text::dots_centre(s, C, ARROW_Y - 28, t.as_str(), 7, 6, WHITE.rgb565());
                    font::centre(s, C, NO_POS_Y, "No position saved", DIM.rgb565());
                }
            }
            let ago_y = if matches!(centre, Centre::Time(_)) { DIST_Y + 2 } else { AGO_Y };
            font::centre(s, C, ago_y, ago.as_str(), DIM.rgb565());
            font::centre(s, C, LEVEL_Y, level.as_str(), WHITE.rgb565());
            let (fill, label, ink) = if *asking { (ORANGE, "Replace?", BLACK) } else { (CHIP, "Park here", WHITE) };
            draw::rrect(s, C - BUTTON_W / 2, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, fill, BLACK);
            font::centre(s, C, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, label, ink.rgb565());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Spot;
    use cmf_wp2_ui::{Fb, geom};

    const DAY: Date = Date { year: 2026, month: 12, day: 18 };
    // made-up places
    const CAR: Pos = Pos { lat_e7: 100_000_000, lon_e7: 200_000_000 };
    const AWAY: Pos = Pos { lat_e7: 100_010_000, lon_e7: 200_000_000 };

    fn parked(pos: Option<Pos>, date: Date, level: Option<i8>) -> Model {
        let mut m = Model::new();
        m.spot = Some(Spot { date, minute: 14 * 60 + 14, pos, level });
        m
    }

    fn stays_on_screen(scr: &Screen) {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, scr);
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{scr:?} outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{scr:?} under the status bar at {x},{y}");
            }
        }
    }

    #[test]
    fn ago_texts() {
        let t = |m| {
            let mut l = Line::new();
            ago(m, &mut l);
            l.as_str().to_string()
        };
        assert_eq!(t(0), "Just now");
        assert_eq!(t(35), "35 min ago");
        assert_eq!(t(120), "2 h ago");
        assert_eq!(t(125), "2 h 5 min ago");
        assert_eq!(t(1440), "1 day ago");
        assert_eq!(t(4000), "2 days ago");
    }

    #[test]
    fn what_it_shows() {
        let m = Model::new();
        assert_eq!(screen(&m, DAY, 0, Gps::Off, None), Screen::Empty { status: "" });
        let m = parked(Some(CAR), DAY, Some(3));
        let Screen::Saved { head, ago, centre, level, .. } = screen(&m, DAY, 15 * 60, Gps::Fix(AWAY), None) else {
            panic!()
        };
        assert_eq!(head.as_str(), "Parked 2:14 PM");
        assert_eq!(ago.as_str(), "46 min ago");
        assert_eq!(level.as_str(), "Level 3");
        let Centre::Compass(word, dist) = centre else { panic!("{centre:?}") };
        assert_eq!((word, dist.as_str()), ("S", "370 ft"));
        // walking north, the car is behind: the arrow points down
        let Screen::Saved { centre, .. } = screen(&m, DAY, 15 * 60, Gps::Fix(AWAY), Some(0)) else { panic!() };
        assert!(matches!(centre, Centre::Arrow(128, _)), "{centre:?}");
        let Screen::Saved { centre, .. } = screen(&m, DAY, 15 * 60, Gps::Fix(CAR), Some(0)) else { panic!() };
        assert_eq!(centre, Centre::Here);
        let Screen::Saved { centre, .. } = screen(&m, DAY, 15 * 60, Gps::Searching, None) else { panic!() };
        assert_eq!(centre, Centre::Finding);
    }

    #[test]
    fn time_only_on_another_day() {
        let m = parked(None, Date { year: 2026, month: 12, day: 17 }, None);
        let Screen::Saved { head, ago, centre, level, .. } = screen(&m, DAY, 15 * 60, Gps::Off, None) else {
            panic!()
        };
        assert_eq!(head.as_str(), "Parked Dec 17");
        assert_eq!(ago.as_str(), "1 day ago");
        assert_eq!(level.as_str(), "Level -");
        let Centre::Time(t) = centre else { panic!() };
        assert_eq!(t.as_str(), "2:14 PM");
    }

    #[test]
    fn a_24_hour_clock_from_the_phone() {
        let mut m = parked(None, Date { year: 2026, month: 12, day: 17 }, None);
        m.clock = Some(companion_rpc::clock::Hours::TwentyFour);
        let Screen::Saved { centre, .. } = screen(&m, DAY, 15 * 60, Gps::Off, None) else { panic!() };
        let Centre::Time(t) = centre else { panic!() };
        assert_eq!(t.as_str(), "14:14");
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        let other = Date { year: 2026, month: 11, day: 28 };
        stays_on_screen(&screen(&Model::new(), DAY, 0, Gps::Searching, None));
        for date in [DAY, other] {
            for (pos, gps) in [(None, Gps::Off), (Some(CAR), Gps::Searching), (Some(CAR), Gps::Fix(AWAY)), (Some(CAR), Gps::Fix(CAR))] {
                for course in [None, Some(0), Some(20_000), Some(41_000)] {
                    let mut m = parked(pos, date, Some(-9));
                    stays_on_screen(&screen(&m, DAY, 23 * 60, gps, course));
                    m.asking = true;
                    stays_on_screen(&screen(&m, DAY, 23 * 60, gps, course));
                }
            }
        }
        let far = Pos { lat_e7: 300_000_000, lon_e7: 200_000_000 };
        stays_on_screen(&screen(&parked(Some(CAR), DAY, None), DAY, 0, Gps::Fix(far), None));
    }

    #[test]
    fn the_button_is_where_it_is_drawn() {
        let empty = screen(&Model::new(), DAY, 0, Gps::Off, None);
        assert!(on_button(&empty, C, C + DISC_R - 2));
        assert!(!on_button(&empty, C, C + DISC_R + 8));
        let saved = screen(&parked(None, DAY, None), DAY, 0, Gps::Off, None);
        assert!(on_button(&saved, C, BUTTON_Y + 20));
        assert!(!on_button(&saved, C, C));
    }

    #[test]
    fn a_spot_without_a_fix_says_keep_open_then_no_position() {
        // tapped before the GPS had a fix: the spot waits, and the screen says the app has to stay open
        let mut m = Model::new();
        m.tap(true, DAY, 14 * 60, None, true);
        assert!(m.waiting);
        for gps in [Gps::Searching, Gps::Off] {
            let scr = screen(&m, DAY, 14 * 60, gps, None);
            let Screen::Saved { centre, .. } = scr else { panic!() };
            assert_eq!(centre, Centre::Saving);
            stays_on_screen(&scr);
        }
        // left before the fix came: the spot loads without a position, and says so
        let mut out = [0u8; crate::model::BLOB_LEN];
        let n = m.save(&mut out);
        let mut again = Model::new();
        again.load(&out[..n]);
        assert!(!again.waiting);
        let scr = screen(&again, DAY, 15 * 60, Gps::Searching, None);
        let Screen::Saved { centre, .. } = scr else { panic!() };
        assert!(matches!(centre, Centre::Time(_)), "{centre:?}");
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, &scr);
        let lit = |y0: i32, y1: i32| (y0..y1).any(|y| (C - 100..C + 100).any(|x| fb.at(x, y) != 0));
        assert!(lit(NO_POS_Y, NO_POS_Y + font::HEIGHT), "the line is drawn");
        assert!(!lit(NO_POS_Y - 6, NO_POS_Y - 2) && !lit(NO_POS_Y + font::HEIGHT + 2, NO_POS_Y + font::HEIGHT + 6), "and stands clear of the time and the age");
    }
}
