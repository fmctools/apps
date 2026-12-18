//! Text without `core::fmt` (it costs code size): distances in metric or US units, counts.

/// A short string in a fixed buffer.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Txt {
    buf: [u8; 24],
    len: u8,
}

impl Txt {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }

    pub fn push(&mut self, s: &str) -> &mut Self {
        for &b in s.as_bytes() {
            if (self.len as usize) < self.buf.len() {
                self.buf[self.len as usize] = b;
                self.len += 1;
            }
        }
        self
    }

    pub fn num(&mut self, mut n: u32) -> &mut Self {
        let mut d = [0u8; 10];
        let mut i = d.len();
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

    pub fn of(s: &str) -> Txt {
        let mut t = Txt::default();
        t.push(s);
        t
    }
}

impl core::fmt::Debug for Txt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `m` metres in units of `unit_mm` mm: "1.2" below 10 (rounded to tenths), whole from there on.
fn units(t: &mut Txt, m: u32, unit_mm: u64) {
    let tenths = (m as u64 * 10_000 + unit_mm / 2) / unit_mm;
    if tenths >= 100 {
        t.num(((m as u64 * 1000 + unit_mm / 2) / unit_mm) as u32);
    } else {
        t.num((tenths / 10) as u32).push(".").num((tenths % 10) as u32);
    }
}

/// A distance as a number and its unit: metric "8 m", "340 m", "1.2 km", "12 km"; US "30 ft", "650 ft", "0.4 mi",
/// "12 mi". Below 100 m (or 1000 ft) to the unit; above, metres and feet to the nearest 10.
pub fn distance(m: u32, imperial: bool) -> (Txt, &'static str) {
    let mut t = Txt::default();
    if imperial {
        // 1 m = 3.28084 ft; 1 mi = 1609.344 m
        let ft = (m as u64 * 328_084 + 50_000) / 100_000;
        if ft < 1000 {
            t.num(if ft < 100 { ft as u32 } else { ((ft as u32 + 5) / 10 * 10).min(990) });
            (t, "ft")
        } else {
            units(&mut t, m, 1_609_344);
            (t, "mi")
        }
    } else if m < 1000 {
        t.num(if m < 100 { m } else { ((m + 5) / 10 * 10).min(990) });
        (t, "m")
    } else {
        units(&mut t, m, 1_000_000);
        (t, "km")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(m: u32, imp: bool) -> String {
        let (n, u) = distance(m, imp);
        format!("{} {}", n.as_str(), u)
    }

    #[test]
    fn metric() {
        assert_eq!(d(0, false), "0 m");
        assert_eq!(d(8, false), "8 m");
        assert_eq!(d(99, false), "99 m");
        assert_eq!(d(344, false), "340 m");
        assert_eq!(d(345, false), "350 m");
        assert_eq!(d(998, false), "990 m");
        assert_eq!(d(1000, false), "1.0 km");
        assert_eq!(d(1249, false), "1.2 km");
        assert_eq!(d(9_949, false), "9.9 km");
        assert_eq!(d(9_950, false), "10 km");
        assert_eq!(d(123_456, false), "123 km");
    }

    #[test]
    fn us_units() {
        assert_eq!(d(9, true), "30 ft");
        assert_eq!(d(30, true), "98 ft");
        assert_eq!(d(200, true), "660 ft");
        assert_eq!(d(304, true), "990 ft");
        assert_eq!(d(305, true), "0.2 mi");
        assert_eq!(d(1_609, true), "1.0 mi");
        assert_eq!(d(16_093, true), "10 mi");
    }

    #[test]
    fn numbers() {
        assert_eq!(Txt::default().num(0).as_str(), "0");
        assert_eq!(Txt::default().num(4_294_967_295).as_str(), "4294967295");
        assert_eq!(Txt::default().push("Point ").num(12).push(" of ").num(40).as_str(), "Point 12 of 40");
    }
}
