use super::*;
use crate::model::{plan, Clock, Location, Settings};
use crate::phone::State;
use cmf_wp2_app::HourFormat;
use crate::text::Place;
use cmf_wp2_ui::geom::inside;
use cmf_wp2_ui::Fb;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

const SET: i32 = 20_789 * 1440 + 600;
const CAIRO: Location = Location { lat_d10: 300, lon_d10: 312, set_min: SET, place: Place::new() };
const OSLO: Location = Location { lat_d10: 599, lon_d10: 108, set_min: SET, place: Place::new() };
/// The widest town name the watch stores: 32 W.
const WIDE: &str = "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW";

fn named(l: Location, name: &str) -> Location {
    Location { place: Place::from(name), ..l }
}
const STATES: [State; 7] = [State::Idle, State::Asking, State::Ok, State::Ask, State::Denied, State::Unavailable, State::NoPhone];

fn clock(m: u32, d: u32, h: u32, min: u32) -> Clock {
    Clock::new(2026, m, d, h, min, 120)
}

fn render(parts: &Parts) -> Vec<u16> {
    let mut px = vec![0u16; (SIZE * SIZE) as usize];
    let mut v = View::new();
    v.show(&mut Fb::new(&mut px), parts);
    px
}

/// Every screen in its widest states.
fn screens() -> Vec<(String, Parts)> {
    let mut out = Vec::new();
    let mut add = |name: String, f: &dyn Fn(&mut Parts)| {
        let mut p = Parts::new();
        f(&mut p);
        out.push((name, p));
    };
    let wide = Settings { method: 2, hanafi: true, high_lat: 1, quiet: false, hijri: -2, tune: [-30, 30, -30, 30, -30, 30] };
    let far = Location { lat_d10: -899, lon_d10: -1799, set_min: SET, place: Place::from(WIDE) };
    // the widest date of the status line
    let late = Location { set_min: crate::astro::days_from_civil(2026, 9, 28) as i32 * 1440, ..CAIRO };
    for s in [Settings::DEFAULT, wide] {
        // the whole day in Cairo and Oslo (Isha after midnight: yesterday's list), a long Hijri month, a 5-figure
        // countdown after Isha in December Oslo
        for (loc, m, d) in [(CAIRO, 3, 5), (named(CAIRO, "Cairo"), 12, 2), (named(OSLO, WIDE), 6, 22), (OSLO, 12, 21), (named(CAIRO, WIDE), 6, 15)] {
            for h in [0, 3, 5, 9, 13, 16, 18, 19, 21, 23] {
                let c = clock(m, d, h, 59);
                let Some(pl) = plan(&s, &loc, &c) else { continue };
                for hr in [HourFormat::TwentyFour, HourFormat::Twelve] {
                    add(format!("main {m}/{d} {h}:59 {s:?} {hr:?}"), &|p| main_screen(p, &pl, &s, c.days, &loc, State::Ok, hr));
                    add(format!("page {m}/{d} {h}:59 {s:?} {hr:?}"), &|p| page_screen(p, &pl, &s, c.days, &loc, hr));
                }
            }
        }
        for scroll in 0..=MAX_SCROLL {
            for loc in [Some(&CAIRO), Some(&far), Some(&named(CAIRO, "Cairo")), None] {
                add(format!("settings {scroll} {loc:?} {s:?}"), &|p| settings_screen(p, &s, loc, scroll));
            }
        }
    }
    // every status line under the widest main screen
    let c = clock(9, 28, 13, 59);
    let pl = plan(&Settings::DEFAULT, &late, &c).unwrap();
    for st in STATES {
        for name in ["", "Cairo", WIDE, "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii"] {
            let l = named(late, name);
            add(format!("main status {st:?} {name}"), &|p| main_screen(p, &pl, &Settings::DEFAULT, c.days, &l, st, HourFormat::Twelve));
        }
        add(format!("first run {st:?}"), &|p| first_run(p, st));
        add(format!("phone {st:?}"), &|p| phone_screen(p, st));
        add(format!("page Location {st:?}"), &|p| page_empty(p, Missing::Location(st)));
    }
    add("no zone".into(), &|p| no_zone(p));
    add("polar".into(), &|p| polar(p, &far));
    for why in [Missing::Zone, Missing::Sun] {
        add(format!("page {why:?}"), &|p| page_empty(p, why));
    }
    out
}

