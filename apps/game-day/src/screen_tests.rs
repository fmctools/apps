use super::*;
use crate::model::tests::{phone_dec29, wall_at};
use crate::model::{Model, Scored};

fn looked(wall: Wall) -> &'static mut Model {
    let m = Box::leak(Box::new(Model::new()));
    m.look(0);
    phone_dec29().settle(m, 0, wall);
    m
}

/// Screens of every kind, for the batch test in view.rs.
pub fn samples() -> Vec<Screen> {
    let wall = wall_at(2026, 12, 29, 14, 0);
    let m = looked(wall);
    let mut v = vec![screen(m, 0, wall, Hours::Twelve), screen(m, 0, wall, Hours::TwentyFour)];
    let g = &mut m.games[0];
    g.status = Some(crate::espn::Status { state: State::In, period: 3, clock: 252, ..Default::default() });
    g.ours = Some(21);
    g.theirs = Some(17);
    m.scored = Some(Scored { points: 7, at: 0 });
    v.push(screen(m, 0, wall, Hours::Twelve));
    m.games[0].status = Some(crate::espn::Status { state: State::Post, period: 5, ..Default::default() });
    m.games[1].status = crate::espn::status_of(include_bytes!("fixtures/status-tbd.json"));
    m.games[1].who = Some(crate::espn::Matchup { opponent: 9, home: false, won: None });
    v.push(screen(m, SCORED_MS, wall, Hours::Twelve));
    v
}

#[test]
fn next_game() {
    let wall = wall_at(2026, 12, 29, 14, 0); // Tue 2:00 PM CST
    let m = looked(wall);
    let s = screen(m, 0, wall, Hours::Twelve);
    assert_eq!(s.top.as_str(), "Next game");
    assert_eq!(s.big.as_str(), "vs DET");
    assert_eq!(s.one.as_str(), "Sun 3:25 PM"); // 4:25 PM EST, the watch is on Central
    assert_eq!(s.two.as_str(), "In 5d 1h, 12-3");
    assert_eq!(screen(m, 0, wall, Hours::TwentyFour).one.as_str(), "Sun 15:25");
    let (t, v) = card(&s);
    assert_eq!((t.as_str(), v.as_str()), ("vs DET", "Next game\nSun 3:25 PM"));
    // the day of the game
    let s = screen(m, 0, wall_at(2027, 1, 3, 13, 0), Hours::Twelve);
    assert_eq!((s.one.as_str(), s.two.as_str()), ("Today 3:25 PM", "In 2h 25m, 12-3"));
    let s = screen(m, 0, wall_at(2027, 1, 3, 15, 10), Hours::Twelve);
    assert_eq!(s.two.as_str(), "In 15 min, 12-3");
}

#[test]
fn live_and_final() {
    let s = samples();
    assert_eq!(s[2].top.as_str(), "Touchdown!");
    assert!(s[2].hot);
    assert_eq!(s[2].big.as_str(), "CHI 21\nDET 17");
    assert_eq!(s[2].ring, (2 * 900 + 900 - 252) * 100 / 3600);
    let (t, v) = card(&s[2]);
    assert_eq!((t.as_str(), v.as_str()), ("CHI 21  DET 17", "Touchdown!\n12-3"));
    assert_eq!(s[3].top.as_str(), "Final (OT)");
    assert_eq!(s[3].one.as_str(), "Won, 12-3");
    assert_eq!(s[3].two.as_str(), "Next at GB Sun");
    assert_eq!(s[3].ring, 100);
}

#[test]
fn clock_formats() {
    let mut l = Line::new();
    clock(&mut l, 0, Hours::Twelve);
    assert_eq!(l.as_str(), "12:00 AM");
    let mut l = Line::new();
    clock(&mut l, 12 * 60 + 5, Hours::Twelve);
    assert_eq!(l.as_str(), "12:05 PM");
    let mut l = Line::new();
    clock(&mut l, 9 * 60 + 5, Hours::TwentyFour);
    assert_eq!(l.as_str(), "09:05");
    assert_eq!(word(6), "Touchdown!");
    assert_eq!(word(3), "Field goal!");
}

#[test]
fn before_anything_and_asking() {
    let m = Box::leak(Box::new(Model::new()));
    let wall = wall_at(2026, 12, 29, 14, 0);
    let s = screen(m, 0, wall, Hours::Twelve);
    assert_eq!((s.big.as_str(), s.one.as_str()), ("CHI", "Loading"));
    m.phone = crate::model::Phone::Ask;
    assert_eq!(screen(m, 0, wall, Hours::Twelve).two.as_str(), "Allow on your phone");
}
