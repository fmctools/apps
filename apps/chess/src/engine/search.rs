//! Iterative-deepening alpha-beta search with a small transposition table.

use crate::engine::eval::{evaluate, has_pieces, VALUE};
use crate::engine::pos::*;

pub const MATE: i32 = 30000;
const INF: i32 = 32000;
/// Deepest ply the search recurses to. Frames are small, but the watch gives apps only an 8 KiB stack.
const MAX_PLY: usize = 24;
const MOVE_BUF: usize = 3072;
const TT_SIZE: usize = 2048;

/// Hooks the host app gives the search: a clock and a way to stop early (crown press).
pub trait Control {
    fn now_ms(&mut self) -> u32;
    /// Return true to abandon the search (the app is being closed).
    fn should_abort(&mut self) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Easy,
    Medium,
    Hard,
}

impl Level {
    /// (max depth, time budget in ms, random noise in centipawns added to root move scores)
    pub fn limits(self) -> (i32, u32, i32) {
        match self {
            Level::Easy => (1, 300, 220),
            Level::Medium => (3, 1500, 12),
            Level::Hard => (12, 4000, 0),
        }
    }
}

#[derive(Clone, Copy)]
struct Tt {
    key: u16,
    score: i16,
    mv: u16,
    depth: i8,
    flag: u8, // 0 empty, 1 exact, 2 lower bound, 3 upper bound
}

const TT0: Tt = Tt { key: 0, score: 0, mv: 0, depth: 0, flag: 0 };

fn pack(m: Move) -> u16 {
    ((m.from as u16) << 8) | m.to as u16
}

pub struct Engine {
    pub pos: Position,
    tt: [Tt; TT_SIZE],
    moves: [Move; MOVE_BUF],
    killers: [[Move; 2]; MAX_PLY + 2],
    /// Root move scores (kept here, not on the stack).
    root_scores: [i32; 256],
    iter_scores: [i32; 256],
    nodes: u32,
    stop: bool,
    start: u32,
    budget: u32,
    rng: u32,
    /// Depth and nodes reached by the last `think` (for the info line).
    pub last_depth: i32,
    pub last_nodes: u32,
}

impl Engine {
    pub const fn new() -> Self {
        Engine {
            pos: Position::empty(),
            tt: [TT0; TT_SIZE],
            moves: [Move::NONE; MOVE_BUF],
            killers: [[Move::NONE; 2]; MAX_PLY + 2],
            root_scores: [0; 256],
            iter_scores: [0; 256],
            nodes: 0,
            stop: false,
            start: 0,
            budget: 0,
            rng: 0x1234_5678,
            last_depth: 0,
            last_nodes: 0,
        }
    }

