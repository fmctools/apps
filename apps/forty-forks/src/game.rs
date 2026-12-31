//! The story as it is being read: the thread so far, what she is doing now, and the save. Pure: the device feeds it
//! the time since boot and the wall clock, and does what the returned flags say.

use crate::clock::{self, DAY, Wait};
use crate::line::Line;
use crate::script::{ENDINGS, NAME};
use crate::story::{Node, Opt, Step, Walker};

/// Choices one reading can hold; the longest path through the script is checked against it.
pub const PATH_MAX: usize = 48;
/// Lines the thread can hold: the whole story, so every day can be scrolled back to.
pub const ITEMS: usize = 224;
const HEAD: usize = 28;
pub const BLOB: usize = HEAD + PATH_MAX;
const MAGIC: [u8; 2] = *b"4F";
/// The tick length is part of the format: a `fast` build's save is not a store build's.
const VERSION: u8 = if DAY == 1440 { 1 } else { 0x81 };

/// Taps do nothing for this long after choices or a question appear, so a double tap takes one thing.
pub const GUARD_MS: u32 = 600;
/// A return found this much after its time is told as "back since", also with the app open (a slept watch).
const LATE: u32 = DAY / 720;

// what the device has to do after a call
pub const REDRAW: u8 = 1;
/// She is back: buzz once.
pub const BUZZ: u8 = 2;
/// A choice was taken: a light tick.
pub const TICK: u8 = 4;
pub const SAVE: u8 = 8;
/// The card's text changed: write it.
pub const CARD: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Her,
    Me,
    Sys,
    /// "Back since 4:10 PM": built from the game's `back`.
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub text: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Between two things: only inside a call.
    Idle,
    /// Her next line arrives at `until`.
    Typing { until: u32 },
    Choosing { since: u32 },
    Away,
    Ended { id: u8, asking: bool, since: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    Option(usize),
    StartOver,
    Erase,
    Keep,
}

pub struct Game {
    script: &'static [Node],
    w: Walker,
    path: [u8; PATH_MAX],
    path_len: usize,
    waits_done: u8,
    items: [Item; ITEMS],
    n: usize,
    pending: Item,
    pub phase: Phase,
    pub wait: Wait,
    started: bool,
    /// When she last came back, and whether the reader was not there for it.
    pub back: u32,
    late: bool,
    day_start: u32,
    /// What the card says now: 0 nothing, 1 away until `.1`, 2 back, 3 ended with ending `.1`.
    card: (u8, u32),
    last_ms: u32,
    /// The app was reopened on lines the reader has had before: they are there at once, not typed again.
    instant: bool,
}

const BLANK: Item = Item { kind: Kind::Sys, text: "" };

impl Game {
    pub const fn new(script: &'static [Node]) -> Game {
        Game {
            script,
            w: Walker { pc: 0, vars: crate::story::Vars { flags: 0, n: [0; crate::story::COUNTERS] } },
            path: [0; PATH_MAX],
            path_len: 0,
            waits_done: 0,
            items: [BLANK; ITEMS],
            n: 0,
            pending: BLANK,
            phase: Phase::Idle,
            wait: Wait { deadline: 0, left_ms: 0 },
            started: false,
            back: 0,
            late: false,
            day_start: 0,
            card: (0, 0),
            last_ms: 0,
            instant: false,
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items[..self.n]
    }

    pub fn options(&self) -> &'static [Opt] {
        match (self.phase, self.script.get(self.w.pc)) {
            (Phase::Choosing { .. }, Some(&Node::Choice(opts))) => opts,
            _ => &[],
        }
    }

    #[cfg(test)]
    pub fn choices_taken(&self) -> usize {
        self.path_len
    }

    #[cfg(test)]
    pub fn waits_done(&self) -> usize {
        usize::from(self.waits_done)
    }

    fn push(&mut self, item: Item) {
        if self.n < ITEMS {
            self.items[self.n] = item;
            self.n += 1;
        }
    }

    fn restart(&mut self) {
        let card = self.card;
        *self = Game::new(self.script);
        self.card = card;
    }

    fn set_card(&mut self, card: (u8, u32)) -> u8 {
        if self.card == card {
            return 0;
        }
        self.card = card;
        CARD | SAVE
    }

