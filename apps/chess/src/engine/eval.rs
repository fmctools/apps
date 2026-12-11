//! Static evaluation: material + piece-square tables (the "simplified evaluation function"),
//! king table blended between middlegame and endgame, bishop pair, small tempo bonus.
//! Scores are centipawns from the point of view of the side to move.

use crate::engine::pos::*;

pub const VALUE: [i32; 7] = [0, 100, 320, 330, 500, 900, 0];

// Tables are written as the board is printed: first row = rank 8, last row = rank 1 (White's view).
#[rustfmt::skip]
const PST: [[i8; 64]; 6] = [
    // pawn
    [  0,  0,  0,  0,  0,  0,  0,  0,
      50, 50, 50, 50, 50, 50, 50, 50,
      10, 10, 20, 30, 30, 20, 10, 10,
       5,  5, 10, 25, 25, 10,  5,  5,
       0,  0,  0, 20, 20,  0,  0,  0,
       5, -5,-10,  0,  0,-10, -5,  5,
       5, 10, 10,-20,-20, 10, 10,  5,
       0,  0,  0,  0,  0,  0,  0,  0],
    // knight
    [-50,-40,-30,-30,-30,-30,-40,-50,
     -40,-20,  0,  0,  0,  0,-20,-40,
     -30,  0, 10, 15, 15, 10,  0,-30,
     -30,  5, 15, 20, 20, 15,  5,-30,
     -30,  0, 15, 20, 20, 15,  0,-30,
     -30,  5, 10, 15, 15, 10,  5,-30,
     -40,-20,  0,  5,  5,  0,-20,-40,
     -50,-40,-30,-30,-30,-30,-40,-50],
    // bishop
    [-20,-10,-10,-10,-10,-10,-10,-20,
     -10,  0,  0,  0,  0,  0,  0,-10,
     -10,  0,  5, 10, 10,  5,  0,-10,
     -10,  5,  5, 10, 10,  5,  5,-10,
     -10,  0, 10, 10, 10, 10,  0,-10,
     -10, 10, 10, 10, 10, 10, 10,-10,
     -10,  5,  0,  0,  0,  0,  5,-10,
     -20,-10,-10,-10,-10,-10,-10,-20],
    // rook
    [  0,  0,  0,  0,  0,  0,  0,  0,
       5, 10, 10, 10, 10, 10, 10,  5,
      -5,  0,  0,  0,  0,  0,  0, -5,
      -5,  0,  0,  0,  0,  0,  0, -5,
      -5,  0,  0,  0,  0,  0,  0, -5,
      -5,  0,  0,  0,  0,  0,  0, -5,
      -5,  0,  0,  0,  0,  0,  0, -5,
       0,  0,  0,  5,  5,  0,  0,  0],
    // queen
    [-20,-10,-10, -5, -5,-10,-10,-20,
     -10,  0,  0,  0,  0,  0,  0,-10,
     -10,  0,  5,  5,  5,  5,  0,-10,
      -5,  0,  5,  5,  5,  5,  0, -5,
       0,  0,  5,  5,  5,  5,  0, -5,
     -10,  5,  5,  5,  5,  5,  0,-10,
     -10,  0,  5,  0,  0,  0,  0,-10,
     -20,-10,-10, -5, -5,-10,-10,-20],
    // king, middlegame
    [-30,-40,-40,-50,-50,-40,-40,-30,
     -30,-40,-40,-50,-50,-40,-40,-30,
     -30,-40,-40,-50,-50,-40,-40,-30,
     -30,-40,-40,-50,-50,-40,-40,-30,
     -20,-30,-30,-40,-40,-30,-30,-20,
     -10,-20,-20,-20,-20,-20,-20,-10,
      20, 20,  0,  0,  0,  0, 20, 20,
      20, 30, 10,  0,  0, 10, 30, 20],
];

#[rustfmt::skip]
const KING_END: [i8; 64] = [
    -50,-40,-30,-20,-20,-30,-40,-50,
    -30,-20,-10,  0,  0,-10,-20,-30,
    -30,-10, 20, 30, 30, 20,-10,-30,
    -30,-10, 30, 40, 40, 30,-10,-30,
    -30,-10, 30, 40, 40, 30,-10,-30,
    -30,-10, 20, 30, 30, 20,-10,-30,
    -30,-30,  0,  0,  0,  0,-30,-30,
    -50,-30,-30,-30,-30,-30,-30,-50,
];

const PHASE: [i32; 7] = [0, 0, 1, 1, 2, 4, 0];

/// Index into a table printed from White's side, for a piece of `side` on 0x88 square `sq`.
#[inline]
fn tindex(sq: usize, side: i8) -> usize {
    let (r, f) = (sq >> 4, sq & 7);
    if side == WHITE { (7 - r) * 8 + f } else { r * 8 + f }
}

/// Evaluation from the side to move's point of view.
pub fn evaluate(pos: &Position) -> i32 {
    let mut score = 0i32; // white minus black
    let mut king_mg = 0i32;
    let mut king_eg = 0i32;
    let mut phase = 0i32;
    let mut bishops = [0u8; 2];
    for sq in 0..128usize {
        if sq & 0x88 != 0 {
            continue;
        }
        let p = pos.b[sq];
        if p == 0 {
            continue;
        }
        let kind = p.abs() as usize;
        let side = if p > 0 { WHITE } else { BLACK };
        let sign = side as i32;
        let idx = tindex(sq, side);
        phase += PHASE[kind];
        if kind == K as usize {
            king_mg += sign * PST[5][idx] as i32;
            king_eg += sign * KING_END[idx] as i32;
        } else {
            score += sign * (VALUE[kind] + PST[kind - 1][idx] as i32);
            if kind == B as usize {
                bishops[(side == BLACK) as usize] += 1;
            }
        }
    }
    if bishops[0] >= 2 {
        score += 30;
    }
    if bishops[1] >= 2 {
        score -= 30;
    }
    let phase = phase.min(24);
    score += (king_mg * phase + king_eg * (24 - phase)) / 24;
    let s = if pos.side == WHITE { score } else { -score };
    s + 10
}

/// True if `side` has anything besides pawns and the king (null-move guard).
pub fn has_pieces(pos: &Position, side: i8) -> bool {
    for sq in 0..128usize {
        if sq & 0x88 != 0 {
            continue;
        }
        let p = pos.b[sq];
        if p != 0 && (p > 0) == (side > 0) && !matches!(p.abs(), P | K) {
            return true;
        }
    }
    false
}
