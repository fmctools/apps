//! Game flow on top of the engine: selecting pieces, legal targets, undo, save and load.

use crate::ui::Marks;
use crate::engine::pos::*;
use crate::engine::{Engine, Level, Status};

pub const SAVE_MAGIC: u8 = 0xC5;
/// 4 header bytes + 3 bytes per ply: 1200 plies would not fit, 400 plies do (STORE_MAX is 4096).
pub const MAX_SAVE_PLIES: usize = 400;
pub const SAVE_MAX: usize = 4 + 3 * MAX_SAVE_PLIES;

pub struct Game {
    pub level: Level,
    /// The side the person plays (WHITE or BLACK).
    pub human: i8,
    pub selected: u8,
    pub targets: u128,
    pub last_from: u8,
    pub last_to: u8,
    /// A promotion waiting for the person's choice: (from, to).
    pub pending: Option<(u8, u8)>,
    pub over: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tap {
    Nothing,
    /// Selection or highlight changed.
    Changed,
    /// The person's move is on the board.
    Moved(Move),
    /// A pawn reaches the last rank: ask which piece.
    NeedPromotion,
}

impl Game {
    pub const fn new() -> Self {
        Game { level: Level::Medium, human: WHITE, selected: 0xFF, targets: 0, last_from: 0xFF, last_to: 0xFF, pending: None, over: false }
    }

    pub fn flipped(&self) -> bool {
        self.human == BLACK
    }

    pub fn start(&mut self, e: &mut Engine, level: Level, human: i8) {
        e.pos.reset();
        self.level = level;
        self.human = human;
        self.clear_marks();
        self.pending = None;
        self.over = false;
    }

    pub fn clear_marks(&mut self) {
        self.selected = 0xFF;
        self.targets = 0;
        self.last_from = 0xFF;
        self.last_to = 0xFF;
    }

    pub fn marks(&self, e: &Engine) -> Marks {
        let check = if e.pos.in_check() { e.pos.ksq[if e.pos.side == WHITE { 0 } else { 1 }] } else { 0xFF };
        Marks { last_from: self.last_from, last_to: self.last_to, selected: self.selected, targets: self.targets, check }
    }

    fn select(&mut self, e: &mut Engine, sq: u8) {
        self.selected = sq;
        self.targets = 0;
        let mut buf = [Move::NONE; 256];
        let n = e.pos.legal_moves(&mut buf);
        for m in &buf[..n] {
            if m.from == sq {
                self.targets |= 1u128 << m.to;
            }
        }
    }

    /// The person tapped board square `sq` (only while it is their move and the game is on).
    pub fn tap(&mut self, e: &mut Engine, sq: u8) -> Tap {
        if self.over || e.pos.side != self.human {
            return Tap::Nothing;
        }
        let p = e.pos.b[sq as usize];
        let own = p != 0 && (p > 0) == (self.human > 0);
        if self.selected != 0xFF && self.targets >> sq & 1 == 1 {
            let from = self.selected;
            let piece = e.pos.b[from as usize].abs();
            let last_rank = if self.human == WHITE { 7 } else { 0 };
            if piece == P && sq >> 4 == last_rank {
                self.pending = Some((from, sq));
                return Tap::NeedPromotion;
            }
            return self.play(e, from, sq, 0);
        }
        if own {
            if self.selected == sq {
                self.selected = 0xFF;
                self.targets = 0;
            } else {
                self.select(e, sq);
            }
            return Tap::Changed;
        }
        if self.selected != 0xFF {
            self.selected = 0xFF;
            self.targets = 0;
            return Tap::Changed;
        }
        Tap::Nothing
    }

    pub fn choose_promotion(&mut self, e: &mut Engine, piece: u8) -> Tap {
        match self.pending.take() {
            Some((from, to)) => self.play(e, from, to, piece),
            None => Tap::Nothing,
        }
    }

    pub fn cancel_promotion(&mut self) {
        self.pending = None;
        self.selected = 0xFF;
        self.targets = 0;
    }

    fn play(&mut self, e: &mut Engine, from: u8, to: u8, promo: u8) -> Tap {
        match e.pos.find_move(from, to, promo) {
            Some(m) if e.pos.make(m) => {
                self.selected = 0xFF;
                self.targets = 0;
                self.last_from = m.from;
                self.last_to = m.to;
                Tap::Moved(m)
            }
            _ => {
                self.selected = 0xFF;
                self.targets = 0;
                Tap::Changed
            }
        }
    }

    /// Applies the engine's reply.
    pub fn apply_engine(&mut self, e: &mut Engine, m: Move) {
        e.pos.make(m);
        self.last_from = m.from;
        self.last_to = m.to;
    }

    /// Takes back the last full turn so it is the person's move again. False when there is nothing to take back.
    pub fn undo(&mut self, e: &mut Engine) -> bool {
        let n = if e.pos.side == self.human { 2 } else { 1 };
        if e.pos.ply < n {
            return false;
        }
        for _ in 0..n {
            e.pos.unmake();
        }
        self.selected = 0xFF;
        self.targets = 0;
        self.pending = None;
        self.over = false;
        if e.pos.ply > 0 {
            let u = e.pos.hist[e.pos.ply - 1].mv;
            self.last_from = u.from;
            self.last_to = u.to;
        } else {
            self.last_from = 0xFF;
            self.last_to = 0xFF;
        }
        true
    }

