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

    /// A number given in hundredths, as a script prints it: "10.25", "10.5", "10", "-0.25".
    pub fn hundredths(&mut self, h: i32) -> &mut Self {
        if h < 0 {
            self.push("-");
        }
        let h = h.unsigned_abs();
        self.num(h / 100);
        let rest = h % 100;
        if rest != 0 {
            self.push(".").num(rest / 10);
            if rest % 10 != 0 {
                self.num(rest % 10);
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
    fn hundredths() {
        let h = |n| Line::<16>::new().hundredths(n).as_str().to_string();
        assert_eq!(h(1025), "10.25");
        assert_eq!(h(1050), "10.5");
        assert_eq!(h(1000), "10");
        assert_eq!(h(5), "0.05");
        assert_eq!(h(0), "0");
        assert_eq!(h(-1800), "-18");
        assert_eq!(h(-25), "-0.25");
    }
}
