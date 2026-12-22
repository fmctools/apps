//! Fetching the cards from FMC Companion's store: `storage.get` of `card1` to `card8`, one after the other.
//!
//! When Wallet opens, on a tap of Sync and when the phone says the cards changed. The values cross the BLE link,
//! which anyone in range can read (see the store page).

use crate::card::{self, CARDS, Card, Problem, Wallet};
use companion_rpc::{self as rpc, Call, Got, RECORD_MAX};

/// A value the companion may hold for a key: a link's value is at most 512 bytes.
const VALUE_MAX: usize = 512;
/// Unanswered requests before giving up: at 3, 6 and 12 s.
const TRIES: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Idle,
    Busy,
    Done,
    /// The phone never answered.
    NoPhone,
    /// The phone answered with an error.
    Failed,
}

pub struct Sync {
    call: Call,
    ids: u8,
    place: usize,
    tries: u8,
    value: [u8; VALUE_MAX],
    len: usize,
    /// The phone holds more than [`VALUE_MAX`] bytes for this key.
    over: bool,
    fresh: Wallet,
    /// Per place, why its value is not a card.
    problems: [Option<Problem>; CARDS],
    pub state: State,
}

/// What a message did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Nothing,
    /// Every key was read: the new wallet.
    Done,
    /// The sync stopped; see [`Sync::state`].
    Stopped,
}

impl Sync {
    pub const fn new() -> Sync {
        Sync {
            call: Call::new(12_000),
            ids: 0,
            place: 0,
            tries: 0,
            value: [0; VALUE_MAX],
            len: 0,
            over: false,
            fresh: Wallet::new(),
            problems: [None; CARDS],
            state: State::Idle,
        }
    }

    pub fn start(&mut self, now: u32) {
        self.place = 0;
        self.tries = 0;
        self.len = 0;
        self.fresh.clear();
        self.problems = [None; CARDS];
        self.state = State::Busy;
        self.call.now(now);
    }

    pub fn wallet(&self) -> &Wallet {
        &self.fresh
    }

    /// Why the value at each place is not a card, from the last sync.
    pub fn problems(&self) -> &[Option<Problem>; CARDS] {
        &self.problems
    }

    /// What the watch tells FMC Companion after a sync: `w1r`, the card count, then per place 0 or its
    /// [`Problem::code`]. Counts and codes only: no card text crosses back.
    pub fn report(&self) -> [u8; 4 + CARDS] {
        let mut r = [0; 4 + CARDS];
        r[..3].copy_from_slice(b"w1r");
        r[3] = self.fresh.len() as u8;
        for (to, p) in r[4..].iter_mut().zip(&self.problems) {
            *to = p.map_or(0, Problem::code);
        }
        r
    }

    /// The card at `place` turned out not to draw: dropped, and said why.
    pub fn refuse(&mut self, place: usize, why: Problem) {
        self.fresh.set(place, None);
        self.problems[place] = Some(why);
    }

