//! Pure calculator logic in 4-decimal fixed point, plus the site unit conversions. No hardware, host-tested.

pub const SCALE: i64 = 10_000;
/// Longest string shown (digits, dot, minus).
pub const MAX_CHARS: usize = 9;
const LIMIT: i128 = 1_000_000_000 * SCALE as i128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op { Add, Sub, Mul, Div }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key { Digit(u8), Dot, Op(Op), Eq, Clear, Back }

#[derive(Clone, Copy, Debug)]
pub struct Calc {
    acc: i64,
    op: Option<Op>,
    buf: [u8; MAX_CHARS],
    len: usize,
    typing: bool,
    after_eq: bool,
    shown: i64,
    err: bool,
}

impl Calc {
    pub const fn new() -> Self {
        Self { acc: 0, op: None, buf: [0; MAX_CHARS], len: 0, typing: false, after_eq: false, shown: 0, err: false }
    }

    pub fn error(&self) -> bool { self.err }
    pub fn pending(&self) -> Option<Op> { self.op }

    fn parse(&self) -> i64 {
        let (mut int, mut frac, mut fd, mut dot) = (0i64, 0i64, 0u32, false);
        for &c in &self.buf[..self.len] {
            if c == b'.' { dot = true; continue; }
            let d = (c - b'0') as i64;
            if dot { if fd < 4 { frac = frac * 10 + d; fd += 1; } } else { int = int * 10 + d; }
        }
        while fd < 4 { frac *= 10; fd += 1; }
        int * SCALE + frac
    }

    /// The value the next operation would use.
    pub fn value(&self) -> i64 { if self.typing { self.parse() } else { self.shown } }

    fn apply(a: i64, op: Op, b: i64) -> Option<i64> {
        let (x, y) = (a as i128, b as i128);
        let r = match op {
            Op::Add => x + y,
            Op::Sub => x - y,
            Op::Mul => round_div(x * y, SCALE as i128),
            Op::Div => { if y == 0 { return None; } round_div(x * SCALE as i128, y) }
        };
        (r.abs() < LIMIT).then_some(r as i64)
    }

    fn set_err(&mut self) { self.err = true; self.typing = false; self.op = None; self.acc = 0; self.shown = 0; }

    pub fn press(&mut self, key: Key) {
        if self.err && key != Key::Clear { return; }
        match key {
            Key::Clear => *self = Self::new(),
            Key::Digit(d) => {
                self.start_typing();
                if self.len == 1 && self.buf[0] == b'0' { self.len = 0; }
                let decimals = self.buf[..self.len].iter().position(|&c| c == b'.').map(|p| self.len - p - 1).unwrap_or(0);
                if self.len < MAX_CHARS && decimals < 4 { self.buf[self.len] = b'0' + d.min(9); self.len += 1; }
            }
            Key::Dot => {
                self.start_typing();
                if self.len == 0 { self.buf[0] = b'0'; self.len = 1; }
                if !self.buf[..self.len].contains(&b'.') && self.len < MAX_CHARS { self.buf[self.len] = b'.'; self.len += 1; }
            }
            Key::Back => {
                if self.typing && self.len > 0 { self.len -= 1; }
            }
            Key::Op(op) => {
                let cur = self.value();
                match self.op {
                    Some(prev) if self.typing => match Self::apply(self.acc, prev, cur) {
                        Some(v) => { self.acc = v; }
                        None => { self.set_err(); return; }
                    },
                    Some(_) => {}
                    None => self.acc = cur,
                }
                self.op = Some(op);
                self.shown = self.acc;
                self.typing = false;
                self.after_eq = false;
            }
            Key::Eq => {
                if let Some(op) = self.op {
                    let cur = self.value();
                    match Self::apply(self.acc, op, cur) {
                        Some(v) => { self.acc = v; self.shown = v; }
                        None => { self.set_err(); return; }
                    }
                    self.op = None;
                    self.typing = false;
                    self.after_eq = true;
                }
            }
        }
    }

    fn start_typing(&mut self) {
        if !self.typing {
            if self.after_eq { self.acc = 0; self.op = None; self.after_eq = false; }
            self.typing = true;
            self.len = 0;
        }
    }

