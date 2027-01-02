//! What the app knows and what it asks the phone next. No `Api`: times come in as arguments, so the host tests run
//! a whole game day.
//!
//! One request at a time, from a short queue of [`Job`]s:
//! - a full look (at start, on `RESUME` after 30 min, every 30 min while shown): the team on the phone (`storage`),
//!   the team's games from two days ago on, the first game's status and who plays, its scores once it started; if
//!   the first game is over, the next one's status and who plays; the home and road records.
//! - while a game is on: its status and both scores every 20 s; a rise in the team's score buzzes.
//! - in the hour before kickoff: the status every minute, so the first snap is not missed.

use crate::date;
use crate::espn::{self, Kick, Matchup, Phase, State, Status, Url};
use crate::teams;
use companion_rpc::{ASK, Call, DENIED, Got, HttpHead, JOINED_MAX, Msg, OK, TOO_LARGE, http, http_get, http_request,
    storage_get, storage_length};

/// The phone storage key the settings page writes: the team's ESPN id.
pub const TEAM_KEY: &str = "team";
/// Biggest body the phone sends (`http.get`: 3751 bytes).
pub const BODY_MAX: usize = 3751;
pub const LIVE_MS: u32 = 20_000;
pub const SOON_MS: u32 = 60_000;
pub const LOOK_MS: u32 = 30 * 60_000;
const CALL_LONGEST_MS: u32 = 30_000;
const ASK_AGAIN_MS: u32 = 10_000;
const DENIED_AGAIN_MS: u32 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Team,
    Games,
    Status(u8),
    Who(u8),
    /// game, the team's own score (else the opponent's)
    Score(u8, bool),
    Record(bool),
}

/// What the phone said last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phone {
    #[default]
    Fine,
    /// the first call: allow the app in FMC Companion
    Ask,
    /// web access for the app is off in FMC Companion
    Denied,
    /// no answer: phone away, asleep or the companion not running
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Game {
    pub id: u32,
    pub status: Option<Status>,
    pub who: Option<Matchup>,
    pub ours: Option<u16>,
    pub theirs: Option<u16>,
}

impl Game {
    pub fn state(&self) -> Option<State> {
        self.status.map(|s| s.state)
    }
}

/// A score the team just made, for the buzz and the word on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scored {
    pub points: u16,
    /// `now` ms when it was seen
    pub at: u32,
}

/// The wall clock as the watch has it: local minutes since 2000 and the zone's offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Wall {
    pub local_min: i64,
    pub offset_min: i16,
}

impl Wall {
    pub fn utc_min(&self) -> i64 {
        self.local_min - i64::from(self.offset_min)
    }
    pub fn today(&self) -> i64 {
        self.local_min.div_euclid(date::MIN_PER_DAY)
    }
}

pub struct Model {
    pub team: u8,
    /// the first game from two days ago on, and the one after it when the first is over
    pub games: [Game; 2],
    pub record: Option<(u8, u8, u8)>,
    home: Option<(u8, u8, u8)>,
    road: Option<(u8, u8, u8)>,
    /// no game from two days ago to seven months on
    pub none: bool,
    pub phone: Phone,
    /// the last full look finished, at `now` ms
    pub looked: Option<u32>,
    pub scored: Option<Scored>,
    /// a buzz to play, taken by the device
    buzz: Option<u16>,
    queue: [Option<Job>; 12],
    job: Option<Job>,
    call: Call,
    ids: u8,
    body: [u8; BODY_MAX],
    want: usize,
    got: usize,
    code: u16,
    next_look: Option<u32>,
    changed: bool,
    dirty: bool,
}

impl Model {
    pub const fn new() -> Model {
        Model {
            team: teams::DEFAULT,
            games: [Game { id: 0, status: None, who: None, ours: None, theirs: None }; 2],
            record: None,
            home: None,
            road: None,
            none: false,
            phone: Phone::Fine,
            looked: None,
            scored: None,
            buzz: None,
            queue: [None; 12],
            job: None,
            call: Call::new(CALL_LONGEST_MS),
            ids: 0,
            body: [0; BODY_MAX],
            want: 0,
            got: 0,
            code: 0,
            next_look: None,
            changed: true,
            dirty: false,
        }
    }

    // --- the queue -----------------------------------------------------------------------------------------------

    fn push(&mut self, j: Job) {
        if self.job == Some(j) || self.queue.contains(&Some(j)) {
            return;
        }
        if let Some(slot) = self.queue.iter_mut().find(|s| s.is_none()) {
            *slot = Some(j);
        }
    }

    fn pop(&mut self) -> Option<Job> {
        let j = self.queue[0];
        self.queue.copy_within(1.., 0);
        self.queue[self.queue.len() - 1] = None;
        j
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || self.queue[0].is_some()
    }

