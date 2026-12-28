//! Numbers out of a web server's JSON body, without floats, a heap or a JSON parser: find `"key":`, read the number
//! after it into fixed point. Every byte is untrusted: nothing here indexes past a slice or panics, and anything odd
//! is `None`.
//!
//! Prices are ×`10^SCALE_DIGITS` (cents), changes are hundredths of a percent (`65` = 0.65 %).

/// Prices are fixed point in cents: multiply by `10^SCALE_DIGITS` (2 decimals).
pub const SCALE_DIGITS: i32 = 2;

/// The significant digits kept of a number; more are rounded off (10^18 still fits an `i64`).
const MAX_DIGITS: u32 = 18;

/// `10^n` for `n` in 0..=18.
fn pow10(n: u32) -> i64 {
    10i64.pow(n.min(18))
}

/// `a / b` rounded half away from zero, `b` > 0.
pub fn div_round(a: i64, b: i64) -> i64 {
    let (q, r) = (a / b, a % b);
    if r.unsigned_abs() * 2 >= b.unsigned_abs() { q + a.signum() } else { q }
}

/// The JSON number at the start of `b` (after spaces), times `10^digits`, rounded half away from zero. `None` if
/// there is no number, it doesn't end (a cut body), or it doesn't fit an `i64`.
///
/// Also accepts a JSON string containing a number (`"210.55"`), which tastytrade uses.
pub fn number(b: &[u8], digits: i32) -> Option<i64> {
    let mut i = 0;
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    let quoted = b.get(i) == Some(&b'"');
    if quoted {
        i += 1;
        while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
            i += 1;
        }
    }
    let neg = b.get(i) == Some(&b'-');
    if neg {
        i += 1;
    }
    let (mut mant, mut exp, mut kept, mut seen) = (0i64, 0i32, 0u32, false);
    // the integer part
    while let Some(c) = b.get(i).filter(|c| c.is_ascii_digit()) {
        seen = true;
        if kept < MAX_DIGITS {
            mant = mant * 10 + (c - b'0') as i64;
            if mant != 0 {
                kept += 1;
            }
        } else {
            exp = exp.saturating_add(1);
        }
        i += 1;
    }
    if !seen {
        return None;
    }
    // the fraction
    if b.get(i) == Some(&b'.') {
        i += 1;
        let mut frac = false;
        while let Some(c) = b.get(i).filter(|c| c.is_ascii_digit()) {
            frac = true;
            if kept < MAX_DIGITS {
                mant = mant * 10 + (c - b'0') as i64;
                exp -= 1;
                if mant != 0 {
                    kept += 1;
                }
            }
            i += 1;
        }
        if !frac {
            return None;
        }
    }
    // the exponent
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        let eneg = b.get(i) == Some(&b'-');
        if matches!(b.get(i), Some(b'-' | b'+')) {
            i += 1;
        }
        let (mut e, mut any) = (0i32, false);
        while let Some(c) = b.get(i).filter(|c| c.is_ascii_digit()) {
            any = true;
            e = (e * 10 + (c - b'0') as i32).min(1000);
            i += 1;
        }
        if !any {
            return None;
        }
        exp = exp.saturating_add(if eneg { -e } else { e });
    }
    if quoted {
        while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
            i += 1;
        }
        if b.get(i) != Some(&b'"') {
            return None;
        }
        i += 1;
    }
    // a number runs to a delimiter; one at the very end may have been cut
    if !matches!(b.get(i), Some(b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n')) {
        return None;
    }
    let shift = exp.saturating_add(digits);
    let v = if mant == 0 {
        0
    } else if shift >= 0 {
        if shift > MAX_DIGITS as i32 {
            return None;
        }
        mant.checked_mul(pow10(shift as u32))?
    } else if shift < -(MAX_DIGITS as i32) {
        0
    } else {
        div_round(mant, pow10((-shift) as u32))
    };
    Some(if neg { -v } else { v })
}

/// Where the value of `"key":` starts in `b` (the first such key), past the colon and any spaces.
pub fn value_at(b: &[u8], key: &[u8]) -> Option<usize> {
    let n = key.len();
    let mut i = 0;
    while i + n + 2 <= b.len() {
        if b[i] == b'"' && &b[i + 1..i + 1 + n] == key && b[i + 1 + n] == b'"' {
            let mut j = i + n + 2;
            while b.get(j).is_some_and(|c| c.is_ascii_whitespace()) {
                j += 1;
            }
            if b.get(j) == Some(&b':') {
                j += 1;
                while b.get(j).is_some_and(|c| c.is_ascii_whitespace()) {
                    j += 1;
                }
                return Some(j);
            }
        }
        i += 1;
    }
    None
}

/// The number of `"key":` in `b`, ×`10^digits`.
pub fn field(b: &[u8], key: &[u8], digits: i32) -> Option<i64> {
    number(b.get(value_at(b, key)?..)?, digits)
}

/// The change from `prev` to `price` (both in cents) in hundredths of a percent.
pub fn change(price: i64, prev: i64) -> Option<i32> {
    if prev <= 0 {
        return None;
    }
    let d = price.checked_sub(prev)?.checked_mul(10_000)?;
    i32::try_from(div_round(d, prev)).ok()
}

/// A hundredths-of-a-percent field, `None` if it doesn't fit.
fn percent(b: &[u8], key: &[u8]) -> Option<i32> {
    i32::try_from(field(b, key, 2)?).ok()
}

/// Everything a quote needs out of a price response.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Parsed {
    /// Price in cents.
    pub price: i64,
    /// Change since previous close in cents, if given.
    pub change: Option<i64>,
    /// Change in hundredths of a percent, if given.
    pub pct: Option<i32>,
    /// Minute of the day (0..1440) in the exchange's timezone, if given.
    pub exchange_min: Option<u16>,
}