    fn rand(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn check_stop(&mut self, ctl: &mut dyn Control) {
        if self.nodes & 511 == 0 {
            let elapsed = ctl.now_ms().wrapping_sub(self.start);
            if elapsed >= self.budget || ctl.should_abort() {
                self.stop = true;
            }
        }
    }

    fn move_score(&self, m: Move, tt_move: u16, ply: usize) -> i32 {
        if tt_move != 0 && pack(m) == tt_move {
            return 1_000_000;
        }
        let mut s = 0;
        if m.flags & CAP != 0 {
            let victim = if m.flags & EP != 0 { P } else { self.pos.b[m.to as usize].abs() };
            let attacker = self.pos.b[m.from as usize].abs();
            s += 100_000 + VALUE[victim as usize] * 10 - VALUE[attacker as usize] / 10;
        }
        if m.promo != 0 {
            s += 90_000 + VALUE[m.promo as usize];
        }
        if s == 0 && ply < self.killers.len() {
            if self.killers[ply][0].same(&m) {
                s = 80_000;
            } else if self.killers[ply][1].same(&m) {
                s = 79_000;
            }
        }
        s
    }

    fn quiesce(&mut self, ctl: &mut dyn Control, mut alpha: i32, beta: i32, ply: usize, base: usize) -> i32 {
        self.nodes += 1;
        self.check_stop(ctl);
        if self.stop {
            return 0;
        }
        let stand = evaluate(&self.pos);
        if ply >= MAX_PLY || base + 128 > MOVE_BUF || self.pos.ply + 2 >= HIST_MAX {
            return stand;
        }
        if stand >= beta {
            return stand;
        }
        if stand > alpha {
            alpha = stand;
        }
        let end = self.pos.gen_moves(&mut self.moves, base, true);
        // order by most valuable victim / least valuable attacker
        let mut best = stand;
        let mut i = base;
        while i < end {
            let mut bi = i;
            let mut bs = self.move_score(self.moves[i], 0, ply);
            for j in i + 1..end {
                let s = self.move_score(self.moves[j], 0, ply);
                if s > bs {
                    bs = s;
                    bi = j;
                }
            }
            self.moves.swap(i, bi);
            let m = self.moves[i];
            i += 1;
            // delta pruning: even winning the victim cannot lift us to alpha
            if m.promo == 0 && m.flags & EP == 0 {
                let victim = self.pos.b[m.to as usize].abs() as usize;
                if stand + VALUE[victim] + 200 < alpha {
                    continue;
                }
            }
            if !self.pos.make(m) {
                continue;
            }
            let score = -self.quiesce(ctl, -beta, -alpha, ply + 1, end);
            self.pos.unmake();
            if self.stop {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    alpha = score;
                    if score >= beta {
                        break;
                    }
                }
            }
        }
        best
    }

    #[allow(clippy::too_many_arguments)]
    fn search(&mut self, ctl: &mut dyn Control, mut alpha: i32, beta: i32, mut depth: i32, ply: usize, base: usize, null_ok: bool) -> i32 {
        self.nodes += 1;
        self.check_stop(ctl);
        if self.stop {
            return 0;
        }
        if ply > 0 {
            if self.pos.half >= 100 || self.pos.repetitions() >= 1 {
                return 0;
            }
            if self.pos.insufficient_material() {
                return 0;
            }
        }
        let in_check = self.pos.in_check();
        if in_check && ply < MAX_PLY {
            depth += 1;
        }
        if depth <= 0 {
            return self.quiesce(ctl, alpha, beta, ply, base);
        }
        if ply >= MAX_PLY || base + 256 > MOVE_BUF || self.pos.ply + 2 >= HIST_MAX {
            return evaluate(&self.pos);
        }
        // mate distance pruning
        alpha = alpha.max(-MATE + ply as i32);
        let beta_m = beta.min(MATE - ply as i32 - 1);
        if alpha >= beta_m {
            return alpha;
        }
        let beta = beta_m;

        let idx = (self.pos.hash as usize) & (TT_SIZE - 1);
        let tkey = (self.pos.hash >> 48) as u16 | 1;
        let mut tt_move = 0u16;
        let e = self.tt[idx];
        if e.flag != 0 && e.key == tkey {
            tt_move = e.mv;
            if e.depth as i32 >= depth && ply > 0 {
                let mut s = e.score as i32;
                if s > MATE - 100 {
                    s -= ply as i32;
                } else if s < -MATE + 100 {
                    s += ply as i32;
                }
                match e.flag {
                    1 => return s,
                    2 if s >= beta => return s,
                    3 if s <= alpha => return s,
                    _ => {}
                }
            }
        }

        let pv_node = beta - alpha > 1;

        // null move
        if null_ok && !in_check && !pv_node && depth >= 3 && has_pieces(&self.pos, self.pos.side) && evaluate(&self.pos) >= beta {
            self.pos.make_null();
            let s = -self.search(ctl, -beta, -beta + 1, depth - 3, ply + 1, base, false);
            self.pos.unmake_null();
            if self.stop {
                return 0;
            }
            if s >= beta {
                return beta;
            }
        }

        let end = self.pos.gen_moves(&mut self.moves, base, false);
        let orig_alpha = alpha;
        let mut best = -INF;
        let mut best_move = Move::NONE;
        let mut legal = 0;
        let mut i = base;
        while i < end {
            // selection sort step: bring the best remaining move to slot i
            let mut bi = i;
            let mut bs = self.move_score(self.moves[i], tt_move, ply);
            for j in i + 1..end {
                let s = self.move_score(self.moves[j], tt_move, ply);
                if s > bs {
                    bs = s;
                    bi = j;
                }
            }
            self.moves.swap(i, bi);
            let m = self.moves[i];
            i += 1;
            if !self.pos.make(m) {
                continue;
            }
            legal += 1;
            let quiet = m.flags & CAP == 0 && m.promo == 0;
            let gives_check = self.pos.in_check();
            let mut score;
            if legal == 1 {
                score = -self.search(ctl, -beta, -alpha, depth - 1, ply + 1, end, true);
            } else {
                let mut red = 0;
                if depth >= 3 && legal > 4 && quiet && !in_check && !gives_check {
                    red = if legal > 10 { 2 } else { 1 };
                }
                score = -self.search(ctl, -alpha - 1, -alpha, depth - 1 - red, ply + 1, end, true);
                if score > alpha && red > 0 {
                    score = -self.search(ctl, -alpha - 1, -alpha, depth - 1, ply + 1, end, true);
                }
                if score > alpha && score < beta {
                    score = -self.search(ctl, -beta, -alpha, depth - 1, ply + 1, end, true);
                }
            }
            self.pos.unmake();
            if self.stop {
                return 0;
            }
            if score > best {
                best = score;
                best_move = m;
                if score > alpha {
                    alpha = score;
                    if score >= beta {
                        if quiet && ply < self.killers.len() {
                            if !self.killers[ply][0].same(&m) {
                                self.killers[ply][1] = self.killers[ply][0];
                                self.killers[ply][0] = m;
                            }
                        }
                        break;
                    }
                }
            }
        }
        if legal == 0 {
            return if in_check { -MATE + ply as i32 } else { 0 };
        }
        let flag = if best >= beta {
            2
        } else if best > orig_alpha {
            1
        } else {
            3
        };
        let mut s = best;
        if s > MATE - 100 {
            s += ply as i32;
        } else if s < -MATE + 100 {
            s -= ply as i32;
        }
        self.tt[idx] = Tt { key: tkey, score: s as i16, mv: pack(best_move), depth: depth.min(100) as i8, flag };
        best
    }