    /// The card's two lines for what [`CARD`] announced.
    pub fn card_text(&self, out: &mut Line<40>) {
        match self.card {
            (1, 0) => {
                out.push(NAME).push(" is away\nOpen the app to go on");
            }
            (1, at) => {
                out.push(NAME).push(" is away\nBack around ");
                clock::clock_text(at, out);
            }
            (2, _) => {
                out.push(NAME).push(" is back\nShe wrote to you");
            }
            (3, id) => {
                out.push("The story has ended\n").push(ENDINGS.get(id as usize).copied().unwrap_or(""));
            }
            _ => {}
        }
    }

    /// Moves the story as far as it goes without the reader. `opening`: the app was just opened, so a wait that is
    /// over ended while nobody was looking.
    fn run(&mut self, now_ms: u32, wall: Option<u32>, opening: bool) -> u8 {
        let open_ms = if opening { 0 } else { now_ms.wrapping_sub(self.last_ms) };
        self.last_ms = now_ms;
        let mut out = 0;
        if self.n == 0 && self.path_len == 0 && self.day_start == 0 {
            self.day_start = wall.unwrap_or(0);
        }
        loop {
            match self.phase {
                Phase::Typing { until } => {
                    if (now_ms.wrapping_sub(until) as i32) < 0 {
                        break;
                    }
                    let item = self.pending;
                    self.push(item);
                    self.phase = Phase::Idle;
                    out |= REDRAW;
                }
                Phase::Idle => match self.w.next(self.script) {
                    Step::Her(text) => {
                        self.pending = Item { kind: Kind::Her, text };
                        let beat = if self.instant { 0 } else { (900 + 12 * text.len() as u32).min(2000) };
                        self.phase = Phase::Typing { until: now_ms.wrapping_add(beat) };
                        out |= REDRAW;
                    }
                    Step::Sys(text) => {
                        self.pending = Item { kind: Kind::Sys, text };
                        self.phase = Phase::Typing { until: now_ms.wrapping_add(if self.instant { 0 } else { 500 }) };
                        out |= REDRAW;
                    }
                    Step::Choice(_) => {
                        self.instant = false;
                        self.phase = Phase::Choosing { since: now_ms };
                        out |= REDRAW;
                    }
                    Step::Wait(_) => {
                        self.instant = false;
                        self.phase = Phase::Away;
                        self.started = false;
                    }
                    Step::End(id) => {
                        self.phase = Phase::Ended { id, asking: false, since: now_ms };
                        out |= REDRAW | SAVE | self.set_card((3, u32::from(id)));
                    }
                    // the host test walks every path: this is a script that cannot happen
                    Step::Broken => {
                        self.phase = Phase::Ended { id: 255, asking: false, since: now_ms };
                        out |= REDRAW;
                    }
                },
                Phase::Away => {
                    let night = matches!(self.script.get(self.w.pc), Some(Node::Night));
                    if !self.started {
                        let minutes = match self.script.get(self.w.pc) {
                            Some(&Node::Wait(m)) => Some(m),
                            _ => None,
                        };
                        self.wait = Wait::start(minutes, wall, self.day_start);
                        self.started = true;
                        out |= REDRAW | SAVE | self.set_card((1, self.wait.deadline));
                        break;
                    }
                    let poll = self.wait.poll(open_ms, wall);
                    if poll.moved {
                        out |= REDRAW | SAVE | self.set_card((1, self.wait.deadline));
                    }
                    if !poll.done {
                        break;
                    }
                    self.w.pass_wait(self.script);
                    self.instant = false;
                    self.waits_done = self.waits_done.saturating_add(1);
                    self.started = false;
                    self.back = self.wait.deadline;
                    self.late = self.back != 0 && wall.is_some_and(|now| opening || now >= self.back + LATE);
                    if night {
                        self.day_start = wall.unwrap_or(0);
                    }
                    // one "back since" line at most: the latest return
                    if let Some(old) = self.items[..self.n].iter().position(|i| i.kind == Kind::Back) {
                        self.items.copy_within(old + 1..self.n, old);
                        self.n -= 1;
                    }
                    if self.late {
                        self.push(Item { kind: Kind::Back, text: "" });
                    }
                    self.phase = Phase::Idle;
                    out |= REDRAW | BUZZ | SAVE | self.set_card((2, 0));
                }
                Phase::Choosing { .. } | Phase::Ended { .. } => break,
            }
        }
        out
    }

