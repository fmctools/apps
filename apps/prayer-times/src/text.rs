//! A short string in a fixed buffer (no heap on the watch), and the few formats the app needs.

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text<const N: usize> {
    buf: [u8; N],
    len: u8,
}

impl<const N: usize> core::fmt::Debug for Text<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Text<N> {
    pub const fn new() -> Self {
        Text { buf: [0; N], len: 0 }
    }

    pub fn from(s: &str) -> Self {
        let mut t = Self::new();
        t.push(s);
        t
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// Appends what fits, whole chars only.
    pub fn push(&mut self, s: &str) -> &mut Self {
        for ch in s.chars() {
            let n = ch.len_utf8();
            if self.len as usize + n > N {
                break;
            }
            ch.encode_utf8(&mut self.buf[self.len as usize..]);
            self.len += n as u8;
        }
        self
    }

    /// Appends `n` in decimal, at least `digits` digits.
    pub fn num(&mut self, n: u32, digits: u32) -> &mut Self {
        let mut d = 1u32;
        let mut k = 1;
        while n / d >= 10 || k < digits {
            d *= 10;
            k += 1;
        }
        while d > 0 {
            let c = [b'0' + (n / d % 10) as u8];
            self.push(core::str::from_utf8(&c).unwrap_or("?"));
            d /= 10;
        }
        self
    }

    /// Appends `n` with its sign: "+3", "-2", "0".
    pub fn signed(&mut self, n: i32) -> &mut Self {
        if n > 0 {
            self.push("+");
        } else if n < 0 {
            self.push("-");
        }
        self.num(n.unsigned_abs(), 1)
    }
}

/// "HH:MM" of minutes from midnight, any day (24:14 is 00:14).
pub fn hhmm(min: i32) -> Text<8> {
    let m = min.rem_euclid(1440) as u32;
    let mut t = Text::new();
    t.num(m / 60, 2).push(":").num(m % 60, 2);
    t
}

/// "H:MM" of a duration in minutes.
pub fn countdown(min: i32) -> Text<8> {
    let m = min.max(0) as u32;
    let mut t = Text::new();
    t.num(m / 60, 1).push(":").num(m % 60, 2);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(hhmm(0).as_str(), "00:00");
        assert_eq!(hhmm(15 * 60 + 26).as_str(), "15:26");
        assert_eq!(hhmm(1454).as_str(), "00:14");
        assert_eq!(hhmm(-10).as_str(), "23:50");
        assert_eq!(countdown(72).as_str(), "1:12");
        assert_eq!(countdown(5).as_str(), "0:05");
        assert_eq!(countdown(680).as_str(), "11:20");
        let mut t = Text::<8>::new();
        t.signed(-2).push(" ").signed(3).push(" ").signed(0);
        assert_eq!(t.as_str(), "-2 +3 0");
        let mut t = Text::<4>::from("abc…");
        assert_eq!(t.as_str(), "abc");
        t.push("d");
        assert_eq!(t.as_str(), "abcd");
    }
}