    /// Chooses a move for the side to move. `None` when there is no legal move.
    pub fn think(&mut self, ctl: &mut dyn Control, level: Level) -> Option<Move> {
        let (max_depth, budget, noise) = level.limits();
        self.think_with(ctl, max_depth, budget, noise)
    }

    /// Same as `think` with explicit limits (used by tests and tuning).
    pub fn think_with(&mut self, ctl: &mut dyn Control, max_depth: i32, budget: u32, noise: i32) -> Option<Move> {
        self.start = ctl.now_ms();
        self.budget = budget;
        self.stop = false;
        self.nodes = 0;
        self.rng ^= self.start.wrapping_mul(2654435761) | 1;
        self.last_depth = 0;
        self.last_nodes = 0;
        for k in self.killers.iter_mut() {
            *k = [Move::NONE; 2];
        }
        for t in self.tt.iter_mut() {
            *t = TT0;
        }

        // root moves (legal only), stored at the start of the move buffer
        let n = self.pos.gen_moves(&mut self.moves, 0, false);
        let mut cnt = 0;
        for i in 0..n {
            let m = self.moves[i];
            if self.pos.make(m) {
                self.pos.unmake();
                self.moves[cnt] = m;
                cnt += 1;
            }
        }
        if cnt == 0 {
            return None;
        }
        if cnt == 1 {
            return Some(self.moves[0]);
        }
        let base = cnt;
        let mut best_move = self.moves[0];

        // order root moves once by capture value so the first iterations are cheap
        for i in 0..cnt {
            self.root_scores[i] = self.move_score(self.moves[i], 0, 0);
        }
        sort_root(&mut self.moves[..cnt], &mut self.root_scores[..cnt]);

        for depth in 1..=max_depth {
            let mut alpha = -INF;
            let mut iter_best = Move::NONE;
            let mut complete = true;
            for i in 0..cnt {
                let m = self.moves[i];
                self.pos.make_unchecked(m);
                let s = if noise > 0 {
                    // noisy levels need a true score for every move: full window
                    -self.search(ctl, -INF, INF, depth - 1, 1, base, true)
                } else if i == 0 {
                    -self.search(ctl, -INF, -alpha, depth - 1, 1, base, true)
                } else {
                    let mut s = -self.search(ctl, -alpha - 1, -alpha, depth - 1, 1, base, true);
                    if s > alpha && !self.stop {
                        s = -self.search(ctl, -INF, -alpha, depth - 1, 1, base, true);
                    }
                    s
                };
                self.pos.unmake();
                if self.stop {
                    complete = false;
                    // a partially searched iteration still counts if its first (previous best) move held up
                    break;
                }
                self.iter_scores[i] = s;
                if s > alpha {
                    alpha = s;
                    iter_best = m;
                }
            }
            if complete {
                best_move = iter_best;
                self.last_depth = depth;
                if noise > 0 && depth == max_depth {
                    // pick among the moves with noise on top of the true scores
                    let mut top = -INF * 2;
                    let mut pick = best_move;
                    for k in 0..cnt {
                        let r = (self.rand() % (2 * noise as u32 + 1)) as i32 - noise;
                        let v = self.iter_scores[k] + r;
                        if v > top {
                            top = v;
                            pick = self.moves[k];
                        }
                    }
                    best_move = pick;
                }
                // next iteration: best move first, others keep their order
                let bi = (0..cnt).find(|&i| self.moves[i].same(&best_move)).unwrap_or(0);
                self.moves[..=bi].rotate_right(1);
                if alpha > MATE - 100 {
                    break; // found a forced mate
                }
            } else {
                // use the best move found so far in this iteration if it beat the previous best
                if !iter_best.is_none() && noise == 0 {
                    best_move = iter_best;
                }
                break;
            }
            if ctl.now_ms().wrapping_sub(self.start) > budget / 2 {
                break; // the next iteration would not finish
            }
        }
        self.last_nodes = self.nodes;
        Some(best_move)
    }
}

