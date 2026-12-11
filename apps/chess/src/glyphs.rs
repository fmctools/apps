//! Piece pictures: 36x36 (board) and 24x24 (captured rows) pixel maps made by `tools/make_glyphs.py`.
//! Each byte is a palette index: '0' clear, '1' outline, '2' body, '3' shade, '4' light, '5' detail.

use crate::glyph_data as d;
use crate::rgb;

pub const BIG: usize = 36;
pub const MED: usize = 24;

pub type Palette = [u16; 6];

pub const WHITE_PAL: Palette = [0, rgb(25, 25, 25), rgb(246, 246, 241), rgb(196, 196, 190), rgb(255, 255, 255), rgb(30, 30, 30)];
pub const BLACK_PAL: Palette = [0, rgb(0, 0, 0), rgb(72, 72, 78), rgb(42, 42, 46), rgb(118, 118, 126), rgb(205, 205, 205)];

pub fn palette(white: bool) -> &'static Palette {
    if white { &WHITE_PAL } else { &BLACK_PAL }
}

/// Picture of piece type 1..=6 (P N B R Q K) at 36x36.
pub fn big(kind: i8) -> &'static [u8; BIG * BIG] {
    match kind {
        1 => &d::BIG_PAWN,
        2 => &d::BIG_KNIGHT,
        3 => &d::BIG_BISHOP,
        4 => &d::BIG_ROOK,
        5 => &d::BIG_QUEEN,
        _ => &d::BIG_KING,
    }
}

/// Picture of piece type 1..=6 at 24x24.
pub fn med(kind: i8) -> &'static [u8; MED * MED] {
    match kind {
        1 => &d::MED_PAWN,
        2 => &d::MED_KNIGHT,
        3 => &d::MED_BISHOP,
        4 => &d::MED_ROOK,
        5 => &d::MED_QUEEN,
        _ => &d::MED_KING,
    }
}

/// Copies the opaque pixels of an `n` x `n` picture into `cell` (row length `stride`) at (ox, oy).
pub fn blit(cell: &mut [u16], stride: usize, data: &[u8], n: usize, ox: usize, oy: usize, pal: &Palette) {
    for r in 0..n {
        for c in 0..n {
            let v = data[r * n + c].wrapping_sub(b'0') as usize;
            if v != 0 && v < 6 {
                cell[(oy + r) * stride + ox + c] = pal[v];
            }
        }
    }
}
