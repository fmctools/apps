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

    /// Appends `s`; what does not fit is dropped at a char boundary.
    pub fn push(&mut self, s: &str) -> &mut Self {
        for ch in s.chars() {
            let mut b = [0u8; 4];
            let e = ch.encode_utf8(&mut b);
            if self.len + e.len() > N {
                break;
            }
            self.buf[self.len..self.len + e.len()].copy_from_slice(e.as_bytes());
            self.len += e.len();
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

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_stops_at_the_end() {
        let mut l = Line::<16>::new();
        l.num(3).push(" of ").num(10);
        assert_eq!(l.as_str(), "3 of 10");
        let mut l = Line::<4>::new();
        l.push("74").push("\u{b0}C");
        assert_eq!(l.as_str(), "74\u{b0}");
        let mut l = Line::<8>::new();
        l.num(0).push(":").num(4_000_000);
        assert_eq!(l.as_str(), "0:400000");
    }
}
