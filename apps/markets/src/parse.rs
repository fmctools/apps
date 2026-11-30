//! Numbers out of a web server's JSON body, without floats, a heap or a JSON parser: find `"key":`, read the number
//! after it into fixed point. Every byte is untrusted: nothing here indexes past a slice or panics, and anything odd
//! is `None`.
//!
//! Prices are ×[`SCALE`] (4 decimals), changes are hundredths of a percent (`65` = 0.65 %).

/// Fixed point of a price: 4 decimals.
pub const SCALE: i64 = 10_000;
pub const SCALE_DIGITS: i32 = 4;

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
pub fn number(b: &[u8], digits: i32) -> Option<i64> {
    let mut i = 0;
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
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

/// The change from `prev` to `price` (both ×[`SCALE`]) in hundredths of a percent; `None` without a usable `prev`.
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

/// A quote: its price ×[`SCALE`] and its change, when the source gave one.
pub type Parsed = (i64, Option<i32>);

/// Yahoo Finance's chart (`/v8/finance/chart/<symbol>?range=1d&interval=1d`): `meta.regularMarketPrice`, the change
/// from `meta.chartPreviousClose`, else `meta.regularMarketChangePercent`.
pub fn yahoo(b: &[u8]) -> Option<Parsed> {
    let price = field(b, b"regularMarketPrice", SCALE_DIGITS).filter(|&p| p > 0)?;
    let ch = field(b, b"chartPreviousClose", SCALE_DIGITS)
        .and_then(|prev| change(price, prev))
        .or_else(|| percent(b, b"regularMarketChangePercent"));
    Some((price, ch))
}

/// CoinGecko's `/simple/price?ids=…&vs_currencies=usd&include_24hr_change=true`: the coin `id`'s object, `usd` and
/// `usd_24h_change`.
pub fn coingecko(b: &[u8], id: &[u8]) -> Option<Parsed> {
    let at = value_at(b, id)?;
    let obj = b.get(at..)?;
    if obj.first() != Some(&b'{') {
        return None;
    }
    let obj = &obj[..=obj.iter().position(|&c| c == b'}')?];
    let price = field(obj, b"usd", SCALE_DIGITS).filter(|&p| p > 0)?;
    Some((price, percent(obj, b"usd_24h_change")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GSPC: &[u8] = include_bytes!("fixtures/yahoo-gspc.json");
    const FTSE: &[u8] = include_bytes!("fixtures/yahoo-ftse.json");
    const CG: &[u8] = include_bytes!("fixtures/coingecko.json");

    #[test]
    fn numbers_into_fixed_point() {
        assert_eq!(number(b"7344.73,", 4), Some(73_447_300));
        assert_eq!(number(b"7344.73}", 2), Some(734_473));
        assert_eq!(number(b" 58893}", 0), Some(58_893));
        assert_eq!(number(b"-0.7024911061174398,", 2), Some(-70));
        assert_eq!(number(b"0.647,", 2), Some(65)); // half away from zero
        assert_eq!(number(b"-0.645,", 2), Some(-65));
        assert_eq!(number(b"0.644,", 2), Some(64));
        assert_eq!(number(b"0,", 4), Some(0));
        assert_eq!(number(b"-0.0001,", 2), Some(0));
        assert_eq!(number(b"1.5e3,", 0), Some(1500));
        assert_eq!(number(b"1.5E-2,", 4), Some(150));
        assert_eq!(number(b"2e+2]", 0), Some(200));
        assert_eq!(number(b"1e-30,", 4), Some(0));
        assert_eq!(number(b"123456789012345678901234,", 0), None); // past i64
        assert_eq!(number(b"99999999999999.9999,", 4), Some(999_999_999_999_999_999));
        // more digits than kept: the rest only rounds away
        assert_eq!(number(b"0.12345678901234567890123,", 4), Some(1235));
    }

    #[test]
    fn garbage_is_none() {
        for b in [&b""[..], b"-", b"abc,", b".5,", b"1.,", b"1e,", b"--1,", b"null,", b"\"7\",", b"1e999999999999,"] {
            assert_eq!(number(b, 4), None, "{:?}", core::str::from_utf8(b));
        }
        // cut: no delimiter after the number
        assert_eq!(number(b"7344.7", 4), None);
    }

    #[test]
    fn keys_need_quotes_and_colon() {
        let b = br#"{"chartPreviousClose":1,"previousClose" : 2, "usd_24h_change":3,"usd":4}"#;
        assert_eq!(field(b, b"previousClose", 0), Some(2));
        assert_eq!(field(b, b"usd", 0), Some(4));
        assert_eq!(field(b, b"missing", 0), None);
        assert_eq!(value_at(b"\"k\"", b"k"), None);
        assert_eq!(field(b"{\"k\":", b"k", 0), None);
    }

    #[test]
    fn yahoo_fixture() {
        assert_eq!(yahoo(GSPC), Some((73_447_300, Some(65))));
        // FTSE: 10695.16 from 10698.81 is -0.0341 %
        assert_eq!(yahoo(FTSE), Some((106_951_600, Some(-3))));
        // without the previous close the server's percent stands in
        let b = br#"{"regularMarketPrice":100.5,"regularMarketChangePercent":-1.234}"#;
        assert_eq!(yahoo(b), Some((1_005_000, Some(-123))));
        assert_eq!(yahoo(br#"{"regularMarketPrice":100.5}"#), Some((1_005_000, None)));
        assert_eq!(yahoo(br#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#), None);
        assert_eq!(yahoo(br#"{"regularMarketPrice":-3,"x":1}"#), None);
    }

    #[test]
    fn coingecko_fixture() {
        assert_eq!(coingecko(CG, b"bitcoin"), Some((591_050_000, Some(-27))));
        assert_eq!(coingecko(CG, b"ethereum"), Some((16_560_800, Some(138))));
        assert_eq!(coingecko(CG, b"solana"), Some((717_800, Some(215))));
        assert_eq!(coingecko(CG, b"dogecoin"), None);
        // a coin's key looked up in its own object only
        let b = br#"{"bitcoin":{"usd":1},"solana":{"usd":2,"usd_24h_change":5}}"#;
        assert_eq!(coingecko(b, b"bitcoin"), Some((10_000, None)));
        assert_eq!(coingecko(br#"{"bitcoin":5}"#, b"bitcoin"), None);
        assert_eq!(coingecko(br#"{"bitcoin":{"usd":5"#, b"bitcoin"), None); // cut
    }

    #[test]
    fn every_cut_of_a_body_is_safe() {
        for b in [GSPC, FTSE, CG] {
            for n in 0..b.len() {
                let _ = yahoo(&b[..n]);
                let _ = coingecko(&b[..n], b"solana");
            }
        }
        // a cut before the price's delimiter never gives a wrong price
        let at = value_at(GSPC, b"regularMarketPrice").unwrap();
        assert_eq!(yahoo(&GSPC[..at + 6]), None);
    }

    #[test]
    fn change_from_previous_close() {
        assert_eq!(change(73_447_300, 72_974_900), Some(65));
        assert_eq!(change(100 * SCALE, 100 * SCALE), Some(0));
        assert_eq!(change(50 * SCALE, 100 * SCALE), Some(-5000));
        assert_eq!(change(300 * SCALE, 100 * SCALE), Some(20000));
        assert_eq!(change(1, 0), None);
        assert_eq!(change(1, -5), None);
        assert_eq!(change(i64::MAX, 1), None);
    }
}
