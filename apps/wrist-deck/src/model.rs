//! Pure logic of wrist-deck: the host protocol, deck pages, pad hit-testing and the saved cache.
//! Protocol: implemented by `host/deck.py`. Messages are `"d1" + kind + seq + body` host -> app and
//! `"d1" + kind + body` app -> host, at most 128 bytes.

use cmf_wp2_ui::text::clip;

pub const MAGIC: &[u8; 2] = b"d1";
pub const MAX_PAGES: usize = 8;
pub const PADS: usize = 4;
pub const TITLE_MAX: usize = 16;
pub const LABEL_MAX: usize = 12;
pub const RESULT_MAX: usize = 48;
#[cfg(test)]
pub const MSG_MAX: usize = 128;

/// Top-left, top-right, bottom-left, bottom-right: 2 x 2 pads inside the round panel.
pub const PAD_RECTS: [(i16, i16, u16, u16); PADS] =
    [(80, 84, 152, 152), (234, 84, 152, 152), (80, 240, 152, 152), (234, 240, 152, 152)];

/// The pad under a screen point, if any.
pub fn pad_at(x: i16, y: i16) -> Option<u8> {
    PAD_RECTS.iter().position(|&(px, py, w, h)| {
        x >= px && x < px + w as i16 && y >= py && y < py + h as i16
    }).map(|i| i as u8)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pad {
    color: u8,
    len: u8,
    label: [u8; LABEL_MAX],
}

impl Pad {
    pub const EMPTY: Pad = Pad { color: 0, len: 0, label: [0; LABEL_MAX] };

    pub fn label(&self) -> &str {
        core::str::from_utf8(&self.label[..self.len as usize]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn color(&self) -> u8 {
        self.color
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Page {
    title_len: u8,
    title: [u8; TITLE_MAX],
    pads: [Pad; PADS],
}

impl Page {
    pub const EMPTY: Page = Page { title_len: 0, title: [0; TITLE_MAX], pads: [Pad::EMPTY; PADS] };

    pub fn title(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len as usize]).unwrap_or("")
    }

    pub fn pad(&self, i: usize) -> Pad {
        self.pads[i]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AckStatus {
    Running,
    Ok,
    Fail,
}

impl AckStatus {
    fn parse(b: u8) -> Option<AckStatus> {
        match b {
            0 => Some(AckStatus::Running),
            1 => Some(AckStatus::Ok),
            2 => Some(AckStatus::Fail),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AckText {
    len: u8,
    bytes: [u8; RESULT_MAX],
}

impl AckText {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }
}

/// What one host message did to the deck.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Ignored,
    /// Sequence gap: the caller sends READY and fetches the current page again.
    Resync,
    Meta,
    Page(u8),
    Ack { req: u8, page: u8, pad: u8, status: AckStatus, text: AckText },
}

/// Rate limit for crown steps: a fast turn arrives as several `CROWN` events; allow one page per cooldown.
#[derive(Clone, Copy, Debug)]
pub struct CrownGate {
    last: Option<u32>,
}

impl CrownGate {
    pub const COOLDOWN_MS: u32 = 500;

    pub const fn new() -> CrownGate {
        CrownGate { last: None }
    }

    /// True for a non-zero crown step once per `COOLDOWN_MS` (timestamps wrap).
    pub fn ready(&mut self, now: u32, delta: i16) -> bool {
        if delta == 0 {
            return false;
        }
        if let Some(last) = self.last {
            if (now.wrapping_sub(last) as i32) < Self::COOLDOWN_MS as i32 {
                return false;
            }
        }
        self.last = Some(now);
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct State {
    pub pages: [Page; MAX_PAGES],
    pub page_count: u8,
    pub generation: u8,
    pub loaded: u8,
    pub current: u8,
    pub initialized: bool,
    last_seq: Option<u8>,
}

impl State {
    pub const fn new() -> State {
        State {
            pages: [Page::EMPTY; MAX_PAGES],
            page_count: 0,
            generation: 0,
            loaded: 0,
            current: 0,
            initialized: false,
            last_seq: None,
        }
    }

    pub fn current_page(&self) -> Option<&Page> {
        let p = self.current as usize;
        (p < self.page_count as usize).then_some(&self.pages[p])
    }

    pub fn current_loaded(&self) -> bool {
        self.current < self.page_count && self.loaded & (1 << self.current) != 0
    }

    /// Turn the crown; wraps both ways. True if the page changed (or was set).
    pub fn turn(&mut self, delta: i16) -> bool {
        if self.page_count == 0 || delta == 0 {
            return false;
        }
        let n = self.page_count as i32;
        let step = if delta > 0 { 1 } else { -1 };
        let next = (self.current as i32 + step).rem_euclid(n) as u8;
        let changed = next != self.current;
        self.current = next;
        changed
    }

    /// Apply one host message (host -> app). Malformed or foreign messages are ignored.
    pub fn apply(&mut self, data: &[u8]) -> Outcome {
        if data.len() < 4 || &data[..2] != MAGIC {
            return Outcome::Ignored;
        }
        let kind = data[2];
        let seq = data[3];
        if let Some(last) = self.last_seq {
            if seq != last.wrapping_add(1) {
                self.last_seq = Some(seq);
                return Outcome::Resync;
            }
        }
        self.last_seq = Some(seq);

        match kind {
            b'M' => self.apply_meta(data),
            b'P' => self.apply_page(data),
            b'A' => self.apply_ack(data),
            _ => Outcome::Ignored,
        }
    }

    fn apply_meta(&mut self, data: &[u8]) -> Outcome {
        if data.len() != 6 {
            return Outcome::Ignored;
        }
        let (generation, pages) = (data[4], data[5]);
        if pages as usize > MAX_PAGES {
            return Outcome::Ignored;
        }
        let changed = self.generation != generation;
        if changed {
            self.loaded = 0;
            self.pages = [Page::EMPTY; MAX_PAGES];
            self.current = 0;
        }
        self.initialized = true;
        self.generation = generation;
        self.page_count = pages;
        let valid = if pages == 0 { 0 } else { (1u16 << pages) - 1 } as u8;
        self.loaded &= valid;
        if self.current >= pages {
            self.current = 0;
        }
        Outcome::Meta
    }

    fn apply_page(&mut self, data: &[u8]) -> Outcome {
        // magic, kind, seq, generation, page, title len, title, 4 x (colour, label len, label)
        if data.len() < 7 || !self.initialized {
            return Outcome::Ignored;
        }
        let (generation, page, title_len) = (data[4], data[5], data[6] as usize);
        if generation != self.generation || page >= self.page_count || title_len > TITLE_MAX {
            return Outcome::Ignored;
        }
        let mut at = 7;
        let end = at + title_len;
        if end > data.len() || core::str::from_utf8(&data[at..end]).is_err() {
            return Outcome::Ignored;
        }
        let mut p = Page::EMPTY;
        p.title_len = title_len as u8;
        p.title[..title_len].copy_from_slice(&data[at..end]);
        at = end;
        for pad in &mut p.pads {
            if at + 2 > data.len() {
                return Outcome::Ignored;
            }
            let color = data[at];
            let len = data[at + 1] as usize;
            at += 2;
            if color >= 8 || len > LABEL_MAX || at + len > data.len()
                || core::str::from_utf8(&data[at..at + len]).is_err()
            {
                return Outcome::Ignored;
            }
            pad.color = color;
            pad.len = len as u8;
            pad.label[..len].copy_from_slice(&data[at..at + len]);
            at += len;
        }
        if at != data.len() {
            return Outcome::Ignored;
        }
        self.pages[page as usize] = p;
        self.loaded |= 1 << page;
        Outcome::Page(page)
    }

    fn apply_ack(&mut self, data: &[u8]) -> Outcome {
        // magic, kind, seq, req, page, pad, status, text len, text
        if data.len() < 9 {
            return Outcome::Ignored;
        }
        let (req, page, pad, st, len) = (data[4], data[5], data[6], data[7], data[8] as usize);
        let Some(status) = AckStatus::parse(st) else {
            return Outcome::Ignored;
        };
        if len > RESULT_MAX || data.len() != 9 + len || core::str::from_utf8(&data[9..]).is_err() {
            return Outcome::Ignored;
        }
        let mut text = AckText { len: len as u8, bytes: [0; RESULT_MAX] };
        text.bytes[..len].copy_from_slice(&data[9..]);
        Outcome::Ack { req, page, pad, status, text }
    }

    /// Serialise the shown deck into `out` (<= 1024 B); 0 if it does not fit.
    pub fn save_blob(&self, out: &mut [u8]) -> usize {
        let n = self.page_count as usize;
        if n > MAX_PAGES {
            return 0;
        }
        // size check first: fixed fields + variable labels
        let mut need = 7;
        for i in 0..n {
            need += 1 + self.pages[i].title_len as usize;
            for pad in &self.pages[i].pads {
                need += 2 + pad.len as usize;
            }
        }
        if need > out.len() {
            return 0;
        }
        out[0] = b'D';
        out[1] = b'1';
        out[2] = 1;
        out[3] = self.page_count;
        out[4] = self.generation;
        out[5] = self.current;
        out[6] = self.loaded;
        let mut at = 7;
        for i in 0..n {
            let p = &self.pages[i];
            let tl = p.title_len as usize;
            out[at] = p.title_len;
            at += 1;
            out[at..at + tl].copy_from_slice(&p.title[..tl]);
            at += tl;
            for pad in &p.pads {
                let ll = pad.len as usize;
                out[at] = pad.color;
                out[at + 1] = pad.len;
                at += 2;
                out[at..at + ll].copy_from_slice(&pad.label[..ll]);
                at += ll;
            }
        }
        at
    }

    /// Restore a saved deck; None for anything malformed. The restored state still waits for the host.
    pub fn from_blob(data: &[u8]) -> Option<State> {
        if data.len() < 7 || &data[..2] != b"D1" || data[2] != 1 {
            return None;
        }
        let pages = data[3];
        if pages as usize > MAX_PAGES {
            return None;
        }
        let (generation, current, loaded) = (data[4], data[5], data[6]);
        let valid = if pages == 0 { 0 } else { (1u16 << pages) - 1 } as u8;
        if loaded & !valid != 0 || (pages > 0 && current >= pages) || (pages == 0 && current != 0) {
            return None;
        }
        let mut state = State::new();
        state.page_count = pages;
        state.generation = generation;
        state.current = current;
        state.loaded = loaded;
        let mut at = 7;
        for i in 0..pages as usize {
            if at >= data.len() {
                return None;
            }
            let tl = data[at] as usize;
            at += 1;
            if tl > TITLE_MAX || at + tl > data.len() || core::str::from_utf8(&data[at..at + tl]).is_err() {
                return None;
            }
            let mut p = Page::EMPTY;
            p.title_len = tl as u8;
            p.title[..tl].copy_from_slice(&data[at..at + tl]);
            at += tl;
            for pad in &mut p.pads {
                if at + 2 > data.len() {
                    return None;
                }
                let (color, len) = (data[at], data[at + 1] as usize);
                at += 2;
                if color >= 8 || len > LABEL_MAX || at + len > data.len()
                    || core::str::from_utf8(&data[at..at + len]).is_err()
                {
                    return None;
                }
                pad.color = color;
                pad.len = len as u8;
                pad.label[..len].copy_from_slice(&data[at..at + len]);
                at += len;
            }
            state.pages[i] = p;
        }
        if at != data.len() {
            return None;
        }
        Some(state)
    }
}

/// App -> host: hello / refresh (asks for META and then the current page).
pub fn ready_msg() -> &'static [u8] {
    b"d1R"
}

/// App -> host: send the definition of `page`.
pub fn get_page_msg(page: u8) -> [u8; 4] {
    [b'd', b'1', b'G', page]
}

/// App -> host: fire the pad. `req` is echoed in the ACK.
pub fn fire_msg(req: u8, page: u8, pad: u8, generation: u8) -> [u8; 7] {
    [b'd', b'1', b'X', req, page, pad, generation]
}

/// Keep a title/label/result printable and bounded for the watch's Inter font.
pub fn printable(s: &str, max_chars: usize) -> &str {
    clip(s.trim(), max_chars).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn meta(seq: u8, generation: u8, pages: u8) -> Vec<u8> {
        Vec::from([b'd', b'1', b'M', seq, generation, pages])
    }

    fn page_msg(seq: u8, generation: u8, page: u8, title: &str, pads: &[(&str, u8)]) -> Vec<u8> {
        let mut m = Vec::from([b'd', b'1', b'P', seq, generation, page, title.len() as u8]);
        m.extend(title.bytes());
        for i in 0..PADS {
            let (label, color) = pads.get(i).copied().unwrap_or(("", 0));
            m.push(color);
            m.push(label.len() as u8);
            m.extend(label.bytes());
        }
        m
    }

    fn ack(seq: u8, req: u8, page: u8, pad: u8, status: u8, text: &str) -> Vec<u8> {
        let mut m = Vec::from([b'd', b'1', b'A', seq, req, page, pad, status, text.len() as u8]);
        m.extend(text.bytes());
        m
    }

    #[test]
    fn parses_meta_page_and_ack() {
        let mut s = State::new();
        assert_eq!(s.apply(b"hello"), Outcome::Ignored);
        assert_eq!(s.apply(&meta(1, 7, 2)), Outcome::Meta);
        assert!(s.initialized && s.generation == 7 && s.page_count == 2 && s.page_count != 0);
        assert!(!s.current_loaded());
        let p = page_msg(2, 7, 0, "MEDIA", &[("PLAY", 0), ("NEXT", 1), ("MUTE", 3), ("", 0)]);
        assert!(p.len() <= MSG_MAX);
        assert_eq!(s.apply(&p), Outcome::Page(0));
        assert!(s.current_loaded());
        let page = s.current_page().unwrap();
        assert_eq!(page.title(), "MEDIA");
        assert_eq!(page.pad(0).label(), "PLAY");
        assert_eq!(page.pad(1).color(), 1);
        assert!(page.pad(3).is_empty());
        let a = ack(3, 9, 0, 1, 1, "OK");
        match s.apply(&a) {
            Outcome::Ack { req: 9, page: 0, pad: 1, status: AckStatus::Ok, text } => assert_eq!(text.as_str(), "OK"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sequence_gap_asks_to_resync() {
        let mut s = State::new();
        assert_eq!(s.apply(&meta(5, 1, 1)), Outcome::Meta);
        assert_eq!(s.apply(&page_msg(8, 1, 0, "A", &[])), Outcome::Resync);
        // the following message is accepted again after the gap was noticed
        assert_eq!(s.apply(&page_msg(9, 1, 0, "A", &[("GO", 2)])), Outcome::Page(0));
    }

    #[test]
    fn rejects_malformed_and_wrong_generation() {
        let mut s = State::new();
        assert_eq!(s.apply(&meta(1, 5, 1)), Outcome::Meta);
        assert_eq!(s.apply(&meta(2, 5, 9)), Outcome::Ignored);
        // wrong generation, overlong title, truncated pad and trailing junk are all ignored
        let bad_page = page_msg(3, 4, 0, "A", &[("GO", 1)]);
        assert_eq!(s.apply(&bad_page), Outcome::Ignored);
        let mut long_title = page_msg(4, 5, 0, "01234567890123456", &[]);
        long_title[6] = 17;
        assert_eq!(s.apply(&long_title), Outcome::Ignored);
        let mut short = page_msg(5, 5, 0, "A", &[]);
        short.truncate(short.len() - 1);
        assert_eq!(s.apply(&short), Outcome::Ignored);
        let mut junk = page_msg(6, 5, 0, "A", &[]);
        junk.push(0);
        assert_eq!(s.apply(&junk), Outcome::Ignored);
        // a bad status/truncated/dangling ACK is rejected too
        let mut bad_ack = ack(7, 1, 0, 0, 3, "x");
        assert_eq!(s.apply(&bad_ack), Outcome::Ignored);
        bad_ack = ack(8, 1, 0, 0, 1, "x");
        bad_ack[8] = 2;
        assert_eq!(s.apply(&bad_ack), Outcome::Ignored);
    }

    #[test]
    fn generation_change_clears_pages_but_same_generation_keeps_them() {
        let mut s = State::new();
        assert_eq!(s.apply(&meta(1, 2, 2)), Outcome::Meta);
        assert_eq!(s.apply(&page_msg(2, 2, 1, "B", &[("ONE", 0)])), Outcome::Page(1));
        s.current = 1;
        assert_eq!(s.apply(&meta(3, 2, 2)), Outcome::Meta);
        assert!(s.current_loaded());
        assert_eq!(s.current_page().unwrap().pad(0).label(), "ONE");
        assert_eq!(s.apply(&meta(4, 3, 1)), Outcome::Meta);
        assert!(!s.current_loaded() && s.current == 0 && s.generation == 3);
        assert_eq!(s.apply(&meta(5, 3, 0)), Outcome::Meta);
        assert_eq!(s.current_page(), None);
        assert!(!s.turn(1));
    }

    #[test]
    fn crown_gate_rate_limits_fast_turns() {
        let mut g = CrownGate::new();
        assert!(!g.ready(0, 0));
        assert!(g.ready(100, 1));
        assert!(!g.ready(200, 1));
        assert!(!g.ready(599, -1));
        assert!(g.ready(600, -1));
        assert!(!g.ready(1099, 1));
        assert!(g.ready(1100, 1));
        let mut w = CrownGate::new();
        assert!(w.ready(u32::MAX - 100, 1));
        assert!(!w.ready(50, 1));
        assert!(w.ready(400, 1));
    }

    #[test]
    fn crown_turns_and_wraps_both_ways() {
        let mut s = State::new();
        assert_eq!(s.apply(&meta(1, 1, 3)), Outcome::Meta);
        assert!(!s.turn(0));
        assert_eq!(s.current, 0);
        assert!(s.turn(1));
        assert_eq!(s.current, 1);
        assert!(s.turn(-1));
        assert_eq!(s.current, 0);
        assert!(s.turn(-1));
        assert_eq!(s.current, 2);
        assert!(s.turn(1));
        assert_eq!(s.current, 0);
    }

    #[test]
    fn hit_test_finds_the_four_pads_and_outside() {
        assert_eq!(pad_at(81, 85), Some(0));
        assert_eq!(pad_at(240, 100), Some(1));
        assert_eq!(pad_at(100, 300), Some(2));
        assert_eq!(pad_at(300, 380), Some(3));
        assert_eq!(pad_at(233, 233), None);
        assert_eq!(pad_at(10, 10), None);
        assert_eq!(pad_at(79, 84), None);
        // all pad corners stay inside the round panel
        for &(x, y, w, h) in &PAD_RECTS {
            for (cx, cy) in [(x, y), (x + w as i16 - 1, y), (x, y + h as i16 - 1), (x + w as i16 - 1, y + h as i16 - 1)] {
                let (dx, dy) = (cx as i32 - 233, cy as i32 - 233);
                assert!(dx * dx + dy * dy < 233 * 233, "corner ({cx},{cy}) outside the circle");
            }
        }
    }

    #[test]
    fn storage_round_trip_and_bad_blobs() {
        let mut s = State::new();
        assert_eq!(s.apply(&meta(1, 9, 2)), Outcome::Meta);
        assert_eq!(s.apply(&page_msg(2, 9, 0, "MEDIA", &[("PLAY", 1), ("NEXT", 2)])), Outcome::Page(0));
        assert_eq!(s.apply(&page_msg(3, 9, 1, "DESK", &[("LOCK", 4)])), Outcome::Page(1));
        s.current = 1;
        let mut blob = [0u8; 1024];
        let n = s.save_blob(&mut blob);
        assert!(n > 7 && n <= 1024);
        let r = State::from_blob(&blob[..n]).expect("loads");
        assert_eq!(r.page_count, 2);
        assert_eq!(r.generation, 9);
        assert_eq!(r.current, 1);
        assert_eq!(r.loaded, 3);
        assert!(!r.initialized);
        assert_eq!(r.pages[0].title(), "MEDIA");
        assert_eq!(r.pages[0].pad(1).label(), "NEXT");
        assert_eq!(r.pages[1].pad(0).color(), 4);
        assert!(State::from_blob(b"nope").is_none());
        assert!(State::from_blob(&blob[..n - 1]).is_none());
        let mut bad = blob;
        bad[0] = b'X';
        assert!(State::from_blob(&bad[..n]).is_none());
        let mut bad = blob;
        bad[3] = 9;
        assert!(State::from_blob(&bad[..n]).is_none());
        // tiny output buffer: save refuses instead of overflowing
        let mut tiny = [0u8; 8];
        assert_eq!(s.save_blob(&mut tiny), 0);
        // a saved deck stays visible and is kept when the host reports the same generation
        let mut r = State::from_blob(&blob[..n]).expect("load");
        assert_eq!(r.apply(&meta(9, 9, 2)), Outcome::Meta);
        assert!(r.current_loaded());
        assert_eq!(r.current_page().unwrap().title(), "DESK");
        // a different generation drops the old pages
        assert_eq!(r.apply(&meta(10, 10, 2)), Outcome::Meta);
        assert!(!r.current_loaded());
        assert_eq!(r.current, 0);
        assert_eq!(r.pages[0].title(), "");
    }

    #[test]
    fn outgoing_messages_are_bounded() {
        assert_eq!(ready_msg(), b"d1R");
        assert_eq!(get_page_msg(3), *b"d1G\x03");
        assert_eq!(fire_msg(7, 2, 3, 5), *b"d1X\x07\x02\x03\x05");
        let mut s = State::new();
        let _ = s.apply(&meta(1, 1, 1));
        let p = page_msg(2, 1, 0, "1234567890123456", &[("123456789012", 7); 4]);
        assert!(p.len() <= MSG_MAX, "page message is {} bytes", p.len());
        let a = ack(3, 1, 0, 0, 1, &"x".repeat(RESULT_MAX));
        assert!(a.len() <= MSG_MAX);
    }
}