/// Every lit pixel is on the round panel, 4 px in from its edge, and below the loader's status bar.
#[test]
fn every_screen_stays_inside_the_circle_and_clear_of_the_status_bar() {
    let all = screens();
    assert!(all.len() > 150);
    for (name, parts) in &all {
        let px = render(parts);
        for y in 0..SIZE {
            for x in 0..SIZE {
                if px[(y * SIZE + x) as usize] != BG {
                    let (dx, dy) = (x - C, y - C);
                    assert!(inside(x, y) && dx * dx + dy * dy <= 229 * 229, "{name}: lit pixel at ({x}, {y})");
                    assert!(y >= 30, "{name}: lit pixel at ({x}, {y}) under the status bar");
                }
            }
        }
    }
}

/// The parts list has room for every screen.
#[test]
fn parts_fit() {
    for (name, p) in screens() {
        assert!(p.n < MAX, "{name}: {}", p.n);
    }
}

/// Counts the loader's cell-font text calls: everything is Inter or dots.
#[test]
fn no_cell_font_text() {
    struct CellText(u32);
    impl Surface for CellText {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: u16) {}
        fn text(&mut self, _: i32, _: i32, s: &str, _: u16) {
            self.0 += !s.is_empty() as u32;
        }
    }
    for (name, p) in screens() {
        let mut c = CellText(0);
        View::new().show(&mut c, &p);
        assert_eq!(c.0, 0, "{name}");
    }
}

/// Texts of one row don't run into each other.
#[test]
fn rows_leave_room() {
    let widest = font::width("Sunrise").max(font::width("Maghrib"));
    assert!(NAME_X + widest + 20 < TIME_R - font::width("00:00"));
    // settings: the label, then the value or "-" value "+"
    for r in ROWS {
        let end = LABEL_X + font::width(label(r));
        match r {
            Row::Hijri | Row::Tune(_) => {
                assert!(end + 12 < MINUS_CX - 4 && end < STEP_FROM, "{r:?}");
                let v = font::width("+30 min");
                assert!(MINUS_CX + KEY_W / 2 + 4 < VALUE_CX - v / 2 && VALUE_CX + v / 2 < PLUS_CX - KEY_W / 2 - 4);
                assert!(end + 8 < MINUS_CX - KEY_W / 2, "{r:?}");
            }
            Row::Update => assert!(font::width(label(r)) + 32 <= 220),
            _ => {
                for v in ["Umm al-Qura", "89.9\u{b0}S 179.9\u{b0}W", "30 Dec 2026", "1/7 night", "Shafi'i"] {
                    assert!(end + 12 < VALUE_R - font::width(v), "{r:?} {v}");
                }
            }
        }
    }
}

