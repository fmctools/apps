//! Dictate's state without `Api`: saved transcripts, the `audio.transcribe` session, and what the screens show.
//!
//! One recording is `start`, ADPCM chunks, `finish`; all carry one request id. The session keeps a bounded pre-roll
//! while the phone has not acknowledged `start`, sends one message at a time (`-11` means try the same one again),
//! and joins the `finish` records only when all have arrived. History keeps the last 12 transcripts in 16 slots so a
//! new transcript can be written before the metadata that names it.

use cmf_wp2_app::Time;
use companion_rpc as rpc;

pub const HISTORY_MAX: usize = 12;
pub const PAGE_SIZE: usize = 15;
pub const BROWSER_MAX: usize = PAGE_SIZE;
pub const SLOTS: usize = 16;
pub const PREVIEW_MAX: usize = 48;
pub const NAME_MAX: usize = 48;
pub const SLOT_NAMES: [&str; SLOTS] = [
    "h00", "h01", "h02", "h03", "h04", "h05", "h06", "h07", "h08", "h09", "h0a", "h0b", "h0c",
    "h0d", "h0e", "h0f",
];

/// Samples in one ADPCM block: 3 header bytes + 117 code bytes = the 120-byte maximum of `audio.chunk`.
pub const BLOCK_SAMPLES: usize = 234;
pub const BLOCK_BYTES: usize = 120;
/// 480000 / 234 rounded down: the longest whole number of blocks the phone accepts.
pub const MAX_BLOCKS: u32 = rpc::AUDIO_SAMPLES_MAX / BLOCK_SAMPLES as u32;
pub const MAX_SAMPLES: u32 = MAX_BLOCKS * BLOCK_SAMPLES as u32;
/// Blocks held while the phone has not answered `start`: about 5.6 s of speech.
pub const PREROLL_CAP: usize = 192;
pub const START_RETRY_MS: u32 = 3_000;
pub const START_TIMEOUT_MS: u32 = 5_000;
pub const FINISH_TIMEOUT_MS: u32 = 30_000;

pub const ENTRY_BYTES: usize = 26 + PREVIEW_MAX;
pub const META_LEN: usize = 5 + HISTORY_MAX * ENTRY_BYTES;
const MAGIC: &[u8; 4] = b"DHV2";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Wall {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl Wall {
    pub const ZERO: Wall = Wall {
        year: 0,
        month: 0,
        day: 0,
        hour: 0,
        minute: 0,
    };

    pub fn from_time(t: Time) -> Wall {
        Wall {
            year: t.year,
            month: t.month,
            day: t.day,
            hour: t.hour,
            minute: t.minute,
        }
    }

    /// "2026-12-15 14:05" (16 bytes), or "--" without a clock.
    pub fn text<'a>(&self, out: &'a mut [u8; 16]) -> &'a str {
        if self.year == 0 {
            return "--";
        }
        let y = self.year.min(9999);
        out[0] = b'0' + (y / 1000) as u8;
        out[1] = b'0' + (y / 100 % 10) as u8;
        out[2] = b'0' + (y / 10 % 10) as u8;
        out[3] = b'0' + (y % 10) as u8;
        out[4] = b'-';
        out[5] = b'0' + self.month / 10;
        out[6] = b'0' + self.month % 10;
        out[7] = b'-';
        out[8] = b'0' + self.day / 10;
        out[9] = b'0' + self.day % 10;
        out[10] = b' ';
        out[11] = b'0' + self.hour / 10;
        out[12] = b'0' + self.hour % 10;
        out[13] = b':';
        out[14] = b'0' + self.minute / 10;
        out[15] = b'0' + self.minute % 10;
        core::str::from_utf8(out).unwrap_or("--")
    }
}

fn preview(text: &[u8]) -> ([u8; PREVIEW_MAX], u8) {
    let mut out = [0u8; PREVIEW_MAX];
    let mut n = 0;
    let mut started = false;
    let mut space = false;
    for ch in rpc::utf8_cut(text, PREVIEW_MAX).chars() {
        let ch = if ch.is_whitespace() { ' ' } else { ch };
        if ch == ' ' {
            if !started || space {
                continue;
            }
            space = true;
        } else {
            started = true;
            space = false;
        }
        let mut b = [0u8; 4];
        let bytes = ch.encode_utf8(&mut b).as_bytes();
        if n + bytes.len() > PREVIEW_MAX {
            break;
        }
        out[n..n + bytes.len()].copy_from_slice(bytes);
        n += bytes.len();
    }
    if space && n > 0 {
        n -= 1;
    }
    (out, n as u8)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub slot: u8,
    pub note: rpc::NoteId,
    pub wall: Wall,
    pub len: u16,
    pub name: [u8; NAME_MAX],
    pub name_len: u8,
    pub preview: [u8; PREVIEW_MAX],
    pub preview_len: u8,
}

