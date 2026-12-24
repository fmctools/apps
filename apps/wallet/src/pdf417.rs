//! PDF417 (ISO/IEC 15438): byte compaction, error correction by the standard's recommended level, columns chosen by
//! the caller so the symbol fits the round screen.

use crate::pdf417_table::PDF417;
use crate::symbol::{Kind, Symbol};

const START: u32 = 0b1_1111_1110_1010_1000;
const STOP: u32 = 0b11_1111_1010_0010_1001;
const BYTES: u16 = 901;
const BYTES_6: u16 = 924;
const PAD: u16 = 900;
/// Codewords a symbol can hold: 90 rows, 30 columns, at most 928.
const MAX_CODEWORDS: usize = 928;
/// Longest data taken.
pub const MAX: usize = 400;

/// Recommended error correction level for `n` data codewords (the standard's annex E): 2 up to 40, 3 up to 160, 4
/// up to 320, else 5.
pub fn level(n: usize) -> u32 {
    match n {
        0..=40 => 2,
        41..=160 => 3,
        161..=320 => 4,
        _ => 5,
    }
}

/// Data codewords for `data` in byte compaction, the mode latch first.
fn compact(data: &[u8], out: &mut [u16]) -> usize {
    let mut n = 0;
    out[n] = if data.len().is_multiple_of(6) { BYTES_6 } else { BYTES };
    n += 1;
    let mut chunks = data.chunks_exact(6);
    for six in &mut chunks {
        let mut v = six.iter().fold(0u64, |v, &b| v << 8 | u64::from(b));
        let mut five = [0u16; 5];
        for w in five.iter_mut().rev() {
            *w = (v % 900) as u16;
            v /= 900;
        }
        out[n..n + 5].copy_from_slice(&five);
        n += 5;
    }
    for &b in chunks.remainder() {
        out[n] = u16::from(b);
        n += 1;
    }
    n
}

/// The data codewords with the length descriptor, before padding: what [`shape`] lays out.
pub fn data_len(len: usize) -> usize {
    1 + 1 + len / 6 * 5 + len % 6
}

/// Rows for `cols` columns, or `None` when the symbol can't be that shape.
pub fn rows(len: usize, cols: usize) -> Option<usize> {
    let n = data_len(len);
    let all = n + (2 << level(n));
    let rows = all.div_ceil(cols).max(3);
    ((1..=30).contains(&cols) && rows <= 90 && rows * cols <= MAX_CODEWORDS).then_some(rows)
}

/// Grid width in modules for `cols` columns: start, left indicator, the data, right indicator, stop.
pub fn width(cols: usize) -> usize {
    17 * cols + 69
}

fn ec(data: &[u16], k: usize, out: &mut [u16]) {
    // generator: (x - 3)(x - 3^2)...(x - 3^k) over GF(929), coefficients low to high
    let mut g = [0u32; 65];
    g[0] = 1;
    let mut root = 1u32;
    for i in 0..k {
        root = root * 3 % 929;
        for j in (0..=i + 1).rev() {
            let lower = if j > 0 { g[j - 1] } else { 0 };
            g[j] = (lower + 929 - g[j] * root % 929) % 929;
        }
    }
    let e = &mut out[..k];
    e.fill(0);
    for &d in data {
        let t = (u32::from(d) + u32::from(e[k - 1])) % 929;
        for j in (1..k).rev() {
            e[j] = ((u32::from(e[j - 1]) + 929 - t * g[j] % 929) % 929) as u16;
        }
        e[0] = ((929 - t * g[0] % 929) % 929) as u16;
    }
    for v in e.iter_mut() {
        if *v != 0 {
            *v = 929 - *v;
        }
    }
    e.reverse();
}

/// Writes `data` as a symbol of `cols` columns into `out`; `false` if it can't be that shape or is too long.
pub fn encode(data: &[u8], cols: usize, out: &mut Symbol) -> bool {
    if data.is_empty() || data.len() > MAX {
        return false;
    }
    let Some(rows) = rows(data.len(), cols) else { return false };
    let mut words = [0u16; MAX_CODEWORDS];
    let n = 1 + compact(data, &mut words[1..]);
    let lvl = level(n);
    let k = 2 << lvl;
    let filled = rows * cols - k;
    for w in &mut words[n..filled] {
        *w = PAD;
    }
    words[0] = filled as u16;
    let (body, check) = words.split_at_mut(filled);
    ec(body, k, &mut check[..k]);
    if !out.reset(Kind::Pdf417, width(cols), rows) {
        return false;
    }
    for r in 0..rows {
        let cluster = r % 3;
        let base = (30 * (r / 3)) as u16;
        let (a, b, c) = (((rows - 1) / 3) as u16, (lvl * 3) as u16 + ((rows - 1) % 3) as u16, (cols - 1) as u16);
        let (left, right) = match cluster {
            0 => (base + a, base + c),
            1 => (base + b, base + a),
            _ => (base + c, base + b),
        };
        let pattern = |w: u16| 1 << 16 | u32::from(PDF417[cluster][usize::from(w)]) << 1;
        let mut x = out.put(0, r, START, 17);
        x = out.put(x, r, pattern(left), 17);
        for col in 0..cols {
            x = out.put(x, r, pattern(words[r * cols + col]), 17);
        }
        x = out.put(x, r, pattern(right), 17);
        out.put(x, r, STOP, 18);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_bytes_to_five_codewords() {
        // the standard's annex example: "alcool" -> 924 163 238 432 766 244
        let mut w = [0; MAX_CODEWORDS];
        assert_eq!(compact(b"alcool", &mut w), 6);
        assert_eq!(&w[..6], &[924, 163, 238, 432, 766, 244]);
    }

    #[test]
    fn leftover_bytes_one_codeword_each() {
        let mut w = [0; MAX_CODEWORDS];
        assert_eq!(compact(b"alcoolAB", &mut w), 8);
        assert_eq!(&w[..8], &[901, 163, 238, 432, 766, 244, 65, 66]);
    }

    #[test]
    fn error_correction_of_the_standard_example() {
        // ISO/IEC 15438 annex: data 5 453 178 121 239 at level 1 gives 452 327 657 619
        let mut e = [0u16; 4];
        ec(&[5, 453, 178, 121, 239], 4, &mut e);
        assert_eq!(e, [452, 327, 657, 619]);
    }

    #[test]
    fn shapes() {
        assert_eq!(width(1), 86);
        assert_eq!(rows(1, 1), Some(11)); // 3 data + 8 check codewords
        assert_eq!(rows(MAX, 30), Some(14)); // 336 data + 64 check codewords
        assert_eq!(rows(10, 31), None);
    }
}
