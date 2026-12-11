//! Board, move generation, make/unmake.
//!
//! Squares use the 0x88 layout: `sq = rank * 16 + file`, rank 0 = White's first rank.
//! Pieces are `i8`: 0 empty, +1..+6 White P N B R Q K, negative = Black.

pub const P: i8 = 1;
pub const N: i8 = 2;
pub const B: i8 = 3;
pub const R: i8 = 4;
pub const Q: i8 = 5;
pub const K: i8 = 6;

pub const WHITE: i8 = 1;
pub const BLACK: i8 = -1;

pub const NO_EP: u8 = 0xFF;

pub const CAP: u8 = 1;
pub const EP: u8 = 2;
pub const CASTLE: u8 = 4;
pub const DOUBLE: u8 = 8;

/// Castling right bits.
pub const WK: u8 = 1;
pub const WQ: u8 = 2;
pub const BK: u8 = 4;
pub const BQ: u8 = 8;

/// Longest game we keep undo information for (plies), search plies included.
pub const HIST_MAX: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    /// Piece type promoted to (N, B, R, Q) or 0.
    pub promo: u8,
    pub flags: u8,
}

impl Move {
    pub const NONE: Move = Move { from: 0, to: 0, promo: 0, flags: 0 };
    pub fn is_none(&self) -> bool {
        self.from == 0 && self.to == 0
    }
    pub fn is_capture(&self) -> bool {
        self.flags & CAP != 0
    }
    pub fn same(&self, o: &Move) -> bool {
        self.from == o.from && self.to == o.to && self.promo == o.promo
    }
}

#[derive(Clone, Copy)]
pub struct Undo {
    pub mv: Move,
    pub cap: i8,
    pub castle: u8,
    pub ep: u8,
    pub half: u8,
    pub hash: u64,
}

const UNDO0: Undo = Undo { mv: Move::NONE, cap: 0, castle: 0, ep: NO_EP, half: 0, hash: 0 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Ongoing,
    Check,
    Checkmate,
    Stalemate,
    DrawFifty,
    DrawRepetition,
    DrawMaterial,
}

const KNIGHT_D: [i16; 8] = [33, 31, 18, 14, -33, -31, -18, -14];
const BISHOP_D: [i16; 4] = [17, 15, -17, -15];
const ROOK_D: [i16; 4] = [16, 1, -16, -1];
const KING_D: [i16; 8] = [16, 1, -16, -1, 17, 15, -17, -15];

#[inline]
pub fn on_board(sq: i16) -> bool {
    sq & 0x88 == 0
}

/// 0x88 square to 0..63 (a1 = 0, h1 = 7, a2 = 8, ...).
#[inline]
pub fn to64(sq: u8) -> usize {
    ((sq >> 4) * 8 + (sq & 7)) as usize
}

#[inline]
pub fn from64(i: usize) -> u8 {
    ((i / 8) * 16 + (i % 8)) as u8
}

fn mix32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
}

/// Zobrist-style key made on the fly (no table in the image).
fn zob(idx: u32) -> u64 {
    let a = mix32(idx.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B);
    let b = mix32(a ^ idx.wrapping_mul(0xC2B2_AE35) ^ 0x27D4_EB2F);
    ((a as u64) << 32) | b as u64
}

#[inline]
fn zpiece(p: i8, sq: u8) -> u64 {
    zob(((p + 6) as u32) * 128 + sq as u32)
}
#[inline]
fn zcastle(c: u8) -> u64 {
    zob(3000 + c as u32)
}
#[inline]
fn zep(ep: u8) -> u64 {
    if ep == NO_EP { 0 } else { zob(3100 + (ep & 7) as u32) }
}
const ZSIDE_IDX: u32 = 3200;

fn castle_mask(sq: u8) -> u8 {
    match sq {
        0x00 => !WQ,
        0x04 => !(WK | WQ),
        0x07 => !WK,
        0x70 => !BQ,
        0x74 => !(BK | BQ),
        0x77 => !BK,
        _ => 0xFF,
    }
}