#[test]
fn partial_redraw_matches_a_full_one() {
    let s = Settings::DEFAULT;
    let mut seqs: Vec<Vec<Parts>> = Vec::new();
    // a day minute by minute around Asr and Isha, then into tomorrow's list
    let mut main = Vec::new();
    let mut page = Vec::new();
    for (h, m) in [(15, 20), (15, 24), (15, 25), (15, 26), (15, 27), (19, 13), (19, 14), (19, 15), (9, 59), (10, 0), (23, 59)] {
        let c = clock(3, 5, h, m);
        let pl = plan(&s, &CAIRO, &c).unwrap();
        let mut p = Parts::new();
        main_screen(&mut p, &pl, &s, c.days, &CAIRO, if h == 9 { State::NoPhone } else { State::Ok }, HourFormat::TwentyFour);
        main.push(p);
        let mut p = Parts::new();
        page_screen(&mut p, &pl, &s, c.days, &named(CAIRO, if h == 9 { WIDE } else { "Cairo" }), HourFormat::TwentyFour);
        page.push(p);
    }
    seqs.push(main);
    seqs.push(page);
    // settings: scrolling and stepping
    let mut set = Vec::new();
    let mut st = Settings::DEFAULT;
    for (scroll, hit) in [(0, SetHit::Nothing), (0, SetHit::Cycle(Row::Method)), (1, SetHit::Step(Row::Hijri, 1)), (5, SetHit::Step(Row::Tune(5), -1)), (8, SetHit::Nothing), (3, SetHit::Cycle(Row::HighLat))] {
        apply(&mut st, hit);
        let mut p = Parts::new();
        settings_screen(&mut p, &st, Some(&CAIRO), scroll);
        set.push(p);
    }
    seqs.push(set);
    // the phone's answers coming in, on both phone screens
    let order = [State::Asking, State::NoPhone, State::Asking, State::Ask, State::Denied, State::Unavailable, State::Asking];
    for back in [false, true] {
        let mut ph = Vec::new();
        for st in order {
            let mut p = Parts::new();
            if back { phone_screen(&mut p, st) } else { first_run(&mut p, st) }
            ph.push(p);
        }
        seqs.push(ph);
    }
    for (k, seq) in seqs.iter().enumerate() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut v = View::new();
        for (i, parts) in seq.iter().enumerate() {
            let mut fb = Fb::new(&mut px);
            v.show(&mut fb, parts);
            assert!(!v.show(&mut fb, parts), "seq {k} step {i}: nothing changed, nothing drawn");
            drop(fb);
            assert!(px == render(parts), "seq {k} step {i}");
        }
    }
}

/// A minute later only the countdown changes, painted over the old figures: no clear over them (a blink).
#[test]
fn the_countdown_changes_without_a_clear() {
    let s = Settings::DEFAULT;
    let c = clock(3, 5, 14, 0);
    let mut a = Parts::new();
    main_screen(&mut a, &plan(&s, &CAIRO, &c).unwrap(), &s, c.days, &CAIRO, State::Ok, HourFormat::TwentyFour);
    let c = clock(3, 5, 14, 1);
    let mut b = Parts::new();
    main_screen(&mut b, &plan(&s, &CAIRO, &c).unwrap(), &s, c.days, &CAIRO, State::Ok, HourFormat::TwentyFour);
    let mut px = vec![0u16; (SIZE * SIZE) as usize];
    let mut v = View::new();
    v.show(&mut Fb::new(&mut px), &a);
    struct Rects(u32, u32);
    impl Surface for Rects {
        fn rect(&mut self, _: i32, _: i32, w: i32, h: i32, c: u16) {
            self.0 += 1;
            self.1 += (c == BG && w > 20 && h > 20) as u32;
        }
        fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
    }
    let mut r = Rects(0, 0);
    assert!(v.show(&mut r, &b));
    assert_eq!(r.1, 0, "a clear");
    assert!(r.0 <= 4 * 64, "{} rects: only the figures", r.0);
}

#[test]
fn settings_taps() {
    let row_y = |k: i32| SET_TOP + k * SET_H + SET_H / 2;
    assert_eq!(settings_hit(0, 233, 50), SetHit::Back);
    assert_eq!(settings_hit(0, 233, row_y(0)), SetHit::Cycle(Row::Method));
    assert_eq!(settings_hit(0, 100, row_y(1)), SetHit::Cycle(Row::Asr));
    assert_eq!(settings_hit(0, 100, row_y(3)), SetHit::Cycle(Row::Alerts));
    assert_eq!(settings_hit(0, 100, row_y(4)), SetHit::Nothing);
    assert_eq!(settings_hit(0, MINUS_CX, row_y(4)), SetHit::Step(Row::Hijri, -1));
    assert_eq!(settings_hit(0, PLUS_CX, row_y(4)), SetHit::Step(Row::Hijri, 1));
    assert_eq!(settings_hit(1, PLUS_CX, row_y(4)), SetHit::Step(Row::Tune(0), 1));
    assert_eq!(settings_hit(MAX_SCROLL, 233, row_y(4)), SetHit::Update);
    assert_eq!(settings_hit(MAX_SCROLL, 233, row_y(2)), SetHit::Nothing);
    assert_eq!(settings_hit(0, 233, 440), SetHit::Nothing);
    let mut s = Settings::DEFAULT;
    assert!(apply(&mut s, SetHit::Cycle(Row::Method)));
    assert_eq!(s.method, 1);
    for _ in 0..4 {
        apply(&mut s, SetHit::Cycle(Row::Method));
    }
    assert_eq!(s.method, 0);
    for _ in 0..5 {
        apply(&mut s, SetHit::Step(Row::Hijri, 1));
    }
    assert_eq!(s.hijri, 2);
    assert!(!apply(&mut s, SetHit::Step(Row::Hijri, 1)));
    for _ in 0..40 {
        apply(&mut s, SetHit::Step(Row::Tune(0), -1));
    }
    assert_eq!(s.tune[0], -30);
    assert!(apply(&mut s, SetHit::Cycle(Row::Asr)) && s.hanafi);
    assert!(apply(&mut s, SetHit::Cycle(Row::Alerts)) && s.quiet);
    assert!(!apply(&mut s, SetHit::Update));
}

