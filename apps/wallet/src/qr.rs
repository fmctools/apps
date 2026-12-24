//! QR code, byte mode, versions 1-13 (21 to 69 modules), error correction M where it fits, else L (ISO/IEC 18004).
//! Up to 425 bytes. The steps follow the standard in the order of Project Nayuki's "QR Code generator" write-up.

use crate::symbol::{Kind, Symbol};

pub const MAX_VERSION: usize = 13;

/// Per version: error correction codewords per block, blocks of the first group and their data codewords, blocks of
/// the second group (one data codeword more each). ISO/IEC 18004, table 9.
const M: [(u8, u8, u8, u8); MAX_VERSION] = [
    (10, 1, 16, 0),
    (16, 1, 28, 0),
    (26, 1, 44, 0),
    (18, 2, 32, 0),
    (24, 2, 43, 0),
    (16, 4, 27, 0),
    (18, 4, 31, 0),
    (22, 2, 38, 2),
    (22, 3, 36, 2),
    (26, 4, 43, 1),
    (30, 1, 50, 4),
    (22, 6, 36, 2),
    (22, 8, 37, 1),
];
const L: [(u8, u8, u8, u8); MAX_VERSION] = [
    (7, 1, 19, 0),
    (10, 1, 34, 0),
    (15, 1, 55, 0),
    (20, 1, 80, 0),
    (26, 1, 108, 0),
    (18, 2, 68, 0),
    (20, 2, 78, 0),
    (24, 2, 97, 0),
    (30, 2, 116, 0),
    (18, 2, 68, 2),
    (20, 4, 81, 0),
    (24, 2, 92, 2),
    (26, 4, 107, 0),
];

/// Data codewords of every version and level fit this; the whole code (data and error correction) too.
const MAX_CODEWORDS: usize = 532;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    L,
    M,
}

fn blocks(version: usize, level: Level) -> (usize, usize, usize, usize) {
    let (ec, b1, d1, b2) = match level {
        Level::M => M[version - 1],
        Level::L => L[version - 1],
    };
    (ec as usize, b1 as usize, d1 as usize, b2 as usize)
}

fn data_codewords(version: usize, level: Level) -> usize {
    let (_, b1, d1, b2) = blocks(version, level);
    b1 * d1 + b2 * (d1 + 1)
}

fn count_bits(version: usize) -> usize {
    if version < 10 { 8 } else { 16 }
}

/// The smallest version that holds `len` bytes, with M if it fits there, else L.
pub fn pick(len: usize) -> Option<(usize, Level)> {
    (1..=MAX_VERSION).find_map(|v| {
        [Level::M, Level::L]
            .into_iter()
            .find(|&l| 4 + count_bits(v) + 8 * len <= 8 * data_codewords(v, l))
            .map(|l| (v, l))
    })
}

pub fn side(version: usize) -> usize {
    17 + 4 * version
}

/// Writes the code for `data` into `out`; `false` for more than 425 bytes. `function` is scratch: which modules are
/// patterns rather than data.
pub fn encode(data: &[u8], out: &mut Symbol, function: &mut Symbol) -> bool {
    let Some((version, level)) = pick(data.len()) else { return false };
    let mut words = [0u8; MAX_CODEWORDS];
    let n = data_codewords(version, level);
    let mut bits = Bits { buf: &mut words[..n], len: 0 };
    bits.push(0b0100, 4);
    bits.push(data.len() as u32, count_bits(version));
    for &b in data {
        bits.push(u32::from(b), 8);
    }
    let room = n * 8 - bits.len;
    bits.push(0, room.min(4));
    let used = bits.len.div_ceil(8);
    for (i, w) in words[used..n].iter_mut().enumerate() {
        *w = if i % 2 == 0 { 0xEC } else { 0x11 };
    }
    let mut all = [0u8; MAX_CODEWORDS];
    let total = interleave(&words[..n], version, level, &mut all);
    let size = side(version);
    out.reset(Kind::Qr, size, size);
    function.reset(Kind::Qr, size, size);
    patterns(out, function, version);
    place(out, function, &all[..total]);
    let mut best = (u32::MAX, 0);
    for mask in 0..8 {
        apply(out, function, mask);
        format(out, function, level, mask);
        let p = penalty(out);
        if p < best.0 {
            best = (p, mask);
        }
        apply(out, function, mask);
    }
    apply(out, function, best.1);
    format(out, function, level, best.1);
    true
}

struct Bits<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl Bits<'_> {
    fn push(&mut self, v: u32, n: usize) {
        for i in (0..n).rev() {
            if v >> i & 1 == 1 {
                self.buf[self.len / 8] |= 1 << (7 - self.len % 8);
            }
            self.len += 1;
        }
    }
}