    /// The app was opened (after [`Game::load`], if there was a save).
    pub fn open(&mut self, now_ms: u32, wall: Option<u32>) -> u8 {
        if let Phase::Choosing { .. } = self.phase {
            self.phase = Phase::Choosing { since: now_ms };
        }
        if let Phase::Ended { id, .. } = self.phase {
            self.phase = Phase::Ended { id, asking: false, since: now_ms };
        }
        // what she wrote since the last answer was on the screen before the app closed
        self.instant = self.phase == Phase::Idle && (self.path_len > 0 || self.waits_done > 0);
        let out = self.run(now_ms, wall, true) | REDRAW;
        self.instant = false;
        out
    }

    pub fn tick(&mut self, now_ms: u32, wall: Option<u32>) -> u8 {
        self.run(now_ms, wall, false)
    }

    /// ms until [`Game::tick`] has something to do, if anything is pending.
    pub fn wake_in(&self, now_ms: u32) -> Option<u32> {
        match self.phase {
            Phase::Typing { until } => Some((until.wrapping_sub(now_ms) as i32).max(0) as u32),
            // the clock decides, so look often enough to be on time and to notice it changing
            Phase::Away => Some(self.wait.left_ms.clamp(200, 20_000)),
            _ => None,
        }
    }

    pub fn tap(&mut self, hit: Hit, now_ms: u32, wall: Option<u32>) -> u8 {
        let settled = |since: u32| now_ms.wrapping_sub(since) >= GUARD_MS;
        match (self.phase, hit) {
            // her line is on its way: a tap anywhere only brings it now
            (Phase::Typing { .. }, _) => {
                self.phase = Phase::Typing { until: now_ms };
                self.run(now_ms, wall, false)
            }
            (Phase::Choosing { since }, Hit::Option(i)) if settled(since) && self.path_len < PATH_MAX => {
                let Some(text) = self.w.choose(self.script, i) else { return 0 };
                self.path[self.path_len] = i as u8;
                self.path_len += 1;
                self.push(Item { kind: Kind::Me, text });
                self.phase = Phase::Idle;
                self.run(now_ms, wall, false) | REDRAW | TICK | SAVE
            }
            (Phase::Ended { id, asking: false, since }, Hit::StartOver) if settled(since) => {
                self.phase = Phase::Ended { id, asking: true, since: now_ms };
                REDRAW
            }
            (Phase::Ended { id, asking: true, since }, Hit::Keep) if settled(since) => {
                self.phase = Phase::Ended { id, asking: false, since: now_ms };
                REDRAW
            }
            (Phase::Ended { asking: true, since, .. }, Hit::Erase) if settled(since) => {
                self.restart();
                self.run(now_ms, wall, false) | REDRAW | SAVE
            }
            _ => 0,
        }
    }

    /// The app is leaving: what is left of a wait goes into the save.
    pub fn leave(&mut self, now_ms: u32, wall: Option<u32>) -> u8 {
        self.run(now_ms, wall, false) | SAVE
    }

    pub fn save(&self, out: &mut [u8; BLOB]) -> usize {
        *out = [0; BLOB];
        out[..2].copy_from_slice(&MAGIC);
        out[2] = VERSION;
        out[3] = self.path_len as u8;
        out[4] = self.waits_done;
        let waiting = self.phase == Phase::Away && self.started;
        out[5] = u8::from(waiting) | u8::from(self.late) << 1;
        if waiting {
            out[6..10].copy_from_slice(&self.wait.deadline.to_le_bytes());
            out[10..14].copy_from_slice(&self.wait.left_ticks().to_le_bytes());
        }
        out[14..18].copy_from_slice(&self.back.to_le_bytes());
        out[18..22].copy_from_slice(&self.day_start.to_le_bytes());
        out[22] = self.card.0;
        out[23..27].copy_from_slice(&self.card.1.to_le_bytes());
        out[HEAD..HEAD + self.path_len].copy_from_slice(&self.path[..self.path_len]);
        let len = HEAD + self.path_len;
        out[27] = checksum(&out[..len]);
        len
    }

