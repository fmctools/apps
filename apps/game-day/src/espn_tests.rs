//! Against ESPN's own answers, saved 2026-12-29 (fixtures/), and the live shapes ESPN sends during a game.
use super::*;

const LIVE: &[u8] = br#"{"$ref":"http://x/status","clock":252.0,"displayClock":"4:12","period":3,"type":{"id":"2","name":"STATUS_IN_PROGRESS","state":"in","completed":false,"description":"In Progress","detail":"4:12 - 3rd Quarter","shortDetail":"4:12 - 3rd"}}"#;
const HALF: &[u8] = br#"{"clock":0.0,"displayClock":"0:00","period":2,"type":{"id":"23","name":"STATUS_HALFTIME","state":"in","completed":false,"description":"Halftime","detail":"Halftime","shortDetail":"Halftime"}}"#;

#[test]
fn urls_fit_and_read_right() {
    assert_eq!(
        games(3, 2026, date::days(2026, 12, 27), date::days(2027, 7, 15)).as_str(),
        "https://sports.core.api.espn.com/v2/sports/football/leagues/nfl/seasons/2026/teams/3/events?dates=20261227-20270715"
    );
    assert_eq!(
        status(401873169, 123_456).as_str(),
        "https://sports.core.api.espn.com/v2/sports/football/leagues/nfl/events/401873169/competitions/401873169/status?n=23456"
    );
    assert!(status(401873169, 99_999).as_str().len() <= 123); // http.get
    assert!(competitors(401873169).as_str().len() <= 123);
    assert!(record(34, 2026, false).as_str().len() <= 123);
    // a score's URL is longer than http.get takes: it goes as http.request
    assert!(score(401873169, 34, 99_999).as_str().ends_with("/competitors/34/score?n=99999"));
    assert_eq!(
        record(3, 2026, true).as_str(),
        "https://sports.core.api.espn.com/v2/sports/football/leagues/nfl/seasons/2026/types/2/teams/3/records/13"
    );
    assert_eq!(season(2027, 1), 2026);
    assert_eq!(season(2026, 9), 2026);
}

#[test]
fn games_list() {
    let mut ids = [0u32; 4];
    let n = event_ids(include_bytes!("fixtures/games.json"), &mut ids);
    assert_eq!(&ids[..n], &[401873169, 401873173]);
    let mut one = [0u32; 1];
    assert_eq!(event_ids(include_bytes!("fixtures/games.json"), &mut one), 1);
    assert_eq!(one[0], 401873169); // the earliest stays
    assert_eq!(event_ids(br#"{"count":0,"items":[]}"#, &mut ids), 0);
}

#[test]
fn statuses() {
    let s = status_of(include_bytes!("fixtures/status-final.json")).unwrap();
    assert_eq!((s.state, s.period, s.phase), (State::Post, 4, Phase::Play));

    let s = status_of(include_bytes!("fixtures/status-pre.json")).unwrap();
    assert_eq!(s.state, State::Pre);
    assert_eq!(s.kick, Kick { month: 1, day: 3, minute: Some(16 * 60 + 25), zone: -300 });
    let today = date::days(2026, 12, 29);
    // 4:25 PM EST = 21:25 UTC
    assert_eq!(s.kick.utc_min(today), Some(date::days(2027, 1, 3) * 1440 + 21 * 60 + 25));

    let s = status_of(include_bytes!("fixtures/status-tbd.json")).unwrap();
    assert_eq!(s.kick, Kick { month: 1, day: 10, minute: None, zone: -300 });
    assert_eq!(s.kick.utc_min(today), None);
    assert_eq!(s.kick.day_on_or_after(today), Some(date::days(2027, 1, 10)));

    let s = status_of(LIVE).unwrap();
    assert_eq!((s.state, s.period, s.clock, s.phase), (State::In, 3, 252, Phase::Play));
    let s = status_of(HALF).unwrap();
    assert_eq!((s.state, s.phase), (State::In, Phase::Halftime));
    assert_eq!(status_of(b"{}"), None);
}

#[test]
fn kick_times() {
    assert_eq!(kick(b"12/25 - 12:00 PM CST").unwrap().minute, Some(12 * 60));
    assert_eq!(kick(b"9/7 - 12:30 AM EDT").unwrap(), Kick { month: 9, day: 7, minute: Some(30), zone: -240 });
    assert_eq!(kick(b"Final"), None);
    assert_eq!(kick(b"Halftime"), None);
    // a game the day before (on now, late at night) still gets this year's date
    let k = kick(b"12/28 - 8:20 PM EST").unwrap();
    assert_eq!(k.day_on_or_after(date::days(2026, 12, 29)), Some(date::days(2026, 12, 28)));
}

#[test]
fn who_plays() {
    let m = matchup(include_bytes!("fixtures/competitors.json"), 3).unwrap();
    assert_eq!(m, Matchup { opponent: 9, home: true, won: Some(true) });
    let m = matchup(include_bytes!("fixtures/competitors.json"), 9).unwrap();
    assert_eq!(m, Matchup { opponent: 3, home: false, won: Some(false) });
    assert_eq!(matchup(include_bytes!("fixtures/competitors.json"), 8), None);
}

#[test]
fn scores_and_records() {
    assert_eq!(score_of(include_bytes!("fixtures/score.json")), Some(21));
    assert_eq!(record_of(include_bytes!("fixtures/record-home.json")), Some((7, 1, 0)));
    assert_eq!(record_of(br#"{"summary":"8-8-1"}"#), Some((8, 8, 1)));
    assert_eq!(record_of(br#"{"summary":"x"}"#), None);
}
