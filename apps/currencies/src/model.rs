//! Currencies, their rates and the sums, without the screen. Money is counted in whole numbers: the watch has no
//! floats.

use companion_rpc::utf8_cut;
use core::fmt::Write;

pub const MAX: usize = 8;
pub const NAME_MAX: usize = 24;
/// The settings text: a line `USD|US Dollar` for each currency.
pub const KEY: &str = "list";
pub const LIST_MAX: usize = MAX * (4 + 1 + NAME_MAX + 1);
/// Until currencies are picked on the phone. The page has the same ones.
pub const DEFAULTS: &str = "USD|US Dollar\nEUR|Euro\nGBP|British Pound\nJPY|Japanese Yen";
/// A rate's unit: 10^-12 of a currency for one US dollar.
const DECIMALS: usize = 12;
const ONE: u64 = 1_000_000_000_000;
/// The largest amount: six digits.
pub const AMOUNT_MAX: u32 = 999_999;
/// `YYYYMMDD` of the rates; 0 for none.
pub type Day = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Currency {
    code: [u8; 4],
    code_len: u8,
    name: [u8; NAME_MAX],
    name_len: u8,
    /// How much of it a dollar buys, in [`ONE`]ths; 0 until it's known.
    pub rate: u64,
}

impl Currency {
    const NONE: Currency = Currency { code: [0; 4], code_len: 0, name: [0; NAME_MAX], name_len: 0, rate: 0 };

    fn parse(line: &str) -> Option<Currency> {
        let (code, name) = line.split_once('|')?;
        // it goes into a web address
        if !matches!(code.len(), 3 | 4) || !code.bytes().all(|c| c.is_ascii_uppercase()) {
            return None;
        }
        let name = utf8_cut(name.trim().as_bytes(), NAME_MAX).as_bytes();
        let mut c = Currency { code_len: code.len() as u8, name_len: name.len() as u8, ..Currency::NONE };
        c.code[..code.len()].copy_from_slice(code.as_bytes());
        c.name[..name.len()].copy_from_slice(name);
        if code == "USD" {
            c.rate = ONE;
        }
        Some(c)
    }

    pub fn code(&self) -> &str {
        core::str::from_utf8(&self.code[..self.code_len as usize]).unwrap_or("")
    }

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }
}

