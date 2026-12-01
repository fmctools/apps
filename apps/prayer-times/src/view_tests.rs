use super::*;
use crate::model::{plan, Clock, Location, Settings};
use cmf_wp2_ui::geom::inside;
use cmf_wp2_ui::Fb;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

const CAIRO: Location = Location { lat_d10: 300, lon_d10: 312, set_days: 20_789 };
const OSLO: Location = Location { lat_d10: 599, lon_d10: 108, set_days: 20_789 };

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
    let wide = Settings { method: 2, hanafi: true, high_lat: 1, hijri: -2, tune: [-30, 30, -30, 30, -30, 30] };
    let far = Location { lat_d10: -899, lon_d10: -1799, set_days: 20_789 };
    for s in [Settings::DEFAULT, wide] {
        // the whole day in Cairo and Oslo (Isha after midnight: yesterday's list), a long Hijri month, a 5-figure
        // countdown after Isha in December Oslo
        for (loc, m, d) in [(CAIRO, 3, 5), (CAIRO, 12, 2), (OSLO, 6, 22), (OSLO, 12, 21), (CAIRO, 6, 15)] {
            for h in [0, 3, 5, 9, 13, 16, 18, 19, 21, 23] {
                let c = clock(m, d, h, 59);
                let Some(pl) = plan(&s, &loc, &c) else { continue };
                add(format!("main {m}/{d} {h}:59 {s:?}"), &|p| main_screen(p, &pl, &s, c.days));
                add(format!("page {m}/{d} {h}:59 {s:?}"), &|p| page_screen(p, &pl, &s, c.days));
            }
        }
        for scroll in 0..=MAX_SCROLL {
            for loc in [Some(&CAIRO), Some(&far), None] {
                add(format!("settings {scroll} {loc:?} {s:?}"), &|p| settings_screen(p, &s, loc, scroll));
            }
        }
    }
    add("first run".into(), &|p| first_run(p));
    for sats in [0, 1, 4, 12, 255] {
        add(format!("locating {sats}"), &|p| locating(p, sats));
    }
    add("failed".into(), &|p| failed(p));
    add("no gps".into(), &|p| no_gps(p));
    add("no zone".into(), &|p| no_zone(p));
    add("polar".into(), &|p| polar(p, &far));
    for why in [Missing::Location, Missing::Zone, Missing::Sun] {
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
            Row::Locate => {}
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
        main_screen(&mut p, &pl, &s, c.days);
        main.push(p);
        let mut p = Parts::new();
        page_screen(&mut p, &pl, &s, c.days);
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
    let mut loc = Vec::new();
    for sats in [0, 3, 12, 9, 1] {
        let mut p = Parts::new();
        locating(&mut p, sats);
        loc.push(p);
    }
    seqs.push(loc);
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
    main_screen(&mut a, &plan(&s, &CAIRO, &c).unwrap(), &s, c.days);
    let c = clock(3, 5, 14, 1);
    let mut b = Parts::new();
    main_screen(&mut b, &plan(&s, &CAIRO, &c).unwrap(), &s, c.days);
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
    assert_eq!(settings_hit(0, 100, row_y(3)), SetHit::Nothing);
    assert_eq!(settings_hit(0, MINUS_CX, row_y(3)), SetHit::Step(Row::Hijri, -1));
    assert_eq!(settings_hit(0, PLUS_CX, row_y(3)), SetHit::Step(Row::Hijri, 1));
    assert_eq!(settings_hit(1, PLUS_CX, row_y(4)), SetHit::Step(Row::Tune(1), 1));
    assert_eq!(settings_hit(MAX_SCROLL, 233, row_y(4)), SetHit::Locate);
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
    assert!(!apply(&mut s, SetHit::Locate));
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
    for l in ["Locate", "Cancel", "Back", "Retry"] {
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
    assert_eq!(hijri_line(&Settings::DEFAULT, d).as_str(), "16 Ramadan 1447");
}
