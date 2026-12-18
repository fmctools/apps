//! Code 128 (ISO/IEC 15417): printable ASCII in code set B, runs of digits packed two to a symbol in code set C.

use crate::code128_table::CODE128;
use crate::symbol::{Kind, Symbol};

const START_B: u8 = 104;
const START_C: u8 = 105;
const TO_B: u8 = 100;
const TO_C: u8 = 99;
const STOP: u32 = 0b1_1000_1110_1011;

/// Longest text taken: more would not fit the screen anyway.
pub const MAX: usize = 80;

fn digits(s: &[u8]) -> usize {
    s.iter().take_while(|c| c.is_ascii_digit()).count()
}

/// The symbol values, start and check included, stop not; `None` for text outside printable ASCII.
pub fn values(text: &[u8], out: &mut [u8; 2 * MAX]) -> Option<usize> {
    if text.is_empty() || text.len() > MAX || text.iter().any(|c| !(32..=126).contains(c)) {
        return None;
    }
    let mut n = 0;
    let push = |v: u8, n: &mut usize, out: &mut [u8; 2 * MAX]| {
        out[*n] = v;
        *n += 1;
    };
    let mut i = 0;
    // code set C pays off for 4 digits at either end, 6 in the middle
    let run = digits(text);
    // an odd run goes one digit in B first, then C
    let mut in_c = run >= 4 && run.is_multiple_of(2);
    push(if in_c { START_C } else { START_B }, &mut n, out);
    while i < text.len() {
        let run = digits(&text[i..]);
        if in_c {
            if run >= 2 {
                push((text[i] - b'0') * 10 + (text[i + 1] - b'0'), &mut n, out);
                i += 2;
                continue;
            }
            push(TO_B, &mut n, out);
            in_c = false;
        }
        let worth = if i + run == text.len() { 4 } else { 6 };
        if run >= worth {
            if run % 2 == 1 {
                push(text[i] - 32, &mut n, out);
                i += 1;
            }
            push(TO_C, &mut n, out);
            in_c = true;
            continue;
        }
        push(text[i] - 32, &mut n, out);
        i += 1;
    }
    let sum = out[..n].iter().enumerate().fold(u32::from(out[0]), |s, (k, &v)| s + k as u32 * u32::from(v));
    push((sum % 103) as u8, &mut n, out);
    Some(n)
}

/// One row of modules: bars dark.
pub fn encode(text: &[u8], out: &mut Symbol) -> bool {
    let mut v = [0u8; 2 * MAX];
    let Some(n) = values(text, &mut v) else { return false };
    if !out.reset(Kind::Code128, 11 * n + 13, 1) {
        return false;
    }
    let mut x = 0;
    for &value in &v[..n] {
        x = out.put(x, 0, u32::from(CODE128[usize::from(value)]), 11);
    }
    out.put(x, 0, STOP, 13);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vals(s: &str) -> Vec<u8> {
        let mut v = [0; 2 * MAX];
        let n = values(s.as_bytes(), &mut v).unwrap();
        v[..n].to_vec()
    }

    #[test]
    fn letters_in_b() {
        // start B, "A" = 33, check (104 + 33) % 103 = 34
        assert_eq!(vals("A"), [104, 33, 34]);
    }

    #[test]
    fn digits_in_c() {
        // start C, 12 34, check (105 + 12 + 2 * 34) % 103 = 82
        assert_eq!(vals("1234"), [105, 12, 34, 82]);
        assert_eq!(vals("12345")[..2], [104, 17]);
        assert_eq!(vals("12345")[2], TO_C);
    }

    #[test]
    fn digits_in_the_middle_switch_back() {
        let v = vals("AB123456CD");
        assert_eq!(&v[..4], &[104, 33, 34, TO_C]);
        assert_eq!(&v[4..8], &[12, 34, 56, TO_B]);
    }

    #[test]
    fn refuses_what_it_cannot_draw() {
        let mut v = [0; 2 * MAX];
        assert!(values(b"", &mut v).is_none());
        assert!(values("caf\u{e9}".as_bytes(), &mut v).is_none());
        assert!(values(&[b'1'; MAX + 1], &mut v).is_none());
    }

    #[test]
    fn width_is_11_per_symbol_and_13_for_stop() {
        let mut s = Symbol::new();
        assert!(encode(b"1234", &mut s));
        assert_eq!(s.w, 4 * 11 + 13);
        assert!(s.get(0, 0) && s.get(s.w - 2, 0) && s.get(s.w - 1, 0));
    }
}