    /// A full look now (start, a tap, `RESUME` after a while).
    pub fn look(&mut self, now: u32) {
        for j in [Job::Team, Job::Games, Job::Record(true), Job::Record(false)] {
            self.push(j);
        }
        self.next_look = Some(now.wrapping_add(LOOK_MS));
        self.start(now);
    }

    fn start(&mut self, now: u32) {
        if self.job.is_none() {
            self.job = self.pop();
            if self.job.is_some() {
                self.call.now(now);
            }
        }
    }

    /// The game on now or about to start: its index.
    fn current(&self) -> Option<usize> {
        (0..2).find(|&i| self.games[i].id != 0 && self.games[i].state() == Some(State::In))
    }

    /// How long until the clock alone changes what to ask: a live game, a kickoff within the hour, a full look.
    fn plan(&mut self, now: u32, wall: Wall) {
        if self.busy() {
            return;
        }
        let due = |at: Option<u32>| at.is_some_and(|t| (now.wrapping_sub(t) as i32) >= 0);
        if due(self.next_look) {
            self.look(now);
            return;
        }
        let poll = self.poll_every(wall);
        if let Some((i, every)) = poll {
            if due(self.looked.map(|t| t.wrapping_add(every))) {
                let i = i as u8;
                self.push(Job::Status(i));
                if self.games[usize::from(i)].state() == Some(State::In) {
                    self.push(Job::Score(i, true));
                    self.push(Job::Score(i, false));
                }
                self.looked = Some(now);
                self.start(now);
            }
        }
    }

    /// (game, how often) while one is on or close to kickoff.
    fn poll_every(&self, wall: Wall) -> Option<(usize, u32)> {
        if let Some(i) = self.current() {
            return Some((i, LIVE_MS));
        }
        let g = &self.games[0];
        let s = g.status?;
        if s.state != State::Pre {
            return None;
        }
        let kick = s.kick.utc_min(wall.today())?;
        (kick - wall.utc_min() <= 60).then_some((0, SOON_MS))
    }

    /// Ms to wait before [`Model::poll`] has something to do.
    pub fn wait(&self, now: u32, wall: Wall) -> u32 {
        if self.job.is_some() {
            return self.call.wait(now);
        }
        let until = |t: u32| (t.wrapping_sub(now) as i32).max(0) as u32;
        let look = self.next_look.map_or(u32::MAX, until);
        let poll = match (self.poll_every(wall), self.looked) {
            (Some((_, every)), Some(t)) => until(t.wrapping_add(every)),
            (Some(_), None) => 0,
            _ => u32::MAX,
        };
        look.min(poll)
    }