fn sort_root(moves: &mut [Move], scores: &mut [i32]) {
    // insertion sort, descending
    for i in 1..moves.len() {
        let (m, s) = (moves[i], scores[i]);
        let mut j = i;
        while j > 0 && scores[j - 1] < s {
            moves[j] = moves[j - 1];
            scores[j] = scores[j - 1];
            j -= 1;
        }
        moves[j] = m;
        scores[j] = s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    pub struct Clock(Instant);
    impl Control for Clock {
        fn now_ms(&mut self) -> u32 {
            self.0.elapsed().as_millis() as u32
        }
        fn should_abort(&mut self) -> bool {
            false
        }
    }

    fn best(fen: &str, level: Level) -> Option<Move> {
        let mut e = Box::new(Engine::new());
        assert!(e.pos.set_fen(fen));
        e.think(&mut Clock(Instant::now()), level)
    }

    fn name(m: Move) -> String {
        let f = |s: u8| format!("{}{}", (b'a' + (s & 7)) as char, (s >> 4) + 1);
        format!("{}{}", f(m.from), f(m.to))
    }

    #[test]
    fn finds_mate_in_one() {
        // Qh5# style: white to play Qxf7#
        let m = best("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 2 3", Level::Hard).unwrap();
        assert_eq!(name(m), "h5f7");
    }

    #[test]
    fn finds_back_rank_mate() {
        let m = best("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1", Level::Medium).unwrap();
        assert_eq!(name(m), "a1a8");
    }

    #[test]
    fn takes_hanging_queen() {
        let m = best("4k3/8/8/3q4/8/8/8/3QK3 w - - 0 1", Level::Medium).unwrap();
        assert_eq!(name(m), "d1d5");
    }
}
