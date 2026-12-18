//! Fetching the cards from FMC Companion's store: `storage.get` of `card1` to `card8`, one after the other.
//!
//! Only on the user's tap: the values cross the BLE link, which anyone in range can read (see the store page).

use crate::card::{self, CARDS, Card, Wallet};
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
    fresh: Wallet,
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
            fresh: Wallet::new(),
            state: State::Idle,
        }
    }

    pub fn start(&mut self, now: u32) {
        self.place = 0;
        self.tries = 0;
        self.len = 0;
        self.fresh.clear();
        self.state = State::Busy;
        self.call.now(now);
    }

    pub fn wallet(&self) -> &Wallet {
        &self.fresh
    }

    /// Ms until [`Sync::due`] has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        if self.state == State::Busy { self.call.wait(now) } else { u32::MAX }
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
            Got::Status(rpc::OK) => self.next(None, now),
            Got::Status(_) => {
                self.state = State::Failed;
                Step::Stopped
            }
            Got::Record { index, record, last, .. } => {
                if index == 0 {
                    self.len = usize::from(rpc::storage_length(record).unwrap_or(0)).min(VALUE_MAX);
                } else {
                    let at = (usize::from(index) - 1) * RECORD_MAX;
                    if let Some(to) = self.value.get_mut(at..at + record.len()) {
                        to.copy_from_slice(record);
                    }
                }
                if last {
                    let value = &self.value[..self.len];
                    self.next(Card::parse(value), now)
                } else {
                    Step::Nothing
                }
            }
        }
    }

    fn next(&mut self, card: Option<Card>, now: u32) -> Step {
        self.fresh.set(self.place, card);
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