    /// Text for the main display. Returns its length.
    pub fn display(&self, out: &mut [u8; 12]) -> usize {
        if self.err { out[..3].copy_from_slice(b"ERR"); return 3; }
        if self.typing {
            if self.len == 0 { out[0] = b'0'; return 1; }
            out[..self.len].copy_from_slice(&self.buf[..self.len]);
            return self.len;
        }
        format(self.shown, out)
    }
}

fn round_div(n: i128, d: i128) -> i128 {
    let half = d.abs() / 2;
    if (n >= 0) == (d > 0) { (n + if n >= 0 { half } else { -half }) / d } else { (n - if n >= 0 { half } else { -half }) / d }
}

/// Formats a fixed-point value into at most `MAX_CHARS` characters, rounding the decimals to fit and trimming zeros.
pub fn format(v: i64, out: &mut [u8; 12]) -> usize {
    let neg = v < 0;
    let mut mag = (v as i128).abs();
    let mut int = (mag / SCALE as i128) as u64;
    let mut int_digits = [0u8; 12];
    let mut n = 0;
    let mut t = int;
    if t == 0 { int_digits[0] = b'0'; n = 1; } else { while t > 0 { int_digits[n] = b'0' + (t % 10) as u8; t /= 10; n += 1; } }
    let room = MAX_CHARS as i32 - n as i32 - neg as i32 - 1; // decimals that fit after the dot
    let dec = room.clamp(0, 4) as u32;
    let unit = 10i128.pow(4 - dec);
    mag = round_div(mag, unit) * unit; // round to `dec` decimals
    int = (mag / SCALE as i128) as u64;
    // rounding may add an integer digit: recompute
    n = 0; t = int;
    if t == 0 { int_digits[0] = b'0'; n = 1; } else { while t > 0 { int_digits[n] = b'0' + (t % 10) as u8; t /= 10; n += 1; } }
    let mut frac = ((mag % SCALE as i128) / unit) as u32;
    let mut len = 0;
    if neg && mag != 0 { out[len] = b'-'; len += 1; }
    for i in (0..n).rev() { out[len] = int_digits[i]; len += 1; }
    if frac != 0 && dec > 0 {
        let mut digits = [b'0'; 4];
        for i in (0..dec as usize).rev() { digits[i] = b'0' + (frac % 10) as u8; frac /= 10; }
        let mut end = dec as usize;
        while end > 0 && digits[end - 1] == b'0' { end -= 1; }
        out[len] = b'.'; len += 1;
        for &d in &digits[..end] { out[len] = d; len += 1; }
    }
    len
}

/// Site conversions: `factor` is the multiplier times 1,000,000.
pub struct Pair { pub label: &'static str, pub unit: &'static str, pub factor: i64 }

pub const PAIRS: [Pair; 12] = [
    Pair { label: "m > ft", unit: "ft", factor: 3_280_840 },
    Pair { label: "ft > m", unit: "m", factor: 304_800 },
    Pair { label: "mm > in", unit: "in", factor: 39_370 },
    Pair { label: "in > mm", unit: "mm", factor: 25_400_000 },
    Pair { label: "m2 > ft2", unit: "ft2", factor: 10_763_910 },
    Pair { label: "ft2 > m2", unit: "m2", factor: 92_903 },
    Pair { label: "m3 > L", unit: "L", factor: 1_000_000_000 },
    Pair { label: "L > m3", unit: "m3", factor: 1_000 },
    Pair { label: "m3 > yd3", unit: "yd3", factor: 1_307_951 },
    Pair { label: "kg > lb", unit: "lb", factor: 2_204_623 },
    Pair { label: "lb > kg", unit: "kg", factor: 453_592 },
    Pair { label: "L > gal", unit: "gal", factor: 264_172 },
];