/// Yahoo Finance's chart (`/v8/finance/chart/<symbol>?range=1d&interval=1d`): `meta.regularMarketPrice`,
/// `regularMarketChange`, `regularMarketChangePercent`, `regularMarketTime` and `gmtoffset`.
pub fn yahoo(b: &[u8]) -> Option<Parsed> {
    let price = field(b, b"regularMarketPrice", SCALE_DIGITS).filter(|&p| p > 0)?;
    let change = field(b, b"regularMarketChange", SCALE_DIGITS).or_else(|| {
        field(b, b"chartPreviousClose", SCALE_DIGITS).map(|prev| price - prev)
    });
    let pct = percent(b, b"regularMarketChangePercent").or_else(|| {
        field(b, b"chartPreviousClose", SCALE_DIGITS).and_then(|prev| self::change(price, prev))
    });
    let exchange_min = match (field(b, b"regularMarketTime", 0), field(b, b"gmtoffset", 0)) {
        (Some(t), Some(off)) => Some(((t + off).div_euclid(60).rem_euclid(1440)) as u16),
        _ => None,
    };
    Some(Parsed { price, change, pct, exchange_min })
}

/// Alpaca's `/v2/stocks/{symbol}/trades/latest?feed=iex` (`trade.p`), with a fallback to the mid of
/// `quotes/latest` (`quote.ap` and `quote.bp`).
pub fn alpaca(b: &[u8]) -> Option<Parsed> {
    let price = field(b, b"p", SCALE_DIGITS)
        .filter(|&p| p > 0)
        .or_else(|| {
            let ask = field(b, b"ap", SCALE_DIGITS)?;
            let bid = field(b, b"bp", SCALE_DIGITS)?;
            Some(div_round(ask.checked_add(bid)?, 2))
        })
        .filter(|&p| p > 0)?;
    Some(Parsed { price, change: None, pct: None, exchange_min: None })
}

/// tastytrade's `/market-data/by-type?equity=<SYM>`: numbers are JSON strings (`"210.55"`). We take `last`/`mid`/`mark`
/// for price and `prev-close` for change/%.
pub fn tasty(b: &[u8]) -> Option<Parsed> {
    let price = [b"last".as_slice(), b"mid", b"mark", b"bid", b"ask"]
        .into_iter()
        .find_map(|k| field(b, k, SCALE_DIGITS).filter(|&p| p > 0))?;
    let prev = field(b, b"prev-close", SCALE_DIGITS).filter(|&p| p > 0);
    let change = prev.map(|p| price - p);
    let pct = prev.and_then(|p| self::change(price, p));
    Some(Parsed { price, change, pct, exchange_min: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_into_fixed_point() {
        assert_eq!(number(b"345.67,", 2), Some(34_567));
        assert_eq!(number(b"0.946}", 2), Some(95));
        assert_eq!(number(b"-18000,", 0), Some(-18_000));
        assert_eq!(number(b"1.7306e2,", 2), Some(17_306));
        assert_eq!(number(b"1234", 2), None); // cut body
        assert_eq!(number(b"oops", 2), None);
        // tastytrade quotes numbers as JSON strings
        assert_eq!(number(br#""210.55","#, 2), Some(21_055));
        assert_eq!(number(br#""-0.25"}"#, 2), Some(-25));
    }

    #[test]
    fn yahoo_chart() {
        let body = br#"{"chart":{"result":[{"meta":{"regularMarketTime":1798135201,"gmtoffset":-18000,"regularMarketPrice":345.67,"regularMarketChangePercent":0.946,"regularMarketChange":3.1,"chartPreviousClose":342.43}}]}}"#;
        let p = yahoo(body).unwrap();
        assert_eq!(p.price, 34_567);
        assert_eq!(p.change, Some(310));
        assert_eq!(p.pct, Some(95));
        assert_eq!(p.exchange_min, Some(13 * 60)); // 18:00 UTC = 13:00 EST
    }

    #[test]
    fn alpaca_trade_and_quote() {
        let trade = br#"{"symbol":"AAPL","trade":{"t":"2026-12-24T21:00:00Z","p":345.67,"s":100}}"#;
        let p = alpaca(trade).unwrap();
        assert_eq!(p.price, 34_567);
        assert_eq!(p.pct, None);
        let quote = br#"{"symbol":"AAPL","quote":{"ap":345.70,"bp":345.64}}"#;
        assert_eq!(alpaca(quote).unwrap().price, 34_567);
    }

    #[test]
    fn tasty_market_data() {
        let body = br#"{"data":{"items":[{"symbol":"AAPL","instrument-type":"Equity","updated-at":"2026-12-27T21:00:00Z","bid":"210.55","ask":"210.60","mid":"210.575","mark":"210.55","last":"210.511","last-mkt":"211.21","open":"208.693","prev-close":"210.14"}]},"pagination":null}"#;
        let p = tasty(body).unwrap();
        assert_eq!(p.price, 21_051); // last
        assert_eq!(p.change, Some(37)); // 210.51 - 210.14 = 0.37
        assert_eq!(p.pct, Some(18)); // ~0.18%
        assert_eq!(p.exchange_min, None);
    }

    #[test]
    fn bad_bodies_are_none() {
        assert!(yahoo(b"{}").is_none());
        assert!(yahoo(br#"{"meta":{"regularMarketPrice":0}}"#).is_none());
        assert!(alpaca(b"not json").is_none());
        assert!(tasty(br#"{"data":{"items":[]}}"#).is_none());
    }
}
