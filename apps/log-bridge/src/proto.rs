use core::fmt::{self, Write};

#[allow(dead_code)]
pub const MSG_MAX: usize = 128;
pub const LOG_CAP: usize = 48;
pub const LOG_LINE: usize = 124;
pub const VIEW_LOGS: usize = 16;
pub const DIAG_LEN: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Diag {
    pub gps_state: [u8; 6],
    pub gps_snr_cnt: u32,
    pub gps_snr_nz: u8,
    pub gps_snr_max: u8,
    pub gps_fix: u8,
    pub gps_sats: u8,
    pub gps_ttff_s: u16,
    pub flags: u8,
    pub p62_nonzero: u8,
}

impl Diag {
    pub fn from_bytes(b: &[u8; DIAG_LEN]) -> Self {
        Self {
            gps_state: [b[0], b[1], b[2], b[3], b[4], b[5]],
            gps_snr_cnt: u32::from_le_bytes([b[6], b[7], b[8], b[9]]),
            gps_snr_nz: b[10],
            gps_snr_max: b[11],
            gps_fix: b[12],
            gps_sats: b[13],
            gps_ttff_s: u16::from_le_bytes([b[14], b[15]]),
            flags: b[16],
            p62_nonzero: b[17],
        }
    }

    pub fn ble_connected(&self) -> bool {
        self.flags & (1 << 0) != 0
    }

    pub fn phone_linked(&self) -> bool {
        self.flags & (1 << 1) != 0
    }

    pub fn host_listening(&self) -> bool {
        self.flags & (1 << 2) != 0
    }
}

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
}

impl LogRing {
    pub const fn new() -> Self {
        Self {
            lines: [[0; LOG_LINE]; LOG_CAP],
            lens: [0; LOG_CAP],
            head: 0,
            count: 0,
            unsent: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
        self.unsent = 0;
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

pub fn mode_name(m: u8) -> &'static str {
    match m {
        0 => "OFF",
        1 => "Nrm",
        2 => "EPO",
        3 => "FW",
        4 => "M4",
        5 => "M5",
        _ => "Unk",
    }
}

pub fn rc_text(rc: i32) -> &'static str {
    match rc {
        0 => "OK",
        -1 => "NoPerm",
        -11 => "Busy",
        -22 => "OldLoader",
        -95 => "NoSup",
        -107 => "NoBLE",
        _ => "Err",
    }
}

/// Split a wire log line into `(title, body)` for two-line `look::fact` display.
pub fn split_log_entry(raw: &str) -> (&str, &str) {
    let trimmed = raw.trim();
    let Some(first_sp) = trimmed.find(' ') else {
        return (trimmed, "");
    };
    let rest = trimmed[first_sp + 1..].trim_start();
    if rest.starts_with("t=") {
        if let Some(second_sp) = rest.find(' ') {
            let cut = first_sp + 1 + second_sp;
            return (trimmed[..cut].trim_end(), trimmed[cut + 1..].trim_start());
        }
    }
    (&trimmed[..first_sp], rest)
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
    fn split_log_entry_formats_fact_pairs() {
        assert_eq!(
            split_log_entry("BOOT t=1 st=[0,1,1,0,0,0] rc=0 evt=0"),
            ("BOOT t=1", "st=[0,1,1,0,0,0] rc=0 evt=0")
        );
        assert_eq!(split_log_entry("CMD ping"), ("CMD", "ping"));
        assert_eq!(split_log_entry("PONG"), ("PONG", ""));
    }

    #[test]
    fn decodes_diag_payload() {
        let mut raw = [0u8; DIAG_LEN];
        raw[..6].copy_from_slice(&[0, 1, 1, 0, 0, 0]);
        raw[6..10].copy_from_slice(&12u32.to_le_bytes());
        raw[10] = 3;
        raw[11] = 38;
        raw[12] = 1;
        raw[13] = 7;
        raw[14..16].copy_from_slice(&15u16.to_le_bytes());
        raw[16] = 0b101;
        raw[17] = 1;
        let d = Diag::from_bytes(&raw);
        assert_eq!(d.gps_state, [0, 1, 1, 0, 0, 0]);
        assert_eq!((d.gps_snr_cnt, d.gps_snr_nz, d.gps_snr_max), (12, 3, 38));
        assert_eq!((d.gps_fix, d.gps_sats, d.gps_ttff_s), (1, 7, 15));
        assert!(d.ble_connected());
        assert!(!d.phone_linked());
        assert!(d.host_listening());
        assert_eq!(d.p62_nonzero, 1);
    }
}
