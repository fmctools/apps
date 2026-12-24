use core::fmt::{self, Write};

pub const MSG_MAX: usize = 128;
pub const LOG_CAP: usize = 48;
pub const LOG_LINE: usize = 124;

pub const LINE_H: i32 = 24;
pub const VIEW_TOP: i32 = 226;
pub const VIEW_H: i32 = 168; // 7 lines * 24 px cleanly inside 466x466 circle
pub const DETENT_PX: i32 = 16;

pub struct Line<const N: usize> {
    pub buf: [u8; N],
    pub len: usize,
}

impl<const N: usize> Line<N> {
    pub const fn new() -> Self {
        Self { buf: [0; N], len: 0 }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.bytes()).unwrap_or("")
    }
}

impl<const N: usize> Write for Line<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let avail = N.saturating_sub(self.len);
        let mut take = s.len().min(avail);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

pub struct LogRing {
    lines: [[u8; LOG_LINE]; LOG_CAP],
    lens: [u8; LOG_CAP],
    head: usize,
    count: usize,
    unsent: usize,
    rev: u32,
}

impl LogRing {
    pub const fn new() -> Self {
        Self {
            lines: [[0; LOG_LINE]; LOG_CAP],
            lens: [0; LOG_CAP],
            head: 0,
            count: 0,
            unsent: 0,
            rev: 1,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn generation(&self) -> u32 {
        self.rev
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
        self.unsent = 0;
        self.rev = self.rev.wrapping_add(1);
    }

    pub fn push(&mut self, msg: &[u8]) {
        let idx = (self.head + self.count) % LOG_CAP;
        if self.count == LOG_CAP {
            self.head = (self.head + 1) % LOG_CAP;
            self.unsent = self.unsent.min(LOG_CAP - 1);
        } else {
            self.count += 1;
        }
        let n = msg.len().min(LOG_LINE);
        self.lines[idx][..n].copy_from_slice(&msg[..n]);
        self.lens[idx] = n as u8;
        if self.unsent < self.count {
            self.unsent += 1;
        }
        self.rev = self.rev.wrapping_add(1);
    }

    pub fn replay_all(&mut self) {
        self.unsent = self.count;
    }

    #[cfg(test)]
    pub fn pending_count(&self) -> usize {
        self.unsent
    }

    pub fn peek_unsent(&self) -> Option<&[u8]> {
        if self.unsent == 0 {
            return None;
        }
        let off = self.count - self.unsent;
        let idx = (self.head + off) % LOG_CAP;
        Some(&self.lines[idx][..usize::from(self.lens[idx])])
    }

    pub fn pop_sent(&mut self) {
        if self.unsent > 0 {
            self.unsent -= 1;
        }
    }

    /// Recent line i (0 = newest)
    pub fn recent(&self, rev_idx: usize) -> Option<&str> {
        if rev_idx >= self.count {
            return None;
        }
        let off = self.count - 1 - rev_idx;
        let idx = (self.head + off) % LOG_CAP;
        let bytes = &self.lines[idx][..usize::from(self.lens[idx])];
        core::str::from_utf8(bytes).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    pub cur_px: i32,
    pub target_px: i32,
}

impl Scroll {
    pub const fn new() -> Self {
        Self { cur_px: 0, target_px: 0 }
    }

    pub fn max_px(count: usize) -> i32 {
        ((count as i32) * LINE_H - VIEW_H).max(0)
    }

    pub fn clamp(&mut self, count: usize) {
        let max = Self::max_px(count);
        self.target_px = self.target_px.clamp(0, max);
        self.cur_px = self.cur_px.clamp(0, max);
    }

    pub fn nudge(&mut self, delta: i32, count: usize) {
        if delta == 0 {
            return;
        }
        let max = Self::max_px(count);
        self.target_px = (self.target_px + delta * DETENT_PX).clamp(0, max);
    }

    pub fn on_push(&mut self, pushed: usize, count: usize) {
        if self.target_px > 0 && pushed > 0 {
            let shift = (pushed as i32) * LINE_H;
            self.target_px += shift;
            self.cur_px += shift;
        }
        self.clamp(count);
    }

    pub fn step_smooth(&mut self) -> bool {
        let diff = self.target_px - self.cur_px;
        if diff == 0 {
            return false;
        }
        let step = if diff.abs() <= 2 {
            diff
        } else {
            (diff + diff.signum()) / 2
        };
        self.cur_px += step;
        true
    }

    pub fn is_animating(&self) -> bool {
        self.cur_px != self.target_px
    }

    pub fn at_live(&self) -> bool {
        self.target_px == 0 && self.cur_px == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Ping,
    Dump,
    Clear,
    Gps(bool),
    Unknown,
}

pub fn parse_cmd(raw: &[u8]) -> Cmd {
    let Ok(s) = core::str::from_utf8(raw) else {
        return Cmd::Unknown;
    };
    let s = s.trim();
    if s == "!ping" {
        Cmd::Ping
    } else if s == "!dump" {
        Cmd::Dump
    } else if s == "!clear" {
        Cmd::Clear
    } else if let Some(arg) = s.strip_prefix("!gps ") {
        match arg.trim() {
            "1" | "on" | "true" => Cmd::Gps(true),
            "0" | "off" | "false" => Cmd::Gps(false),
            _ => Cmd::Unknown,
        }
    } else {
        Cmd::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_commands() {
        assert_eq!(parse_cmd(b"!ping"), Cmd::Ping);
        assert_eq!(parse_cmd(b"!dump"), Cmd::Dump);
        assert_eq!(parse_cmd(b"!clear"), Cmd::Clear);
        assert_eq!(parse_cmd(b"!gps 1"), Cmd::Gps(true));
        assert_eq!(parse_cmd(b"!gps off"), Cmd::Gps(false));
        assert_eq!(parse_cmd(b"!unknown"), Cmd::Unknown);
    }

    #[test]
    fn ring_buffers_and_replays() {
        let mut r = LogRing::new();
        for i in 0..(LOG_CAP + 8) {
            let mut l = Line::<32>::new();
            let _ = write!(l, "line-{i}");
            r.push(l.bytes());
        }
        assert_eq!(r.len(), LOG_CAP);
        assert_eq!(r.recent(0), Some("line-55"));
        while r.peek_unsent().is_some() {
            r.pop_sent();
        }
        assert_eq!(r.pending_count(), 0);
        r.replay_all();
        assert_eq!(r.pending_count(), LOG_CAP);
        assert_eq!(r.peek_unsent(), Some(b"line-8".as_slice()));
    }

    #[test]
    fn scroll_clamps_eases_and_preserves_history_anchor() {
        let mut s = Scroll::new();
        s.nudge(10, 20);
        assert_eq!(s.target_px, 10 * DETENT_PX);
        assert!(s.is_animating());

        let mut steps = 0;
        while s.step_smooth() {
            steps += 1;
            assert!(steps < 32);
        }
        assert_eq!(s.cur_px, s.target_px);
        assert!(!s.at_live());

        let before = s.target_px;
        s.on_push(1, 21);
        assert_eq!(s.target_px, before + LINE_H);
        assert_eq!(s.cur_px, before + LINE_H);

        s.nudge(-100, 21);
        assert_eq!(s.target_px, 0);
    }
}
