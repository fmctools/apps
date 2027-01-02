//! ESPN's public NFL data (sports.core.api.espn.com, no key): the URLs the watch asks for and what it reads from
//! the answers. Each document asked for is small (250 B to 2.8 KB), under the phone's 3751-byte limit; the big
//! scoreboard and team pages are never asked for.
//!
//! - a team's games from a date on: `seasons/<year>/teams/<id>/events?dates=<from>-<to>`, a list of event links;
//! - a game's state: `events/<e>/competitions/<e>/status` (pre, in, post; quarter, clock; before kickoff the date
//!   and time in `shortDetail`, "1/3 - 4:25 PM EST");
//! - who plays: `…/competitors`, the two team ids, home and away, the winner once it is over;
//! - a score: `…/competitors/<team>/score`;
//! - the record: `seasons/<year>/types/2/teams/<id>/records/13` (home) and `/14` (road); the overall one is too big.

use crate::date;
use crate::json;
use core::fmt::Write;

pub const HOST: &str = "https://sports.core.api.espn.com/v2/sports/football/leagues/nfl/";

/// A URL being built; the longest is about 130 bytes.
pub struct Url {
    buf: [u8; 160],
    len: usize,
}

impl Write for Url {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        let end = self.len + b.len();
        if end > self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..end].copy_from_slice(b);
        self.len = end;
        Ok(())
    }
}

impl Url {
    fn new() -> Url {
        let mut u = Url { buf: [0; 160], len: 0 };
        let _ = u.write_str(HOST);
        u
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

/// The season a date belongs to: the year it started in (September), so January's games are last year's season.
pub fn season(year: i32, month: u32) -> i32 {
    if month >= 3 { year } else { year - 1 }
}

fn ymd(u: &mut Url, day: i64) {
    let (y, m, d) = date::civil(day);
    let _ = write!(u, "{y:04}{m:02}{d:02}");
}

/// The team's games from `from` to `to` (days since 2000), any season type.
pub fn games(team: u8, season: i32, from: i64, to: i64) -> Url {
    let mut u = Url::new();
    let _ = write!(u, "seasons/{season}/teams/{team}/events?dates=");
    ymd(&mut u, from);
    let _ = u.write_str("-");
    ymd(&mut u, to);
    u
}

fn event(event: u32, rest: &str) -> Url {
    let mut u = Url::new();
    let _ = write!(u, "events/{event}/competitions/{event}/{rest}");
    u
}

/// `tick` changes the URL so that no cache on the way answers with an old clock.
pub fn status(e: u32, tick: u32) -> Url {
    let mut u = event(e, "status");
    let _ = write!(u, "?n={}", tick % 100_000);
    u
}

pub fn competitors(e: u32) -> Url {
    event(e, "competitors")
}

pub fn score(e: u32, team: u8, tick: u32) -> Url {
    let mut u = event(e, "competitors");
    let _ = write!(u, "/{team}/score?n={}", tick % 100_000);
    u
}

/// `home` true: the home record (13), else the road record (14).
pub fn record(team: u8, season: i32, home: bool) -> Url {
    let mut u = Url::new();
    let _ = write!(u, "seasons/{season}/types/2/teams/{team}/records/{}", if home { 13 } else { 14 });
    u
}

/// Event ids in a list of games, smallest first (ESPN numbers a season's games in the order they are played).
pub fn event_ids(body: &[u8], out: &mut [u32]) -> usize {
    let mut n = 0;
    let mut at = 0;
    while let Some(p) = json::find(body, b"/events/", at) {
        at = p + 8;
        let Some(id) = json::number(&body[at..]).filter(|&v| v > 0) else { continue };
        let id = id as u32;
        if out[..n].contains(&id) {
            continue;
        }
        if n < out.len() {
            out[n] = id;
            n += 1;
        } else if let Some(max) = out.iter_mut().max().filter(|m| **m > id) {
            *max = id; // keep the earliest ones
        }
    }
    out[..n].sort_unstable();
    n
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Pre,
    In,
    Post,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Play,
    Halftime,
    EndOfQuarter,
    Delayed,
    Postponed,
}

/// Kickoff as ESPN writes it before the game, in the time zone it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Kick {
    pub month: u8,
    pub day: u8,
    /// minutes after midnight in `zone`, `None` while the time is "TBD"
    pub minute: Option<u16>,
    /// the zone's offset from UTC in minutes
    pub zone: i16,
}

impl Kick {
    /// Kickoff in UTC minutes since 2000, with the year of the next such date on or after `today` (days since 2000),
    /// a day back allowed for a game that is on now. `None` while the time is TBD.
    pub fn utc_min(&self, today: i64) -> Option<i64> {
        let day = self.day_on_or_after(today)?;
        Some(day * date::MIN_PER_DAY + i64::from(self.minute?) - i64::from(self.zone))
    }

