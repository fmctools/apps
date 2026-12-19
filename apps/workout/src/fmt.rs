//! Text for the screens: times, distances, paces, written by hand into small buffers (no `core::fmt` on the watch).

pub const MM_PER_MILE: u64 = 1_609_344;
pub const MM_PER_KM: u64 = 1_000_000;

/// A short ASCII string in a fixed buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Text<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Text { buf: [0; N], len: 0 }
    }
}

impl<const N: usize> Text<N> {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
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
        let mut d = [0u8; 10];
        let mut i = d.len();
        let mut n = n;
        loop {
            i -= 1;
            d[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.push(core::str::from_utf8(&d[i..]).unwrap_or(""))
    }

    /// Two digits, zero-padded.
    pub fn two(&mut self, n: u32) -> &mut Self {
        if n < 10 {
            self.push("0");
        }
        self.num(n)
    }
}

pub fn of<const N: usize>(s: &str) -> Text<N> {
    let mut t = Text::default();
    t.push(s);
    t
}

/// `m:ss` under an hour, `h:mm:ss` from an hour on.
pub fn clock(ms: u32) -> Text<10> {
    let s = ms / 1_000;
    let mut t = Text::default();
    if s >= 3_600 {
        t.num(s / 3_600).push(":").two(s / 60 % 60);
    } else {
        t.num(s / 60);
    }
    t.push(":").two(s % 60);
    t
}

/// Time in a zone for the summary's narrow columns: `m:ss` under 100 minutes, then whole minutes (`125m`).
pub fn zone_time(ms: u32) -> Text<8> {
    let s = ms / 1_000;
    let mut t = Text::default();
    if s < 6_000 {
        t.num(s / 60).push(":").two(s % 60);
    } else {
        t.num(s / 60).push("m");
    }
    t
}

/// Distance in the unit with two decimals, cut (not rounded), as "0.00" to "999.99".
pub fn distance(mm: u64, miles: bool) -> Text<10> {
    let unit = if miles { MM_PER_MILE } else { MM_PER_KM };
    let hundredths = (mm * 100 / unit).min(99_999) as u32;
    let mut t = Text::default();
    t.num(hundredths / 100).push(".").two(hundredths % 100);
    t
}

pub fn unit(miles: bool) -> &'static str {
    if miles { "mi" } else { "km" }
}

/// Pace from seconds per km in the unit, `m:ss`; slower than 59:59 (or none) is `--:--`.
pub fn pace(s_km: Option<u32>, miles: bool) -> Text<10> {
    let s = s_km.map(|p| if miles { (p as u64 * MM_PER_MILE / MM_PER_KM) as u32 } else { p });
    match s {
        Some(s) if s < 3_600 => {
            let mut t = Text::default();
            t.num(s / 60).push(":").two(s % 60);
            t
        }
        _ => of("--:--"),
    }
}

pub fn bpm(b: Option<u32>) -> Text<4> {
    match b {
        Some(b) => {
            let mut t = Text::default();
            t.num(b.min(999));
            t
        }
        None => of("--"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        assert_eq!(clock(0).as_str(), "0:00");
        assert_eq!(clock(59_999).as_str(), "0:59");
        assert_eq!(clock(605_000).as_str(), "10:05");
        assert_eq!(clock(3_725_000).as_str(), "1:02:05");
    }

    #[test]
    fn zone_times() {
        assert_eq!(zone_time(0).as_str(), "0:00");
        assert_eq!(zone_time(754_000).as_str(), "12:34");
        assert_eq!(zone_time(5_999_000).as_str(), "99:59");
        assert_eq!(zone_time(7_530_000).as_str(), "125m");
    }

    #[test]
    fn distances() {
        assert_eq!(distance(0, true).as_str(), "0.00");
        assert_eq!(distance(MM_PER_MILE * 3 / 2, true).as_str(), "1.50");
        assert_eq!(distance(5_049_000, false).as_str(), "5.04");
        assert_eq!(distance(u64::MAX / 200, false).as_str(), "999.99");
    }

    #[test]
    fn paces() {
        assert_eq!(pace(Some(300), false).as_str(), "5:00");
        assert_eq!(pace(Some(300), true).as_str(), "8:02");
        assert_eq!(pace(None, true).as_str(), "--:--");
        assert_eq!(pace(Some(5_000), false).as_str(), "--:--");
    }

    #[test]
    fn heart_rate_text() {
        assert_eq!(bpm(Some(72)).as_str(), "72");
        assert_eq!(bpm(None).as_str(), "--");
    }
}
