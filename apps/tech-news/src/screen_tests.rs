extern crate std;

use super::*;
use crate::model::wall_min;
use crate::parse::front_page;
use cmf_wp2_ui::Fb;
use std::vec;
use std::vec::Vec;

const FRONT: &[u8] = include_bytes!("fixtures/front.json");
const WALL: i32 = 1440 * 20_000 + 14 * 60 + 5;

/// 21:02 in UTC+2 on the day of the fixture: its stories are 1 to 30 hours old.
fn clock() -> Clock {
    Clock::new(wall_min(2026, 12, 1, 21, 2), 120)
}

fn real() -> Model {
    let mut m = Model::new();
    m.count = front_page(FRONT, &mut m.stories);
    m.fetched = Some(clock().wall - 3);
    m.status = Status::Ok;
    m
}

/// Eight stories as long as titles get, with the widest numbers.
fn widest() -> Model {
    let mut m = real();
    for (k, s) in m.stories.iter_mut().enumerate() {
        let t = if k % 2 == 0 { "WWWWWWWW ".repeat(10) } else { "Mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm".repeat(2) };
        *s = Story::new(&t, u32::MAX, Some(u32::MAX), 0);
    }
    m
}

/// One-word stories: the list holds many at once.
fn short() -> Model {
    let mut m = real();
    for (k, s) in m.stories.iter_mut().enumerate() {
        *s = Story::new(if k == 0 { "A" } else { "Cryptopocalypse" }, 1, Some(1), 1_796_147_550);
    }
    m
}

/// Every lit pixel lies 2 px inside the round panel.
fn inside(draw: impl Fn(&mut Fb)) {
    let mut px = vec![0u16; (SIZE * SIZE) as usize];
    let mut fb = Fb::new(&mut px);
    draw(&mut fb);
    let r = C - 2;
    let mut lit = 0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            if fb.at(x, y) != BLACK {
                lit += 1;
                let (dx, dy) = (2 * x + 1 - 2 * C, 2 * y + 1 - 2 * C);
                assert!(dx * dx + dy * dy <= 4 * r * r, "lit at ({x}, {y})");
            }
        }
    }
    assert!(lit > 0);
}

fn states() -> Vec<Model> {
    let mut v = vec![Model::new(), real(), widest(), short()];
    let mut ask = Model::new();
    ask.status = Status::Ask;
    v.push(ask);
    let mut denied = Model::new();
    denied.status = Status::Denied;
    v.push(denied);
    let mut stale = real();
    stale.fetched = Some(clock().wall - 300);
    stale.status = Status::Failed;
    v.push(stale);
    let mut one = real();
    one.count = 1;
    v.push(one);
    v
}

#[test]
fn menu_stays_inside_the_circle() {
    for m in states() {
        for scroll in 0..=max_scroll(&m) {
            let ui = Ui { scroll, detail: None, group: 0 };
            inside(|fb| menu(fb, &m, &ui, clock()));
        }
        for i in 0..m.count {
            let ui = Ui { scroll: 0, detail: Some(i), group: 0 };
            inside(|fb| menu(fb, &m, &ui, clock()));
        }
    }
}

#[test]
fn page_stays_inside_the_circle() {
    for m in states() {
        for group in 0..groups(&m) {
            let ui = Ui { scroll: 0, detail: None, group };
            inside(|fb| page(fb, &m, &ui, clock()));
        }
    }
}

/// The rows with lit pixels of colour `c` in columns x0..x1, as (first, last).
fn lit_y(fb: &Fb, x0: i32, x1: i32, c: u16) -> Option<(i32, i32)> {
    let v: Vec<i32> = (0..SIZE).filter(|&y| (x0..x1).any(|x| fb.at(x, y) == c)).collect();
    Some((*v.first()?, *v.last()?))
}

#[test]
fn nothing_under_the_status_bar() {
    // the loader's clock sits at the top centre, about 72 px wide from y 4: nothing lit above y 32 on any screen
    for m in states() {
        let mut draws: Vec<std::boxed::Box<dyn Fn(&mut Fb)>> = Vec::new();
        let mm = &m;
        draws.push(std::boxed::Box::new(move |fb| menu(fb, mm, &Ui::new(), clock())));
        draws.push(std::boxed::Box::new(move |fb| page(fb, mm, &Ui::new(), clock())));
        if m.count > 0 {
            draws.push(std::boxed::Box::new(move |fb| detail(fb, mm, 0, clock())));
        }
        for d in draws {
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut fb = Fb::new(&mut px);
            d(&mut fb);
            assert!((0..32).all(|y| (0..SIZE).all(|x| fb.at(x, y) == BLACK)));
        }
    }
}

