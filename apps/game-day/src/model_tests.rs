//! A game day against a fake phone: the model asks, the phone answers from ESPN's saved documents (fixtures/) or
//! from documents a test writes, as FMC Companion would (http.get / http.request records of 121 bytes).
use super::*;
use companion_rpc::method;

pub struct Phone<'a> {
    /// (URL part, HTTP code, body): the first whose part is in the URL answers
    pub docs: Vec<(&'a str, u16, Vec<u8>)>,
    pub team: Option<&'a [u8]>,
    pub asked: Vec<String>,
}

fn reply(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
    let mut m = vec![b'R', b'1', b'A', id, status, index, total];
    m.extend_from_slice(record);
    m
}

impl Phone<'_> {
    /// Answers every request the model sends now; false when it sent none.
    pub fn round(&mut self, m: &mut Model, now: u32, wall: Wall) -> bool {
        let mut out = [0u8; JOINED_MAX];
        let mut msgs = [None, None];
        m.poll(now, wall, &mut out, &mut msgs);
        let sent: Vec<Vec<u8>> = msgs.iter().flatten().map(|x| x.as_bytes().to_vec()).collect();
        if sent.is_empty() {
            return false;
        }
        let (id, meth) = (sent[0][3], sent[0][4]);
        let answers = match meth {
            method::STORAGE_GET => {
                self.asked.push("storage team".into());
                match self.team {
                    Some(v) => vec![reply(id, OK, 0, 2, &(v.len() as u16).to_le_bytes()), reply(id, OK, 1, 2, v)],
                    None => vec![reply(id, OK, 0, 0, &[])],
                }
            }
            method::HTTP_GET | method::HTTP_REQUEST => {
                let url = if meth == method::HTTP_GET {
                    String::from_utf8(sent[0][5..].to_vec()).unwrap()
                } else {
                    let joined: Vec<u8> = sent.iter().flat_map(|p| p[7..].to_vec()).collect();
                    assert_eq!(joined[0], http::GET);
                    String::from_utf8(joined[2..2 + joined[1] as usize].to_vec()).unwrap()
                };
                assert!(url.starts_with(espn::HOST), "{url}");
                self.asked.push(url.clone());
                let (code, body) = self
                    .docs
                    .iter()
                    .find(|(k, _, _)| url.contains(k))
                    .map(|(_, c, b)| (*c, b.clone()))
                    .unwrap_or((404, b"{\"error\":{\"code\":404}}".to_vec()));
                let chunks: Vec<&[u8]> = body.chunks(121).collect();
                let total = 1 + chunks.len() as u8;
                let mut head = code.to_le_bytes().to_vec();
                head.extend((body.len() as u16).to_le_bytes());
                let mut v = vec![reply(id, OK, 0, total, &head)];
                for (i, c) in chunks.iter().enumerate() {
                    v.push(reply(id, OK, 1 + i as u8, total, c));
                }
                v
            }
            other => panic!("unexpected method {other:#x}"),
        };
        for a in answers {
            m.take(&a, now);
        }
        true
    }

    /// Rounds until the model has nothing more to ask now.
    pub fn settle(&mut self, m: &mut Model, now: u32, wall: Wall) {
        for _ in 0..40 {
            if !self.round(m, now, wall) {
                return;
            }
        }
        panic!("the model kept asking");
    }
}