fn mul(a: u8, b: u8) -> u8 {
    let mut r: u16 = 0;
    for i in (0..8).rev() {
        r = (r << 1) ^ ((r >> 7) * 0x11D);
        r ^= u16::from(b >> i & 1) * u16::from(a);
    }
    r as u8
}

/// The Reed-Solomon generator of `degree`, without its leading 1.
fn divisor(degree: usize, out: &mut [u8; 32]) {
    out.fill(0);
    out[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            out[j] = mul(out[j], root);
            if j + 1 < degree {
                out[j] ^= out[j + 1];
            }
        }
        root = mul(root, 2);
    }
}

fn remainder(data: &[u8], div: &[u8], out: &mut [u8]) {
    out.fill(0);
    let n = out.len();
    for &b in data {
        let factor = b ^ out[0];
        out.copy_within(1.., 0);
        out[n - 1] = 0;
        for i in 0..n {
            out[i] ^= mul(div[i], factor);
        }
    }
}

/// Splits the data into blocks, adds each block's error correction and interleaves them; the length.
fn interleave(data: &[u8], version: usize, level: Level, out: &mut [u8; MAX_CODEWORDS]) -> usize {
    let (ec, b1, d1, b2) = blocks(version, level);
    let count = b1 + b2;
    let mut div = [0u8; 32];
    divisor(ec, &mut div);
    let start = |b: usize| b * d1 + b.saturating_sub(b1);
    let len = |b: usize| d1 + usize::from(b >= b1);
    let mut at = 0;
    for i in 0..=d1 {
        for b in 0..count {
            if i < len(b) {
                out[at] = data[start(b) + i];
                at += 1;
            }
        }
    }
    let mut check = [0u8; 32];
    for b in 0..count {
        remainder(&data[start(b)..start(b) + len(b)], &div[..ec], &mut check[..ec]);
        for (i, &c) in check[..ec].iter().enumerate() {
            out[at + i * count + b] = c;
        }
    }
    at + ec * count
}

fn mark(out: &mut Symbol, function: &mut Symbol, x: usize, y: usize, dark: bool) {
    out.set(x, y, dark);
    function.set(x, y, true);
}

fn alignment_positions(version: usize, out: &mut [usize; 7]) -> usize {
    if version == 1 {
        return 0;
    }
    let n = version / 7 + 2;
    let step = (version * 8 + n * 3 + 5) / (n * 4 - 4) * 2;
    let last = side(version) - 7;
    for (i, p) in out[..n].iter_mut().enumerate() {
        *p = if i == 0 { 6 } else { last - (n - 1 - i) * step };
    }
    n
}

fn patterns(out: &mut Symbol, function: &mut Symbol, version: usize) {
    let size = side(version);
    for i in 0..size {
        mark(out, function, 6, i, i % 2 == 0);
        mark(out, function, i, 6, i % 2 == 0);
    }
    for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                    let d = dx.abs().max(dy.abs());
                    mark(out, function, x as usize, y as usize, d != 2 && d != 4);
                }
            }
        }
    }
    let mut pos = [0; 7];
    let n = alignment_positions(version, &mut pos);
    for i in 0..n {
        for j in 0..n {
            if (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0) {
                continue;
            }
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let d = dx.abs().max(dy.abs());
                    mark(out, function, (pos[i] as i32 + dx) as usize, (pos[j] as i32 + dy) as usize, d != 1);
                }
            }
        }
    }
    format(out, function, Level::M, 0);
    if version >= 7 {
        let mut rem = version as u32;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
        }
        let bits = (version as u32) << 12 | rem;
        for i in 0..18 {
            let dark = bits >> i & 1 == 1;
            let (a, b) = (size - 11 + i % 3, i / 3);
            mark(out, function, a, b, dark);
            mark(out, function, b, a, dark);
        }
    }
}

/// The 15 format bits; their modules count as function modules.
fn format(out: &mut Symbol, function: &mut Symbol, level: Level, mask: u32) {
    let data = (match level {
        Level::L => 1,
        Level::M => 0,
    }) << 3
        | mask;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = (data << 10 | rem) ^ 0x5412;
    let bit = |i: usize| bits >> i & 1 == 1;
    let size = out.w;
    for i in 0..6 {
        mark(out, function, 8, i, bit(i));
    }
    mark(out, function, 8, 7, bit(6));
    mark(out, function, 8, 8, bit(7));
    mark(out, function, 7, 8, bit(8));
    for i in 9..15 {
        mark(out, function, 14 - i, 8, bit(i));
    }
    for i in 0..8 {
        mark(out, function, size - 1 - i, 8, bit(i));
    }
    for i in 8..15 {
        mark(out, function, 8, size - 15 + i, bit(i));
    }
    mark(out, function, 8, size - 8, true);
}

