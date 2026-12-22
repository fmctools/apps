//! Short text in a fixed buffer: what the watch shows of a name, a destination or a status.

use core::fmt;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Str<const N: usize> {
    buf: [u8; N],
    len: u8,
}

impl<const N: usize> Str<N> {
    pub const fn new() -> Self {
        Str { buf: [0; N], len: 0 }
    }

    pub fn from(s: &str) -> Self {
        let mut t = Self::new();
        t.push_str(s);
        t
    }

    pub fn as_str(&self) -> &str {
        // only ASCII goes in
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// One byte; anything else the watch font can't draw (it has ASCII and Cyrillic) becomes `?`. Full: dropped.
    pub fn push(&mut self, c: u8) {
        if (self.len as usize) < N {
            self.buf[self.len as usize] = if (0x20..0x7F).contains(&c) || c == b'\n' { c } else { b'?' };
            self.len += 1;
        }
    }

    pub fn push_str(&mut self, s: &str) {
        for c in s.bytes() {
            self.push(c);
        }
    }

    /// A JSON string's raw content (between the quotes), unescaped; a non-ASCII character counts once, as `?`.
    pub fn push_json(&mut self, raw: &[u8]) {
        let mut i = 0;
        while i < raw.len() {
            let c = raw[i];
            if c == b'\\' && i + 1 < raw.len() {
                let e = raw[i + 1];
                i += 2;
                match e {
                    b'n' | b'r' | b't' => self.push(b' '),
                    b'u' => {
                        let v = raw.get(i..i + 4).and_then(|h| core::str::from_utf8(h).ok()).and_then(|h| u16::from_str_radix(h, 16).ok());
                        i += 4;
                        match v {
                            Some(v) if v < 0x80 => self.push(v as u8),
                            Some(0x2019) | Some(0x2018) => self.push(b'\''),
                            _ => self.push(b'?'),
                        }
                    }
                    other => self.push(other),
                }
                continue;
            }
            if c >= 0x80 {
                // skip the character's continuation bytes
                i += 1;
                while i < raw.len() && raw[i] & 0xC0 == 0x80 {
                    i += 1;
                }
                if c == 0xE2 {
                    self.push(b'\''); // most likely a curly quote; dashes read fine as one too
                } else {
                    self.push(b'?');
                }
                continue;
            }
            self.push(c);
            i += 1;
        }
        // trailing spaces from line breaks
        while self.len > 0 && self.buf[self.len as usize - 1] == b' ' {
            self.len -= 1;
        }
    }
}

impl<const N: usize> Default for Str<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> fmt::Write for Str<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.push_str(s);
        Ok(())
    }
}

impl<const N: usize> fmt::Debug for Str<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// `Str` from format arguments.
#[macro_export]
macro_rules! str_of {
    ($n:literal, $($a:tt)*) => {{
        let mut s = $crate::text::Str::<$n>::new();
        let _ = core::fmt::Write::write_fmt(&mut s, format_args!($($a)*));
        s
    }};
}