#[derive(Clone)]
pub struct Position {
    pub b: [i8; 128],
    pub side: i8,
    pub castle: u8,
    pub ep: u8,
    pub half: u8,
    pub ksq: [u8; 2],
    pub hash: u64,
    /// Number of moves played so far (index into `hist`).
    pub ply: usize,
    pub hist: [Undo; HIST_MAX],
}

impl Position {
    pub const fn empty() -> Self {
        Position {
            b: [0; 128],
            side: WHITE,
            castle: 0,
            ep: NO_EP,
            half: 0,
            ksq: [0x04, 0x74],
            hash: 0,
            ply: 0,
            hist: [UNDO0; HIST_MAX],
        }
    }

    pub fn reset(&mut self) {
        const BACK: [i8; 8] = [R, N, B, Q, K, B, N, R];
        self.b = [0; 128];
        for f in 0..8 {
            self.b[f] = BACK[f];
            self.b[16 + f] = P;
            self.b[96 + f] = -P;
            self.b[112 + f] = -BACK[f];
        }
        self.side = WHITE;
        self.castle = WK | WQ | BK | BQ;
        self.ep = NO_EP;
        self.half = 0;
        self.ksq = [0x04, 0x74];
        self.ply = 0;
        self.hash = self.compute_hash();
    }

    pub fn compute_hash(&self) -> u64 {
        let mut h = 0u64;
        for sq in 0..128u8 {
            if sq & 0x88 != 0 {
                continue;
            }
            let p = self.b[sq as usize];
            if p != 0 {
                h ^= zpiece(p, sq);
            }
        }
        if self.side == BLACK {
            h ^= zob(ZSIDE_IDX);
        }
        h ^ zcastle(self.castle) ^ zep(self.ep)
    }

    #[inline]
    fn sidx(side: i8) -> usize {
        if side == WHITE { 0 } else { 1 }
    }

    pub fn in_check(&self) -> bool {
        self.attacked(self.ksq[Self::sidx(self.side)], -self.side)
    }

    /// Is `sq` attacked by a piece of colour `by`?
    pub fn attacked(&self, sq: u8, by: i8) -> bool {
        let s = sq as i16;
        // pawns
        let (a, c) = if by == WHITE { (s - 15, s - 17) } else { (s + 15, s + 17) };
        for t in [a, c] {
            if on_board(t) && self.b[t as usize] == P * by {
                return true;
            }
        }
        for d in KNIGHT_D {
            let t = s + d;
            if on_board(t) && self.b[t as usize] == N * by {
                return true;
            }
        }
        for d in KING_D {
            let t = s + d;
            if on_board(t) && self.b[t as usize] == K * by {
                return true;
            }
        }
        for d in BISHOP_D {
            let mut t = s + d;
            while on_board(t) {
                let p = self.b[t as usize];
                if p != 0 {
                    if p == B * by || p == Q * by {
                        return true;
                    }
                    break;
                }
                t += d;
            }
        }
        for d in ROOK_D {
            let mut t = s + d;
            while on_board(t) {
                let p = self.b[t as usize];
                if p != 0 {
                    if p == R * by || p == Q * by {
                        return true;
                    }
                    break;
                }
                t += d;
            }
        }
        false
    }

