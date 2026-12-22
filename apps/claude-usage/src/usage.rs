//! What the computer publishes and what the screen says about it, without `Api`. The body is the status line's
//! `rate_limits` with the time it was seen, see `claude-usage.sh`:
//!
//! ```json
//! {"at":1766400000,"five_hour":{"used_percentage":42.5,"resets_at":1766410800},"seven_day":{...}}
//! ```
//!
//! Every byte is untrusted: what can't be read is `None`, and a missing window is a dash.

use core::fmt::Write;

/// A short text built in place; what doesn't fit is cut.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Line {
    buf: [u8; 32],
    len: usize,
}

impl Line {
    pub fn new(a: core::fmt::Arguments) -> Line {
        let mut l = Line { buf: [0; 32], len: 0 };
        let _ = l.write_fmt(a);
        l
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for b in s.bytes().filter(u8::is_ascii) {
            if self.len < self.buf.len() {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        Ok(())
    }
}

/// One limit: how much of it is used, and when it starts over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Window {
    /// 0-100.
    pub used: u8,
    /// Unix seconds.
    pub resets: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Usage {
    /// Unix seconds the computer saw these numbers.
    pub at: u32,
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

/// What follows `"key":` in `b`, spaces skipped.
fn after<'a>(b: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let k = key.as_bytes();
    let at = b.windows(k.len() + 2).position(|w| w[0] == b'"' && w[k.len() + 1] == b'"' && &w[1..=k.len()] == k)?;
    b[at + k.len() + 2..].trim_ascii_start().strip_prefix(b":").map(<[u8]>::trim_ascii_start)
}

/// The non-negative number `key` has in `b`, rounded down. `None` for anything else, and for one cut off by the end.
fn number(b: &[u8], key: &str) -> Option<u32> {
    let v = after(b, key)?;
    let n = v.iter().position(|c| !c.is_ascii_digit())?;
    if n == 0 {
        return None;
    }
    v[..n].iter().try_fold(0u32, |a, c| a.checked_mul(10)?.checked_add((c - b'0') as u32))
}

fn window(b: &[u8], key: &str) -> Option<Window> {
    let v = after(b, key)?.strip_prefix(b"{")?;
    let v = &v[..=v.iter().position(|&c| c == b'}')?];
    Some(Window { used: number(v, "used_percentage")?.min(100) as u8, resets: number(v, "resets_at")? })
}

pub fn parse(b: &[u8]) -> Option<Usage> {
    let u = Usage { at: number(b, "at")?, five_hour: window(b, "five_hour"), seven_day: window(b, "seven_day") };
    (u.five_hour.is_some() || u.seven_day.is_some()).then_some(u)
}

/// The watch's clock.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Clock {
    /// Unix seconds, in whole minutes.
    pub unix: i64,
}

impl Clock {
    /// From the wall clock and its offset in minutes. `None` with an offset no place on earth has (`i16::MIN`: never synced).
    pub fn new(y: i32, m: u32, d: u32, hour: u32, minute: u32, offset: i32) -> Option<Clock> {
        let y = if m <= 2 { y - 1 } else { y };
        let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
        let doy = (153 * ((m as i32 + 9) % 12) + 2) / 5 + d as i32 - 1;
        let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
        let wall = days as i64 * 1440 + (hour * 60 + minute) as i64;
        (offset.abs() <= 14 * 60).then_some(Clock { unix: (wall - offset as i64) * 60 })
    }
}

/// A limit as shown: its percent, `None` when unknown, and the line under its name.
pub fn shown(w: Option<Window>, clock: Option<Clock>) -> (Option<u8>, Line) {
    let Some(w) = w else { return (None, Line::new(format_args!("No data"))) };
    let Some(c) = clock else { return (Some(w.used), Line::new(format_args!(""))) };
    let left = w.resets as i64 - c.unix;
    if left <= 0 {
        // over: nothing is used until the computer says otherwise
        return (Some(0), Line::new(format_args!("Has reset")));
    }
    // the clock has whole minutes
    let m = (left + 59) / 60;
    (Some(w.used), match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, m) => Line::new(format_args!("Resets in {m}m")),
        (0, h, m) => Line::new(format_args!("Resets in {h}h {m}m")),
        (d, h, _) => Line::new(format_args!("Resets in {d}d {h}h")),
    })
}

/// How old the numbers are.
pub fn age(u: &Usage, clock: Option<Clock>) -> Line {
    let Some(c) = clock else { return Line::new(format_args!("")) };
    match (c.unix - u.at as i64) / 60 {
        ..1 => Line::new(format_args!("Updated just now")), // the computer's clock may be ahead
        m @ 1..60 => Line::new(format_args!("Updated {m}m ago")),
        m @ 60..1440 => Line::new(format_args!("Updated {}h ago", m / 60)),
        m => Line::new(format_args!("Updated {}d ago", m / 1440)),
    }
}

/// The cache in the app's storage: magic, version, then `at` and used and resets of both windows (used 255: none).
pub const BLOB: usize = 3 + 4 + 2 * 5;