#[test]
fn taps_act_on_the_lift() {
    let mut t = Tap::default();
    assert_eq!(t.up(100), None, "a lift without a touch");
    t.down(200, 300, 1_000);
    assert_eq!(t.up(1_300), Some((200, 300)));
    assert_eq!(t.up(1_310), None, "once");
    // a long press is no tap
    t.down(200, 300, 2_000);
    assert_eq!(t.up(2_000 + TAP_MS + 1), None);
    // a swipe away from the page: DOWN, PAUSE, then (after RESUME) an UP
    t.down(200, 300, 3_000);
    t.cancel();
    assert_eq!(t.up(3_100), None);
    // the clock wraps
    t.down(10, 20, u32::MAX - 100);
    assert_eq!(t.up(200), Some((10, 20)));
}

#[test]
fn pills_and_their_hits() {
    assert!(hit(ONE_PILL, C, 300) && !hit(ONE_PILL, C, 360));
    assert!(hit(LEFT_PILL, 100, 300) && !hit(LEFT_PILL, 300, 300));
    assert!(hit(RIGHT_PILL, 300, 300) && !hit(RIGHT_PILL, 100, 300));
    for l in ["Back", "Retry"] {
        assert!(font::width(l) + 32 <= PILL_W, "{l}");
    }
}

#[test]
fn date_lines() {
    let d = crate::astro::days_from_civil(2026, 3, 5);
    assert_eq!(date_line(d, 0).as_str(), "Thu 5 Mar 2026");
    assert_eq!(date_line(d + 1, 1).as_str(), "Tomorrow, Fri 6 Mar");
    assert_eq!(date_line(d - 1, -1).as_str(), "Yesterday, Wed 4 Mar");
    assert_eq!(short_date(d).as_str(), "5 Mar 2026");
    assert_eq!(day_month(d).as_str(), "5 Mar");
    assert_eq!(hijri_line(&Settings::DEFAULT, d).as_str(), "16 Ramadan 1447");
}

#[test]
fn status_lines() {
    let line = |l: &Location, st| status_line(l, st);
    let cairo = named(CAIRO, "Cairo");
    assert_eq!(line(&cairo, State::Ok), (Str::from("Cairo \u{b7} 2 Dec"), GREY));
    assert_eq!(line(&cairo, State::Idle).0, line(&cairo, State::Ok).0);
    assert_eq!(line(&cairo, State::Asking).0, line(&cairo, State::Ok).0, "no flicker while asking");
    assert_eq!(line(&cairo, State::NoPhone), (Str::from("Cairo \u{b7} no phone"), GREY));
    assert_eq!(line(&cairo, State::Unavailable), (Str::from("Cairo \u{b7} no fix"), GREY));
    // no name the font draws
    assert_eq!(line(&CAIRO, State::Ok), (Str::from("From phone \u{b7} 2 Dec"), GREY));
    assert_eq!(line(&CAIRO, State::NoPhone), (Str::from("No phone \u{b7} saved 2 Dec"), GREY));
    assert_eq!(line(&CAIRO, State::Unavailable), (Str::from("No fix \u{b7} saved 2 Dec"), GREY));
    for l in [&cairo, &CAIRO] {
        assert_eq!(line(l, State::Ask), (Str::from("Allow on your phone"), ACCENT));
        assert_eq!(line(l, State::Denied), (Str::from("Off in Companion"), ACCENT));
    }
    // a long name is cut with "…", the date stays
    let (t, _) = line(&named(CAIRO, WIDE), State::Ok);
    assert!(t.as_str().starts_with("WWW") && t.as_str().ends_with("W\u{2026} \u{b7} 2 Dec"), "{t:?}");
    assert!(font::width(t.as_str()) <= STATUS_W);
    let (t, _) = line(&named(CAIRO, "San Fernando del Valle de Catama"), State::Ok);
    assert!(t.as_str().ends_with("\u{2026} \u{b7} 2 Dec") && !t.as_str().contains(" \u{2026}"), "{t:?}");
}

