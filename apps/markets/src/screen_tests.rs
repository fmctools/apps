extern crate std;

use super::*;
use crate::model::{BTC, Quote};
use cmf_wp2_ui::Fb;
use std::vec;

const WALL: i32 = 1440 * 20_000 + 14 * 60 + 5;

fn full(price: i64, change: i32) -> Model {
    let mut m = Model::new();
    for q in m.quotes.iter_mut() {
        *q = Some(Quote { price, change: Some(change), at: WALL });
    }
    m.status = [Status::Ok; 2];
    m
}

fn real() -> Model {
    let mut m = full(0, 0);
    let qs: [(i64, i32); N] = [
        (73_447_300, 65),
        (244_792_070, 145),
        (508_237_300, 10),
        (253_736_800, -27),
        (106_951_600, -3),
        (600_707_500, 232),
        (591_050_000, -27),
        (16_560_800, 138),
        (717_800, 0),
    ];
    for (q, (p, c)) in m.quotes.iter_mut().zip(qs) {
        *q = Some(Quote { price: p, change: Some(c), at: WALL });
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

fn states() -> std::vec::Vec<Model> {
    let mut v = vec![Model::new(), real(), full(i64::MAX, i32::MIN), full(1, 99_999), full(999_999_999_999, -99_999)];
    let mut ask = Model::new();
    ask.status[0] = Status::Ask;
    v.push(ask);
    let mut denied = Model::new();
    denied.status = [Status::Denied, Status::Failed];
    v.push(denied);
    let mut stale = real();
    stale.quotes[2].as_mut().unwrap().at = WALL - 600;
    stale.quotes[3] = None;
    v.push(stale);
    v
}

#[test]
fn menu_stays_inside_the_circle() {
    for m in states() {
        for scroll in 0..=N - ROWS {
            let ui = Ui { scroll };
            inside(|fb| menu(fb, &m, &ui, WALL + 1));
            inside(|fb| menu(fb, &m, &ui, WALL + 1000));
        }
    }
}

#[test]
fn page_stays_inside_the_circle() {
    for mut m in states() {
        for p in 0..N {
            m.pinned = p;
            inside(|fb| page(fb, &m, WALL + 1));
        }
    }
}

#[test]
fn every_row_shows_its_name_price_and_change_in_full() {
    // with the real prices nothing is cut: name, gap, price on line 1; arrow and change on line 2
    let m = real();
    for scroll in 0..=N - ROWS {
        for r in 0..ROWS {
            let i = scroll + r;
            let (l, rt) = menu_text(r);
            let need = width(INSTRUMENTS[i].name) + GAP + width(m.price_text(i).as_str());
            assert!(need <= rt - l, "row {r} item {i}: {need} > {}", rt - l);
            assert!(change_width(&m, i, true) <= rt - l);
        }
    }
    // the page's others: full name, price and change on one line
    let (x0, x1) = page_text();
    for i in 0..N {
        let need = width(INSTRUMENTS[i].name) + GAP + width(m.price_text(i).as_str()) + GAP + change_column();
        assert!(need <= x1 - x0, "item {i}: {need} > {}", x1 - x0);
    }
}

/// The columns of lit pixels in rows y0..y1, as (first, last).
fn lit_x(fb: &Fb, y0: i32, y1: i32, x0: i32, x1: i32, c: u16) -> Option<(i32, i32)> {
    let xs = (x0..x1).filter(|&x| (y0..y1).any(|y| fb.at(x, y) == c));
    let v: std::vec::Vec<i32> = xs.collect();
    Some((*v.first()?, *v.last()?))
}

#[test]
fn prices_and_changes_are_right_aligned() {
    let m = real();
    let ui = Ui::new();
    let mut px = vec![0u16; (SIZE * SIZE) as usize];
    let mut fb = Fb::new(&mut px);
    menu(&mut fb, &m, &ui, WALL + 1);
    let mut ends = std::vec::Vec::new();
    for r in 0..ROWS {
        let (y, _, x1) = menu_row(r);
        let (l, _) = menu_text(r);
        let mid = (l + x1) / 2;
        // the price on line 1 (white, right half) and the change on line 2 (green or red)
        let price = lit_x(&fb, y + 6, y + 28, mid, x1, WHITE).unwrap();
        let c = colour(m.quotes[r].unwrap().change);
        let change = lit_x(&fb, y + 30, y + 54, mid, x1, c).unwrap();
        ends.push((price.1, change.1));
    }
    for w in ends.windows(2) {
        assert!((w[0].0 - w[1].0).abs() <= 2 && (w[0].1 - w[1].1).abs() <= 2, "{ends:?}");
    }
}

#[test]
fn title_and_page_name_clear_the_status_bar() {
    // the loader's clock sits at the top centre, about 72 px wide from y 4: nothing lit above y 30 near it
    for m in states() {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        menu(&mut fb, &m, &Ui::new(), WALL + 1);
        assert!(lit_x(&fb, 0, 32, C - 60, C + 60, ACCENT).is_none());
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        page(&mut fb, &m, WALL + 1);
        assert!((0..32).all(|y| (0..SIZE).all(|x| fb.at(x, y) == BLACK)));
    }
}

#[test]
fn menu_taps() {
    let mut m = real();
    let mut ui = Ui::new();
    for r in 0..ROWS {
        let (y, _, _) = menu_row(r);
        assert_eq!(menu_hit(&m, &ui, C, y + ROW_H / 2), Hit::Pin(r));
    }
    assert!(ui.crown(1));
    for _ in 0..10 {
        ui.crown(5);
    }
    assert_eq!(ui.scroll, N - ROWS);
    assert!(!ui.crown(1));
    assert_eq!(menu_hit(&m, &ui, C, LIST_TOP + 1), Hit::Pin(N - ROWS));
    assert_eq!(menu_hit(&m, &ui, C, PILL_Y + 10), Hit::Refresh);
    assert_eq!(menu_hit(&m, &ui, C, 20), Hit::Nothing);
    assert!(ui.crown(-1));
    // the help text has no rows
    m.quotes = [None; N];
    m.status[0] = Status::Ask;
    assert_eq!(menu_hit(&m, &ui, C, LIST_TOP + 10), Hit::Nothing);
}

#[test]
fn page_taps_pin_the_others() {
    let mut m = real();
    m.pinned = BTC;
    let o = others(&m);
    assert_eq!(o, [0, 1, 7, 2]);
    assert!(!o.contains(&BTC));
    for (r, &i) in o.iter().enumerate() {
        assert_eq!(page_hit(&m, C, OTHERS_Y + r as i32 * OTHER_H + 5), Hit::Pin(i));
    }
    assert_eq!(page_hit(&m, C, PRICE_Y + 10), Hit::Refresh);
    assert_eq!(page_hit(&m, C, OTHERS_Y - 1), Hit::Refresh);
    m.pinned = 0;
    assert_eq!(others(&m), [6, 1, 7, 2]);
}

#[test]
fn status_lines() {
    let st = |m: &Model, w: i32| status(m, w).0;
    let mut m = Model::new();
    assert_eq!(st(&m, WALL).as_str(), "No prices yet");
    m.refresh(0);
    m.poll(0);
    assert_eq!(st(&m, WALL).as_str(), "Updating...");
    m.poll(companion_rpc::RETRY_MS);
    assert_eq!(st(&m, WALL).as_str(), "No phone");
    let mut m = real();
    assert_eq!(st(&m, WALL + 3).as_str(), "Updated 14:05");
    assert_eq!(status(&m, WALL + 31), (Line::of("Stale 14:05"), ACCENT));
    m.status[1] = Status::Failed;
    assert_eq!(st(&m, WALL).as_str(), "Can't load 14:05");
    m.status[1] = Status::Denied;
    assert_eq!(st(&m, WALL).as_str(), "Off in Companion");
    m.status[0] = Status::Ask;
    assert_eq!(st(&m, WALL).as_str(), "Allow on phone");
    let mut m = real();
    m.hours = time_of_day::HourFormat::Twelve;
    assert_eq!(st(&m, WALL + 3).as_str(), "Updated 2:05 PM");
    // the clock key moves when a quote goes stale
    let m = real();
    assert_eq!(clock_key(&m, WALL + 5), clock_key(&m, WALL + 6));
    assert_ne!(clock_key(&m, WALL + 5), clock_key(&m, WALL + 31));
}

#[test]
fn page_price_pitch() {
    assert_eq!(fit_pitch("7,344.73", PRICE_Y), (6, "7,344.73"));
    assert_eq!(fit_pitch("59,105", PRICE_Y), (6, "59,105"));
    assert_eq!(fit_pitch("60,070.75", PRICE_Y), (5, "60,070.75"));
    let (p, shown) = fit_pitch("92,233,720,368,547,758.07", PRICE_Y);
    assert_eq!(p, 2);
    assert!(shown.len() < 26 && "92,233,720,368,547,758.07".starts_with(shown));
    // a comma and a point take less room than a digit; gaps stay between the dots
    assert_eq!(dot_width("1,2.3", 1), 8 + 4 + 8 + 3 + 8 - 1);
    for p in PITCHES {
        assert!((1..p).contains(&dot_size(p)), "{p}");
    }
}