fn place(out: &mut Symbol, function: &Symbol, words: &[u8]) {
    let size = out.w;
    let mut i = 0;
    let mut right = size - 1;
    loop {
        if right == 6 {
            right = 5;
        }
        for vert in 0..size {
            for j in 0..2 {
                let x = right - j;
                let up = (right + 1) & 2 == 0;
                let y = if up { size - 1 - vert } else { vert };
                if !function.get(x, y) && i < words.len() * 8 {
                    out.set(x, y, words[i / 8] >> (7 - i % 8) & 1 == 1);
                    i += 1;
                }
            }
        }
        if right < 2 {
            break;
        }
        right -= 2;
    }
}

fn apply(out: &mut Symbol, function: &Symbol, mask: u32) {
    for y in 0..out.h {
        for x in 0..out.w {
            let flip = match mask {
                0 => (x + y) % 2 == 0,
                1 => y % 2 == 0,
                2 => x % 3 == 0,
                3 => (x + y) % 3 == 0,
                4 => (x / 3 + y / 2) % 2 == 0,
                5 => x * y % 2 + x * y % 3 == 0,
                6 => (x * y % 2 + x * y % 3) % 2 == 0,
                _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
            };
            if flip && !function.get(x, y) {
                out.flip(x, y);
            }
        }
    }
}

/// The standard's four penalty rules; the mask with the lowest wins.
fn penalty(s: &Symbol) -> u32 {
    let size = s.w;
    let mut p = 0u32;
    for horizontal in [true, false] {
        for a in 0..size {
            let at = |b: usize| if horizontal { s.get(b, a) } else { s.get(a, b) };
            let mut run = 0;
            let mut last = false;
            let mut window = 0u32;
            for b in 0..size {
                let d = at(b);
                if b > 0 && d == last {
                    run += 1;
                } else {
                    if run >= 5 {
                        p += 3 + (run - 5);
                    }
                    run = 1;
                    last = d;
                }
                window = (window << 1 | u32::from(d)) & 0x7FF;
                if b >= 10 && (window == 0b101_1101_0000 || window == 0b000_0101_1101) {
                    p += 40;
                }
            }
            if run >= 5 {
                p += 3 + (run - 5);
            }
        }
    }
    let mut dark = 0;
    for y in 0..size {
        for x in 0..size {
            dark += u32::from(s.get(x, y));
            if x + 1 < size && y + 1 < size {
                let c = s.get(x, y);
                if c == s.get(x + 1, y) && c == s.get(x, y + 1) && c == s.get(x + 1, y + 1) {
                    p += 3;
                }
            }
        }
    }
    let total = (size * size) as u32;
    let k = (dark * 20).abs_diff(total * 10).div_ceil(total).saturating_sub(1);
    p + k * 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacities_match_the_standard() {
        // byte mode capacity per version, L and M (ISO/IEC 18004, table 7)
        let l = [17, 32, 53, 78, 106, 134, 154, 192, 230, 271, 321, 367, 425];
        let m = [14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331];
        for v in 1..=MAX_VERSION {
            let cap = |lv| (8 * data_codewords(v, lv) - 4 - count_bits(v)) / 8;
            assert_eq!(cap(Level::L), l[v - 1], "L v{v}");
            assert_eq!(cap(Level::M), m[v - 1], "M v{v}");
        }
    }

    #[test]
    fn totals_match_the_standard() {
        let total = [26, 44, 70, 100, 134, 172, 196, 242, 292, 346, 404, 466, 532];
        for v in 1..=MAX_VERSION {
            for lv in [Level::L, Level::M] {
                let (ec, b1, _, b2) = blocks(v, lv);
                assert_eq!(data_codewords(v, lv) + ec * (b1 + b2), total[v - 1], "v{v} {lv:?}");
            }
        }
    }

    #[test]
    fn alignment_patterns_where_the_standard_puts_them() {
        let mut p = [0; 7];
        assert_eq!(alignment_positions(1, &mut p), 0);
        for (v, want) in [(2, &[6, 18][..]), (7, &[6, 22, 38]), (10, &[6, 28, 50]), (13, &[6, 34, 62])] {
            let n = alignment_positions(v, &mut p);
            assert_eq!(&p[..n], want, "v{v}");
        }
    }

    #[test]
    fn picks_the_smallest_version() {
        assert_eq!(pick(14), Some((1, Level::M)));
        assert_eq!(pick(15), Some((1, Level::L)));
        assert_eq!(pick(425), Some((13, Level::L)));
        assert_eq!(pick(426), None);
    }

    #[test]
    fn known_reed_solomon_remainder() {
        // "HELLO WORLD" version 1-M, from the Thonky tutorial's worked example
        let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        let mut div = [0u8; 32];
        divisor(10, &mut div);
        let mut out = [0u8; 10];
        remainder(&data, &div[..10], &mut out);
        assert_eq!(out, [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }
}