impl Entry {
    pub const EMPTY: Entry = Entry {
        slot: 0,
        note: [0; 16],
        wall: Wall::ZERO,
        len: 0,
        name: [0; NAME_MAX],
        name_len: 0,
        preview: [0; PREVIEW_MAX],
        preview_len: 0,
    };

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }

    pub fn preview(&self) -> &str {
        core::str::from_utf8(&self.preview[..self.preview_len as usize]).unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct History {
    pub entries: [Entry; BROWSER_MAX],
    pub len: u8,
}

impl History {
    pub const fn new() -> History {
        History {
            entries: [Entry::EMPTY; BROWSER_MAX],
            len: 0,
        }
    }

    pub fn get(&self, i: usize) -> Option<Entry> {
        (i < self.len as usize).then(|| self.entries[i])
    }

    pub fn free_slot(&self) -> Option<u8> {
        let mut used = 0u16;
        for e in &self.entries[..self.len as usize] {
            used |= 1 << e.slot;
        }
        (0..SLOTS as u8).find(|&s| used & (1 << s) == 0)
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn copy_from(&mut self, other: &History) {
        let n = other.len as usize;
        self.entries[..n].copy_from_slice(&other.entries[..n]);
        self.len = other.len;
    }

    /// Writes the history with `text` first into `out`, returning the evicted slot when full.
    pub fn write_added(
        &self,
        out: &mut History,
        slot: u8,
        note: rpc::NoteId,
        wall: Wall,
        text: &[u8],
    ) -> Option<Option<u8>> {
        if slot as usize >= SLOTS
            || text.is_empty()
            || text.len() > rpc::TRANSCRIPT_MAX
            || self.free_slot() != Some(slot)
        {
            return None;
        }
        let (p, pl) = preview(text);
        let e = Entry {
            slot,
            note,
            wall,
            len: text.len() as u16,
            name: [0; NAME_MAX],
            name_len: 0,
            preview: p,
            preview_len: pl,
        };
        out.entries[0] = e;
        out.len = 1;
        let mut evicted = None;
        for entry in &self.entries[..self.len as usize] {
            if entry.note == note || out.len as usize == HISTORY_MAX {
                evicted = Some(entry.slot);
            } else {
                out.entries[out.len as usize] = *entry;
                out.len += 1;
            }
        }
        Some(evicted)
    }

    /// The history with `text` first, and the slot that fell out when it was full.
    #[cfg(test)]
    pub fn with_added(
        &self,
        slot: u8,
        note: rpc::NoteId,
        wall: Wall,
        text: &[u8],
    ) -> Option<(History, Option<u8>)> {
        let mut next = History::new();
        let evicted = self.write_added(&mut next, slot, note, wall, text)?;
        Some((next, evicted))
    }

    /// [`META_LEN`] bytes for [`cmf_wp2_app::Api::save`]; `None` if `out` is short.
    pub fn save(&self, out: &mut [u8]) -> Option<usize> {
        if out.len() < META_LEN || self.len as usize > HISTORY_MAX {
            return None;
        }
        out[..META_LEN].fill(0);
        out[..4].copy_from_slice(MAGIC);
        out[4] = self.len;
        for (i, e) in self.entries[..self.len as usize].iter().enumerate() {
            let o = &mut out[5 + i * ENTRY_BYTES..5 + (i + 1) * ENTRY_BYTES];
            o[0] = e.slot;
            o[1..3].copy_from_slice(&e.wall.year.to_le_bytes());
            o[3] = e.wall.month;
            o[4] = e.wall.day;
            o[5] = e.wall.hour;
            o[6] = e.wall.minute;
            o[7..9].copy_from_slice(&e.len.to_le_bytes());
            o[9] = e.preview_len;
            o[10..26].copy_from_slice(&e.note);
            o[26..].copy_from_slice(&e.preview);
        }
        Some(META_LEN)
    }

    pub fn load(b: &[u8]) -> History {
        if b.len() != META_LEN || &b[..4] != MAGIC || b[4] as usize > HISTORY_MAX {
            return History::new();
        }
        let mut h = History::new();
        let mut used = 0u16;
        for i in 0..b[4] as usize {
            let o = &b[5 + i * ENTRY_BYTES..5 + (i + 1) * ENTRY_BYTES];
            let slot = o[0];
            let len = u16::from_le_bytes([o[7], o[8]]);
            let pl = o[9] as usize;
            let wall = Wall {
                year: u16::from_le_bytes([o[1], o[2]]),
                month: o[3],
                day: o[4],
                hour: o[5],
                minute: o[6],
            };
            let valid = (slot as usize) < SLOTS
                && used & (1 << slot) == 0
                && len > 0
                && len as usize <= rpc::TRANSCRIPT_MAX
                && pl <= PREVIEW_MAX
                && pl <= len as usize
                && core::str::from_utf8(&o[26..26 + pl]).is_ok()
                && wall.month <= 12
                && wall.day <= 31
                && wall.hour <= 23
                && wall.minute <= 59;
            if !valid {
                return History::new();
            }
            used |= 1 << slot;
            let mut e = Entry::EMPTY;
            e.slot = slot;
            e.note.copy_from_slice(&o[10..26]);
            if h.entries[..i].iter().any(|entry| entry.note == e.note) {
                return History::new();
            }
            e.wall = wall;
            e.len = len;
            e.preview_len = pl as u8;
            e.preview[..pl].copy_from_slice(&o[26..26 + pl]);
            h.entries[i] = e;
        }
        h.len = b[4];
        h
    }
}

impl Default for History {
    fn default() -> History {
        History::new()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Recording,
    Processing,
    Result,
    Error,
    History,
    ConfirmDelete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Starting,
    Streaming,
    Ending,
    Finishing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorKind {
    None,
    Mic,
    TooShort,
    NoSpeech,
    NoPhone,
    Ask,
    Denied,
    Unavailable,
    UpdateCompanion,
    TooLarge,
    BadRequest,
    Timeout,
    Protocol,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Retry {
    None,
    Start,
    Finish,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Save {
    None,
    Pending,
    Saved,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ViewKey {
    browser_busy: bool,
    browser_failed: bool,
    browser_online: bool,
    browser_offset: u32,
    browser_total: u32,
    browser_more: bool,
    browser_len: u8,
    reading: bool,
    selected: Option<rpc::NoteId>,
    export_pending: bool,
    screen: Screen,
    phase: Phase,
    error: ErrorKind,
    retry: Retry,
    save: Save,
    history_len: u8,
    text_len: usize,
    error_back: Screen,
}

struct BlockQueue {
    blocks: [[u8; BLOCK_BYTES]; PREROLL_CAP],
    head: usize,
    len: usize,
}

impl BlockQueue {
    const fn new() -> BlockQueue {
        BlockQueue {
            blocks: [[0; BLOCK_BYTES]; PREROLL_CAP],
            head: 0,
            len: 0,
        }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn push(&mut self, block: &[u8; BLOCK_BYTES]) -> bool {
        if self.len == PREROLL_CAP {
            return false;
        }
        let at = (self.head + self.len) % PREROLL_CAP;
        self.blocks[at] = *block;
        self.len += 1;
        true
    }

    fn pop(&mut self) -> Option<[u8; BLOCK_BYTES]> {
        if self.len == 0 {
            return None;
        }
        let b = self.blocks[self.head];
        self.head = (self.head + 1) % PREROLL_CAP;
        self.len -= 1;
        Some(b)
    }
}

#[derive(Clone, Copy)]
enum Pending {
    Start,
    Chunk { seq: u16, block: [u8; BLOCK_BYTES] },
    Finish,
    Cancel,
}

pub struct Model {
    pub browser: crate::browser::Browser,
    pub reading: bool,
    pub screen: Screen,
    pub phase: Phase,
    pub history: History,
    pub error: ErrorKind,
    pub retry: Retry,
    pub save: Save,
    pub selected: Option<rpc::NoteId>,
    pub note: rpc::NoteId,
    pub export_pending: bool,
    operation: rpc::NoteId,
    pub samples: u32,
    pub text: [u8; rpc::TRANSCRIPT_MAX],
    pub text_len: usize,
    transcript: rpc::Transcript,
    queue: BlockQueue,
    pending: Option<Pending>,
    stream_id: u8,
    finish_id: u8,
    next_id: u8,
    next_seq: u16,
    released: bool,
    input_done: bool,
    stream_open: bool,
    awaiting_finish: bool,
    start_retry_at: u32,
    start_deadline: u32,
    finish_deadline: u32,
    error_back: Screen,
}

fn reached(now: u32, at: u32) -> bool {
    (now.wrapping_sub(at) as i32) >= 0
}

fn status_error(status: u8) -> ErrorKind {
    match status {
        rpc::BAD_REQUEST => ErrorKind::BadRequest,
        rpc::DENIED => ErrorKind::Denied,
        rpc::UNAVAILABLE => ErrorKind::Unavailable,
        rpc::ASK => ErrorKind::Ask,
        rpc::TOO_LARGE => ErrorKind::TooLarge,
        _ => ErrorKind::Protocol,
    }
}

fn status_retry(status: u8) -> bool {
    matches!(status, rpc::ASK | rpc::DENIED | rpc::UNAVAILABLE)
}

impl Model {
    pub const fn new() -> Model {
        Model {
            browser: crate::browser::Browser::new(),
            reading: false,
            screen: Screen::Home,
            phase: Phase::Idle,
            history: History::new(),
            error: ErrorKind::None,
            retry: Retry::None,
            save: Save::None,
            selected: None,
            note: [0; 16],
            export_pending: false,
            operation: [0; 16],
            samples: 0,
            text: [0; rpc::TRANSCRIPT_MAX],
            text_len: 0,
            transcript: rpc::Transcript::EMPTY,
            queue: BlockQueue::new(),
            pending: None,
            stream_id: 0,
            finish_id: 0,
            next_id: 0,
            next_seq: 0,
            released: false,
            input_done: false,
            stream_open: false,
            awaiting_finish: false,
            start_retry_at: 0,
            start_deadline: 0,
            finish_deadline: 0,
            error_back: Screen::Home,
        }
    }

    pub fn view_key(&self) -> ViewKey {
        ViewKey {
            browser_busy: self.browser.busy,
            browser_failed: self.browser.failed,
            browser_online: self.browser.online,
            browser_offset: self.browser.offset,
            browser_total: self.browser.total,
            browser_more: self.browser.more,
            browser_len: self.browser.history.len,
            reading: self.reading,
            selected: self.selected,
            export_pending: self.export_pending,
            screen: self.screen,
            phase: self.phase,
            error: self.error,
            retry: self.retry,
            save: self.save,
            history_len: self.history.len,
            text_len: self.text_len,
            error_back: self.error_back,
        }
    }

    pub fn load_history(&mut self, blob: &[u8]) {
        self.history = History::load(blob);
    }

    pub fn wants_capture(&self) -> bool {
        self.screen == Screen::Recording
            && !self.released
            && matches!(self.phase, Phase::Starting | Phase::Streaming)
            && self.error == ErrorKind::None
    }

    pub fn begin_recording(&mut self, now: u32) {
        self.queue.clear();
        self.transcript.clear();
        self.text_len = 0;
        self.samples = 0;
        self.next_seq = 0;
        self.released = false;
        self.input_done = false;
        self.stream_open = false;
        self.awaiting_finish = false;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.save = Save::None;
        self.screen = Screen::Recording;
        self.phase = Phase::Starting;
        self.export_pending = false;
        self.next_id = self.next_id.wrapping_add(1) & 127;
        self.stream_id = self.next_id;
        self.pending = Some(Pending::Start);
        self.start_retry_at = now.wrapping_add(START_RETRY_MS);
        self.start_deadline = now.wrapping_add(START_TIMEOUT_MS);
        self.error_back = Screen::Home;
    }

    pub fn mic_failed(&mut self) {
        self.abort_cancel(ErrorKind::Mic, true);
    }

    /// The mic's sample count; `true` when it reached the longest recording and was released by itself.
    pub fn on_samples(&mut self, n: u32) -> bool {
        if !self.wants_capture() {
            return false;
        }
        self.samples = self.samples.max(n.min(MAX_SAMPLES));
        if self.samples >= MAX_SAMPLES {
            self.released = true;
            self.screen = Screen::Processing;
            return true;
        }
        false
    }

    /// The person let go: the samples already taken still go out.
    pub fn release(&mut self) -> bool {
        if !self.wants_capture() {
            return false;
        }
        self.released = true;
        self.screen = Screen::Processing;
        true
    }

    pub fn on_block(&mut self, block: &[u8; BLOCK_BYTES]) {
        if self.input_done
            || self.awaiting_finish
            || self.error != ErrorKind::None
            || !matches!(self.phase, Phase::Starting | Phase::Streaming)
            || !matches!(self.screen, Screen::Recording | Screen::Processing)
        {
            return;
        }
        if !self.queue.push(block) {
            self.abort_cancel(ErrorKind::NoPhone, true);
        }
    }

    /// All audio has been queued: too short fails, else the stream finishes when `start` has been answered.
    pub fn input_done(&mut self) {
        if self.input_done {
            return;
        }
        self.input_done = true;
        self.released = true;
        if self.samples < rpc::AUDIO_SAMPLES_MIN {
            self.abort_cancel(ErrorKind::TooShort, true);
            return;
        }
        if self.phase == Phase::Streaming {
            self.phase = Phase::Ending;
            self.screen = Screen::Processing;
        }
    }

    /// Timers: an unanswered `start`, a `finish` that took too long.
    pub fn tick(&mut self, now: u32) {
        if self.phase == Phase::Starting && reached(now, self.start_deadline) {
            self.abort_cancel(ErrorKind::NoPhone, true);
        } else if self.phase == Phase::Finishing && reached(now, self.finish_deadline) {
            self.pending = None;
            self.phase = Phase::Idle;
            self.error = ErrorKind::Timeout;
            self.retry = Retry::Finish;
            self.error_back = Screen::Home;
            self.screen = Screen::Error;
            self.save = Save::None;
            self.awaiting_finish = true;
        }
    }

    /// The next message to send, or none; call [`Model::sent`] with `api.send`'s result.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if self.pending.is_none() {
            match self.phase {
                Phase::Starting if reached(now, self.start_deadline) => {
                    self.abort_cancel(ErrorKind::NoPhone, true);
                }
                Phase::Starting if reached(now, self.start_retry_at) => {
                    self.next_id = self.next_id.wrapping_add(1) & 127;
                    self.stream_id = self.next_id;
                    self.pending = Some(Pending::Start);
                    self.start_retry_at = now.wrapping_add(START_RETRY_MS);
                }
                Phase::Streaming | Phase::Ending if !self.queue.is_empty() => {
                    if let Some(block) = self.queue.pop() {
                        self.pending = Some(Pending::Chunk {
                            seq: self.next_seq,
                            block,
                        });
                    }
                }
                Phase::Ending => {
                    self.phase = Phase::Finishing;
                    self.transcript.clear();
                    self.awaiting_finish = true;
                    self.finish_id = self.stream_id;
                    self.finish_deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
                    self.pending = Some(Pending::Finish);
                }
                _ => {}
            }
        }
        let p = self.pending?;
        Some(match p {
            Pending::Start => rpc::audio_note_start(self.stream_id, self.selected),
            Pending::Chunk { seq, block } => rpc::audio_chunk(self.stream_id, seq, &block)
                .unwrap_or_else(|| rpc::audio_cancel(self.stream_id)),
            Pending::Finish => rpc::audio_note_finish(self.finish_id, self.operation),
            Pending::Cancel => rpc::audio_cancel(self.stream_id),
        })
    }

    /// The result of the last [`Model::poll`] message. `-11` keeps it for the next turn.
    pub fn sent(&mut self, rc: i32) {
        let Some(p) = self.pending else { return };
        if rc == -11 {
            return;
        }
        if rc != 0 {
            self.pending = None;
            if matches!(p, Pending::Cancel) {
                self.stream_open = false;
                return;
            }
            if matches!(p, Pending::Finish) {
                self.finish_retry_error(ErrorKind::NoPhone);
                return;
            }
            self.stream_open = false;
            self.queue.clear();
            self.transcript.clear();
            self.phase = Phase::Idle;
            self.error = ErrorKind::NoPhone;
            self.retry = Retry::None;
            self.error_back = Screen::Home;
            self.screen = Screen::Error;
            self.save = Save::None;
            self.awaiting_finish = false;
            self.released = true;
            self.input_done = true;
            return;
        }
        self.pending = None;
        match p {
            Pending::Start => self.stream_open = true,
            Pending::Chunk { .. } => self.next_seq = self.next_seq.wrapping_add(1),
            Pending::Finish => {}
            Pending::Cancel => self.stream_open = false,
        }
    }

    /// A message from the phone; `true` if it changed the session.
    pub fn reply(&mut self, msg: &[u8], _now: u32) -> bool {
        let Some(r) = rpc::reply(msg) else {
            return false;
        };
        let expected = if self.awaiting_finish {
            self.finish_id
        } else {
            self.stream_id
        };
        if r.id != expected {
            return false;
        }
        if self.phase == Phase::Starting {
            if r.status == rpc::OK {
                if r.total != 1 || r.index != 0 || r.record.len() != 16 {
                    self.start_error(ErrorKind::UpdateCompanion, false);
                    return true;
                }
                self.operation.copy_from_slice(r.record);
                if !self.released {
                    self.phase = Phase::Streaming;
                } else if self.samples < rpc::AUDIO_SAMPLES_MIN {
                    self.abort_cancel(ErrorKind::TooShort, true);
                } else {
                    self.phase = Phase::Ending;
                    self.screen = Screen::Processing;
                }
            } else {
                let retry = status_retry(r.status);
                let error = if r.status == rpc::BAD_REQUEST {
                    ErrorKind::UpdateCompanion
                } else {
                    status_error(r.status)
                };
                self.start_error(error, retry);
            }
            return true;
        }
        if !self.awaiting_finish || !matches!(self.phase, Phase::Finishing | Phase::Idle) {
            return false;
        }
        if r.status != rpc::OK {
            let kind = status_error(r.status);
            if status_retry(r.status) {
                self.finish_retry_error(kind);
            } else {
                self.finish_hard_error(kind);
            }
            return true;
        }
        if r.total == 0 {
            self.finish_hard_error(ErrorKind::NoSpeech);
            return true;
        }
        let record = if r.index == 0 {
            if r.total < 2 || r.record.len() != 17 || r.record[0] > 1 {
                self.protocol_error();
                return true;
            }
            self.export_pending = r.record[0] == 1;
            self.note.copy_from_slice(&r.record[1..]);
            if self.note != self.selected.unwrap_or(self.operation) {
                self.protocol_error();
                return true;
            }
            &[][..]
        } else {
            r.record
        };
        if !self.transcript.put(r.index, r.total, record) {
            self.protocol_error();
            return true;
        }
        if self.transcript.complete() {
            let n = match self.transcript.text(&mut self.text) {
                Some(s) => s.len(),
                None => {
                    self.protocol_error();
                    return true;
                }
            };
            self.text_len = n;
            self.phase = Phase::Idle;
            self.awaiting_finish = false;
            self.stream_open = false;
            self.queue.clear();
            self.error = ErrorKind::None;
            self.retry = Retry::None;
            self.error_back = Screen::Home;
            self.screen = Screen::Result;
            self.save = Save::Pending;
            self.released = true;
            self.input_done = true;
        }
        true
    }

    pub fn retry(&mut self, now: u32) -> bool {
        match self.retry {
            Retry::Finish if self.awaiting_finish => {
                self.transcript.clear();
                self.next_id = self.next_id.wrapping_add(1) & 127;
                self.finish_id = self.next_id;
                self.phase = Phase::Finishing;
                self.finish_deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
                self.pending = Some(Pending::Finish);
                self.retry = Retry::None;
                self.error = ErrorKind::None;
                self.screen = Screen::Processing;
                self.save = Save::None;
                true
            }
            Retry::Start if !self.queue.is_empty() && self.samples >= rpc::AUDIO_SAMPLES_MIN => {
                self.next_id = self.next_id.wrapping_add(1) & 127;
                self.stream_id = self.next_id;
                self.pending = Some(Pending::Start);
                self.start_retry_at = now.wrapping_add(START_RETRY_MS);
                self.start_deadline = now.wrapping_add(START_TIMEOUT_MS);
                self.phase = Phase::Starting;
                self.retry = Retry::None;
                self.error = ErrorKind::None;
                self.screen = Screen::Processing;
                self.released = true;
                self.input_done = true;
                self.stream_open = false;
                true
            }
            _ => false,
        }
    }

    pub fn can_retry(&self) -> bool {
        self.retry != Retry::None
    }

    pub fn error_back(&self) -> Screen {
        self.error_back
    }

    /// Leave the error screen: back to Home or the history it came from.
    pub fn dismiss_error(&mut self) -> bool {
        if self.screen != Screen::Error || self.retry != Retry::None {
            return false;
        }
        self.screen = self.error_back;
        self.error = ErrorKind::None;
        self.error_back = Screen::Home;
        true
    }

    pub fn new_note(&mut self) {
        self.reading = false;
        self.selected = None;
        self.text_len = 0;
    }

    pub fn visible_history(&self) -> &History {
        if self.browser.online {
            &self.browser.history
        } else {
            &self.history
        }
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        let note = self.selected?;
        self.visible_history().entries[..self.visible_history().len as usize]
            .iter()
            .find(|entry| entry.note == note)
    }

    pub fn open_history(&mut self) {
        self.screen = Screen::History;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
    }

    #[cfg(test)]
    pub fn select_note(&mut self, index: usize) -> Option<Entry> {
        let entry = self.history.get(index)?;
        self.selected = Some(entry.note);
        self.screen = Screen::Home;
        self.text_len = 0;
        Some(entry)
    }

    /// The watch's back: a cancel to send best effort when a stream may still be open.
    pub fn abandon(&mut self) -> Option<rpc::Msg> {
        self.reading = false;
        self.browser.busy = false;
        let cancel = self.stream_open.then(|| rpc::audio_cancel(self.stream_id));
        self.phase = Phase::Idle;
        self.screen = Screen::Home;
        self.pending = None;
        self.stream_open = false;
        self.awaiting_finish = false;
        self.released = true;
        self.input_done = true;
        self.queue.clear();
        self.transcript.clear();
        self.text_len = 0;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.save = Save::None;
        self.error_back = Screen::Home;
        cancel
    }

    /// How long the loop may wait before [`Model::tick`] or [`Model::poll`] has work.
    pub fn wait(&self, now: u32) -> u32 {
        if self.pending.is_some() {
            return 5;
        }
        let mut w = u32::MAX;
        if self.phase == Phase::Starting {
            w = w.min((self.start_retry_at.wrapping_sub(now) as i32).max(0) as u32);
            w = w.min((self.start_deadline.wrapping_sub(now) as i32).max(0) as u32);
        }
        if self.phase == Phase::Finishing {
            w = w.min((self.finish_deadline.wrapping_sub(now) as i32).max(0) as u32);
        }
        if self.phase == Phase::Ending
            || (self.screen == Screen::Recording && !self.queue.is_empty())
        {
            w = 0;
        }
        if self.screen == Screen::Recording {
            w = w.min(20);
        }
        w
    }

    fn start_error(&mut self, kind: ErrorKind, retry: bool) {
        self.phase = Phase::Idle;
        self.pending = None;
        self.stream_open = false;
        self.awaiting_finish = false;
        self.released = true;
        self.input_done = true;
        self.error = kind;
        self.retry = if retry { Retry::Start } else { Retry::None };
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
        if !retry {
            self.queue.clear();
            self.transcript.clear();
        }
    }

    fn finish_retry_error(&mut self, kind: ErrorKind) {
        self.phase = Phase::Idle;
        self.pending = None;
        self.stream_open = true;
        self.awaiting_finish = true;
        self.released = true;
        self.input_done = true;
        self.queue.clear();
        self.transcript.clear();
        self.error = kind;
        self.retry = Retry::Finish;
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
    }

    fn finish_hard_error(&mut self, kind: ErrorKind) {
        let cancel = self.stream_open && kind == ErrorKind::Protocol;
        self.phase = Phase::Idle;
        self.pending = cancel.then_some(Pending::Cancel);
        self.stream_open = false;
        self.awaiting_finish = false;
        self.released = true;
        self.input_done = true;
        self.queue.clear();
        self.transcript.clear();
        self.error = kind;
        self.retry = Retry::None;
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
    }

    fn protocol_error(&mut self) {
        self.finish_hard_error(ErrorKind::Protocol);
    }

    fn abort_cancel(&mut self, kind: ErrorKind, clear_queue: bool) {
        let cancel = self.stream_open;
        self.phase = Phase::Idle;
        self.pending = cancel.then_some(Pending::Cancel);
        self.stream_open = false;
        self.awaiting_finish = false;
        self.released = true;
        self.input_done = true;
        if clear_queue {
            self.queue.clear();
        }
        self.transcript.clear();
        self.error = kind;
        self.retry = Retry::None;
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
