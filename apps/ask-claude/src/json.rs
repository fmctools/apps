//! Just enough JSON for a Messages API answer: walking an object's fields and an array's items, and a string's value
//! decoded (escapes, `\u` with surrogate pairs) into UTF-8. No allocation; bad input gives `None`.

fn ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// The index after the string whose opening quote is at `i`.
fn string_end(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// The index after the value that starts at `i` (whitespace skipped first).
pub fn value_end(b: &[u8], i: usize) -> Option<usize> {
    let i = ws(b, i);
    match b.get(i)? {
        b'"' => string_end(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = string_end(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// Calls `f(key, value_start)` for each field of the object at `i` (its `{`), the key raw (escapes as written).
/// `false` if it isn't a whole object.
pub fn fields(b: &[u8], i: usize, mut f: impl FnMut(&[u8], usize)) -> bool {
    let mut i = ws(b, i);
    if b.get(i) != Some(&b'{') {
        return false;
    }
    i = ws(b, i + 1);
    if b.get(i) == Some(&b'}') {
        return true;
    }
    loop {
        if b.get(i) != Some(&b'"') {
            return false;
        }
        let Some(k_end) = string_end(b, i) else { return false };
        let key = &b[i + 1..k_end - 1];
        i = ws(b, k_end);
        if b.get(i) != Some(&b':') {
            return false;
        }
        let v = ws(b, i + 1);
        let Some(v_end) = value_end(b, v) else { return false };
        f(key, v);
        i = ws(b, v_end);
        match b.get(i) {
            Some(b',') => i = ws(b, i + 1),
            Some(b'}') => return true,
            _ => return false,
        }
    }
}

/// Calls `f(item_start)` for each item of the array at `i` (its `[`). `false` if it isn't a whole array.
pub fn items(b: &[u8], i: usize, mut f: impl FnMut(usize)) -> bool {
    let mut i = ws(b, i);
    if b.get(i) != Some(&b'[') {
        return false;
    }
    i = ws(b, i + 1);
    if b.get(i) == Some(&b']') {
        return true;
    }
    loop {
        let Some(end) = value_end(b, i) else { return false };
        f(i);
        i = ws(b, end);
        match b.get(i) {
            Some(b',') => i = ws(b, i + 1),
            Some(b']') => return true,
            _ => return false,
        }
    }
}

/// The value of field `key` in the object at `i`.
pub fn get(b: &[u8], i: usize, key: &[u8]) -> Option<usize> {
    let mut at = None;
    fields(b, i, |k, v| {
        if at.is_none() && k == key {
            at = Some(v);
        }
    });
    at
}

fn hex4(b: &[u8]) -> Option<u32> {
    let s = core::str::from_utf8(b.get(..4)?).ok()?;
    u32::from_str_radix(s, 16).ok()
}

/// The string at `i` decoded into `out`; the bytes written (cut at a char boundary when `out` is full). `None` if
/// there is no string at `i`.
pub fn string(b: &[u8], i: usize, out: &mut [u8]) -> Option<usize> {
    let i = ws(b, i);
    if b.get(i) != Some(&b'"') {
        return None;
    }
    let end = string_end(b, i)? - 1;
    let mut j = i + 1;
    let mut n = 0;
    let mut put = |c: char, n: &mut usize| -> bool {
        let mut tmp = [0u8; 4];
        let s = c.encode_utf8(&mut tmp);
        if *n + s.len() > out.len() {
            return false;
        }
        out[*n..*n + s.len()].copy_from_slice(s.as_bytes());
        *n += s.len();
        true
    };
    while j < end {
        let c = b[j];
        if c != b'\\' {
            // raw UTF-8: copy one whole char
            let len = match c {
                0x00..=0x7F => 1,
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                _ => 4,
            };
            let ch = core::str::from_utf8(b.get(j..j + len)?).ok()?.chars().next()?;
            if !put(ch, &mut n) {
                break;
            }
            j += len;
            continue;
        }
        let e = *b.get(j + 1)?;
        j += 2;
        let ch = match e {
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'b' | b'f' => ' ',
            b'u' => {
                let hi = hex4(&b[j..])?;
                j += 4;
                let code = if (0xD800..0xDC00).contains(&hi) && b.get(j) == Some(&b'\\') && b.get(j + 1) == Some(&b'u') {
                    let lo = hex4(&b[j + 2..])?;
                    j += 6;
                    0x10000 + ((hi - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF)
                } else {
                    hi
                };
                char::from_u32(code).unwrap_or('?')
            }
            other => other as char,
        };
        if !put(ch, &mut n) {
            break;
        }
    }
    Some(n)
}

/// Whether the value at `i` is the string `want` (compared raw: for plain ASCII names such as `"text"`).
pub fn is_str(b: &[u8], i: usize, want: &[u8]) -> bool {
    let i = ws(b, i);
    b.get(i) == Some(&b'"') && b.get(i + 1..i + 1 + want.len()) == Some(want) && b.get(i + 1 + want.len()) == Some(&b'"')
}
