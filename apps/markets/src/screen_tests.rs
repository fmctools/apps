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
fn every_row_shows_its_price_and_change_in_full() {
    // with the real prices nothing is cut: price, gap, arrow, change fit each row's chord
    let m = real();
    for scroll in 0..=N - ROWS {
        for r in 0..ROWS {
            let i = scroll + r;
            let (_, x0, x1) = menu_row(r);
            let need = width(m.price_text(i).as_str()) + CHAR + 16 + width(m.change_text(i).as_str());
            assert!(need <= x1 - x0 - 2 * (PAD + 8), "row {r} item {i}: {need} > {}", x1 - x0 - 2 * (PAD + 8));
        }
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
    assert_eq!(page_hit(&m, C, 100), Hit::Refresh);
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
    // the clock key moves when a quote goes stale
    let m = real();
    assert_eq!(clock_key(&m, WALL + 5), clock_key(&m, WALL + 6));
    assert_ne!(clock_key(&m, WALL + 5), clock_key(&m, WALL + 31));
}

#[test]
fn page_price_scale() {
    assert_eq!(fit_scale("7,344.73", PRICE_Y), 5);
    assert_eq!(fit_scale("60,070.75", PRICE_Y), 4);
    assert!(fit_scale("92,233,720,368,547,758.07", PRICE_Y) == 2);
}