    /// Pseudo-legal moves (own king may be left in check) appended to `out[n..]`; returns the new length.
    /// With `caps_only` only captures and promotions are generated.
    pub fn gen_moves(&self, out: &mut [Move], mut n: usize, caps_only: bool) -> usize {
        let side = self.side;
        for from in 0..128u8 {
            if from & 0x88 != 0 {
                continue;
            }
            let p = self.b[from as usize];
            if p == 0 || (p > 0) != (side > 0) {
                continue;
            }
            let kind = p.abs();
            let f = from as i16;
            match kind {
                P => {
                    let dir: i16 = 16 * side as i16;
                    let promo_rank = if side == WHITE { 6 } else { 1 };
                    let start_rank = if side == WHITE { 1 } else { 6 };
                    let rank = from >> 4;
                    let one = f + dir;
                    if on_board(one) && self.b[one as usize] == 0 {
                        if rank == promo_rank {
                            n = push_promos(out, n, from, one as u8, 0);
                        } else if !caps_only {
                            out[n] = Move { from, to: one as u8, promo: 0, flags: 0 };
                            n += 1;
                            let two = one + dir;
                            if rank == start_rank && self.b[two as usize] == 0 {
                                out[n] = Move { from, to: two as u8, promo: 0, flags: DOUBLE };
                                n += 1;
                            }
                        }
                    }
                    for cd in [dir - 1, dir + 1] {
                        let t = f + cd;
                        if !on_board(t) {
                            continue;
                        }
                        let tp = self.b[t as usize];
                        if tp != 0 && (tp > 0) != (side > 0) {
                            if rank == promo_rank {
                                n = push_promos(out, n, from, t as u8, CAP);
                            } else {
                                out[n] = Move { from, to: t as u8, promo: 0, flags: CAP };
                                n += 1;
                            }
                        } else if tp == 0 && t as u8 == self.ep {
                            out[n] = Move { from, to: t as u8, promo: 0, flags: CAP | EP };
                            n += 1;
                        }
                    }
                }
                N | K => {
                    let dirs: &[i16] = if kind == N { &KNIGHT_D } else { &KING_D };
                    for &d in dirs {
                        let t = f + d;
                        if !on_board(t) {
                            continue;
                        }
                        let tp = self.b[t as usize];
                        if tp == 0 {
                            if !caps_only {
                                out[n] = Move { from, to: t as u8, promo: 0, flags: 0 };
                                n += 1;
                            }
                        } else if (tp > 0) != (side > 0) {
                            out[n] = Move { from, to: t as u8, promo: 0, flags: CAP };
                            n += 1;
                        }
                    }
                    if kind == K && !caps_only {
                        n = self.gen_castle(out, n);
                    }
                }
                _ => {
                    let dirs: &[i16] = match kind {
                        B => &BISHOP_D,
                        R => &ROOK_D,
                        _ => &KING_D,
                    };
                    for &d in dirs {
                        let mut t = f + d;
                        while on_board(t) {
                            let tp = self.b[t as usize];
                            if tp == 0 {
                                if !caps_only {
                                    out[n] = Move { from, to: t as u8, promo: 0, flags: 0 };
                                    n += 1;
                                }
                            } else {
                                if (tp > 0) != (side > 0) {
                                    out[n] = Move { from, to: t as u8, promo: 0, flags: CAP };
                                    n += 1;
                                }
                                break;
                            }
                            t += d;
                        }
                    }
                }
            }
        }
        n
    }

    fn gen_castle(&self, out: &mut [Move], mut n: usize) -> usize {
        let (home, ks, qs) = if self.side == WHITE { (0x04u8, WK, WQ) } else { (0x74u8, BK, BQ) };
        if self.b[home as usize] != K * self.side {
            return n;
        }
        let them = -self.side;
        if self.castle & (ks | qs) == 0 || self.attacked(home, them) {
            return n;
        }
        let h = home as usize;
        if self.castle & ks != 0
            && self.b[h + 1] == 0
            && self.b[h + 2] == 0
            && self.b[h + 3] == R * self.side
            && !self.attacked(home + 1, them)
            && !self.attacked(home + 2, them)
        {
            out[n] = Move { from: home, to: home + 2, promo: 0, flags: CASTLE };
            n += 1;
        }
        if self.castle & qs != 0
            && self.b[h - 1] == 0
            && self.b[h - 2] == 0
            && self.b[h - 3] == 0
            && self.b[h - 4] == R * self.side
            && !self.attacked(home - 1, them)
            && !self.attacked(home - 2, them)
        {
            out[n] = Move { from: home, to: home - 2, promo: 0, flags: CASTLE };
            n += 1;
        }
        n
    }