    /// Rebuilds the thread from a save. Anything that is not a whole, consistent save leaves a new story.
    pub fn load(&mut self, blob: &[u8]) -> bool {
        let card = self.card;
        *self = Game::new(self.script);
        self.card = card;
        if self.read(blob).is_some() {
            return true;
        }
        *self = Game::new(self.script);
        self.card = card;
        false
    }

    fn read(&mut self, b: &[u8]) -> Option<()> {
        if b.len() < HEAD || b.len() > BLOB || b[..2] != MAGIC || b[2] != VERSION {
            return None;
        }
        let path_len = usize::from(b[3]);
        if b.len() != HEAD + path_len {
            return None;
        }
        let mut sum = [0u8; BLOB];
        sum[..b.len()].copy_from_slice(b);
        sum[27] = 0;
        if checksum(&sum[..b.len()]) != b[27] || b[5] > 3 || b[22] > 3 {
            return None;
        }
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let (waits_done, waiting) = (b[4], b[5] & 1 != 0);
        self.late = b[5] & 2 != 0;
        self.back = word(14);
        self.day_start = word(18);
        self.card = (b[22], word(23));
        // the path of choices, replayed, is the thread
        let (mut taken, mut waited) = (0, 0u8);
        loop {
            match self.w.next(self.script) {
                Step::Her(text) => self.push(Item { kind: Kind::Her, text }),
                Step::Sys(text) => self.push(Item { kind: Kind::Sys, text }),
                Step::Choice(_) if taken < path_len => {
                    let text = self.w.choose(self.script, usize::from(b[HEAD + taken]))?;
                    self.path[taken] = b[HEAD + taken];
                    taken += 1;
                    self.push(Item { kind: Kind::Me, text });
                }
                Step::Choice(_) => {
                    self.phase = Phase::Choosing { since: 0 };
                    break;
                }
                Step::Wait(_) if waited < waits_done => {
                    self.w.pass_wait(self.script);
                    waited += 1;
                    if waited == waits_done && self.late && self.back != 0 {
                        self.push(Item { kind: Kind::Back, text: "" });
                    }
                }
                Step::Wait(_) => {
                    self.phase = Phase::Away;
                    self.started = waiting;
                    if waiting {
                        self.wait = Wait::resume(word(6), word(10));
                    }
                    break;
                }
                Step::End(id) => {
                    self.phase = Phase::Ended { id, asking: false, since: 0 };
                    break;
                }
                Step::Broken => return None,
            }
        }
        self.path_len = path_len;
        self.waits_done = waits_done;
        (taken == path_len && waited == waits_done && !(waiting && self.phase != Phase::Away)).then_some(())
    }
}

fn checksum(b: &[u8]) -> u8 {
    b.iter().fold(0x5Au8, |a, &x| a.rotate_left(3) ^ x)
}

#[cfg(all(test, not(feature = "fast")))]
mod tests {
    use super::*;
    use crate::script::SCRIPT;
    use cmf_wp2_app::STORE_MAX;

    /// A reader with a fake watch: `ms` since boot and a wall clock in minutes that move together.
    struct Reader {
        g: Box<Game>,
        ms: u32,
        wall: Option<u32>,
        buzzes: u32,
        ticks: u32,
        cards: Vec<String>,
        saved: Vec<u8>,
    }

    const NINE: u32 = 9000 * DAY + 9 * 60;

    impl Reader {
        fn new(wall: Option<u32>) -> Reader {
            let mut r = Reader { g: Box::new(Game::new(SCRIPT)), ms: 5000, wall, buzzes: 0, ticks: 0, cards: vec![], saved: vec![] };
            let out = r.g.open(r.ms, r.wall);
            r.took(out);
            r
        }

        fn took(&mut self, out: u8) {
            self.buzzes += u32::from(out & BUZZ != 0);
            self.ticks += u32::from(out & TICK != 0);
            if out & CARD != 0 {
                let mut l = Line::new();
                self.g.card_text(&mut l);
                self.cards.push(l.as_str().to_string());
            }
            if out & SAVE != 0 {
                let mut blob = [0u8; BLOB];
                let n = self.g.save(&mut blob);
                self.saved = blob[..n].to_vec();
            }
        }

