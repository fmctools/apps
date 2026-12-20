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

    /// "$12.05" for 1205 cents.
    pub fn money(&mut self, cents: u32) -> &mut Self {
        self.push("$").num(cents / 100).push(".");
        if cents % 100 < 10 {
            self.push("0");
        }
        self.num(cents % 100)
    }

    /// A number given in thousandths, with no trailing zeros: "8.875", "10.25", "10.5", "10", "0.125".
    pub fn thousandths(&mut self, t: u32) -> &mut Self {
        self.num(t / 1000);
        let mut rest = t % 1000;
        if rest != 0 {
            self.push(".");
            let mut place = 100;
            while rest != 0 {
                self.num(rest / place);
                rest %= place;
                place /= 10;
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
    fn money() {
        let m = |c| Line::<16>::new().money(c).as_str().to_string();
        assert_eq!(m(0), "$0.00");
        assert_eq!(m(5), "$0.05");
        assert_eq!(m(1205), "$12.05");
        assert_eq!(m(149_999), "$1499.99");
    }

    #[test]
    fn thousandths() {
        let t = |n| Line::<16>::new().thousandths(n).as_str().to_string();
        assert_eq!(t(8875), "8.875");
        assert_eq!(t(10250), "10.25");
        assert_eq!(t(10500), "10.5");
        assert_eq!(t(10000), "10");
        assert_eq!(t(125), "0.125");
        assert_eq!(t(5), "0.005");
        assert_eq!(t(50), "0.05");
        assert_eq!(t(0), "0");
        assert_eq!(t(19875), "19.875");
    }
}