    /// Plays `m` if it is legal (own king not left in check); otherwise leaves the position untouched.
    pub fn make(&mut self, m: Move) -> bool {
        self.make_unchecked(m);
        let mover = -self.side;
        if self.attacked(self.ksq[Self::sidx(mover)], self.side) {
            self.unmake();
            return false;
        }
        true
    }

    pub fn make_unchecked(&mut self, m: Move) {
        let side = self.side;
        let from = m.from as usize;
        let to = m.to as usize;
        let piece = self.b[from];
        let mut cap = self.b[to];
        let mut h = self.hash;
        self.hist[self.ply] = Undo { mv: m, cap: 0, castle: self.castle, ep: self.ep, half: self.half, hash: h };

        h ^= zcastle(self.castle) ^ zep(self.ep);
        h ^= zpiece(piece, m.from);
        if m.flags & EP != 0 {
            let csq = (to as i16 - 16 * side as i16) as usize;
            cap = self.b[csq];
            self.b[csq] = 0;
            h ^= zpiece(cap, csq as u8);
        } else if cap != 0 {
            h ^= zpiece(cap, m.to);
        }
        self.b[from] = 0;
        let placed = if m.promo != 0 { m.promo as i8 * side } else { piece };
        self.b[to] = placed;
        h ^= zpiece(placed, m.to);

        if m.flags & CASTLE != 0 {
            let (rf, rt) = if to > from { (from + 3, from + 1) } else { (from - 4, from - 1) };
            let rook = self.b[rf];
            self.b[rf] = 0;
            self.b[rt] = rook;
            h ^= zpiece(rook, rf as u8) ^ zpiece(rook, rt as u8);
        }
        if piece.abs() == K {
            self.ksq[Self::sidx(side)] = m.to;
        }
        self.castle &= castle_mask(m.from) & castle_mask(m.to);
        self.ep = if m.flags & DOUBLE != 0 { ((from + to) / 2) as u8 } else { NO_EP };
        h ^= zcastle(self.castle) ^ zep(self.ep) ^ zob(ZSIDE_IDX);
        self.half = if piece.abs() == P || cap != 0 { 0 } else { self.half.saturating_add(1) };
        self.hist[self.ply].cap = cap;
        self.ply += 1;
        self.side = -side;
        self.hash = h;
    }

    pub fn unmake(&mut self) {
        self.ply -= 1;
        let u = self.hist[self.ply];
        let m = u.mv;
        self.side = -self.side;
        let side = self.side;
        let from = m.from as usize;
        let to = m.to as usize;
        let placed = self.b[to];
        let piece = if m.promo != 0 { P * side } else { placed };
        self.b[from] = piece;
        if m.flags & EP != 0 {
            self.b[to] = 0;
            let csq = (to as i16 - 16 * side as i16) as usize;
            self.b[csq] = u.cap;
        } else {
            self.b[to] = u.cap;
        }
        if m.flags & CASTLE != 0 {
            let (rf, rt) = if to > from { (from + 3, from + 1) } else { (from - 4, from - 1) };
            self.b[rf] = self.b[rt];
            self.b[rt] = 0;
        }
        if piece.abs() == K {
            self.ksq[Self::sidx(side)] = m.from;
        }
        self.castle = u.castle;
        self.ep = u.ep;
        self.half = u.half;
        self.hash = u.hash;
    }

    /// Passes the turn (null move). Must be undone with `unmake_null`.
    pub fn make_null(&mut self) {
        self.hist[self.ply] = Undo { mv: Move::NONE, cap: 0, castle: self.castle, ep: self.ep, half: self.half, hash: self.hash };
        self.hash ^= zep(self.ep) ^ zob(ZSIDE_IDX);
        self.ep = NO_EP;
        self.half = self.half.saturating_add(1);
        self.side = -self.side;
        self.ply += 1;
    }

