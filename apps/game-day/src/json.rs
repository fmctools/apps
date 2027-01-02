//! Just enough JSON for ESPN's small documents: the value of a key, found by text. The bodies are at most 3751
//! bytes (the phone's `http.get` limit) and their keys are known, so a scan beats a parser in a 4 KiB app.

/// Where the value of `"key":` starts, searching from `from`.
pub fn key(body: &[u8], key: &str, from: usize) -> Option<usize> {
    let k = key.as_bytes();
    let mut i = from;
    while i + k.len() + 3 <= body.len() {
        if body[i] == b'"' && body[i + 1..].starts_with(k) && body[i + 1 + k.len()] == b'"' && body[i + 2 + k.len()] == b':'
        {
            let at = i + 3 + k.len();
            let space = body[at..].iter().take_while(|c| c.is_ascii_whitespace()).count();
            return Some(at + space);
        }
        i += 1;
    }
    None
}

/// The string value of `"key":"…"` (no escapes in the values read here).
pub fn string<'a>(body: &'a [u8], k: &str, from: usize) -> Option<&'a [u8]> {
    let at = key(body, k, from)?;
    let rest = body.get(at..)?.strip_prefix(b"\"")?;
    let end = rest.iter().position(|&c| c == b'"')?;
    Some(&rest[..end])
}

/// The whole-number part of `"key":12` or `"key":12.0`.
pub fn int(body: &[u8], k: &str, from: usize) -> Option<i32> {
    let at = key(body, k, from)?;
    number(body.get(at..)?)
}

/// `true` or `false` after `"key":`.
pub fn boolean(body: &[u8], k: &str, from: usize) -> Option<bool> {
    let rest = body.get(key(body, k, from)?..)?;
    if rest.starts_with(b"true") {
        Some(true)
    } else if rest.starts_with(b"false") {
        Some(false)
    } else {
        None
    }
}

/// A leading integer, with an optional minus sign; `None` without a digit.
pub fn number(s: &[u8]) -> Option<i32> {
    let (neg, s) = match s.first() {
        Some(b'-') => (true, &s[1..]),
        _ => (false, s),
    };
    let digits = s.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let v = s[..digits].iter().fold(0i32, |v, &c| v * 10 + i32::from(c - b'0'));
    Some(if neg { -v } else { v })
}

/// Where `needle` next occurs from `from`.
pub fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values() {
        let b = br#"{"shortDetail":"Final","detail":"Final/OT","period":5,"value":21.0,"winner":true,"x":-3}"#;
        assert_eq!(string(b, "detail", 0), Some(&b"Final/OT"[..]));
        assert_eq!(string(b, "shortDetail", 0), Some(&b"Final"[..]));
        assert_eq!(int(b, "period", 0), Some(5));
        assert_eq!(int(b, "value", 0), Some(21));
        assert_eq!(int(b, "x", 0), Some(-3));
        assert_eq!(boolean(b, "winner", 0), Some(true));
        assert_eq!(int(b, "missing", 0), None);
        assert_eq!(find(b, b"period", 0), Some(44));
        // pretty-printed JSON, as some servers send it
        let p = br#"{"state": "in", "period": 2, "winner": false}"#;
        assert_eq!(string(p, "state", 0), Some(&b"in"[..]));
        assert_eq!(int(p, "period", 0), Some(2));
        assert_eq!(boolean(p, "winner", 0), Some(false));
    }
}