pub fn save(u: &Usage) -> [u8; BLOB] {
    let mut b = [0; BLOB];
    b[..3].copy_from_slice(b"CU\x01");
    b[3..7].copy_from_slice(&u.at.to_le_bytes());
    for (w, o) in [u.five_hour, u.seven_day].iter().zip(b[7..].chunks_exact_mut(5)) {
        o[0] = w.map_or(255, |w| w.used);
        o[1..].copy_from_slice(&w.map_or(0, |w| w.resets).to_le_bytes());
    }
    b
}

pub fn load(b: &[u8]) -> Option<Usage> {
    let b: &[u8; BLOB] = b.try_into().ok()?;
    let le = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let w = |i: usize| (b[i] <= 100).then(|| Window { used: b[i], resets: le(i + 1) });
    (&b[..3] == b"CU\x01").then(|| Usage { at: le(3), five_hour: w(7), seven_day: w(12) })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    const BODY: &[u8] = br#"{"at":1766400000,"five_hour":{"used_percentage":42.9,"resets_at":1766410800},"seven_day":{"used_percentage":18,"resets_at":1766700000}}"#;
    // 2025-12-22 10:40 UTC, 13:40 at +3
    const NOW: Clock = Clock { unix: 1_766_400_000 };

    #[test]
    fn reads_what_the_script_writes() {
        let u = parse(BODY).unwrap();
        assert_eq!(u.at, 1_766_400_000);
        assert_eq!(u.five_hour, Some(Window { used: 42, resets: 1_766_410_800 }));
        assert_eq!(u.seven_day, Some(Window { used: 18, resets: 1_766_700_000 }));
        // spaces and another order, as a formatter leaves it; one window only
        let u = parse(b"{\n \"seven_day\" : { \"resets_at\": 5, \"used_percentage\": 100.0 },\n \"at\" : 7 }").unwrap();
        assert_eq!((u.at, u.five_hour, u.seven_day), (7, None, Some(Window { used: 100, resets: 5 })));
    }

    #[test]
    fn anything_else_is_none() {
        for cut in 0..BODY.len() {
            // a cut body gives nothing, or the windows that came whole
            if let Some(u) = parse(&BODY[..cut]) {
                assert_eq!(u.five_hour, parse(BODY).unwrap().five_hour);
            }
        }
        for b in [&b""[..], b"{}", b"<html>", b"{\"at\":1}", b"{\"at\":1,\"five_hour\":null}",
            b"{\"at\":1,\"five_hour\":{\"used_percentage\":-4,\"resets_at\":1}}",
            b"{\"at\":99999999999,\"five_hour\":{\"used_percentage\":4,\"resets_at\":1}}"] {
            assert_eq!(parse(b), None);
        }
        assert_eq!(parse(b"{\"at\":1,\"five_hour\":{\"used_percentage\":250,\"resets_at\":1}}").unwrap().five_hour.unwrap().used, 100);
    }

    #[test]
    fn the_wall_clock_as_unix_time() {
        assert_eq!(Clock::new(2025, 12, 22, 13, 40, 180), Some(NOW));
        assert_eq!(Clock::new(2024, 2, 29, 0, 0, 0).unwrap().unix, 1_709_164_800);
        assert_eq!(Clock::new(2025, 12, 22, 13, 40, i16::MIN as i32), None);
    }

    #[test]
    fn times_and_a_window_that_is_over() {
        let u = parse(BODY).unwrap();
        let of = |w, c| { let (p, l) = shown(w, c); (p, std::string::String::from(l.as_str())) };
        assert_eq!(of(u.five_hour, Some(NOW)), (Some(42), "Resets in 3h 0m".into()));
        assert_eq!(of(u.seven_day, Some(NOW)), (Some(18), "Resets in 3d 11h".into()));
        assert_eq!(of(u.five_hour, Some(Clock { unix: 1_766_410_800 })), (Some(0), "Has reset".into()));
        assert_eq!(of(u.five_hour, Some(Clock { unix: 1_766_410_799 })), (Some(42), "Resets in 1m".into()));
        assert_eq!(of(u.five_hour, None), (Some(42), "".into()));
        assert_eq!(of(None, Some(NOW)), (None, "No data".into()));
        for (s, text) in [(-90, "just now"), (59, "just now"), (60, "1m ago"), (3_599, "59m ago"), (3_600, "1h ago"), (90_000, "1d ago")] {
            let l = age(&u, Some(Clock { unix: u.at as i64 + s }));
            assert_eq!(l.as_str().strip_prefix("Updated "), Some(text));
        }
    }

    #[test]
    fn the_cache_comes_back() {
        let u = parse(BODY).unwrap();
        assert_eq!(load(&save(&u)), Some(u));
        let half = Usage { seven_day: None, ..u };
        assert_eq!(load(&save(&half)), Some(half));
        assert_eq!(load(&[0; BLOB]), None);
        assert_eq!(load(b"CU\x01"), None);
    }
}
