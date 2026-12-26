//! Just enough JSON for the CTA's answers: the objects of an array under a key, and a field's raw value in an object.
//! It never allocates and never fails loudly: bad input gives `None` or no objects.

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// The index after the string that starts at `i` (its opening quote).
fn string_end(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// The index after the value that starts at `i`.
fn value_end(b: &[u8], i: usize) -> usize {
    match b.get(i) {
        Some(b'"') => string_end(b, i),
        Some(b'{') | Some(b'[') => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = string_end(b, j);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return j + 1;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            b.len()
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            j
        }
    }
}

/// Where the value of the first `"key":` at or after `from` starts, at any depth.
fn find_key(b: &[u8], key: &str, from: usize) -> Option<usize> {
    let k = key.as_bytes();
    let mut i = from;
    while i < b.len() {
        if b[i] == b'"' {
            let end = string_end(b, i);
            if end - i == k.len() + 2 && &b[i + 1..end - 1] == k {
                let j = skip_ws(b, end);
                if b.get(j) == Some(&b':') {
                    return Some(skip_ws(b, j + 1));
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    None
}

/// A field's raw value: a string's content without quotes, or the literal (`12`, `true`, `null`), or a whole object
/// or array. Searches at any depth, first match.
pub fn field<'a>(b: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let i = find_key(b, key, 0)?;
    let end = value_end(b, i);
    if b.get(i) == Some(&b'"') { b.get(i + 1..end.saturating_sub(1)) } else { b.get(i..end) }
}

/// A field as a number: `12`, `"12"`.
pub fn number(b: &[u8], key: &str) -> Option<i32> {
    core::str::from_utf8(field(b, key)?).ok()?.trim_ascii().parse().ok()
}

/// A field as a flag: `true`, `"1"`, `1`, `"true"`.
pub fn flag(b: &[u8], key: &str) -> bool {
    matches!(field(b, key), Some(b"1") | Some(b"true"))
}

/// The objects under `key`: each element of its array, or the object itself (the CTA's XML-to-JSON gives one
/// object where a list has one entry).
pub fn objects<'a>(b: &'a [u8], key: &str) -> Objects<'a> {
    match find_key(b, key, 0) {
        Some(i) if b.get(i) == Some(&b'[') => Objects { b, at: i + 1, end: value_end(b, i), single: false },
        Some(i) if b.get(i) == Some(&b'{') => Objects { b, at: i, end: value_end(b, i), single: true },
        _ => Objects { b, at: 0, end: 0, single: false },
    }
}

pub struct Objects<'a> {
    b: &'a [u8],
    at: usize,
    end: usize,
    single: bool,
}

impl<'a> Iterator for Objects<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        if self.single {
            self.single = false;
            let o = &self.b[self.at..self.end];
            self.at = self.end;
            return Some(o);
        }
        loop {
            self.at = skip_ws(self.b, self.at);
            if self.at >= self.end {
                return None;
            }
            match self.b[self.at] {
                b',' => self.at += 1,
                b'{' => {
                    let e = value_end(self.b, self.at).min(self.end);
                    let o = &self.b[self.at..e];
                    self.at = e;
                    return Some(o);
                }
                b']' => {
                    self.at = self.end;
                    return None;
                }
                _ => self.at = value_end(self.b, self.at),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_and_arrays() {
        let b = br#"{"a":{"eta":[{"x":"1","n":"a\"b"},{"x":2, "f": true}],"z" : null}}"#;
        let v: Vec<_> = objects(b, "eta").collect();
        assert_eq!(v.len(), 2);
        assert_eq!(field(v[0], "n"), Some(&br#"a\"b"#[..]));
        assert_eq!(number(v[0], "x"), Some(1));
        assert_eq!(number(v[1], "x"), Some(2));
        assert!(flag(v[1], "f") && !flag(v[0], "f"));
        assert_eq!(field(b, "z"), Some(&b"null"[..]));
        assert_eq!(objects(b, "none").count(), 0);
    }

    #[test]
    fn one_object_where_a_list_would_be() {
        let b = br#"{"RouteInfo":{"Route":"Clark","RouteStatus":"Bus Stop Note"}}"#;
        let v: Vec<_> = objects(b, "RouteInfo").collect();
        assert_eq!(v.len(), 1);
        assert_eq!(field(v[0], "RouteStatus"), Some(&b"Bus Stop Note"[..]));
    }

    #[test]
    fn a_cut_body_gives_what_is_whole() {
        let b = br#"{"prd":[{"a":"1"},{"a":"2"#;
        let v: Vec<_> = objects(b, "prd").collect();
        assert_eq!(number(v[0], "a"), Some(1));
        assert!(v.len() <= 2);
    }

    #[test]
    fn a_key_inside_a_string_is_not_a_key() {
        let b = br#"{"t":"\"x\":1","x":2}"#;
        assert_eq!(number(b, "x"), Some(2));
    }
}