    pub fn unmake_null(&mut self) {
        self.ply -= 1;
        let u = self.hist[self.ply];
        self.side = -self.side;
        self.ep = u.ep;
        self.half = u.half;
        self.hash = u.hash;
    }

    /// How many earlier positions (same side to move, within the reversible window) equal this one.
    pub fn repetitions(&self) -> u32 {
        let mut count = 0;
        let mut back = 2usize;
        while back <= self.half as usize && back <= self.ply {
            if self.hist[self.ply - back].hash == self.hash {
                count += 1;
            }
            back += 2;
        }
        count
    }

    pub fn insufficient_material(&self) -> bool {
        let mut minors = 0;
        for sq in 0..128usize {
            if sq & 0x88 != 0 {
                continue;
            }
            match self.b[sq].abs() {
                P | R | Q => return false,
                N | B => minors += 1,
                _ => {}
            }
        }
        minors <= 1
    }

    /// All legal moves into `out` (needs room for 256); returns the count.
    pub fn legal_moves(&mut self, out: &mut [Move]) -> usize {
        let n = self.gen_moves(out, 0, false);
        let mut k = 0;
        for i in 0..n {
            let m = out[i];
            if self.make(m) {
                self.unmake();
                out[k] = m;
                k += 1;
            }
        }
        k
    }

    pub fn status(&mut self) -> Status {
        let mut buf = [Move::NONE; 256];
        let any = self.legal_moves(&mut buf);
        let check = self.in_check();
        if any == 0 {
            return if check { Status::Checkmate } else { Status::Stalemate };
        }
        if self.half >= 100 {
            return Status::DrawFifty;
        }
        if self.repetitions() >= 2 {
            return Status::DrawRepetition;
        }
        if self.insufficient_material() {
            return Status::DrawMaterial;
        }
        if check { Status::Check } else { Status::Ongoing }
    }

    /// Finds the legal move `from -> to` (promotion piece `promo`, 0 = queen when a promotion is needed).
    pub fn find_move(&mut self, from: u8, to: u8, promo: u8) -> Option<Move> {
        let mut buf = [Move::NONE; 256];
        let n = self.legal_moves(&mut buf);
        for m in &buf[..n] {
            if m.from == from && m.to == to {
                if m.promo == 0 || m.promo == if promo == 0 { Q as u8 } else { promo } {
                    return Some(*m);
                }
            }
        }
        None
    }

    /// Loads a position from FEN (board, side, castling, en passant, halfmove clock). Returns false on bad input.
    pub fn set_fen(&mut self, fen: &str) -> bool {
        let mut it = fen.split_whitespace();
        let Some(board) = it.next() else { return false };
        self.b = [0; 128];
        let (mut rank, mut file) = (7i32, 0i32);
        for c in board.chars() {
            match c {
                '/' => {
                    rank -= 1;
                    file = 0;
                }
                '1'..='8' => file += c as i32 - '0' as i32,
                _ => {
                    let side = if c.is_ascii_uppercase() { WHITE } else { BLACK };
                    let kind = match c.to_ascii_lowercase() {
                        'p' => P,
                        'n' => N,
                        'b' => B,
                        'r' => R,
                        'q' => Q,
                        'k' => K,
                        _ => return false,
                    };
                    if !(0..8).contains(&rank) || !(0..8).contains(&file) {
                        return false;
                    }
                    let sq = (rank * 16 + file) as usize;
                    self.b[sq] = kind * side;
                    if kind == K {
                        self.ksq[Self::sidx(side)] = sq as u8;
                    }
                    file += 1;
                }
            }
        }
        self.side = if it.next() == Some("b") { BLACK } else { WHITE };
        self.castle = 0;
        for c in it.next().unwrap_or("-").chars() {
            self.castle |= match c {
                'K' => WK,
                'Q' => WQ,
                'k' => BK,
                'q' => BQ,
                _ => 0,
            };
        }
        self.ep = NO_EP;
        if let Some(e) = it.next() {
            let e = e.as_bytes();
            if e.len() == 2 && e[0] >= b'a' && e[0] <= b'h' && e[1] >= b'1' && e[1] <= b'8' {
                self.ep = (e[1] - b'1') * 16 + (e[0] - b'a');
            }
        }
        self.half = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        self.ply = 0;
        self.hash = self.compute_hash();
        true
    }
}

