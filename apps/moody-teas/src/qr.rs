//! A version 1 QR code (21 x 21, error correction M) of up to 20 letters and digits.

pub const SIDE: usize = 21;
const DATA: usize = 16;
const CHECK: usize = 10;
/// Error correction M with mask 0, already masked (ISO/IEC 18004, table C.1).
const FORMAT: u32 = 0b101_0100_0001_0010;

/// One number a row, bit `x` set for a dark module.
pub type Grid = [u32; SIDE];

fn value(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'A'..=b'Z' => Some(u32::from(b - b'A') + 10),
        _ => None,
    }
}

pub fn encode(text: &[u8]) -> Option<Grid> {
    if text.len() > 20 {
        return None;
    }
    let mut bits = Bits { bytes: [0; DATA + CHECK], len: 0 };
    bits.push(0b0010, 4);
    bits.push(text.len() as u32, 9);
    for pair in text.chunks(2) {
        match *pair {
            [a, b] => bits.push(value(a)? * 45 + value(b)?, 11),
            [a] => bits.push(value(a)?, 6),
            _ => {}
        }
    }
    let used = (bits.len + 4).min(DATA * 8).div_ceil(8);
    for (i, b) in bits.bytes[used..DATA].iter_mut().enumerate() {
        *b = if i % 2 == 0 { 0xEC } else { 0x11 };
    }
    let (data, check) = bits.bytes.split_at_mut(DATA);
    remainder(data, check);
    Some(place(&bits.bytes))
}

struct Bits {
    bytes: [u8; DATA + CHECK],
    len: usize,
}

impl Bits {
    fn push(&mut self, v: u32, n: usize) {
        for i in (0..n).rev() {
            self.bytes[self.len / 8] |= ((v >> i & 1) as u8) << (7 - self.len % 8);
            self.len += 1;
        }
    }
}

fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 != 0 {
            out ^= a;
        }
        a = a << 1 ^ if a & 0x80 != 0 { 0x1D } else { 0 };
        b >>= 1;
    }
    out
}

// Reed-Solomon: the rest of data / (x - 1)(x - 2)(x - 4)...
fn remainder(data: &[u8], out: &mut [u8]) {
    let mut poly = [0u8; CHECK];
    poly[CHECK - 1] = 1;
    let mut root = 1;
    for _ in 0..CHECK {
        for i in 0..CHECK {
            poly[i] = mul(poly[i], root) ^ poly.get(i + 1).copied().unwrap_or(0);
        }
        root = mul(root, 2);
    }
    out.fill(0);
    for &b in data {
        let factor = b ^ out[0];
        out.rotate_left(1);
        out[CHECK - 1] = 0;
        for (o, p) in out.iter_mut().zip(poly) {
            *o ^= mul(p, factor);
        }
    }
}

// finder patterns with their format bits, and the timing lines
fn reserved(x: usize, y: usize) -> bool {
    (x < 9 && y < 9) || (x >= SIDE - 8 && y < 9) || (x < 9 && y >= SIDE - 8) || x == 6 || y == 6
}

fn place(bytes: &[u8]) -> Grid {
    let mut grid = [0u32; SIDE];
    for (cx, cy) in [(3, 3), (SIDE - 4, 3), (3, SIDE - 4)] {
        for y in cy - 3..=cy + 3 {
            for x in cx - 3..=cx + 3 {
                let ring = x.abs_diff(cx).max(y.abs_diff(cy));
                grid[y] |= u32::from(ring != 2) << x;
            }
        }
    }
    for i in (8..SIDE - 8).step_by(2) {
        grid[6] |= 1 << i;
        grid[i] |= 1 << 6;
    }
    for i in 0..15 {
        let bit = FORMAT >> i & 1;
        let (x, y) = match i {
            0..=5 => (8, i),
            6 => (8, 7),
            7 => (8, 8),
            8 => (7, 8),
            _ => (14 - i, 8),
        };
        grid[y] |= bit << x;
        let (x, y) = if i < 8 { (SIDE - 1 - i, 8) } else { (8, SIDE - 15 + i) };
        grid[y] |= bit << x;
    }
    grid[SIDE - 8] |= 1 << 8;
    let mut at = 0;
    for pair in 0..10 {
        let right = SIDE - 1 - 2 * pair - usize::from(pair >= 7);
        for step in 0..SIDE {
            let y = if pair % 2 == 0 { SIDE - 1 - step } else { step };
            for x in [right, right - 1] {
                if !reserved(x, y) {
                    let bit = bytes[at / 8] >> (7 - at % 8) & 1;
                    grid[y] |= u32::from(bit ^ u8::from((x + y) % 2 == 0)) << x;
                    at += 1;
                }
            }
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    // `remainder` of the worked example in ISO/IEC 18004, annex I: "01234567" in version 1-M
    #[test]
    fn check_bytes() {
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        let mut out = [0; CHECK];
        remainder(&data, &mut out);
        assert_eq!(out, [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
    }

    #[test]
    fn letters_and_digits_only() {
        assert!(encode(b"042ABCDEFGHJKMN").is_some());
        assert!(encode(b"042abc").is_none());
        assert!(encode(&[b'A'; 21]).is_none());
    }
}