#[test]
fn the_list_fits_between_status_and_pill() {
    for m in states() {
        for scroll in 0..=max_scroll(&m) {
            let (items, n) = menu_layout(&m, scroll);
            assert!(n >= 1 || m.count == 0);
            for &(_, y, h) in &items[..n] {
                assert!(y >= LIST_TOP && y + h <= LIST_BOTTOM, "{y} {h}");
            }
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut fb = Fb::new(&mut px);
            menu(&mut fb, &m, &Ui { scroll, detail: None, group: 0 }, clock());
            // the text column (not the scroll bar at the rim): white and grey between the status line and the pill
            let (x0, x1) = list_box();
            if m.count > 0 {
                let (top, bottom) = lit_y(&fb, x0, x1, WHITE).unwrap();
                assert!(top < LIST_TOP + 10, "{top}");
                assert!(bottom >= PILL_Y, "the pill's label");
                let rows: Vec<i32> = (LIST_TOP - 4..PILL_Y).filter(|&y| (x0..x1).any(|x| fb.at(x, y) != BLACK)).collect();
                assert!(rows.iter().all(|&y| y < LIST_BOTTOM), "{:?}", rows.last());
            }
        }
    }
}

#[test]
fn scrolling_reaches_the_last_story() {
    for m in [real(), widest(), short()] {
        let mut ui = Ui::new();
        for _ in 0..20 {
            ui.crown(&m, 1);
        }
        assert_eq!(ui.scroll, max_scroll(&m));
        let (items, n) = menu_layout(&m, ui.scroll);
        assert_eq!(items[n - 1].0, m.count - 1, "the last story shows at the end");
        assert!(!ui.crown(&m, 1));
        // one detent less hides it, or there's nothing to scroll
        if ui.scroll > 0 {
            assert!(ui.crown(&m, -1));
            let (items, n) = menu_layout(&m, ui.scroll);
            assert!(items[n - 1].0 < m.count - 1 || n == m.count - ui.scroll);
        }
    }
    assert_eq!(max_scroll(&short()), 4); // four one-line stories fill the list
    assert!(max_scroll(&widest()) >= 5);
    assert_eq!(max_scroll(&Model::new()), 0);
}

#[test]
fn titles_wrap_to_three_lines_in_the_list() {
    let m = real();
    let (x0, x1) = list_box();
    assert!(x1 - x0 >= 280, "{}", x1 - x0);
    for s in m.stories() {
        let (ls, n) = wrap(s.title(), x1 - x0, MENU_LINES);
        assert!((1..=MENU_LINES).contains(&n));
        // the fixture's titles show whole
        assert_eq!(ls[..n].join(" "), s.title());
        for l in &ls[..n] {
            assert!(width(l) <= x1 - x0, "{l:?}");
        }
    }
    // and with their meta line in full
    for s in m.stories() {
        let full = format::meta(s.points, s.comments, clock().age(s.time));
        assert!(width(full.as_str()) <= x1 - x0, "{full:?}");
    }
    // a story shows the fixture's titles whole, and the longest real ones (80 characters)
    let (d0, d1) = detail_box();
    let long = Story::new("Show HN: I built a tiny relational database in 4,000 lines of C, and you can too!", 1, None, 0);
    assert_eq!(long.title().len(), 81);
    for s in m.stories().iter().chain([&long]) {
        let (ls, n) = wrap(s.title(), d1 - d0, DETAIL_LINES);
        assert!(n <= 4, "{ls:?}");
        assert!(ls[..n].iter().all(|l| width(l) <= d1 - d0), "{ls:?}");
    }
    // a pathological one: the last of six lines is cut
    for s in widest().stories() {
        let (ls, n) = wrap(s.title(), d1 - d0, DETAIL_LINES);
        assert!(n <= DETAIL_LINES);
        assert!(ls[..n - 1].iter().all(|l| width(l) <= d1 - d0), "{ls:?}");
    }
}