        /// Time passes with the app open.
        fn pass(&mut self, ms: u32) {
            let mut left = ms;
            while left > 0 {
                let step = self.g.wake_in(self.ms).unwrap_or(left).clamp(1, left);
                left -= step;
                let before = self.ms / 60_000;
                self.ms += step;
                self.wall = self.wall.map(|w| w + (self.ms / 60_000 - before));
                let out = self.g.tick(self.ms, self.wall);
                self.took(out);
            }
        }

        fn tap(&mut self, hit: Hit) -> u8 {
            let out = self.g.tap(hit, self.ms, self.wall);
            self.took(out);
            out
        }

        /// Reads on until a choice, a wait or the end.
        fn read(&mut self) {
            while matches!(self.g.phase, Phase::Typing { .. }) {
                self.pass(2100);
            }
        }

        fn choose(&mut self, i: usize) {
            self.read();
            assert!(matches!(self.g.phase, Phase::Choosing { .. }), "{:?}", self.g.phase);
            self.pass(GUARD_MS);
            assert_ne!(self.tap(Hit::Option(i)) & TICK, 0);
        }

        /// Leaves the app, lets `minutes` go by on the wall clock, and opens it again (a fresh boot clock).
        fn away(&mut self, minutes: u32) {
            let out = self.g.leave(self.ms, self.wall);
            self.took(out);
            self.wall = self.wall.map(|w| w + minutes);
            self.reopen();
        }

        fn reopen(&mut self) {
            self.ms = 777;
            let mut g = Box::new(Game::new(SCRIPT));
            assert_eq!(g.load(&self.saved), !self.saved.is_empty());
            self.g = g;
            let out = self.g.open(self.ms, self.wall);
            self.took(out);
        }

        fn last(&self) -> Item {
            *self.g.items().last().unwrap()
        }

        /// Plays to the end, always taking option `pick(choice number, options)`, opening the app when each wait is over.
        fn finish(&mut self, pick: impl Fn(usize, &[Opt]) -> usize) -> u8 {
            loop {
                self.read();
                match self.g.phase {
                    Phase::Choosing { .. } => {
                        let i = pick(self.g.choices_taken(), self.g.options());
                        self.choose(i);
                    }
                    Phase::Away => match self.wall {
                        Some(now) => self.away(self.g.wait.deadline - now),
                        None => self.pass(self.g.wait.left_ms),
                    },
                    Phase::Ended { id, .. } => return id,
                    p => panic!("{p:?}"),
                }
            }
        }
    }

    #[test]
    fn her_first_lines_come_one_at_a_time_then_the_choices() {
        let mut r = Reader::new(Some(NINE));
        assert!(r.g.items().is_empty() && matches!(r.g.phase, Phase::Typing { .. }));
        r.pass(600);
        assert_eq!(r.g.items(), [Item { kind: Kind::Sys, text: "Monday" }]);
        r.pass(1000);
        assert_eq!(r.g.items().len(), 1, "she is still typing");
        r.pass(1100);
        assert_eq!(r.g.items().len(), 2);
        assert_eq!(r.last().kind, Kind::Her);
        r.read();
        assert_eq!(r.g.items().len(), 6);
        assert_eq!(r.g.options().len(), 3);
        assert_eq!((r.buzzes, r.ticks), (0, 0));
        assert!(r.cards.is_empty(), "nothing to put on the card yet");
    }

    #[test]
    fn a_tap_while_she_types_only_brings_the_line_sooner() {
        let mut r = Reader::new(Some(NINE));
        for want in 1..=6 {
            assert_ne!(r.tap(Hit::Option(0)) & REDRAW, 0);
            assert_eq!(r.g.items().len(), want);
        }
        // the choices are up now, and the tap that brought them takes none
        assert!(matches!(r.g.phase, Phase::Choosing { .. }));
        assert_eq!(r.tap(Hit::Option(0)), 0);
        r.pass(GUARD_MS - 10);
        assert_eq!(r.tap(Hit::Option(0)), 0);
        r.pass(10);
        assert_ne!(r.tap(Hit::Option(0)), 0);
        assert_eq!(r.g.choices_taken(), 1);
    }

