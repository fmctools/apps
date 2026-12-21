//! Text built into a small buffer, without a heap.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Line<N> {
    pub fn new() -> Self {
        Line { buf: [0; N], len: 0 }
    }

    pub fn push(&mut self, s: &str) -> &mut Self {
        for &b in s.as_bytes() {
            if self.len < N {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        self
    }

    pub fn num(&mut self, n: u32) -> &mut Self {
        let mut digits = [0u8; 10];
        let (mut n, mut i) = (n, 0);
        loop {
            digits[i] = b'0' + (n % 10) as u8;
            i += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        while i > 0 {
            i -= 1;
            if self.len < N {
                self.buf[self.len] = digits[i];
                self.len += 1;
            }
        }
        self
    }

    /// `n` with at least two digits: "05".
    pub fn two(&mut self, n: u32) -> &mut Self {
        if n < 10 {
            self.push("0");
        }
        self.num(n)
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_text() {
        let mut l = Line::<16>::new();
        l.push("Set ").num(0).push(":").two(7).push(" ").num(4096);
        assert_eq!(l.as_str(), "Set 0:07 4096");
        let mut short = Line::<3>::new();
        short.push("abcdef");
        assert_eq!(short.as_str(), "abc");
    }
}