/// Text put together in place; what doesn't fit is dropped.
#[derive(Clone, Copy, PartialEq)]
pub struct Line<const N: usize = 64> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Line<N> {
    pub const fn new() -> Self {
        Line { buf: [0; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Write for Line<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let s = utf8_cut(s.as_bytes(), N - self.len);
        self.buf[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

#[derive(Clone, PartialEq)]
pub struct Model {
    pub list: [Currency; MAX],
    pub count: usize,
    /// The one the amount is in.
    pub from: usize,
    pub amount: u32,
    pub day: Day,
}

const MAGIC: [u8; 3] = *b"CU\x01";
const HEAD: usize = 3 + 1 + 4 + 4;
pub const BLOB_MAX: usize = HEAD + MAX * 8 + LIST_MAX;

impl Model {
    pub const EMPTY: Model = Model { list: [Currency::NONE; MAX], count: 0, from: 0, amount: 100, day: 0 };

    /// Takes the phone's list, the built-in one when it has none. Rates of currencies that stay are kept, and so is
    /// the one the amount is in; if that is gone, it's the first.
    pub fn set_list(&mut self, text: &[u8]) {
        let old = self.clone();
        let text = core::str::from_utf8(text).unwrap_or("");
        self.count = 0;
        for c in text.lines().filter_map(Currency::parse) {
            self.push(c);
        }
        if self.count == 0 {
            DEFAULTS.lines().filter_map(Currency::parse).for_each(|c| self.push(c));
        }
        for c in &mut self.list[..self.count] {
            if let Some(o) = old.all().iter().find(|o| o.code() == c.code()) {
                c.rate = o.rate;
            }
        }
        let from = old.all().get(old.from).and_then(|f| self.all().iter().position(|c| c.code() == f.code()));
        self.from = from.unwrap_or(0);
    }

    fn push(&mut self, c: Currency) {
        if self.count < MAX && !self.all().iter().any(|o| o.code() == c.code()) {
            self.list[self.count] = c;
            self.count += 1;
        }
    }

    pub fn all(&self) -> &[Currency] {
        &self.list[..self.count]
    }

    /// The currency on card `row`: the one the amount is in, then the others in order.
    pub fn at(&self, row: usize) -> usize {
        match row {
            0 => self.from,
            r if r <= self.from => r - 1,
            r => r,
        }
    }

    /// Rates came for every currency.
    pub fn known(&self) -> bool {
        self.all().iter().all(|c| c.rate > 0)
    }

    /// Whether there is anything to ask for: a dollar is a dollar.
    pub fn asks(&self) -> bool {
        self.all().iter().any(|c| c.code() != "USD")
    }

    /// The address of the rates: only the picked currencies, since the phone passes on 2 KiB at most.
    pub fn url(&self) -> Line<120> {
        let mut u = Line::new();
        let _ = write!(u, "https://api.frankfurter.dev/v2/rates?base=USD&quotes=");
        let mut first = true;
        for c in self.all().iter().filter(|c| c.code() != "USD") {
            let _ = write!(u, "{}{}", if first { "" } else { "," }, c.code());
            first = false;
        }
        u
    }

    /// Reads `[{"date":"2026-12-29","base":"USD","quote":"EUR","rate":0.93679},…]`. False when it has no rate at all.
    pub fn read(&mut self, body: &[u8]) -> bool {
        let Ok(body) = core::str::from_utf8(body) else { return false };
        let mut day = 0;
        for part in body.split('}') {
            let Some(rate) = field(part, "\"rate\":").and_then(decimal) else { continue };
            let quote = field(part, "\"quote\":\"").unwrap_or("");
            let Some(c) = self.list[..self.count].iter_mut().find(|c| c.code() == quote) else { continue };
            c.rate = rate;
            day = day.max(field(part, "\"date\":\"").map_or(0, date));
        }
        if day > 0 {
            self.day = day;
        }
        day > 0
    }

    /// The amount in currency `i`, in 10^-8 of it.
    fn sum(&self, i: usize) -> Option<u128> {
        let (from, to) = (self.list[self.from].rate, self.list[i].rate);
        (from > 0 && to > 0).then(|| {
            // at most 10^6 · 10^8 · 2^64: far from the end of 128 bits
            let n = u128::from(self.amount) * 100_000_000 * u128::from(to);
            (n + u128::from(from) / 2) / u128::from(from)
        })
    }

    /// "93.68 EUR", or the code alone without a rate.
    pub fn money(&self, i: usize) -> Line {
        let mut l = Line::new();
        if i == self.from {
            whole(&mut l, u128::from(self.amount));
            let _ = l.write_str(" ");
        } else if let Some(n) = self.sum(i) {
            number(&mut l, n);
            let _ = l.write_str(" ");
        }
        let _ = l.write_str(self.list[i].code());
        l
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..3].copy_from_slice(&MAGIC);
        out[3] = self.from as u8;
        out[4..8].copy_from_slice(&self.amount.to_le_bytes());
        out[8..12].copy_from_slice(&self.day.to_le_bytes());
        let mut at = HEAD;
        for c in &self.list {
            out[at..at + 8].copy_from_slice(&c.rate.to_le_bytes());
            at += 8;
        }
        for c in self.all() {
            for part in [c.code(), "|", c.name(), "\n"] {
                out[at..at + part.len()].copy_from_slice(part.as_bytes());
                at += part.len();
            }
        }
        at
    }

    /// The saved state, or a fresh one when the bytes aren't this app's.
    pub fn load(&mut self, blob: &[u8]) {
        *self = Model::EMPTY;
        let text = HEAD + MAX * 8;
        if blob.len() < text || blob[..3] != MAGIC {
            return self.set_list(b"");
        }
        let word = |at: usize| u32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]]);
        self.set_list(&blob[text..]);
        self.from = usize::from(blob[3]).min(self.count - 1);
        self.amount = word(4).min(AMOUNT_MAX);
        self.day = word(8);
        for i in 0..self.count {
            let at = HEAD + 8 * i;
            self.list[i].rate = u64::from(word(at)) | u64::from(word(at + 4)) << 32;
        }
    }
}

/// What follows `key` in `part`, up to the end of the value.
fn field<'a>(part: &'a str, key: &str) -> Option<&'a str> {
    let rest = &part[part.find(key)? + key.len()..];
    Some(rest[..rest.find(['"', ',', '}']).unwrap_or(rest.len())].trim())
}