    #[test]
    fn a_choice_joins_the_thread_and_a_double_tap_takes_one() {
        let mut r = Reader::new(Some(NINE));
        r.choose(1);
        assert_eq!(r.last(), Item { kind: Kind::Me, text: "This Friday?" });
        // the second tap of a double tap only hurries her answer
        r.tap(Hit::Option(1));
        assert_eq!(r.last().kind, Kind::Her);
        assert_eq!((r.g.choices_taken(), r.ticks), (1, 1));
        r.tap(Hit::Nothing);
        r.read();
        assert_eq!(r.g.options().len(), 2);
        assert_eq!(r.tap(Hit::Option(7)), 0, "no such option");
        assert_eq!(r.tap(Hit::Nothing), 0);
        assert_eq!(r.tap(Hit::StartOver) | r.tap(Hit::Erase) | r.tap(Hit::Keep), 0);
    }

    #[test]
    fn she_goes_away_the_card_says_until_when_and_she_buzzes_back() {
        let mut r = Reader::new(Some(NINE));
        r.choose(0);
        r.choose(0);
        r.read();
        assert_eq!(r.g.phase, Phase::Away);
        assert_eq!(r.last(), Item { kind: Kind::Sys, text: "Yasna went down to the stalls" });
        let started = r.wall.unwrap();
        assert_eq!(r.g.wait.deadline, started + 10);
        let mut l = Line::<40>::new();
        clock::clock_text(started + 10, &mut l);
        assert_eq!(r.cards, [format!("Yasna is away\nBack around {}", l.as_str())]);
        // the app stays open, the panel may be dark: nothing until her minute
        r.pass(9 * 60_000);
        assert_eq!((r.g.phase, r.buzzes), (Phase::Away, 0));
        r.pass(60_000);
        assert_eq!(r.buzzes, 1);
        assert_eq!(r.cards.len(), 2);
        assert_eq!(r.cards[1], "Yasna is back\nShe wrote to you");
        r.read();
        assert!(r.g.items().iter().all(|i| i.kind != Kind::Back), "she was seen coming back");
        assert_eq!(r.buzzes, 1);
    }

    #[test]
    fn leaving_mid_wait_and_coming_back_late_says_since_when() {
        let mut r = Reader::new(Some(NINE));
        r.choose(0);
        r.choose(0);
        r.read();
        let due = r.g.wait.deadline;
        r.pass(3 * 60_000);
        // back too early: she is still away, with the same hour
        r.away(2);
        assert_eq!((r.g.phase, r.g.wait.deadline, r.buzzes), (Phase::Away, due, 0));
        r.away(200);
        assert_eq!(r.buzzes, 1);
        assert_eq!(r.g.back, due);
        let back = r.g.items().iter().position(|i| i.kind == Kind::Back).unwrap();
        assert_eq!(r.g.items()[back - 1].text, "Yasna went down to the stalls");
        // her lines after it still come one at a time, for the reader
        assert_eq!(r.g.items().len(), back + 1);
        r.read();
        assert!(r.g.items().len() > back + 2);
        // closing and opening again: the line stays, the buzz does not come twice
        let thread: Vec<Item> = r.g.items().to_vec();
        r.away(1);
        assert_eq!(r.g.items(), thread);
        assert_eq!(r.buzzes, 1);
        assert_eq!(r.cards.len(), 2, "the card was written at the start of the wait and at her return");
    }

    #[test]
    fn a_far_jump_ends_one_wait_and_skips_nothing() {
        let mut r = Reader::new(Some(NINE));
        r.choose(0);
        r.choose(0);
        r.read();
        r.away(30 * DAY);
        r.read();
        // she is back from the stalls and asks the next thing: the roof is not climbed yet
        assert!(matches!(r.g.phase, Phase::Choosing { .. }));
        assert_eq!(r.g.choices_taken(), 2);
        assert_eq!(r.buzzes, 1);
        assert!(r.g.items().iter().all(|i| i.text != "Yasna is on the stairs"));
    }

    #[test]
    fn progress_is_the_same_after_any_reopen() {
        let mut r = Reader::new(Some(NINE));
        for step in 0..40 {
            r.read();
            match r.g.phase {
                Phase::Choosing { .. } => r.choose(step % 2),
                Phase::Away => r.pass(r.g.wait.left_ms),
                _ => break,
            }
            r.read();
            let (thread, phase, taken) = (r.g.items().to_vec(), r.g.phase, r.g.choices_taken());
            let thread: Vec<Item> = thread.into_iter().filter(|i| i.kind != Kind::Back).collect();
            let out = r.g.leave(r.ms, r.wall);
            r.took(out);
            r.reopen();
            // nothing is typed a second time: the thread is whole the moment the app is open
            let now: Vec<Item> = r.g.items().iter().copied().filter(|i| i.kind != Kind::Back).collect();
            assert_eq!(now, thread, "step {step}");
            assert_eq!(r.g.choices_taken(), taken);
            assert_eq!(core::mem::discriminant(&r.g.phase), core::mem::discriminant(&phase));
        }
    }