fn push_promos(out: &mut [Move], mut n: usize, from: u8, to: u8, flags: u8) -> usize {
    for p in [Q, R, B, N] {
        out[n] = Move { from, to, promo: p as u8, flags };
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perft(pos: &mut Position, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let mut buf = [Move::NONE; 256];
        let n = pos.gen_moves(&mut buf, 0, false);
        let mut total = 0;
        for i in 0..n {
            if pos.make(buf[i]) {
                debug_assert_eq!(pos.hash, pos.compute_hash(), "hash drift after {:?}", buf[i]);
                total += perft(pos, depth - 1);
                pos.unmake();
            }
        }
        total
    }

    fn run(fen: &str, counts: &[u64]) {
        let mut p = Position::empty();
        assert!(p.set_fen(fen));
        let before = p.b;
        for (i, &c) in counts.iter().enumerate() {
            assert_eq!(perft(&mut p, i as u32 + 1), c, "{fen} depth {}", i + 1);
        }
        assert_eq!(p.b, before);
        assert_eq!(p.hash, p.compute_hash());
    }

    #[test]
    fn perft_start() {
        run("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", &[20, 400, 8902, 197281]);
    }
    #[test]
    fn perft_kiwipete() {
        run("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", &[48, 2039, 97862]);
    }
    #[test]
    fn perft_pos3() {
        run("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", &[14, 191, 2812, 43238]);
    }
    #[test]
    fn perft_pos4() {
        run("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", &[6, 264, 9467]);
    }
    #[test]
    fn perft_pos5() {
        run("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", &[44, 1486, 62379]);
    }
    #[test]
    fn perft_pos6() {
        run("r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10", &[46, 2079, 89890]);
    }

    #[test]
    fn mates_and_draws() {
        let mut p = Position::empty();
        p.set_fen("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3");
        assert_eq!(p.status(), Status::Checkmate);
        p.set_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1");
        assert_eq!(p.status(), Status::Stalemate);
        p.set_fen("8/8/4k3/8/8/4K3/8/8 w - - 0 1");
        assert_eq!(p.status(), Status::DrawMaterial);
        p.set_fen("8/8/4k3/8/8/4K3/8/7R w - - 100 80");
        assert_eq!(p.status(), Status::DrawFifty);
    }

    #[test]
    fn threefold() {
        let mut p = Position::empty();
        p.reset();
        for _ in 0..2 {
            for (f, t) in [(0x06u8, 0x25u8), (0x76, 0x55), (0x25, 0x06), (0x55, 0x76)] {
                let m = p.find_move(f, t, 0).unwrap();
                assert!(p.make(m));
            }
        }
        assert_eq!(p.status(), Status::DrawRepetition);
    }

    #[test]
    fn promotion_and_ep_roundtrip() {
        let mut p = Position::empty();
        p.set_fen("4k3/P7/8/3pP3/8/8/8/4K3 w - d6 0 1");
        let ep = p.find_move(0x44, 0x53, 0).unwrap();
        assert!(ep.flags & EP != 0);
        let h = p.hash;
        assert!(p.make(ep));
        assert_eq!(p.b[0x43], 0);
        p.unmake();
        assert_eq!(p.hash, h);
        assert_eq!(p.b[0x43], -P);
        let pr = p.find_move(0x60, 0x70, N as u8).unwrap();
        assert!(p.make(pr));
        assert_eq!(p.b[0x70], N);
        p.unmake();
        assert_eq!(p.b[0x60], P);
    }
}