fn fx(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/src/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn status(state: &str, name: &str, period: u8, clock: &str) -> Vec<u8> {
    format!(
        r#"{{"clock":0.0,"displayClock":"{clock}","period":{period},"type":{{"id":"2","name":"{name}","state":"{state}","completed":false,"shortDetail":"x"}}}}"#
    )
    .into_bytes()
}

fn score(v: u16) -> Vec<u8> {
    format!(r#"{{"$ref":"http://x","value":{v}.0,"displayValue":"{v}"}}"#).into_bytes()
}

pub fn wall_at(y: i32, mo: u32, d: u32, h: i64, mi: i64) -> Wall {
    Wall { local_min: date::days(y, mo, d) * 1440 + h * 60 + mi, offset_min: -360 }
}

/// The documents of 2026-12-29: Chicago 12-3, next home vs Detroit 1/3 4:25 PM EST, then 1/10 TBD.
pub fn phone_dec29() -> Phone<'static> {
    let mut road = fx("record-home.json");
    let at = road.windows(5).position(|w| w == b"\"7-1\"").unwrap();
    road[at + 1..at + 4].copy_from_slice(b"5-2");
    let who_det = String::from_utf8(fx("competitors.json")).unwrap().replace("competitors/9", "competitors/8");
    Phone {
        docs: vec![
            ("/teams/3/events?dates=20261227-", 200, fx("games.json")),
            ("events/401873169/competitions/401873169/status", 200, fx("status-pre.json")),
            ("events/401873169/competitions/401873169/competitors/3/score", 200, score(0)),
            ("events/401873169/competitions/401873169/competitors/8/score", 200, score(0)),
            ("events/401873169/competitions/401873169/competitors", 200, who_det.into_bytes()),
            ("records/13", 200, fx("record-home.json")),
            ("records/14", 200, road),
        ],
        team: None,
        asked: vec![],
    }
}

#[test]
fn a_full_look_finds_the_next_game_and_the_record() {
    let m = Box::leak(Box::new(Model::new()));
    let mut p = phone_dec29();
    let wall = wall_at(2026, 12, 29, 14, 0);
    m.look(0);
    p.settle(m, 0, wall);
    assert_eq!(m.team, 3);
    assert_eq!(m.record, Some((12, 3, 0)));
    let g = m.games[0];
    assert_eq!(g.id, 401873169);
    assert_eq!(g.state(), Some(State::Pre));
    assert_eq!(g.who, Some(Matchup { opponent: 8, home: true, won: Some(true) }));
    assert_eq!(m.games[1].id, 401873173);
    assert_eq!(m.phone, super::Phone::Fine);
    // nothing more until the next look in 30 minutes (kickoff is days away)
    assert!(!p.round(m, 1_000, wall));
    assert_eq!(m.wait(1_000, wall), LOOK_MS - 1_000);
    assert_eq!(p.asked.len(), 6, "{:?}", p.asked);
}

#[test]
fn the_team_comes_from_the_phone() {
    let m = Box::leak(Box::new(Model::new()));
    let mut p = phone_dec29();
    p.team = Some(b"9");
    m.look(0);
    p.settle(m, 0, wall_at(2026, 12, 29, 14, 0));
    assert_eq!(m.team, 9);
    assert!(p.asked.iter().any(|u| u.contains("/teams/9/events")));
}

#[test]
fn a_live_game_polls_and_buzzes_on_a_score() {
    let m = Box::leak(Box::new(Model::new()));
    let mut p = phone_dec29();
    let mut wall = wall_at(2027, 1, 3, 15, 0); // 15:00 CST, kickoff 15:25 CST
    p.docs[0].0 = "/teams/3/events?dates=20270101-";
    m.look(0);
    p.settle(m, 0, wall);
    assert_eq!(m.games[0].state(), Some(State::Pre));
    // within the hour before kickoff: the status every minute
    assert_eq!(m.wait(0, wall), SOON_MS);
    let set = |p: &mut Phone, k: &str, v: Vec<u8>| p.docs.iter_mut().find(|d| d.0.ends_with(k)).unwrap().2 = v;
    set(&mut p, "/status", status("in", "STATUS_IN_PROGRESS", 1, "15:00"));
    wall.local_min += 26;
    p.settle(m, SOON_MS, wall);
    assert_eq!(m.games[0].state(), Some(State::In));
    assert_eq!((m.games[0].ours, m.games[0].theirs), (Some(0), Some(0)));
    assert_eq!(m.take_buzz(), None); // the first score read is no score
    // 20 s later Chicago has 7
    set(&mut p, "/status", status("in", "STATUS_IN_PROGRESS", 1, "9:41"));
    set(&mut p, "competitors/3/score", score(7));
    let t = SOON_MS + LIVE_MS;
    assert_eq!(m.wait(SOON_MS, wall), LIVE_MS);
    p.settle(m, t, wall);
    assert_eq!(m.games[0].ours, Some(7));
    assert_eq!(m.take_buzz(), Some(7));
    assert_eq!(m.take_buzz(), None);
    // Detroit's score buzzes nothing
    set(&mut p, "competitors/8/score", score(3));
    p.settle(m, t + LIVE_MS, wall);
    assert_eq!((m.games[0].theirs, m.take_buzz()), (Some(3), None));
    // final: no more live polls
    set(&mut p, "/status", fx("status-final.json"));
    p.settle(m, t + 2 * LIVE_MS, wall);
    assert_eq!(m.games[0].state(), Some(State::Post));
    let asked = p.asked.len();
    assert!(!p.round(m, t + 3 * LIVE_MS, wall));
    assert_eq!(p.asked.len(), asked);
}

#[test]
fn allow_on_the_phone_then_it_answers() {
    let m = Box::leak(Box::new(Model::new()));
    let wall = wall_at(2026, 12, 29, 14, 0);
    m.look(0);
    let mut out = [0u8; JOINED_MAX];
    let mut msgs = [None, None];
    m.poll(0, wall, &mut out, &mut msgs); // storage: no grant needed
    let id = msgs[0].unwrap().as_bytes()[3];
    m.take(&reply(id, OK, 0, 0, &[]), 0);
    m.poll(0, wall, &mut out, &mut msgs); // the games: the phone asks the user
    let id = msgs[0].unwrap().as_bytes()[3];
    m.take(&reply(id, ASK, 0, 0, &[]), 0);
    assert_eq!(m.phone, super::Phone::Ask);
    m.poll(5_000, wall, &mut out, &mut msgs);
    assert!(msgs[0].is_none()); // waits 10 s
    let mut p = phone_dec29();
    p.settle(m, ASK_AGAIN_MS, wall);
    assert_eq!(m.phone, super::Phone::Fine);
    assert_eq!(m.games[0].id, 401873169);
}

#[test]
fn a_silent_phone_retries() {
    let m = Box::leak(Box::new(Model::new()));
    let wall = wall_at(2026, 12, 29, 14, 0);
    m.look(0);
    let mut out = [0u8; JOINED_MAX];
    let mut msgs = [None, None];
    m.poll(0, wall, &mut out, &mut msgs);
    assert!(msgs[0].is_some());
    m.poll(companion_rpc::RETRY_MS, wall, &mut out, &mut msgs);
    assert!(msgs[0].is_some());
    assert_eq!(m.phone, super::Phone::Silent);
}

#[test]
fn keeps_and_loads() {
    let m = Box::leak(Box::new(Model::new()));
    let mut p = phone_dec29();
    m.look(0);
    p.settle(m, 0, wall_at(2026, 12, 29, 14, 0));
    let mut b = [0u8; SAVE_LEN];
    let n = m.save(&mut b);
    let back = Box::leak(Box::new(Model::new()));
    back.load(&b[..n]);
    assert_eq!(back.team, m.team);
    assert_eq!(back.record, m.record);
    assert_eq!(back.games, m.games);
    let other = Box::leak(Box::new(Model::new()));
    other.load(&b[..n - 1]);
    assert_eq!(other.games[0].id, 0);
}
