//! Numbers as the screen and the widget card show them, in km or miles, without `core::fmt` (code size) and without
//! floats. Everything here is ASCII: the watch font has no `·` or `°`.

use crate::trip::Totals;

/// A short ASCII string in a fixed buffer; pushes past `N` bytes are cut.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> core::fmt::Debug for Text<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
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
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.len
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

    pub fn num(&mut self, n: u64) -> &mut Self {
        let mut digits = [0u8; 20];
        let mut i = digits.len();
        let mut v = n;
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.push(core::str::from_utf8(&digits[i..]).unwrap_or("?"))
    }

    /// `n` with at least two digits.
    pub fn num2(&mut self, n: u64) -> &mut Self {
        if n < 10 {
            self.push("0");
        }
        self.num(n)
    }

    /// `v` in units of 10^-`decimals`, e.g. `fixed(1234, 2)` = "12.34".
    pub fn fixed(&mut self, v: u64, decimals: u32) -> &mut Self {
        let p = 10u64.pow(decimals);
        self.num(v / p);
        if decimals > 0 {
            self.push(".");
            let mut frac = v % p;
            let mut d = p / 10;
            while d > 0 {
                self.num(frac / d);
                frac %= d;
                d /= 10;
            }
        }
        self
    }
}

const MM_PER_KM: u64 = 1_000_000;
const MM_PER_MI: u64 = 1_609_344;

/// `mm` in km or miles × `scale`, rounded.
fn scaled(mm: u64, imperial: bool, scale: u64) -> u64 {
    let unit = if imperial { MM_PER_MI } else { MM_PER_KM };
    (mm.saturating_mul(scale) + unit / 2) / unit
}

pub fn speed_unit(imperial: bool) -> &'static str {
    if imperial { "mph" } else { "km/h" }
}

pub fn distance_unit(imperial: bool) -> &'static str {
    if imperial { "mi" } else { "km" }
}

/// Tenths of km/h or mph, rounded.
pub fn speed_tenths(mm_s: u32, imperial: bool) -> u64 {
    // 1 mm/s = 0.0036 km/h = 0.00223694 mph
    if imperial { (mm_s as u64 * 22_369 + 500_000) / 1_000_000 } else { (mm_s as u64 * 36 + 500) / 1_000 }
}

/// "27.4" below 100, "123" from there (at most 4 chars: the big digits have room for that).
pub fn speed(mm_s: u32, imperial: bool) -> Text<8> {
    let t = speed_tenths(mm_s, imperial).min(9_999);
    let mut s = Text::new();
    if t < 1_000 { s.fixed(t, 1) } else { s.num((t + 5) / 10) };
    s
}

/// Whole km/h or mph, capped at 999 (the widget).
pub fn speed_int(mm_s: u32, imperial: bool) -> u64 {
    ((speed_tenths(mm_s, imperial) + 5) / 10).min(999)
}

/// "3.42" below 100, "123.4" below 1000, then "1234" (at most 5 digits).
pub fn distance(mm: u64, imperial: bool) -> Text<8> {
    let mut s = Text::new();
    let h = scaled(mm, imperial, 100);
    if h < 10_000 {
        s.fixed(h, 2);
    } else if scaled(mm, imperial, 10) < 10_000 {
        s.fixed(scaled(mm, imperial, 10), 1);
    } else {
        s.num(scaled(mm, imperial, 1).min(99_999));
    }
    s
}

/// "12.4" below 1000, then whole units (the widget's title).
pub fn distance_short(mm: u64, imperial: bool) -> Text<8> {
    let mut s = Text::new();
    let t = scaled(mm, imperial, 10);
    if t < 10_000 { s.fixed(t, 1) } else { s.num(scaled(mm, imperial, 1).min(99_999)) };
    s
}

/// "1:02:33" (hours up to 999).
pub fn duration(ms: u32) -> Text<10> {
    let s = ms / 1_000;
    let mut t = Text::new();
    t.num((s / 3_600).min(999) as u64).push(":").num2((s / 60 % 60) as u64).push(":").num2((s % 60) as u64);
    t
}

/// "1:02" (hours and minutes).
pub fn hours_minutes(ms: u32) -> Text<8> {
    let s = ms / 1_000;
    let mut t = Text::new();
    t.num((s / 3_600).min(999) as u64).push(":").num2((s / 60 % 60) as u64);
    t
}