#[test]
fn names_fit() {
    assert_eq!(fit("Cairo", " \u{b7} 2 Dec", 236).as_str(), "Cairo \u{b7} 2 Dec");
    assert_eq!(fit("", "", 200).as_str(), "");
    for w in [120, 200, 236] {
        for name in [WIDE, "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii", "Llanfairpwllgwyngyllgogerychwyrn"] {
            let t = fit(name, " \u{b7} 30 Sep", w);
            assert!(font::width(t.as_str()) <= w, "{w} {t:?}");
            assert!(t.as_str().ends_with(" \u{b7} 30 Sep"));
        }
    }
    // the town on its settings row: cut to the room after its label
    let mut p = Parts::new();
    settings_screen(&mut p, &Settings::DEFAULT, Some(&named(CAIRO, WIDE)), MAX_SCROLL);
    let town = p.p[..p.n].iter().find_map(|q| match q {
        Part::Text { s, align: Align::Right, .. } if s.as_str().starts_with("WW") => Some(*s),
        _ => None,
    });
    let town = town.expect("the town's row");
    assert!(town.as_str().ends_with('\u{2026}') && font::width(town.as_str()) <= place_room());
    let mut p = Parts::new();
    settings_screen(&mut p, &Settings::DEFAULT, Some(&named(CAIRO, "Cairo")), MAX_SCROLL);
    assert!(p.p[..p.n].iter().any(|q| matches!(q, Part::Text { s, .. } if s.as_str() == "Cairo")));
}

#[test]
fn phone_screen_taps() {
    // first run: Retry; "Update location": Back and Retry, where the pills are
    let mut p = Parts::new();
    first_run(&mut p, State::Ask);
    assert!(p.p[..p.n].iter().any(|q| matches!(q, Part::Pill { x, y, .. } if (*x as i32, *y as i32) == (ONE_PILL.0, ONE_PILL.1))));
    let mut p = Parts::new();
    phone_screen(&mut p, State::Denied);
    for b in [LEFT_PILL, RIGHT_PILL] {
        assert!(p.p[..p.n].iter().any(|q| matches!(q, Part::Pill { x, y, .. } if (*x as i32, *y as i32) == (b.0, b.1))));
    }
    // the help text stays above the pills
    for st in STATES {
        let mut p = Parts::new();
        phone_screen(&mut p, st);
        for part in &p.p[..p.n] {
            if let (Part::Text { .. }, Some(b)) = (part, part.bounds()) {
                assert!(b.3 <= LEFT_PILL.1 || b.1 >= LEFT_PILL.1, "{st:?}: {part:?}");
            }
        }
    }
}

/// A pill's label sits on its own pill.
#[test]
fn pill_labels_are_on_their_pills() {
    for st in STATES {
        let mut p = Parts::new();
        phone_screen(&mut p, st);
        let mut pills = 0;
        for k in 0..p.n {
            if let Part::Pill { x, y, w, h, .. } = p.p[k] {
                let label = p.p[k + 1].bounds().unwrap();
                let (x, y, w, h) = (x as i32, y as i32, w as i32, h as i32);
                assert!(label.0 > x && label.2 < x + w && label.1 > y && label.3 < y + h, "{st:?} {:?}", p.p[k + 1]);
                pills += 1;
            }
        }
        assert_eq!(pills, 2);
    }
}