/// A positive decimal number in [`ONE`]ths. None for anything else: a rate misread by a power of ten is worse than
/// none.
fn decimal(s: &str) -> Option<u64> {
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty() || !whole.bytes().chain(part.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = part.bytes().chain(core::iter::repeat(b'0')).take(DECIMALS);
    let n = whole.bytes().chain(digits).try_fold(0u64, |n, d| n.checked_mul(10)?.checked_add(u64::from(d - b'0')))?;
    (n > 0).then_some(n)
}

/// "2026-12-29" as 20261229, 0 when it isn't one.
fn date(s: &str) -> Day {
    let ok = s.len() == 10 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 4 | 7) { c == b'-' } else { c.is_ascii_digit() });
    if !ok {
        return 0;
    }
    s.bytes().filter(u8::is_ascii_digit).fold(0, |n, d| n * 10 + u32::from(d - b'0'))
}

/// "29 Dec".
pub fn day_text(day: Day) -> Line<16> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut l = Line::new();
    let month = MONTHS.get((day / 100 % 100).wrapping_sub(1) as usize).unwrap_or(&"");
    let _ = write!(l, "{} {month}", day % 100);
    l
}

/// "1 234 567".
fn whole<const N: usize>(l: &mut Line<N>, n: u128) {
    if n < 1000 {
        let _ = write!(l, "{n}");
    } else {
        whole(l, n / 1000);
        let _ = write!(l, " {:03}", n % 1000);
    }
}