/// Whole metres or feet, signed.
pub fn height(dm: i64, imperial: bool) -> Text<10> {
    let mut t = Text::new();
    if dm < 0 {
        t.push("-");
    }
    let a = dm.unsigned_abs();
    // 1 dm = 0.328084 ft
    t.num(if imperial { (a * 328_084 + 500_000) / 1_000_000 } else { (a + 5) / 10 }.min(999_999));
    t.push(if imperial { " ft" } else { " m" });
    t
}

/// Characters per card line that the stock card draws without wrapping: it fits about 17 of its font, and a wider
/// line wraps and is cut with "..." (seen in the emulator: "Moving 0:00 avg 80" lost the whole second line).
pub const WIDGET_LINE_MAX: usize = 15;

/// The card left of the watch face: `Trip 12.4 km` over `0:42 avg 21\nmax 54 km/h` (moving time first).
pub fn widget(t: &Totals, imperial: bool) -> (Text<24>, Text<40>) {
    let mut title = Text::new();
    let mut value = Text::new();
    if !t.started && t.distance_mm == 0 {
        title.push("Trip Computer");
        value.push("No trip yet\nOpen to start");
        return (title, value);
    }
    title.push("Trip ").push(distance_short(t.distance_mm, imperial).as_str()).push(" ").push(distance_unit(imperial));
    value
        .push(hours_minutes(t.moving_ms).as_str())
        .push(" avg ")
        .num(speed_int(t.avg_mm_s(), imperial))
        .push("\nmax ")
        .num(speed_int(t.max_mm_s, imperial))
        .push(" ")
        .push(speed_unit(imperial));
    (title, value)
}

/// While the app runs, write the card at most once per [`WIDGET_MS`] (it shows minutes, and every write is a NAND
/// write), and at start, `PAUSE` and exit when the text changed.
pub const WIDGET_MS: u32 = 60_000;

#[derive(Default)]
pub struct WidgetGate {
    last: Option<(Text<24>, Text<40>)>,
    at: Option<u32>,
}

impl WidgetGate {
    pub fn due(&self, card: &(Text<24>, Text<40>), now: u32, force: bool) -> bool {
        if self.last.as_ref() == Some(card) {
            return false;
        }
        force || self.at.is_none_or(|a| now.wrapping_sub(a) >= WIDGET_MS)
    }