    /// Status of the position; sets `over`.
    pub fn status(&mut self, e: &mut Engine) -> Status {
        let s = e.pos.status();
        self.over = !matches!(s, Status::Ongoing | Status::Check);
        s
    }

    /// Text and colour for the status line.
    pub fn status_text(&self, s: Status, e: &Engine) -> &'static str {
        let human_to_move = e.pos.side == self.human;
        match s {
            Status::Checkmate => {
                if human_to_move { "You lose" } else { "You win!" }
            }
            Status::Stalemate => "Stalemate",
            Status::DrawFifty => "Draw (50)",
            Status::DrawRepetition => "Draw (rep.)",
            Status::DrawMaterial => "Draw",
            Status::Check => {
                if human_to_move { "Check!" } else { "Check" }
            }
            Status::Ongoing => {
                if human_to_move { "Your move" } else { "Thinking..." }
            }
        }
    }

    // ---- saving ----

    /// Writes level, side and moves. Returns the length, or 0 when the game is too long to keep.
    pub fn encode(&self, e: &Engine, out: &mut [u8; SAVE_MAX]) -> usize {
        let plies = e.pos.ply;
        if plies > MAX_SAVE_PLIES {
            return 0;
        }
        out[0] = SAVE_MAGIC;
        out[1] = match self.level {
            Level::Easy => 0,
            Level::Medium => 1,
            Level::Hard => 2,
        };
        out[2] = if self.human == WHITE { 0 } else { 1 };
        out[3] = 0;
        let mut at = 4;
        for i in 0..plies {
            let m = e.pos.hist[i].mv;
            out[at] = m.from;
            out[at + 1] = m.to;
            out[at + 2] = m.promo;
            at += 3;
        }
        at
    }

    /// Rebuilds a saved game by replaying its moves. False (and a fresh start) if the data is not valid.
    pub fn decode(&mut self, e: &mut Engine, data: &[u8]) -> bool {
        if data.len() < 4 || data[0] != SAVE_MAGIC || (data.len() - 4) % 3 != 0 {
            return false;
        }
        let level = match data[1] {
            0 => Level::Easy,
            1 => Level::Medium,
            2 => Level::Hard,
            _ => return false,
        };
        let human = if data[2] == 0 { WHITE } else { BLACK };
        self.start(e, level, human);
        for c in data[4..].chunks(3) {
            let Some(m) = e.pos.find_move(c[0], c[1], c[2]) else {
                self.start(e, level, human);
                return false;
            };
            if !e.pos.make(m) {
                self.start(e, level, human);
                return false;
            }
            self.last_from = m.from;
            self.last_to = m.to;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq(name: &str) -> u8 {
        let b = name.as_bytes();
        (b[1] - b'1') * 16 + (b[0] - b'a')
    }

    #[test]
    fn tap_flow_select_move_undo_save() {
        let mut e = Box::new(Engine::new());
        let mut g = Game::new();
        g.start(&mut e, Level::Easy, WHITE);
        assert_eq!(g.tap(&mut e, sq("e2")), Tap::Changed);
        assert_eq!(g.targets.count_ones(), 2);
        assert_eq!(g.tap(&mut e, sq("e5")), Tap::Changed); // not a target: deselect
        assert_eq!(g.selected, 0xFF);
        g.tap(&mut e, sq("e2"));
        let Tap::Moved(m) = g.tap(&mut e, sq("e4")) else { panic!() };
        assert_eq!((m.from, m.to), (sq("e2"), sq("e4")));
        // not the person's turn now
        assert_eq!(g.tap(&mut e, sq("d2")), Tap::Nothing);
        let reply = e.pos.find_move(sq("e7"), sq("e5"), 0).unwrap();
        g.apply_engine(&mut e, reply);
        let mut buf = [0u8; SAVE_MAX];
        let n = g.encode(&e, &mut buf);
        assert_eq!(n, 4 + 6);
        let mut e2 = Box::new(Engine::new());
        let mut g2 = Game::new();
        assert!(g2.decode(&mut e2, &buf[..n]));
        assert_eq!(e2.pos.hash, e.pos.hash);
        assert!(g.undo(&mut e));
        assert_eq!(e.pos.ply, 0);
        assert!(!g.undo(&mut e));
    }

    #[test]
    fn black_side_and_promotion() {
        let mut e = Box::new(Engine::new());
        let mut g = Game::new();
        g.start(&mut e, Level::Easy, BLACK);
        assert!(g.flipped());
        assert_eq!(g.tap(&mut e, sq("e7")), Tap::Nothing); // white to move first
        assert!(e.pos.set_fen("8/P6k/8/8/8/8/8/K7 w - - 0 1"));
        g.human = WHITE;
        g.tap(&mut e, sq("a7"));
        assert_eq!(g.tap(&mut e, sq("a8")), Tap::NeedPromotion);
        let Tap::Moved(m) = g.choose_promotion(&mut e, N as u8) else { panic!() };
        assert_eq!(m.promo, N as u8);
    }

    #[test]
    fn bad_save_is_rejected() {
        let mut e = Box::new(Engine::new());
        let mut g = Game::new();
        assert!(!g.decode(&mut e, &[1, 2, 3]));
        assert!(!g.decode(&mut e, &[SAVE_MAGIC, 1, 0, 0, 0x14, 0x14, 0])); // illegal move
        assert_eq!(e.pos.ply, 0);
    }
}