#[test]
fn menu_taps() {
    let m = real();
    let mut ui = Ui::new();
    let (items, n) = menu_layout(&m, 0);
    assert!(n >= 2);
    for &(i, y, h) in &items[..n] {
        assert_eq!(menu_hit(&m, &ui, C, y + 1), Hit::Open(i));
        assert_eq!(menu_hit(&m, &ui, C, y + h - 1), Hit::Open(i));
        assert_eq!(menu_hit(&m, &ui, C, y + h / 2), Hit::Open(i));
    }
    // the rule between two stories splits them
    let (_, y1, h1) = items[0];
    assert_eq!(menu_hit(&m, &ui, C, y1 + h1 + ITEM_GAP / 2 - 1), Hit::Open(0));
    assert_eq!(menu_hit(&m, &ui, C, y1 + h1 + ITEM_GAP / 2), Hit::Open(1));
    assert_eq!(menu_hit(&m, &ui, C, PILL_Y + 10), Hit::Refresh);
    assert_eq!(menu_hit(&m, &ui, C, 20), Hit::Nothing);
    assert_eq!(menu_hit(&m, &ui, C, 66), Hit::Nothing);
    // scrolled: the first row is the scroll's story
    ui.crown(&m, 1);
    ui.crown(&m, 1);
    assert_eq!(menu_hit(&m, &ui, C, LIST_TOP + 2), Hit::Open(2));
    // a story open: any tap goes back, the crown steps through the stories
    ui.detail = Some(0);
    assert_eq!(menu_hit(&m, &ui, C, 200), Hit::Back);
    assert_eq!(menu_hit(&m, &ui, C, PILL_Y + 10), Hit::Back);
    assert!(!ui.crown(&m, -1));
    assert!(ui.crown(&m, 1));
    assert_eq!(ui.detail, Some(1));
    for _ in 0..20 {
        ui.crown(&m, 1);
    }
    assert_eq!(ui.detail, Some(7));
    // the help text has no rows
    let mut m = Model::new();
    m.status = Status::Ask;
    assert_eq!(menu_hit(&m, &Ui::new(), C, LIST_TOP + 10), Hit::Nothing);
    assert_eq!(menu_hit(&m, &Ui::new(), C, PILL_Y + 10), Hit::Refresh);
    let m = Model::new();
    assert_eq!(menu_hit(&m, &Ui::new(), C, LIST_TOP + 10), Hit::Nothing);
}

#[test]
fn page_taps_cycle_threes() {
    let m = real();
    assert_eq!(groups(&m), 3);
    assert_eq!(page_hit(&m), Hit::Next);
    let mut one = real();
    one.count = 3;
    assert_eq!(page_hit(&one), Hit::Nothing);
    assert_eq!(page_hit(&Model::new()), Hit::Nothing);
    // fewer stories after an answer: back to the first three, nothing open past the end
    let mut ui = Ui { scroll: 5, detail: Some(7), group: 2 };
    ui.fit(&one);
    assert_eq!((ui.scroll, ui.detail, ui.group), (0, None, 0));
}

#[test]
fn the_page_shows_three_with_two_lines_each() {
    let (x0, x1) = page_box();
    for m in [real(), widest()] {
        // three headlines of two lines and their meta fit above the status line
        let mut y = PAGE_TOP;
        for s in m.stories().iter().take(PAGE_PER) {
            let (_, n) = wrap(s.title(), x1 - x0, 2);
            assert!(n <= 2);
            y += n as i32 * LINE_H + META_H + 14;
        }
        assert!(y - 14 <= 350, "{y}");
    }
}

#[test]
fn status_lines() {
    let st = |m: &Model, w: i32| status(m, w).0;
    let mut m = Model::new();
    assert_eq!(st(&m, WALL).as_str(), "No news yet");
    m.refresh(0);
    m.poll(0);
    assert_eq!(st(&m, WALL).as_str(), "Updating...");
    m.sent(0, 0);
    m.poll(0);
    m.sent(0, 0);
    m.poll(companion_rpc::RETRY_MS);
    assert_eq!(st(&m, WALL).as_str(), "No phone");
    let mut m = real();
    m.fetched = Some(WALL);
    assert_eq!(st(&m, WALL + 3).as_str(), "Updated 14:05");
    assert_eq!(status(&m, WALL + 61), (Line::of("Stale 14:05"), ACCENT));
    m.status = Status::Failed;
    assert_eq!(st(&m, WALL).as_str(), "Can't load 14:05");
    assert_eq!(st(&m, WALL + 61).as_str(), "Stale 14:05");
    // a silent phone with headlines: when they're from, "Stale" once they're old
    let mut q = real();
    q.fetched = Some(WALL);
    q.refresh(0);
    q.poll(0);
    q.poll(companion_rpc::RETRY_MS);
    assert!(q.silent());
    assert_eq!(st(&q, WALL + 2).as_str(), "No phone 14:05");
    assert_eq!(status(&q, WALL + 61), (Line::of("Stale 14:05"), ACCENT));
    m.status = Status::Denied;
    assert_eq!(st(&m, WALL).as_str(), "Off in Companion");
    let mut m = real();
    m.fetched = Some(WALL);
    m.hours = time_of_day::HourFormat::Twelve;
    assert_eq!(st(&m, WALL + 3).as_str(), "Updated 2:05 PM");
    m.status = Status::Ask;
    assert_eq!(st(&m, WALL).as_str(), "Allow on phone");
    // the clock key moves when the status or an age changes
    let m = real();
    let at = |min: i32| Clock { wall: clock().wall + min, utc: clock().utc + min };
    assert_eq!(clock_key(&m, at(0)).0, clock_key(&m, at(1)).0);
    assert_ne!(clock_key(&m, at(0)), clock_key(&m, at(61)));
    let mut fresh = real();
    fresh.stories[0].time = (clock().utc as u32) * 60 - 120; // 2 minutes old
    assert_ne!(clock_key(&fresh, at(0)), clock_key(&fresh, at(1)));
}