    #[test]
    fn with_no_clock_the_story_moves_on_open_time_alone() {
        let mut r = Reader::new(None);
        r.choose(0);
        r.choose(0);
        r.read();
        assert_eq!((r.g.phase, r.g.wait.deadline), (Phase::Away, 0));
        assert_eq!(r.cards, ["Yasna is away\nOpen the app to go on"]);
        // closed for a week: nothing moved
        r.away(0);
        r.away(0);
        assert_eq!((r.g.phase, r.buzzes), (Phase::Away, 0));
        r.pass(clock::BLIND * 60_000);
        assert_eq!(r.buzzes, 1);
        assert!(r.g.items().iter().all(|i| i.kind != Kind::Back));
        // the whole story can be read this way
        let id = r.finish(|_, _| 0);
        assert!(usize::from(id) < ENDINGS.len());
    }

    #[test]
    fn the_phone_setting_the_clock_mid_wait_keeps_the_wait_short() {
        let mut r = Reader::new(None);
        r.choose(0);
        r.choose(0);
        r.read();
        r.pass(30_000);
        r.wall = Some(NINE);
        r.pass(1000);
        assert_eq!(r.g.wait.deadline, NINE + 2);
        assert_eq!(r.cards.last().unwrap(), "Yasna is away\nBack around 9:02 AM");
        r.away(5);
        assert_eq!(r.buzzes, 1);
    }

    #[test]
    fn a_clock_set_back_during_a_wait_does_not_stretch_it() {
        let mut r = Reader::new(Some(NINE));
        r.choose(0);
        r.choose(0);
        r.read();
        r.pass(4 * 60_000);
        let out = r.g.leave(r.ms, r.wall);
        r.took(out);
        r.wall = Some(NINE - 5 * DAY);
        r.reopen();
        assert_eq!(r.g.phase, Phase::Away);
        assert_eq!(r.g.wait.deadline, NINE - 5 * DAY + 6, "six minutes were left");
        r.pass(6 * 60_000);
        assert_eq!(r.buzzes, 1);
    }

    #[test]
    fn nights_end_at_half_past_eight_for_a_reader_at_any_pace() {
        for lag in [0, 7, 45, 200] {
            let mut r = Reader::new(Some(NINE));
            let mut nights = 0;
            loop {
                r.read();
                match r.g.phase {
                    Phase::Choosing { .. } => r.choose(0),
                    Phase::Away => {
                        let (now, due) = (r.wall.unwrap(), r.g.wait.deadline);
                        if r.last().text.contains("asleep") {
                            nights += 1;
                            assert_eq!(due % DAY, clock::MORNING, "lag {lag} night {nights}");
                            assert!(due > now && due - now < DAY);
                        } else {
                            assert!(due - now <= 180, "{}", r.last().text);
                        }
                        r.away(due - now + lag);
                    }
                    _ => break,
                }
            }
            assert_eq!(nights, 4);
        }
    }