    pub fn wrote(&mut self, card: &(Text<24>, Text<40>), now: u32) {
        self.last = Some(*card);
        self.at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The card's limits (`Api::widget`): title 23 bytes, value 39 bytes with one `\n`.
    const WIDGET_TITLE_MAX: usize = 23;
    const WIDGET_VALUE_MAX: usize = 39;

    #[test]
    fn speeds_in_both_units() {
        assert_eq!(speed(0, false).as_str(), "0.0");
        assert_eq!(speed(10_000, false).as_str(), "36.0"); // 10 m/s
        assert_eq!(speed(7_611, false).as_str(), "27.4");
        assert_eq!(speed(27_778, false).as_str(), "100"); // 100.0 km/h: no room for the decimal
        assert_eq!(speed(83_334, false).as_str(), "300");
        assert_eq!(speed(10_000, true).as_str(), "22.4"); // 22.37 mph
        assert_eq!(speed(44_704, true).as_str(), "100"); // 100 mph
        assert!(speed(u32::MAX, false).len() <= 4);
        assert_eq!(speed_int(10_000, false), 36);
        assert_eq!(speed_int(u32::MAX, false), 999);
    }

    #[test]
    fn distances_in_both_units() {
        assert_eq!(distance(0, false).as_str(), "0.00");
        assert_eq!(distance(1_234_000, false).as_str(), "1.23");
        assert_eq!(distance(99_994_000, false).as_str(), "99.99");
        assert_eq!(distance(99_996_000, false).as_str(), "100.0");
        assert_eq!(distance(123_456_000, false).as_str(), "123.5");
        assert_eq!(distance(1_234_567_000, false).as_str(), "1235");
        assert_eq!(distance(1_609_344, true).as_str(), "1.00");
        assert_eq!(distance(16_093_440, true).as_str(), "10.00");
        assert_eq!(distance(u64::MAX / 1_000, false).as_str(), "99999");
        assert_eq!(distance_short(12_449_000, false).as_str(), "12.4");
        assert_eq!(distance_short(12_450_000, false).as_str(), "12.5");
        assert_eq!(distance_short(1_000_000_000, false).as_str(), "1000");
    }

    #[test]
    fn times_and_heights() {
        assert_eq!(duration(0).as_str(), "0:00:00");
        assert_eq!(duration(3_753_000).as_str(), "1:02:33");
        assert_eq!(duration(u32::MAX).as_str(), "999:02:47"); // 1193 h, capped
        assert_eq!(hours_minutes(2_520_000).as_str(), "0:42");
        assert_eq!(hours_minutes(36_000_000).as_str(), "10:00");
        assert_eq!(height(3_124, false).as_str(), "312 m");
        assert_eq!(height(-45, false).as_str(), "-5 m"); // -4.5 m rounds away from zero
        assert_eq!(height(3_048, true).as_str(), "1000 ft");
        assert_eq!(height(0, true).as_str(), "0 ft");
    }

    #[test]
    fn fixed_point() {
        let mut t = Text::<12>::new();
        t.fixed(1_005, 2);
        assert_eq!(t.as_str(), "10.05");
        let mut t = Text::<12>::new();
        t.fixed(7, 1);
        assert_eq!(t.as_str(), "0.7");
        let mut t = Text::<4>::new();
        t.push("abcdef");
        assert_eq!(t.as_str(), "abcd");
    }

    #[test]
    fn widget_text_fits_the_card() {
        let empty = widget(&Totals::default(), false);
        assert_eq!(empty.0.as_str(), "Trip Computer");
        assert_eq!(empty.1.as_str(), "No trip yet\nOpen to start");
        let t = Totals {
            distance_mm: 12_400_000,
            moving_ms: 2_520_000,
            elapsed_ms: 3_000_000,
            max_mm_s: 15_000,
            ascent_dm: 0,
            started: true,
        };
        let (title, value) = widget(&t, false);
        assert_eq!(title.as_str(), "Trip 12.4 km");
        assert_eq!(value.as_str(), "0:42 avg 18\nmax 54 km/h");
        let (title, value) = widget(&t, true);
        assert_eq!(title.as_str(), "Trip 7.7 mi");
        assert_eq!(value.as_str(), "0:42 avg 11\nmax 34 mph");
        // the longest anything can get
        let max = Totals {
            distance_mm: u64::MAX / 1_000,
            moving_ms: u32::MAX,
            elapsed_ms: u32::MAX,
            max_mm_s: u32::MAX,
            ascent_dm: u32::MAX,
            started: true,
        };
        for imperial in [false, true] {
            for t in [empty_started(), t, max] {
                let (title, value) = widget(&t, imperial);
                assert!(title.len() <= WIDGET_TITLE_MAX, "{title:?}");
                assert!(value.len() <= WIDGET_VALUE_MAX, "{value:?}");
                assert_eq!(value.as_str().matches('\n').count(), 1);
                assert!(title.as_str().is_ascii() && value.as_str().is_ascii());
                for line in core::iter::once(title.as_str()).chain(value.as_str().split('\n')) {
                    assert!(line.len() <= WIDGET_LINE_MAX, "{line:?} is wider than the card");
                }
            }
        }
    }

    fn empty_started() -> Totals {
        Totals { started: true, ..Totals::default() }
    }

    #[test]
    fn widget_writes_on_change_at_most_once_a_minute() {
        let mut g = WidgetGate::default();
        let a = widget(&Totals::default(), false);
        assert!(g.due(&a, 0, false), "first write");
        g.wrote(&a, 0);
        assert!(!g.due(&a, 120_000, true), "same text: never");
        let b = widget(&Totals { started: true, distance_mm: 1_000_000, ..Totals::default() }, false);
        assert!(!g.due(&b, 30_000, false), "changed, but within the minute");
        assert!(g.due(&b, 30_000, true), "PAUSE or exit writes at once");
        assert!(g.due(&b, 60_000, false));
        g.wrote(&b, 60_000);
        assert!(!g.due(&b, 200_000, false));
    }
}