    /// Ms until [`Sync::due`] has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        if self.state == State::Busy { self.call.wait(now) } else { u32::MAX }
    }

    /// One pass of the app's loop: the request to send now, and the ms to wait for the next event. 0 when this
    /// pass ended the sync (the phone stayed silent), so the loop shows the end at once instead of waiting forever.
    pub fn step(&mut self, now: u32) -> (Option<rpc::Msg>, u32) {
        let was = self.state;
        let request = self.due(now);
        (request, if self.state == was { self.wait(now) } else { 0 })
    }

    /// The request to send now, if one is due; a fourth unanswered one stops the sync.
    pub fn due(&mut self, now: u32) -> Option<rpc::Msg> {
        if self.state != State::Busy {
            return None;
        }
        let id = self.call.due(now, &mut self.ids)?;
        if self.call.silent() {
            self.tries += 1;
            if self.tries >= TRIES {
                self.call.stop();
                self.state = State::NoPhone;
                return None;
            }
        }
        self.len = 0;
        rpc::storage_get(id, card::key(self.place))
    }

    pub fn take(&mut self, m: &[u8], now: u32) -> Step {
        if self.state != State::Busy {
            return Step::Nothing;
        }
        match self.call.take(m) {
            Got::Nothing => Step::Nothing,
            Got::Status(rpc::OK) => self.next(Ok(None), now),
            Got::Status(_) => {
                self.state = State::Failed;
                Step::Stopped
            }
            Got::Record { index, record, last, .. } => {
                if index == 0 {
                    let len = usize::from(rpc::storage_length(record).unwrap_or(0));
                    self.over = len > VALUE_MAX;
                    self.len = len.min(VALUE_MAX);
                } else {
                    let at = (usize::from(index) - 1) * RECORD_MAX;
                    if let Some(to) = self.value.get_mut(at..at + record.len()) {
                        to.copy_from_slice(record);
                    }
                }
                if last {
                    let card = if self.over { Err(Problem::Long) } else { Card::parse(&self.value[..self.len]) };
                    self.next(card, now)
                } else {
                    Step::Nothing
                }
            }
        }
    }

    fn next(&mut self, card: Result<Option<Card>, Problem>, now: u32) -> Step {
        match card {
            Ok(card) => self.fresh.set(self.place, card),
            Err(why) => self.problems[self.place] = Some(why),
        }
        self.place += 1;
        self.tries = 0;
        if self.place == CARDS {
            self.state = State::Done;
            return Step::Done;
        }
        self.call.now(now);
        Step::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
        let mut m = vec![b'R', b'1', b'A', id, status, index, total];
        m.extend_from_slice(record);
        m
    }

    fn answer(s: &mut Sync, now: u32, value: Option<&[u8]>) -> Step {
        let q = s.due(now).expect("a request");
        assert_eq!(&q[..3], b"R1Q");
        assert_eq!(q[4], rpc::method::STORAGE_GET);
        let id = q[3];
        let Some(v) = value else { return s.take(&reply(id, rpc::OK, 0, 0, &[]), now) };
        let chunks: Vec<&[u8]> = v.chunks(RECORD_MAX).collect();
        let total = 1 + chunks.len() as u8;
        // the parts may come in any order
        let mut step = s.take(&reply(id, rpc::OK, 1, total, chunks[0]), now);
        for (i, c) in chunks.iter().enumerate().skip(1) {
            step = s.take(&reply(id, rpc::OK, 1 + i as u8, total, c), now);
        }
        assert_eq!(step, Step::Nothing);
        s.take(&reply(id, rpc::OK, 0, total, &(v.len() as u16).to_le_bytes()), now)
    }

    #[test]
    fn reads_all_eight_keys() {
        let mut s = Sync::new();
        s.start(0);
        let long = format!("pdf417|Flight|{}", "M1TEST/PASSENGER E".repeat(20));
        for place in 0..CARDS {
            let value: Option<&[u8]> = match place {
                0 => Some(b"qr|Gym|0123456789"),
                2 => Some(long.as_bytes()),
                5 => Some(b"delete"),
                _ => None,
            };
            let step = answer(&mut s, place as u32, value);
            assert_eq!(step, if place == CARDS - 1 { Step::Done } else { Step::Nothing });
        }
        assert_eq!(s.state, State::Done);
        assert_eq!(s.wallet().len(), 2);
        assert_eq!(s.wallet().get(1).unwrap().data().len(), long.len() - 14);
        assert_eq!(s.problems(), &[None; CARDS]);
    }

    #[test]
    fn a_value_that_is_not_a_card_is_reported() {
        let mut s = Sync::new();
        s.start(0);
        let big = [b'x'; VALUE_MAX + 1];
        for place in 0..CARDS {
            let value: Option<&[u8]> = match place {
                0 => Some(b"@K7Q2M9X4T1B8ZP"),
                1 => Some(b"qr|Gym|@K7Q2M9X4T1B8ZP"),
                3 => Some(&big),
                _ => None,
            };
            answer(&mut s, place as u32, value);
        }
        assert_eq!(s.state, State::Done);
        assert_eq!(s.wallet().len(), 1);
        assert_eq!(s.wallet().at(1).unwrap().data(), b"@K7Q2M9X4T1B8ZP");
        let mut want = [None; CARDS];
        want[0] = Some(Problem::Type);
        want[3] = Some(Problem::Long);
        assert_eq!(s.problems(), &want);
        assert_eq!(s.report(), *b"w1r\x01\x01\x00\x00\x03\x00\x00\x00\x00");
        s.refuse(1, Problem::Draw);
        assert_eq!(s.wallet().len(), 0);
        assert_eq!(s.report()[3..6], [0, 1, 4]);
        s.start(0);
        assert_eq!(s.problems(), &[None; CARDS]);
    }

    #[test]
    fn keys_go_in_order() {
        let mut s = Sync::new();
        s.start(0);
        assert!(s.due(0).unwrap().ends_with(b"card1"));
        s.call.stop();
        s.state = State::Busy;
        s.call.now(0);
        s.place = 7;
        assert!(s.due(0).unwrap().ends_with(b"card8"));
    }

    #[test]
    fn gives_up_when_the_phone_is_quiet() {
        let mut s = Sync::new();
        s.start(0);
        let mut t = 0;
        while s.state == State::Busy {
            s.due(t);
            t += 1000;
            assert!(t < 60_000);
        }
        assert_eq!(s.state, State::NoPhone);
    }

    #[test]
    fn a_silent_phone_ends_in_phone_not_found_at_once() {
        // the app's loop: each pass sleeps the wait it was given, the phone never answers
        let mut s = Sync::new();
        s.start(0);
        let (mut t, mut sent) = (0u32, 0);
        loop {
            let (request, wait) = s.step(t);
            sent += usize::from(request.is_some());
            if s.state != State::Busy {
                assert_eq!(wait, 0, "the end shows without waiting for another event");
                break;
            }
            assert!(wait < u32::MAX);
            t += wait;
            assert!(t < 60_000, "still syncing after a minute");
        }
        assert_eq!(s.state, State::NoPhone);
        assert_eq!(sent, 3);
        let (request, wait) = s.step(t);
        assert!(request.is_none());
        assert_eq!(wait, u32::MAX);
    }

    #[test]
    fn an_error_stops_it() {
        let mut s = Sync::new();
        s.start(0);
        let id = s.due(0).unwrap()[3];
        assert_eq!(s.take(&reply(id, rpc::BAD_REQUEST, 0, 0, &[]), 0), Step::Stopped);
        assert_eq!(s.state, State::Failed);
    }

    #[test]
    fn old_answers_are_ignored() {
        let mut s = Sync::new();
        s.start(0);
        let id = s.due(0).unwrap()[3];
        assert_eq!(s.take(&reply(id.wrapping_sub(1), rpc::OK, 0, 0, &[]), 0), Step::Nothing);
        assert_eq!(s.take(b"other", 0), Step::Nothing);
    }
}