    #[test]
    fn starting_over_takes_two_taps_in_two_places_and_wipes_nothing_by_accident() {
        let mut r = Reader::new(Some(NINE));
        let id = r.finish(|_, _| 0);
        assert!(matches!(r.g.phase, Phase::Ended { asking: false, .. }));
        assert!(r.cards.last().unwrap().starts_with("The story has ended\n"));
        assert!(r.cards.last().unwrap().ends_with(ENDINGS[usize::from(id)]));
        let thread = r.g.items().len();
        // Erase is not on offer yet, and a double tap on Start over only asks
        assert_eq!(r.tap(Hit::Erase), 0);
        r.pass(GUARD_MS);
        assert_eq!(r.tap(Hit::StartOver), REDRAW);
        assert_eq!(r.tap(Hit::StartOver), 0);
        assert_eq!(r.tap(Hit::Erase), 0, "too soon after the question came up");
        assert_eq!(r.tap(Hit::Keep), 0);
        r.pass(GUARD_MS);
        assert_eq!(r.tap(Hit::Keep), REDRAW);
        assert_eq!(r.g.items().len(), thread);
        // leaving at the question and coming back: still ended, not asking
        r.pass(GUARD_MS);
        r.tap(Hit::StartOver);
        r.away(10);
        assert!(matches!(r.g.phase, Phase::Ended { asking: false, .. }));
        assert_eq!(r.g.items().len(), thread);
        r.pass(GUARD_MS);
        r.tap(Hit::StartOver);
        r.pass(GUARD_MS);
        assert_ne!(r.tap(Hit::Erase) & SAVE, 0);
        assert!(r.g.items().is_empty() && r.g.choices_taken() == 0);
        r.reopen();
        r.read();
        assert_eq!(r.g.items()[0].text, "Monday");
        assert_eq!(r.g.options().len(), 3);
    }

    #[test]
    fn every_ending_is_played_to_with_the_clock_running() {
        // option texts that steer; anything else takes the first option
        let plays: [(&[&str], u8); 5] = [
            (&["Tell him the truth", "Ask Dusan to carry him", "The Chinese character", "Invite the whole family", "Let him announce it", "Ask the niece", "Send the fork with her", "Go after the skipped one"], 0),
            (&["Tell him the truth", "Ask Dusan to carry him", "Only Rosendo", "Ask the niece", "Send a photo, keep the fork"], 1),
            (&["Cut the lock tonight", "Ask Dusan to carry him", "Let him announce it", "Ask the niece", "Stay out of his way"], 2),
            (&["Tell him the truth", "Don't make him climb", "The Greek letter", "Let her keep it", "Only Rosendo", "Ask the niece", "Send a photo, keep the fork", "Stay with the pot"], 3),
            (&["Up the hill", "Go to Calama Thursday"], 4),
        ];
        for (wants, ending) in plays {
            let mut r = Reader::new(Some(NINE));
            let id = r.finish(|_, opts| opts.iter().position(|o| wants.contains(&o.text)).unwrap_or(0));
            assert_eq!(id, ending, "{wants:?}");
            let days = (r.wall.unwrap() - NINE) as f32 / DAY as f32;
            println!("{:<22} {} choices, {} lines, {:.2} days from a 9:00 start, save {} B", ENDINGS[usize::from(id)], r.g.choices_taken(), r.g.items().len(), days, r.saved.len());
            assert!((3.9..5.2).contains(&days), "{days}");
            assert!(r.saved.len() <= BLOB && BLOB <= STORE_MAX);
            assert_eq!(r.buzzes as usize, r.g.waits_done(), "one buzz for each return, no more");
            assert_eq!(r.g.items().iter().filter(|i| i.kind == Kind::Back).count(), 1);
        }
    }

    #[test]
    fn a_short_long_or_garbage_save_is_a_new_story() {
        let mut r = Reader::new(Some(NINE));
        r.choose(2);
        r.choose(1);
        r.read();
        let good = r.saved.clone();
        let mut g = Box::new(Game::new(SCRIPT));
        assert!(g.load(&good));
        assert_eq!(g.choices_taken(), 2);
        let fresh = |g: &Game| g.items().is_empty() && g.choices_taken() == 0 && g.phase == Phase::Idle;
        for cut in 0..good.len() {
            assert!(!g.load(&good[..cut]) && fresh(&g), "cut at {cut}");
        }
        let mut long = good.clone();
        long.push(0);
        assert!(!g.load(&long) && fresh(&g));
        assert!(!g.load(&[0xFF; STORE_MAX]) && fresh(&g));
        for at in 0..good.len() {
            for bit in 0..8 {
                let mut bad = good.clone();
                bad[at] ^= 1 << bit;
                assert!(!g.load(&bad) && fresh(&g), "byte {at} bit {bit}");
            }
        }
        // a path that asks for an option the script does not have, with a right checksum
        let mut bad = good.clone();
        bad[HEAD] = 9;
        bad[27] = 0;
        bad[27] = checksum(&bad);
        assert!(!g.load(&bad) && fresh(&g));
        // and after all that a new story still starts
        assert_ne!(g.open(0, None) & REDRAW, 0);
    }
}