    /// The request to send now, if any. A long URL goes as several parts: send them all.
    pub fn poll<'a>(&mut self, now: u32, wall: Wall, out: &'a mut [u8; JOINED_MAX], msgs: &mut [Option<Msg>; 2]) {
        *msgs = [None, None];
        self.plan(now, wall);
        self.start(now);
        let Some(job) = self.job else { return };
        let Some(id) = self.call.due(now, &mut self.ids) else { return };
        if self.call.silent() && self.phone != Phone::Silent {
            self.phone = Phone::Silent;
            self.changed = true;
        }
        self.want = 0;
        self.got = 0;
        self.code = 0;
        if job == Job::Team {
            msgs[0] = storage_get(id, TEAM_KEY);
            return;
        }
        let Some(url) = self.url(job, now, wall) else {
            self.done(now); // nothing to ask (a game we don't know yet): next job
            return;
        };
        let u = url.as_str();
        if u.len() <= 123 {
            msgs[0] = http_get(id, u);
        } else if let Some(parts) = http_request(id, http::GET, u, &[], out) {
            for (slot, m) in msgs.iter_mut().zip(parts) {
                *slot = Some(m);
            }
        }
    }

    fn url(&self, job: Job, now: u32, wall: Wall) -> Option<Url> {
        let today = wall.today();
        let (y, m, _) = date::civil(today);
        let season = espn::season(y, m);
        let tick = now / 1000;
        Some(match job {
            Job::Team => return None,
            Job::Games => espn::games(self.team, season, today - 2, today + 210),
            Job::Status(i) => espn::status(self.game(i)?.id, tick),
            Job::Who(i) => espn::competitors(self.game(i)?.id),
            Job::Score(i, ours) => {
                let g = self.game(i)?;
                let team = if ours { self.team } else { g.who?.opponent };
                espn::score(g.id, team, tick)
            }
            Job::Record(home) => espn::record(self.team, season, home),
        })
    }

    fn game(&self, i: u8) -> Option<&Game> {
        self.games.get(usize::from(i)).filter(|g| g.id != 0)
    }

    // --- answers -------------------------------------------------------------------------------------------------

    /// A message from the phone.
    pub fn take(&mut self, m: &[u8], now: u32) {
        let Some(job) = self.job else { return };
        match self.call.take(m) {
            Got::Nothing => {}
            Got::Status(s) => {
                let phone = match s {
                    ASK => Phone::Ask,
                    DENIED => Phone::Denied,
                    _ => Phone::Fine,
                };
                if phone != self.phone {
                    self.phone = phone;
                    self.changed = true;
                }
                match s {
                    ASK => self.call.after(now, ASK_AGAIN_MS),
                    DENIED => self.call.after(now, DENIED_AGAIN_MS),
                    OK | TOO_LARGE => {
                        // an empty storage value: Chicago; a body the phone wouldn't send: skip it
                        self.done(now);
                    }
                    _ => self.call.after(now, LIVE_MS), // unavailable: the phone has no network; try again
                }
            }
            Got::Record { index, record, last, .. } => {
                if self.phone != Phone::Fine {
                    self.phone = Phone::Fine;
                    self.changed = true;
                }
                if index == 0 {
                    if job == Job::Team {
                        self.want = storage_length(record).map_or(0, usize::from);
                    } else if let Some(h) = HttpHead::decode(record) {
                        self.want = usize::from(h.length);
                        self.code = h.code;
                    }
                } else {
                    let at = (usize::from(index) - 1) * 121;
                    let end = (at + record.len()).min(BODY_MAX);
                    if at < end {
                        self.body[at..end].copy_from_slice(&record[..end - at]);
                        self.got = self.got.max(end);
                    }
                }
                if last {
                    let n = self.want.min(self.got);
                    let fine = job == Job::Team || self.code == 200;
                    if fine && n == self.want {
                        self.answer(job, n, now);
                    }
                    self.done(now);
                }
            }
        }
    }

    fn done(&mut self, now: u32) {
        self.job = None;
        self.call.stop();
        if !self.busy() {
            self.looked = Some(now);
        }
        self.start(now);
    }

    fn answer(&mut self, job: Job, n: usize, now: u32) {
        let body = &self.body[..n];
        match job {
            Job::Team => {
                let team = teams::parse(body).unwrap_or(teams::DEFAULT);
                if team != self.team {
                    self.team = team;
                    self.games = [Game::default(); 2];
                    self.record = None;
                    self.home = None;
                    self.road = None;
                    self.scored = None;
                    self.changed = true;
                    self.dirty = true;
                }
            }
            Job::Games => {
                let mut ids = [0u32; 2];
                let count = espn::event_ids(body, &mut ids);
                self.none = count == 0;
                for (i, g) in self.games.iter_mut().enumerate() {
                    let id = if i < count { ids[i] } else { 0 };
                    if g.id != id {
                        *g = Game { id, ..Game::default() };
                    }
                }
                if count > 0 {
                    self.push(Job::Status(0));
                    self.push(Job::Who(0));
                }
                self.changed = true;
                self.dirty = true;
            }
            Job::Status(i) => {
                let Some(s) = espn::status_of(body) else { return };
                let at = usize::from(i);
                self.games[at].status = Some(s);
                if s.state != State::Pre {
                    if self.games[at].who.is_none() {
                        self.push(Job::Who(i));
                    }
                    self.push(Job::Score(i, true));
                    self.push(Job::Score(i, false));
                }
                if i == 0 && s.state == State::Post && self.games[1].id != 0 {
                    self.push(Job::Status(1));
                    self.push(Job::Who(1));
                }
                self.changed = true;
                self.dirty = true;
            }
            Job::Who(i) => {
                if let Some(m) = espn::matchup(body, self.team) {
                    self.games[usize::from(i)].who = Some(m);
                    self.changed = true;
                    self.dirty = true;
                }
            }
            Job::Score(i, ours) => {
                let Some(v) = espn::score_of(body) else { return };
                let g = &mut self.games[usize::from(i)];
                if ours {
                    let live = g.state() == Some(State::In) || g.state() == Some(State::Post);
                    if let Some(old) = g.ours.filter(|&o| v > o && live) {
                        let points = v - old;
                        self.scored = Some(Scored { points, at: now });
                        self.buzz = Some(points);
                    }
                    g.ours = Some(v);
                } else {
                    g.theirs = Some(v);
                }
                self.changed = true;
                self.dirty = true;
            }
            Job::Record(home) => {
                let r = espn::record_of(body);
                if home { self.home = r } else { self.road = r }
                let sum = match (self.home, self.road) {
                    (Some(a), Some(b)) => Some((a.0 + b.0, a.1 + b.1, a.2 + b.2)),
                    _ => None,
                };
                if sum.is_some() && sum != self.record {
                    self.record = sum;
                    self.changed = true;
                    self.dirty = true;
                }
            }
        }
    }

    /// The points of a score to buzz for, once.
    pub fn take_buzz(&mut self) -> Option<u16> {
        self.buzz.take()
    }

    pub fn take_changed(&mut self) -> bool {
        core::mem::take(&mut self.changed)
    }

    pub fn take_dirty(&mut self) -> bool {
        core::mem::take(&mut self.dirty)
    }

    /// `RESUME`: a full look if the last one is old, else the live poll picks up by itself.
    pub fn resume(&mut self, now: u32) {
        let stale = self.looked.is_none_or(|t| now.wrapping_sub(t) > LOOK_MS);
        if stale && !self.busy() {
            self.look(now);
        }
        self.changed = true;
    }

    /// `PAUSE`: drop the request in flight; the queue waits.
    pub fn pause(&mut self) {
        if let Some(j) = self.job.take() {
            self.call.stop();
            // put it back first
            let n = self.queue.len();
            self.queue.copy_within(..n - 1, 1);
            self.queue[0] = Some(j);
        }
    }

    // --- kept on the watch ---------------------------------------------------------------------------------------

    /// What opens the screen at once next time: team, record, both games.
    pub fn save(&self, out: &mut [u8; SAVE_LEN]) -> usize {
        out.fill(0);
        out[0] = SAVE_VERSION;
        out[1] = self.team;
        if let Some((w, l, t)) = self.record {
            out[2..5].copy_from_slice(&[w, l, t]);
            out[5] = 1;
        }
        for (i, g) in self.games.iter().enumerate() {
            let o = &mut out[6 + i * GAME_LEN..6 + (i + 1) * GAME_LEN];
            o[..4].copy_from_slice(&g.id.to_le_bytes());
            if let Some(s) = g.status {
                o[4] = 1 + s.state as u8;
                o[5] = s.period;
                o[6..8].copy_from_slice(&s.clock.to_le_bytes());
                o[8] = s.phase as u8;
                o[9] = s.kick.month;
                o[10] = s.kick.day;
                o[11..13].copy_from_slice(&s.kick.minute.unwrap_or(u16::MAX).to_le_bytes());
                o[13..15].copy_from_slice(&s.kick.zone.to_le_bytes());
            }
            if let Some(w) = g.who {
                o[15] = w.opponent;
                o[16] = 1 | (u8::from(w.home) << 1) | match w.won { Some(true) => 4, Some(false) => 8, None => 0 };
            }
            o[17..19].copy_from_slice(&g.ours.unwrap_or(u16::MAX).to_le_bytes());
            o[19..21].copy_from_slice(&g.theirs.unwrap_or(u16::MAX).to_le_bytes());
        }
        SAVE_LEN
    }

    pub fn load(&mut self, b: &[u8]) {
        if b.len() != SAVE_LEN || b[0] != SAVE_VERSION || !teams::valid(b[1]) {
            return;
        }
        self.team = b[1];
        self.record = (b[5] == 1).then_some((b[2], b[3], b[4]));
        for (i, g) in self.games.iter_mut().enumerate() {
            let o = &b[6 + i * GAME_LEN..6 + (i + 1) * GAME_LEN];
            let u16_at = |k: usize| u16::from_le_bytes([o[k], o[k + 1]]);
            let opt = |v: u16| (v != u16::MAX).then_some(v);
            *g = Game {
                id: u32::from_le_bytes([o[0], o[1], o[2], o[3]]),
                status: (1..=3).contains(&o[4]).then(|| Status {
                    state: [State::Pre, State::In, State::Post][usize::from(o[4] - 1)],
                    period: o[5],
                    clock: u16_at(6),
                    phase: [Phase::Play, Phase::Halftime, Phase::EndOfQuarter, Phase::Delayed, Phase::Postponed]
                        [usize::from(o[8].min(4))],
                    kick: Kick { month: o[9], day: o[10], minute: opt(u16_at(11)), zone: u16_at(13) as i16 },
                }),
                who: (o[16] & 1 == 1).then(|| Matchup {
                    opponent: o[15],
                    home: o[16] & 2 != 0,
                    won: if o[16] & 4 != 0 { Some(true) } else if o[16] & 8 != 0 { Some(false) } else { None },
                }),
                ours: opt(u16_at(17)),
                theirs: opt(u16_at(19)),
            };
        }
        self.changed = true;
    }
}

const SAVE_VERSION: u8 = 1;
const GAME_LEN: usize = 21;
pub const SAVE_LEN: usize = 6 + 2 * GAME_LEN;

#[cfg(test)]
#[path = "model_tests.rs"]
pub(crate) mod tests;
