//! A short line of text built without an allocator.

pub struct Line {
    buf: [u8; 40],
    len: usize,
}

impl Line {
    pub fn new() -> Self {
        Line { buf: [0; 40], len: 0 }
    }

    pub fn text(mut self, t: &str) -> Self {
        for &b in t.as_bytes() {
            if let Some(to) = self.buf.get_mut(self.len) {
                *to = b;
                self.len += 1;
            }
        }
        self
    }

    pub fn number(self, n: u32) -> Self {
        let line = if n > 9 { self.number(n / 10) } else { self };
        let digit = [b'0' + (n % 10) as u8];
        line.text(core::str::from_utf8(&digit).unwrap_or(""))
    }

    /// Minutes and seconds, as a clock shows them.
    pub fn clock(self, seconds: u32) -> Self {
        let line = self.number(seconds / 60).text(":");
        let rest = seconds % 60;
        if rest < 10 { line.text("0").number(rest) } else { line.number(rest) }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_clocks() {
        assert_eq!(Line::new().number(0).as_str(), "0");
        assert_eq!(Line::new().number(9_999_999).text(" leaves").as_str(), "9999999 leaves");
        assert_eq!(Line::new().clock(0).as_str(), "0:00");
        assert_eq!(Line::new().clock(65).as_str(), "1:05");
        assert_eq!(Line::new().clock(420).as_str(), "7:00");
    }
}