    /// The day (since 2000) of the date in ESPN's zone.
    pub fn day_on_or_after(&self, today: i64) -> Option<i64> {
        if !(1..=12).contains(&self.month) || !(1..=31).contains(&self.day) {
            return None;
        }
        let (y, _, _) = date::civil(today);
        [y - 1, y, y + 1]
            .into_iter()
            .map(|y| date::days(y, u32::from(self.month), u32::from(self.day)))
            .find(|&d| d >= today - 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Status {
    pub state: State,
    pub phase: Phase,
    /// 1..=4, 5 and up overtime, 0 before kickoff
    pub period: u8,
    /// seconds left in the quarter
    pub clock: u16,
    pub kick: Kick,
}

/// "4:12" or "12:00.0" in seconds.
fn clock_seconds(s: &[u8]) -> u16 {
    let mut parts = s.split(|&c| c == b':');
    let first = parts.next().and_then(json::number).unwrap_or(0).max(0) as u16;
    match parts.next().and_then(json::number) {
        Some(sec) => first.saturating_mul(60).saturating_add(sec.max(0) as u16),
        None => first,
    }
}

fn zone(z: &[u8]) -> i16 {
    match z {
        b"EST" => -300,
        b"EDT" => -240,
        b"CST" => -360,
        b"CDT" => -300,
        b"MST" => -420,
        b"MDT" => -360,
        b"PST" => -480,
        b"PDT" => -420,
        b"GMT" | b"UTC" => 0,
        b"BST" => 60,
        b"CET" => 60,
        b"CEST" => 120,
        _ => -300, // ESPN writes Eastern; an unknown name is most likely one of its spellings
    }
}

/// "1/3 - 4:25 PM EST", "1/10 - TBD"; `None` when it is not a date.
pub fn kick(s: &[u8]) -> Option<Kick> {
    let slash = s.iter().position(|&c| c == b'/')?;
    let month = json::number(&s[..slash])?;
    let day = json::number(&s[slash + 1..])?;
    let mut k = Kick { month: month as u8, day: day as u8, minute: None, zone: -300 };
    let dash = json::find(s, b" - ", slash)?;
    let rest = &s[dash + 3..];
    let colon = rest.iter().position(|&c| c == b':');
    if let Some(colon) = colon {
        let h = json::number(&rest[..colon])?;
        let m = json::number(&rest[colon + 1..])?;
        let mut words = rest[colon + 1..].split(|&c| c == b' ').skip(1);
        let pm = match words.next() {
            Some(b"PM") => true,
            Some(b"AM") => false,
            _ => return None,
        };
        let h = (h % 12) + if pm { 12 } else { 0 };
        k.minute = Some((h * 60 + m) as u16);
        k.zone = zone(words.next().unwrap_or(b"EST"));
    }
    Some(k)
}

pub fn status_of(body: &[u8]) -> Option<Status> {
    let state = match json::string(body, "state", 0)? {
        b"pre" => State::Pre,
        b"in" => State::In,
        b"post" => State::Post,
        _ => return None,
    };
    let name = json::string(body, "name", 0).unwrap_or(b"");
    let has = |w: &[u8]| json::find(name, w, 0).is_some();
    let phase = if has(b"HALFTIME") {
        Phase::Halftime
    } else if has(b"END_PERIOD") {
        Phase::EndOfQuarter
    } else if has(b"POSTPONED") || has(b"CANCELED") {
        Phase::Postponed
    } else if has(b"DELAY") {
        Phase::Delayed
    } else {
        Phase::Play
    };
    let short = json::string(body, "shortDetail", 0).unwrap_or(b"");
    let kick = kick(short)
        .or_else(|| json::string(body, "detail", 0).and_then(kick))
        .unwrap_or_default();
    Some(Status {
        state,
        phase,
        period: json::int(body, "period", 0).unwrap_or(0).clamp(0, 20) as u8,
        clock: json::string(body, "displayClock", 0).map_or(0, clock_seconds),
        kick,
    })
}

/// Who plays a game, as `team` sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Matchup {
    pub opponent: u8,
    pub home: bool,
    /// once the game is over: the team won (`Some(true)`), lost, or `None` (not decided, or a tie)
    pub won: Option<bool>,
}

pub fn matchup(body: &[u8], team: u8) -> Option<Matchup> {
    let mut ours: Option<(bool, Option<bool>)> = None;
    let mut opponent = None;
    // each item starts with its own link, ".../competitors/<id>?lang=…"; its score and record links go on past the
    // id ("/competitors/<id>/score") and are not item starts
    let mut at = item_start(body, 0);
    while let Some((p, id)) = at {
        let next = item_start(body, p);
        let item = &body[..next.map_or(body.len(), |n| n.0)];
        let home = json::string(item, "homeAway", p).map(|h| h == b"home").unwrap_or(false);
        let winner = json::boolean(item, "winner", p);
        if id == team {
            ours = Some((home, winner));
        } else {
            opponent = Some(id);
        }
        at = next;
    }
    let (home, won) = ours?;
    Some(Matchup { opponent: opponent?, home, won })
}

/// The next ".../competitors/<id>?" from `from`: where its id starts, and the id.
fn item_start(body: &[u8], from: usize) -> Option<(usize, u8)> {
    let mut at = from;
    while let Some(p) = json::find(body, b"/competitors/", at) {
        at = p + 13;
        let digits = body[at..].iter().take_while(|c| c.is_ascii_digit()).count();
        if body.get(at + digits) == Some(&b'?') {
            if let Some(id) = json::number(&body[at..]).filter(|v| (1..=255).contains(v)) {
                return Some((at, id as u8));
            }
        }
    }
    None
}

pub fn score_of(body: &[u8]) -> Option<u16> {
    json::int(body, "value", 0).filter(|v| (0..1000).contains(v)).map(|v| v as u16)
}

/// Wins, losses, ties of a record document ("7-1" or "7-1-1").
pub fn record_of(body: &[u8]) -> Option<(u8, u8, u8)> {
    let s = json::string(body, "summary", 0)?;
    let mut it = s.split(|&c| c == b'-').map(json::number);
    let w = it.next()??;
    let l = it.next()??;
    let t = it.next().flatten().unwrap_or(0);
    let ok = |v: i32| (0..=40).contains(&v);
    (ok(w) && ok(l) && ok(t)).then_some((w as u8, l as u8, t as u8))
}

#[cfg(test)]
#[path = "espn_tests.rs"]
mod tests;