/// A sum in 10^-8: cents up to 100 000, none above, and four digits that count below 1.
fn number<const N: usize>(l: &mut Line<N>, n: u128) {
    const UNIT: u128 = 100_000_000;
    // rounded to 10^-places
    let places = if n == 0 || n >= 100_000 * UNIT {
        0
    } else if n >= UNIT {
        2
    } else {
        let mut p = 4;
        let mut top = UNIT / 10;
        while p < 8 && n < top {
            top /= 10;
            p += 1;
        }
        p
    };
    let step = 10u128.pow(8 - places);
    let n = (n + step / 2) / step;
    let one = 10u128.pow(places);
    whole(l, n / one);
    if places > 0 {
        let _ = write!(l, ".{:0w$}", n % one, w = places as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"[{"date":"2026-12-28","base":"USD","quote":"BTC","rate":0.000020606},{"date":"2026-12-29","base":"USD","quote":"EUR","rate":0.93679},{"date":"2026-12-29","base":"USD","quote":"RUB","rate":82.14},{"date":"2026-12-29","base":"USD","quote":"IDR","rate":16790}]"#;

    fn model() -> Model {
        let mut m = Model::EMPTY;
        m.set_list("USD|US Dollar\nEUR|Euro\nRUB|Рубль\nBTC|Bitcoin\nIDR|Rupiah".as_bytes());
        assert!(!m.known());
        assert!(m.read(BODY.as_bytes()));
        m
    }

    fn money(m: &Model) -> Vec<String> {
        (0..m.count).map(|r| m.money(m.at(r)).as_str().to_string()).collect()
    }

    #[test]
    fn converts_from_any_currency() {
        let mut m = model();
        assert!(m.known());
        assert_eq!(money(&m), ["100 USD", "93.68 EUR", "8 214.00 RUB", "0.002061 BTC", "1 679 000 IDR"]);
        m.from = 2;
        // 100 / 82.14 = 1.2174, times 0.93679 = 1.1405
        assert_eq!(money(&m), ["100 RUB", "1.22 USD", "1.14 EUR", "0.00002509 BTC", "20 440.71 IDR"]);
        m.amount = AMOUNT_MAX;
        m.from = 3;
        assert_eq!(money(&m)[0], "999 999 BTC");
        assert_eq!(money(&m)[1], "48 529 505 969 USD");
        m.amount = 0;
        assert_eq!(money(&m)[1], "0 USD");
    }

    #[test]
    fn reads_only_what_it_understands() {
        assert_eq!(decimal("0.000020606"), Some(20_606_000));
        assert_eq!(decimal("16790"), Some(16_790 * ONE));
        for bad in ["", "-1", "2.06e-5", "1.2.3", ".5", "0", "0.0", "null", "99999999999999"] {
            assert_eq!(decimal(bad), None, "{bad:?}");
        }
        let mut m = model();
        let before = m.clone();
        for bad in ["", "[]", "<html>", r#"{"message":"not found"}"#, r#"[{"date":"29","quote":"EUR","rate":2}]"#] {
            assert!(!m.read(bad.as_bytes()) || m.day == before.day, "{bad}");
        }
        assert_eq!(day_text(m.day).as_str(), "29 Dec");
        assert_eq!(day_text(0).as_str(), "0 ");
    }

    #[test]
    fn a_new_list_keeps_the_rates_and_the_choice() {
        let mut m = model();
        m.from = 2;
        m.set_list("KZT|Tenge\nRUB|Ruble\nRUB|Again\nusd|x\nEUR\nTOOLONG|x\nUSD|Dollar".as_bytes());
        assert_eq!(m.all().iter().map(Currency::code).collect::<Vec<_>>(), ["KZT", "RUB", "USD"]);
        assert_eq!(m.from, 1);
        assert_eq!(money(&m), ["100 RUB", "KZT", "1.22 USD"]);
        assert!(!m.known());
        assert_eq!(m.url().as_str(), "https://api.frankfurter.dev/v2/rates?base=USD&quotes=KZT,RUB");
        m.set_list(b"\n");
        assert_eq!((m.count, m.from), (4, 0));
        // eight four-letter codes fit the address
        m.set_list(b"USDT|a\nUSDC|b\nAAVE|c\nATOM|d\nAVAX|e\nLINK|f\nHBAR|g\nMANA|h\nNEAR|i");
        assert_eq!(m.count, MAX);
        assert!(m.url().as_str().ends_with(",HBAR,MANA"));
        assert!(companion_rpc::http_get(1, m.url().as_str()).is_some());
    }

    #[test]
    fn keeps_its_state() {
        let mut m = model();
        (m.from, m.amount) = (3, 250);
        let mut blob = [0; BLOB_MAX];
        let n = m.save(&mut blob);
        let mut back = Model::EMPTY;
        back.load(&blob[..n]);
        assert!(back == m);
        back.load(b"other");
        assert_eq!((back.count, back.amount), (4, 100));
        // the longest list fits
        let long: String = (0..MAX).map(|i| format!("AAA{}|{}\n", (b'A' + i as u8) as char, "x".repeat(NAME_MAX))).collect();
        assert!(long.len() <= LIST_MAX);
        m.set_list(long.as_bytes());
        assert!(m.save(&mut blob) <= BLOB_MAX);
    }
}