/// Converts a fixed-point value; `None` when it would overflow the display range.
pub fn convert(value: i64, pair: usize) -> Option<i64> {
    let f = PAIRS[pair % PAIRS.len()].factor as i128;
    let r = round_div(value as i128 * f, 1_000_000);
    (r.abs() < LIMIT).then_some(r as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(keys: &[Key]) -> ([u8; 12], usize) {
        let mut c = Calc::new();
        for &k in keys { c.press(k); }
        let mut out = [0u8; 12];
        let n = c.display(&mut out);
        (out, n)
    }
    fn text(keys: &[Key]) -> String { let (o, n) = run(keys); String::from_utf8(o[..n].to_vec()).unwrap() }
    fn d(n: u8) -> Key { Key::Digit(n) }

    #[test]
    fn adds_and_multiplies() {
        assert_eq!(text(&[d(1), d(2), Key::Op(Op::Add), d(3), Key::Eq]), "15");
        assert_eq!(text(&[d(2), Key::Dot, d(5), Key::Op(Op::Mul), d(4), Key::Eq]), "10");
    }
    #[test]
    fn chains_left_to_right() {
        assert_eq!(text(&[d(2), Key::Op(Op::Add), d(3), Key::Op(Op::Mul), d(4), Key::Eq]), "20");
    }
    #[test]
    fn division_rounds_and_trims() {
        assert_eq!(text(&[d(1), Key::Op(Op::Div), d(3), Key::Eq]), "0.3333");
        assert_eq!(text(&[d(7), Key::Op(Op::Div), d(2), Key::Eq]), "3.5");
    }
    #[test]
    fn divide_by_zero_is_error_and_clear_recovers() {
        let mut c = Calc::new();
        for k in [d(5), Key::Op(Op::Div), d(0), Key::Eq] { c.press(k); }
        assert!(c.error());
        c.press(d(3)); assert!(c.error());
        c.press(Key::Clear); assert!(!c.error());
    }
    #[test]
    fn typing_rules() {
        assert_eq!(text(&[d(0), d(0), d(7)]), "7");
        assert_eq!(text(&[Key::Dot, d(5)]), "0.5");
        assert_eq!(text(&[d(1), Key::Dot, d(2), Key::Dot, d(3)]), "1.23");
        assert_eq!(text(&[d(1), Key::Dot, d(2), d(3), d(4), d(5), d(6)]), "1.2345");
        assert_eq!(text(&[d(1), d(2), d(3), Key::Back]), "12");
        assert_eq!(text(&[d(1), d(2), d(3), d(4), d(5), d(6), d(7), d(8), d(9), d(1)]), "123456789");
    }
    #[test]
    fn digit_after_equals_starts_fresh() {
        assert_eq!(text(&[d(2), Key::Op(Op::Add), d(3), Key::Eq, d(9)]), "9");
    }
    #[test]
    fn negative_results() {
        assert_eq!(text(&[d(3), Key::Op(Op::Sub), d(5), Key::Eq]), "-2");
    }
    #[test]
    fn large_results_fit_the_display() {
        let (o, n) = run(&[d(9), d(9), d(9), d(9), d(9), Key::Op(Op::Mul), d(9), d(9), d(9), d(9), d(9), Key::Eq]);
        assert!(n <= MAX_CHARS, "{:?}", String::from_utf8_lossy(&o[..n]));
        assert_eq!(text(&[d(9), d(9), d(9), d(9), d(9), d(9), d(9), d(9), d(9), Key::Op(Op::Mul), d(9), d(9), d(9), Key::Eq]), "ERR");
    }
    #[test]
    fn format_rounds_to_fit() {
        let mut out = [0u8; 12];
        let n = format(12345 * SCALE + 6789, &mut out); // 12345.6789 -> 9 chars: 12345.679
        assert_eq!(&out[..n], b"12345.679");
        let n = format(-5 * SCALE / 2, &mut out);
        assert_eq!(&out[..n], b"-2.5");
        let n = format(99_999 * SCALE + 9_999, &mut out);
        assert_eq!(&out[..n], b"100000");
    }
    #[test]
    fn conversions() {
        let f = |v: i64, p: usize| { let mut o = [0u8; 12]; let n = format(convert(v * SCALE, p).unwrap(), &mut o); String::from_utf8(o[..n].to_vec()).unwrap() };
        assert_eq!(f(1, 0), "3.2808");
        assert_eq!(f(10, 1), "3.048");
        assert_eq!(f(100, 3), "2540");
        assert_eq!(f(1, 6), "1000");
        assert_eq!(f(1, 8), "1.308");
        assert_eq!(f(100, 9), "220.4623");
        assert_eq!(f(1, 10), "0.4536");
    }
}
