//! Dictate's state without `Api`: transcript history, speech operations, document saves and the screens.

use cmf_wp2_app::Time;
use companion_rpc as rpc;

pub const HISTORY_MAX: usize = 15;
pub const PAGE_SIZE: usize = 15;
pub const BROWSER_MAX: usize = PAGE_SIZE;
pub const SLOTS: usize = 16;
pub const PREVIEW_MAX: usize = rpc::DOC_PREVIEW_MAX;
pub const NAME_MAX: usize = rpc::DOC_NAME_MAX;
pub const SLOT_NAMES: [&str; SLOTS] = [
    "h00", "h01", "h02", "h03", "h04", "h05", "h06", "h07", "h08", "h09", "h0a", "h0b", "h0c",
    "h0d", "h0e", "h0f",
];

pub const BLOCK_SAMPLES: usize = 234;
pub const BLOCK_BYTES: usize = 120;
pub const MAX_BLOCKS: u32 = rpc::AUDIO_SAMPLES_MAX / BLOCK_SAMPLES as u32;
pub const MAX_SAMPLES: u32 = MAX_BLOCKS * BLOCK_SAMPLES as u32;
pub const PREROLL_CAP: usize = 192;
pub const START_RETRY_MS: u32 = 3_000;
pub const START_TIMEOUT_MS: u32 = 5_000;
pub const FINISH_TIMEOUT_MS: u32 = 30_000;
pub const RESULT_POLL_MS: u32 = 500;
pub const SAVE_TIMEOUT_MS: u32 = 15_000;
pub const PENDING_RETRY_MS: u32 = 1_000;
pub const PENDING_RETRIES: u8 = 10;

const META_HEAD: usize = 9;
const ENTRY_BYTES: usize = 1 + 16 + 4 + 6 + 2 + 1 + 1 + NAME_MAX + PREVIEW_MAX;
pub const META_LEN: usize = META_HEAD + HISTORY_MAX * ENTRY_BYTES;
const MAGIC: &[u8; 4] = b"DHV3";
const MAGIC_V2: &[u8; 4] = b"DHV2";
const ENTRY_BYTES_V2: usize = 26 + PREVIEW_MAX;
const META_LEN_V2: usize = 5 + 12 * ENTRY_BYTES_V2;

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

fn month_name(m: u8) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

fn push(out: &mut [u8], at: &mut usize, b: &[u8]) -> bool {
    let Some(o) = out.get_mut(*at..*at + b.len()) else {
        return false;
    };
    o.copy_from_slice(b);
    *at += b.len();
    true
}

fn push_u32(out: &mut [u8], at: &mut usize, mut n: u32, min_digits: usize) -> bool {
    let mut b = [0u8; 10];
    let mut i = b.len();
    loop {
        i -= 1;
        b[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 && b.len() - i >= min_digits {
            break;
        }
    }
    push(out, at, &b[i..])
}

fn format_title(n: u32, out: &mut [u8]) -> Option<usize> {
    let mut at = 0;
    if !push(out, &mut at, b"Dictate #") || !push_u32(out, &mut at, n, 1) {
        return None;
    }
    Some(at)
}

fn format_file_name(n: u32, out: &mut [u8; rpc::DOC_NAME_INPUT_MAX]) -> Option<usize> {
    let mut at = 0;
    if !push(out, &mut at, b"Dictate #")
        || !push_u32(out, &mut at, n, 1)
        || !push(out, &mut at, b".md")
    {
        return None;
    }
    Some(at)
}

fn push_date(wall: Wall, out: &mut [u8], at: &mut usize) -> bool {
    if wall.year == 0 || !(1..=12).contains(&wall.month) || !(1..=31).contains(&wall.day) {
        return push(out, at, b"## Unknown date\n");
    }
    let month = month_name(wall.month);
    push(out, at, b"## ")
        && push(out, at, month.as_bytes())
        && push(out, at, b" ")
        && push_u32(out, at, wall.day as u32, 1)
        && push(out, at, b", ")
        && push_u32(out, at, wall.year as u32, 4)
        && push(out, at, b"\n")
}

fn build_new_content(title: &[u8], wall: Wall, text: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut at = 0;
    if !push(out, &mut at, b"# ")
        || !push(out, &mut at, title)
        || !push(out, &mut at, b"\n\n")
        || !push_date(wall, out, &mut at)
        || !push(out, &mut at, b"\n")
        || !push(out, &mut at, text)
    {
        return None;
    }
    if !text.ends_with(b"\n") && !push(out, &mut at, b"\n") {
        return None;
    }
    Some(at)
}

fn build_append_content(wall: Wall, text: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut at = 0;
    if !push(out, &mut at, b"\n\n") || !push_date(wall, out, &mut at) || !push(out, &mut at, b"\n") || !push(out, &mut at, text) {
        return None;
    }
    if !text.ends_with(b"\n") && !push(out, &mut at, b"\n") {
        return None;
    }
    Some(at)
}

fn note_number(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("Dictate #").or_else(|| name.strip_prefix("Dicate #"))?;
    let digits: &str = rest.split(|c: char| !c.is_ascii_digit()).next()?;
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

fn is_local_cache_doc(doc: rpc::DocumentId) -> bool {
    doc[..15] == [0; 15]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub slot: u8,
    pub doc: rpc::DocumentId,
    pub revision: u32,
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
        doc: [0; 16],
        revision: 0,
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
    pub next_number: u32,
}

impl History {
    pub const fn new() -> History {
        History {
            entries: [Entry::EMPTY; BROWSER_MAX],
            len: 0,
            next_number: 1,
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

    fn observe_name(&mut self, name: &[u8]) {
        if let Ok(s) = core::str::from_utf8(name) {
            if let Some(n) = note_number(s) {
                if n >= self.next_number {
                    self.next_number = n.saturating_add(1);
                }
            }
        }
    }

    fn observe_loaded(&mut self) {
        let len = self.len as usize;
        for i in 0..len {
            let mut buf = [0u8; NAME_MAX];
            let nl = self.entries[i].name_len as usize;
            buf[..nl].copy_from_slice(&self.entries[i].name[..nl]);
            self.observe_name(&buf[..nl]);
        }
    }

    pub fn add_doc(
        &mut self,
        doc: rpc::DocumentId,
        revision: u32,
        wall: Wall,
        name: &[u8],
        text: &[u8],
    ) -> Option<(u8, Option<u8>)> {
        if doc == [0; 16]
            || name.len() > NAME_MAX
            || text.is_empty()
            || text.len() > rpc::TRANSCRIPT_MAX
        {
            return None;
        }
        let mut existing_slot = None;
        let mut existing_idx = None;
        for i in 0..self.len as usize {
            if self.entries[i].doc == doc {
                existing_idx = Some(i);
                existing_slot = Some(self.entries[i].slot);
                break;
            }
        }
        if let Some(i) = existing_idx {
            let n = self.len as usize;
            self.entries.copy_within(i + 1..n, i);
            self.len -= 1;
        }
        let slot = existing_slot.or_else(|| self.free_slot())?;
        let mut evicted = None;
        if self.len as usize >= HISTORY_MAX {
            evicted = Some(self.entries[HISTORY_MAX - 1].slot);
            self.len -= 1;
        }
        let (p, pl) = preview(text);
        let mut e = Entry::EMPTY;
        e.slot = slot;
        e.doc = doc;
        e.revision = revision;
        e.wall = wall;
        e.len = text.len() as u16;
        e.name_len = name.len() as u8;
        e.name[..name.len()].copy_from_slice(name);
        e.preview = p;
        e.preview_len = pl;
        let n = self.len as usize;
        if n > 0 {
            self.entries.copy_within(0..n, 1);
        }
        self.entries[0] = e;
        self.len = (n + 1) as u8;
        self.observe_name(name);
        Some((slot, evicted))
    }

    pub fn remove_doc(&mut self, doc: rpc::DocumentId) -> Option<u8> {
        let n = self.len as usize;
        let idx = self.entries[..n].iter().position(|e| e.doc == doc)?;
        let slot = self.entries[idx].slot;
        self.entries.copy_within(idx + 1..n, idx);
        self.len -= 1;
        Some(slot)
    }

    #[cfg(test)]
    pub fn with_added(
        &self,
        slot: u8,
        doc: rpc::DocumentId,
        revision: u32,
        wall: Wall,
        name: &[u8],
        text: &[u8],
    ) -> Option<(History, Option<u8>)> {
        if self.free_slot() != Some(slot) {
            return None;
        }
        let mut next = *self;
        let (used, evicted) = next.add_doc(doc, revision, wall, name, text)?;
        if used != slot {
            return None;
        }
        Some((next, evicted))
    }

    pub fn save(&self, out: &mut [u8]) -> Option<usize> {
        if out.len() < META_LEN || self.len as usize > HISTORY_MAX {
            return None;
        }
        out[..META_LEN].fill(0);
        out[..4].copy_from_slice(MAGIC);
        out[4] = self.len;
        out[5..9].copy_from_slice(&self.next_number.to_le_bytes());
        for (i, e) in self.entries[..self.len as usize].iter().enumerate() {
            let o = &mut out[META_HEAD + i * ENTRY_BYTES..META_HEAD + (i + 1) * ENTRY_BYTES];
            o[0] = e.slot;
            o[1..17].copy_from_slice(&e.doc);
            o[17..21].copy_from_slice(&e.revision.to_le_bytes());
            o[21..23].copy_from_slice(&e.wall.year.to_le_bytes());
            o[23] = e.wall.month;
            o[24] = e.wall.day;
            o[25] = e.wall.hour;
            o[26] = e.wall.minute;
            o[27..29].copy_from_slice(&e.len.to_le_bytes());
            o[29] = e.name_len;
            o[30] = e.preview_len;
            o[31..31 + NAME_MAX].copy_from_slice(&e.name);
            o[31 + NAME_MAX..].copy_from_slice(&e.preview);
        }
        Some(META_LEN)
    }

    fn reset(&mut self) {
        self.entries.fill(Entry::EMPTY);
        self.len = 0;
        self.next_number = 1;
    }

    pub fn load(b: &[u8]) -> History {
        let mut h = History::new();
        h.load_into(b);
        h
    }

    pub fn load_into(&mut self, b: &[u8]) {
        self.reset();
        if b.len() == META_LEN && &b[..4] == MAGIC {
            self.load_v3_into(b);
        } else if b.len() == META_LEN_V2 && &b[..4] == MAGIC_V2 {
            self.load_v2_into(b);
        }
    }

    fn load_v3_into(&mut self, b: &[u8]) {
        if b[4] as usize > HISTORY_MAX {
            return;
        }
        let next = u32::from_le_bytes([b[5], b[6], b[7], b[8]]);
        self.next_number = next.max(1);
        let mut used = 0u16;
        for i in 0..b[4] as usize {
            let o = &b[META_HEAD + i * ENTRY_BYTES..META_HEAD + (i + 1) * ENTRY_BYTES];
            let slot = o[0];
            let mut doc = [0u8; 16];
            doc.copy_from_slice(&o[1..17]);
            let revision = u32::from_le_bytes([o[17], o[18], o[19], o[20]]);
            let wall = Wall {
                year: u16::from_le_bytes([o[21], o[22]]),
                month: o[23],
                day: o[24],
                hour: o[25],
                minute: o[26],
            };
            let len = u16::from_le_bytes([o[27], o[28]]);
            let nl = o[29] as usize;
            let pl = o[30] as usize;
            let name = &o[31..31 + NAME_MAX];
            let prev = &o[31 + NAME_MAX..31 + NAME_MAX + pl];
            let valid = (slot as usize) < SLOTS
                && used & (1 << slot) == 0
                && doc != [0; 16]
                && len > 0
                && len as usize <= rpc::TRANSCRIPT_MAX
                && nl <= NAME_MAX
                && pl <= PREVIEW_MAX
                && pl <= len as usize
                && core::str::from_utf8(&name[..nl]).is_ok()
                && core::str::from_utf8(prev).is_ok()
                && wall.month <= 12
                && wall.day <= 31
                && wall.hour <= 23
                && wall.minute <= 59;
            if !valid || self.entries[..i].iter().any(|e| e.doc == doc) {
                self.reset();
                return;
            }
            used |= 1 << slot;
            let e = &mut self.entries[i];
            *e = Entry::EMPTY;
            e.slot = slot;
            e.doc = doc;
            e.revision = revision;
            e.wall = wall;
            e.len = len;
            e.name_len = nl as u8;
            e.name[..nl].copy_from_slice(&name[..nl]);
            e.preview_len = pl as u8;
            e.preview[..pl].copy_from_slice(prev);
        }
        self.len = b[4];
        self.observe_loaded();
    }

    fn load_v2_into(&mut self, b: &[u8]) {
        if b[4] as usize > 12 {
            return;
        }
        for i in 0..b[4] as usize {
            let o = &b[5 + i * ENTRY_BYTES_V2..5 + (i + 1) * ENTRY_BYTES_V2];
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
                && len > 0
                && len as usize <= rpc::TRANSCRIPT_MAX
                && pl <= PREVIEW_MAX
                && core::str::from_utf8(&o[26..26 + pl]).is_ok()
                && wall.month <= 12
                && wall.day <= 31
                && wall.hour <= 23
                && wall.minute <= 59;
            if !valid {
                self.reset();
                return;
            }
            let e = &mut self.entries[i];
            *e = Entry::EMPTY;
            e.slot = slot;
            e.doc = [0; 16];
            e.doc[15] = slot.wrapping_add(1);
            e.wall = wall;
            e.len = len;
            e.preview_len = pl as u8;
            e.preview[..pl].copy_from_slice(&o[26..26 + pl]);
        }
        self.len = b[4];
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
    Conflict,
    NotFound,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Retry {
    None,
    Start,
    Finish,
    Save,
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
    selected: Option<rpc::DocumentId>,
    selected_revision: u32,
    selected_name_len: u8,
    screen: Screen,
    phase: Phase,
    error: ErrorKind,
    retry: Retry,
    save: Save,
    save_error: ErrorKind,
    delete_busy: bool,
    delete_failed: bool,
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
    Result,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MutationKind {
    Create,
    Write,
    Append,
    Delete,
    Refresh,
}

#[derive(Clone, Copy)]
struct Mutation {
    kind: MutationKind,
    original: MutationKind,
    op: rpc::OperationId,
    doc: rpc::DocumentId,
    revision: u32,
    name: [u8; rpc::DOC_NAME_INPUT_MAX],
    name_len: u8,
    content_len: u16,
    wall: Wall,
    req_id: u8,
    step: u8,
    total: u8,
    sending: bool,
    awaiting: bool,
    deadline: u32,
    failed: bool,
    conflict_retries: u8,
    pending_retries: u8,
    retry_at: u32,
    r_seen: u32,
    r_total: u8,
    r_head: bool,
    refreshed_rev: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CacheUpdate {
    pub write_slot: Option<u8>,
    pub delete_slot: Option<u8>,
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
    pub save_error: ErrorKind,
    pub selected: Option<rpc::DocumentId>,
    pub selected_revision: u32,
    pub selected_name: [u8; NAME_MAX],
    pub selected_name_len: u8,
    pub samples: u32,
    pub text: [u8; rpc::TRANSCRIPT_MAX],
    pub text_len: usize,
    operation: rpc::OperationId,
    op_ready: bool,
    transcript: rpc::Transcript,
    queue: BlockQueue,
    pending: Option<Pending>,
    stream_id: u8,
    finish_id: u8,
    next_id: u8,
    next_mut_id: u8,
    next_seq: u16,
    released: bool,
    input_done: bool,
    awaiting_finish: bool,
    speech_final: bool,
    speech_total: u8,
    wall: Wall,
    start_retry_at: u32,
    start_deadline: u32,
    finish_deadline: u32,
    result_at: u32,
    error_back: Screen,
    doc_content: [u8; rpc::DOC_CONTENT_MAX],
    doc_buf: [u8; rpc::DOC_JOINED_MAX],
    mutation: Option<Mutation>,
    op_seq: u16,
    cache_update: Option<CacheUpdate>,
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
        rpc::CONFLICT => ErrorKind::Conflict,
        rpc::NOT_FOUND => ErrorKind::NotFound,
        _ => ErrorKind::Protocol,
    }
}

fn status_retry(status: u8) -> bool {
    matches!(status, rpc::ASK | rpc::DENIED | rpc::UNAVAILABLE)
}

fn mutation_parts_total(content_len: usize) -> Option<u8> {
    let joined = rpc::DOC_MUTATION_HEAD + content_len;
    let total = joined.div_ceil(rpc::CHUNK_MAX);
    (total <= rpc::DOC_PARTS_MAX && total <= u8::MAX as usize).then_some(total as u8)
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
            save_error: ErrorKind::None,
            selected: None,
            selected_revision: 0,
            selected_name: [0; NAME_MAX],
            selected_name_len: 0,
            samples: 0,
            text: [0; rpc::TRANSCRIPT_MAX],
            text_len: 0,
            operation: [0; 16],
            op_ready: false,
            transcript: rpc::Transcript::EMPTY,
            queue: BlockQueue::new(),
            pending: None,
            stream_id: 0,
            finish_id: 0,
            next_id: 0,
            next_mut_id: 63,
            next_seq: 0,
            released: false,
            input_done: false,
            awaiting_finish: false,
            speech_final: false,
            speech_total: 0,
            wall: Wall::ZERO,
            start_retry_at: 0,
            start_deadline: 0,
            finish_deadline: 0,
            result_at: u32::MAX,
            error_back: Screen::Home,
            doc_content: [0; rpc::DOC_CONTENT_MAX],
            doc_buf: [0; rpc::DOC_JOINED_MAX],
            mutation: None,
            op_seq: 0,
            cache_update: None,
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
            selected_revision: self.selected_revision,
            selected_name_len: self.selected_name_len,
            screen: self.screen,
            phase: self.phase,
            error: self.error,
            retry: self.retry,
            save: self.save,
            save_error: self.save_error,
            delete_busy: self.mutation.map_or(false, |m| m.original == MutationKind::Delete && !m.failed),
            delete_failed: self.mutation.map_or(false, |m| m.original == MutationKind::Delete && m.failed),
            history_len: self.history.len,
            text_len: self.text_len,
            error_back: self.error_back,
        }
    }

    #[inline(never)]
    pub fn load_history(&mut self, blob: &[u8]) {
        self.history.load_into(blob);
    }

    pub fn wants_capture(&self) -> bool {
        self.screen == Screen::Recording
            && !self.released
            && matches!(self.phase, Phase::Starting | Phase::Streaming)
            && self.error == ErrorKind::None
    }

    fn next_speech_id(&mut self) -> u8 {
        self.next_id = if self.next_id >= 1 && self.next_id < 63 {
            self.next_id + 1
        } else {
            1
        };
        self.next_id
    }

    fn next_mutation_id(&mut self) -> u8 {
        self.next_mut_id = if self.next_mut_id >= 65 && self.next_mut_id <= 123 {
            self.next_mut_id + 2
        } else {
            65
        };
        self.next_mut_id
    }

    fn new_operation(&mut self, wall: Wall, now: u32) -> rpc::OperationId {
        self.op_seq = self.op_seq.wrapping_add(1);
        let mut op = [0u8; 16];
        op[..4].copy_from_slice(b"DICT");
        op[4..6].copy_from_slice(&wall.year.to_le_bytes());
        op[6] = wall.month;
        op[7] = wall.day;
        op[8] = wall.hour;
        op[9] = wall.minute;
        op[10..12].copy_from_slice(&self.op_seq.to_le_bytes());
        op[12..16].copy_from_slice(&now.to_le_bytes());
        op
    }

    pub fn begin_recording(&mut self, now: u32, wall: Wall) {
        self.queue.clear();
        self.transcript.clear();
        self.text_len = 0;
        self.samples = 0;
        self.next_seq = 0;
        self.released = false;
        self.input_done = false;
        self.awaiting_finish = false;
        self.speech_final = false;
        self.speech_total = 0;
        self.result_at = u32::MAX;
        self.operation = [0; 16];
        self.op_ready = false;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.save = Save::None;
        self.save_error = ErrorKind::None;
        self.screen = Screen::Recording;
        self.phase = Phase::Starting;
        self.wall = wall;
        self.next_id = self.next_speech_id();
        self.stream_id = self.next_id;
        self.finish_id = self.stream_id;
        self.pending = Some(Pending::Start);
        self.start_retry_at = now.wrapping_add(START_RETRY_MS);
        self.start_deadline = now.wrapping_add(START_TIMEOUT_MS);
        self.error_back = Screen::Home;
        self.mutation = None;
        self.cache_update = None;
    }

    pub fn mic_failed(&mut self) {
        self.abort_cancel(ErrorKind::Mic, true);
    }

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

    pub fn tick(&mut self, now: u32) {
        if self.phase == Phase::Starting && reached(now, self.start_deadline) {
            self.abort_cancel(ErrorKind::NoPhone, true);
        } else if self.phase == Phase::Finishing && reached(now, self.finish_deadline) {
            self.pending = None;
            self.finish_retry_error(ErrorKind::Timeout);
        }
        self.mutation_tick(now);
    }

    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if let Some(msg) = self.speech_poll(now) {
            return Some(msg);
        }
        self.mutation_poll()
    }

    fn speech_poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if self.pending.is_none() {
            match self.phase {
                Phase::Starting if reached(now, self.start_deadline) => {
                    self.abort_cancel(ErrorKind::NoPhone, true);
                }
                Phase::Starting if reached(now, self.start_retry_at) => {
                    self.next_id = self.next_speech_id();
                    self.stream_id = self.next_id;
                    self.finish_id = self.stream_id;
                    self.pending = Some(Pending::Start);
                    self.start_retry_at = now.wrapping_add(START_RETRY_MS);
                    self.start_deadline = now.wrapping_add(START_TIMEOUT_MS);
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
                    self.speech_final = false;
                    self.speech_total = 0;
                    self.awaiting_finish = true;
                    self.finish_id = self.stream_id;
                    self.finish_deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
                    self.result_at = u32::MAX;
                    self.pending = Some(Pending::Finish);
                }
                Phase::Finishing if self.result_at != u32::MAX && reached(now, self.result_at) => {
                    self.result_at = u32::MAX;
                    self.pending = Some(Pending::Result);
                }
                _ => {}
            }
        }
        let p = self.pending?;
        match p {
            Pending::Start => Some(rpc::audio_start(self.stream_id)),
            Pending::Chunk { seq, block } => match rpc::audio_chunk(self.stream_id, seq, &block) {
                Some(msg) => Some(msg),
                None => {
                    self.pending = None;
                    self.abort_cancel(ErrorKind::Protocol, true);
                    None
                }
            },
            Pending::Finish => Some(rpc::audio_finish(self.finish_id, self.operation)),
            Pending::Result => Some(rpc::audio_result(self.finish_id, self.operation)),
            Pending::Cancel => Some(rpc::audio_cancel(self.stream_id, self.operation)),
        }
    }

    pub fn sent(&mut self, rc: i32) {
        if self.pending.is_some() {
            let Some(p) = self.pending else { return };
            if rc == -11 {
                return;
            }
            if rc != 0 {
                self.pending = None;
                match p {
                    Pending::Cancel => {}
                    Pending::Finish | Pending::Result => {
                        self.finish_retry_error(ErrorKind::NoPhone);
                    }
                    Pending::Start | Pending::Chunk { .. } => {
                        self.phase = Phase::Idle;
                        self.awaiting_finish = false;
                        self.result_at = u32::MAX;
                        self.op_ready = false;
                        self.queue.clear();
                        self.transcript.clear();
                        self.error = ErrorKind::NoPhone;
                        self.retry = Retry::None;
                        self.error_back = Screen::Home;
                        self.screen = Screen::Error;
                        self.save = Save::None;
                        self.released = true;
                        self.input_done = true;
                    }
                }
                return;
            }
            self.pending = None;
            match p {
                Pending::Start => {}
                Pending::Chunk { .. } => self.next_seq = self.next_seq.wrapping_add(1),
                Pending::Finish | Pending::Result | Pending::Cancel => {}
            }
            return;
        }
        self.mutation_sent(rc);
    }

    pub fn reply(&mut self, msg: &[u8], now: u32) -> bool {
        let Some(r) = rpc::reply(msg) else {
            return false;
        };
        if self.mutation_reply(r, now) {
            return true;
        }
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
                self.op_ready = true;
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
        self.speech_result_reply(r, now)
    }

    fn speech_result_reply(&mut self, r: rpc::Reply<'_>, now: u32) -> bool {
        if r.total == 0 || r.index >= r.total {
            self.protocol_error();
            return true;
        }
        if r.index == 0 {
            let Some(state) = rpc::speech_state(r.record) else {
                self.protocol_error();
                return true;
            };
            match state {
                rpc::SPEECH_PENDING => {
                    if r.total != 1 || self.speech_final || self.transcript.total() != 0 {
                        self.protocol_error();
                        return true;
                    }
                    self.result_at = now.wrapping_add(RESULT_POLL_MS);
                    self.finish_deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
                    return true;
                }
                rpc::SPEECH_EMPTY => {
                    if r.total != 1 || self.transcript.total() != 0 {
                        self.protocol_error();
                        return true;
                    }
                    self.op_ready = false;
                    self.finish_hard_error(ErrorKind::NoSpeech);
                    return true;
                }
                rpc::SPEECH_FINAL => {
                    if r.total < 2 {
                        self.protocol_error();
                        return true;
                    }
                    let total = r.total - 1;
                    if total as usize > rpc::TRANSCRIPT_RECORDS
                        || (self.transcript.total() != 0 && self.transcript.total() != total)
                    {
                        self.protocol_error();
                        return true;
                    }
                    self.speech_final = true;
                    self.speech_total = total;
                    self.result_at = u32::MAX;
                }
                _ => {
                    self.protocol_error();
                    return true;
                }
            }
        } else {
            if r.total < 2 || self.transcript.put(r.index - 1, r.total - 1, r.record) == false {
                self.protocol_error();
                return true;
            }
            if self.speech_final && self.speech_total != r.total - 1 {
                self.protocol_error();
                return true;
            }
            if self.transcript.complete() && !self.speech_final {
                return true;
            }
        }
        if self.speech_final
            && self.transcript.total() == self.speech_total
            && self.transcript.complete()
        {
            let n = match self.transcript.text(&mut self.text) {
                Some(s) => s.len(),
                None => {
                    self.protocol_error();
                    return true;
                }
            };
            if n == 0 {
                self.op_ready = false;
                self.finish_hard_error(ErrorKind::NoSpeech);
                return true;
            }
            self.finish_success(n, now);
        }
        true
    }

    fn finish_success(&mut self, n: usize, now: u32) {
        self.text_len = n;
        self.phase = Phase::Idle;
        self.awaiting_finish = false;
        self.op_ready = false;
        self.result_at = u32::MAX;
        self.queue.clear();
        self.transcript.clear();
        self.speech_final = false;
        self.speech_total = 0;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.error_back = Screen::Home;
        self.screen = Screen::Result;
        self.save = Save::Pending;
        self.save_error = ErrorKind::None;
        self.released = true;
        self.input_done = true;
        self.mutation = None;
        self.start_save(now);
    }

    pub fn retry(&mut self, now: u32) -> bool {
        if self.screen == Screen::Result && self.save == Save::Failed {
            return self.retry_save(now);
        }
        if self.screen == Screen::ConfirmDelete {
            return self.retry_delete(now);
        }
        match self.retry {
            Retry::Finish if self.op_ready => {
                self.transcript.clear();
                self.speech_final = false;
                self.speech_total = 0;
                self.phase = Phase::Finishing;
                self.awaiting_finish = true;
                self.finish_id = self.next_speech_id();
                self.finish_deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
                self.result_at = u32::MAX;
                self.pending = Some(Pending::Finish);
                self.retry = Retry::None;
                self.error = ErrorKind::None;
                self.screen = Screen::Processing;
                self.save = Save::None;
                true
            }
            Retry::Start if !self.queue.is_empty() && self.samples >= rpc::AUDIO_SAMPLES_MIN => {
                self.transcript.clear();
                self.next_id = self.next_speech_id();
                self.stream_id = self.next_id;
                self.finish_id = self.stream_id;
                self.pending = Some(Pending::Start);
                self.start_retry_at = now.wrapping_add(START_RETRY_MS);
                self.start_deadline = now.wrapping_add(START_TIMEOUT_MS);
                self.phase = Phase::Starting;
                self.retry = Retry::None;
                self.error = ErrorKind::None;
                self.screen = Screen::Processing;
                self.released = true;
                self.input_done = true;
                self.awaiting_finish = false;
                self.op_ready = false;
                self.result_at = u32::MAX;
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
        self.selected_revision = 0;
        self.selected_name_len = 0;
        self.text_len = 0;
        self.save = Save::None;
        self.save_error = ErrorKind::None;
        self.cache_update = None;
        self.mutation = None;
    }

    pub fn visible_history(&self) -> &History {
        if self.browser.online {
            &self.browser.history
        } else {
            &self.history
        }
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        let doc = self.selected?;
        let h = self.visible_history();
        h.entries[..h.len as usize].iter().find(|entry| entry.doc == doc)
    }

    pub fn open_history(&mut self) {
        self.screen = Screen::History;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
    }

    pub fn take_cache_update(&mut self) -> Option<CacheUpdate> {
        self.cache_update.take()
    }

    pub fn delete_failed(&self) -> bool {
        self.mutation.map_or(false, |m| m.original == MutationKind::Delete && m.failed)
    }

    pub fn delete_busy(&self) -> bool {
        self.mutation.map_or(false, |m| m.original == MutationKind::Delete && !m.failed)
    }

    pub fn save_busy(&self) -> bool {
        self.mutation.map_or(false, |m| m.original != MutationKind::Delete && !m.failed)
    }

    pub fn select_entry(&mut self, entry: &Entry) {
        self.selected = Some(entry.doc);
        self.selected_revision = entry.revision;
        self.selected_name_len = entry.name_len;
        self.selected_name[..entry.name_len as usize]
            .copy_from_slice(&entry.name[..entry.name_len as usize]);
        self.screen = Screen::Result;
        self.reading = true;
        self.save = Save::None;
        self.save_error = ErrorKind::None;
        self.text_len = 0;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.mutation = None;
    }

    pub fn can_delete(&self) -> bool {
        self.selected
            .map_or(false, |d| d != [0; 16] && !is_local_cache_doc(d))
    }

    pub fn cancel_delete(&mut self) {
        if self.mutation.map_or(false, |m| m.original == MutationKind::Delete && m.failed) {
            self.mutation = None;
        }
    }

    pub fn is_local_entry(entry: &Entry) -> bool {
        is_local_cache_doc(entry.doc)
    }

    #[cfg(test)]
    pub fn select_doc(&mut self, index: usize) -> Option<Entry> {
        let entry = self.history.get(index)?;
        self.selected = Some(entry.doc);
        self.selected_revision = entry.revision;
        self.selected_name_len = entry.name_len;
        self.selected_name[..entry.name_len as usize]
            .copy_from_slice(&entry.name[..entry.name_len as usize]);
        self.screen = Screen::Home;
        self.text_len = 0;
        Some(entry)
    }

    pub fn abandon(&mut self) -> Option<rpc::Msg> {
        self.reading = false;
        self.browser.busy = false;
        let cancel = self.op_ready.then(|| rpc::audio_cancel(self.stream_id, self.operation));
        self.phase = Phase::Idle;
        self.screen = Screen::Home;
        self.pending = None;
        self.op_ready = false;
        self.awaiting_finish = false;
        self.speech_final = false;
        self.speech_total = 0;
        self.result_at = u32::MAX;
        self.released = true;
        self.input_done = true;
        self.queue.clear();
        self.transcript.clear();
        self.text_len = 0;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.save = Save::None;
        self.save_error = ErrorKind::None;
        self.error_back = Screen::Home;
        self.mutation = None;
        cancel
    }

    pub fn wait(&self, now: u32) -> u32 {
        if self.pending.is_some() {
            return 5;
        }
        if let Some(m) = self.mutation {
            if !m.failed {
                if m.sending {
                    return 5;
                }
                if m.awaiting {
                    return (m.deadline.wrapping_sub(now) as i32).max(0) as u32;
                }
                if m.retry_at != 0 {
                    return (m.retry_at.wrapping_sub(now) as i32).max(0) as u32;
                }
            }
        }
        let mut w = u32::MAX;
        if self.phase == Phase::Starting {
            w = w.min((self.start_retry_at.wrapping_sub(now) as i32).max(0) as u32);
            w = w.min((self.start_deadline.wrapping_sub(now) as i32).max(0) as u32);
        }
        if self.phase == Phase::Finishing {
            w = w.min((self.finish_deadline.wrapping_sub(now) as i32).max(0) as u32);
            if self.result_at != u32::MAX {
                w = w.min((self.result_at.wrapping_sub(now) as i32).max(0) as u32);
            }
        }
        if self.phase == Phase::Ending || (self.screen == Screen::Recording && !self.queue.is_empty()) {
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
        self.op_ready = false;
        self.awaiting_finish = false;
        self.result_at = u32::MAX;
        self.released = true;
        self.input_done = true;
        self.error = kind;
        let can = retry && !self.queue.is_empty() && self.samples >= rpc::AUDIO_SAMPLES_MIN;
        self.retry = if can { Retry::Start } else { Retry::None };
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
        if !can {
            self.queue.clear();
            self.transcript.clear();
        }
    }

    fn finish_retry_error(&mut self, kind: ErrorKind) {
        self.phase = Phase::Idle;
        self.pending = None;
        self.awaiting_finish = true;
        self.result_at = u32::MAX;
        self.released = true;
        self.input_done = true;
        self.queue.clear();
        self.transcript.clear();
        self.speech_final = false;
        self.speech_total = 0;
        self.error = kind;
        self.retry = if self.op_ready { Retry::Finish } else { Retry::None };
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
    }

    fn finish_hard_error(&mut self, kind: ErrorKind) {
        let cancel = self.op_ready && kind == ErrorKind::Protocol;
        self.phase = Phase::Idle;
        self.pending = cancel.then_some(Pending::Cancel);
        self.op_ready = false;
        self.awaiting_finish = false;
        self.result_at = u32::MAX;
        self.released = true;
        self.input_done = true;
        self.queue.clear();
        self.transcript.clear();
        self.speech_final = false;
        self.speech_total = 0;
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
        let cancel = self.op_ready;
        self.phase = Phase::Idle;
        self.pending = cancel.then_some(Pending::Cancel);
        self.op_ready = false;
        self.awaiting_finish = false;
        self.result_at = u32::MAX;
        self.released = true;
        self.input_done = true;
        if clear_queue {
            self.queue.clear();
        }
        self.transcript.clear();
        self.speech_final = false;
        self.speech_total = 0;
        self.error = kind;
        self.retry = Retry::None;
        self.error_back = Screen::Home;
        self.screen = Screen::Error;
        self.save = Save::None;
    }
}

impl Model {
    fn set_mutation_total(&self, m: &mut Mutation) {
        m.total = match m.kind {
            MutationKind::Write | MutationKind::Append => {
                mutation_parts_total(m.content_len as usize).unwrap_or(1)
            }
            MutationKind::Create | MutationKind::Delete | MutationKind::Refresh => 1,
        };
    }

    fn begin_mutation_send(&mut self, now: u32) {
        let Some(mut m) = self.mutation else { return };
        m.req_id = self.next_mutation_id();
        m.step = 0;
        m.sending = true;
        m.awaiting = false;
        m.failed = false;
        m.retry_at = 0;
        m.deadline = now.wrapping_add(SAVE_TIMEOUT_MS);
        self.mutation = Some(m);
    }

    pub fn start_save(&mut self, now: u32) -> bool {
        if self.save != Save::Pending || self.mutation.is_some() || self.text_len == 0 {
            return false;
        }
        let wall = self.wall;
        let text_len = self.text_len;
        let mut m = Mutation {
            kind: MutationKind::Create,
            original: MutationKind::Create,
            op: self.new_operation(wall, now),
            doc: [0; 16],
            revision: 0,
            name: [0; rpc::DOC_NAME_INPUT_MAX],
            name_len: 0,
            content_len: 0,
            wall,
            req_id: 0,
            step: 0,
            total: 1,
            sending: false,
            awaiting: false,
            deadline: 0,
            failed: false,
            conflict_retries: 0,
            pending_retries: 0,
            retry_at: 0,
            r_seen: 0,
            r_total: 0,
            r_head: false,
            refreshed_rev: 0,
        };
        if let Some(doc) = self.selected {
            if doc != [0; 16] && !is_local_cache_doc(doc) {
                let Some(n) = build_append_content(
                    wall,
                    &self.text[..text_len],
                    &mut self.doc_content[..rpc::DOC_CONTENT_MAX],
                ) else {
                    self.save = Save::Failed;
                    self.save_error = ErrorKind::TooLarge;
                    return false;
                };
                m.kind = MutationKind::Append;
                m.original = MutationKind::Append;
                m.doc = doc;
                m.revision = self.selected_revision;
                m.name_len = self.selected_name_len;
                let nl = m.name_len as usize;
                m.name[..nl].copy_from_slice(&self.selected_name[..nl]);
                m.content_len = n as u16;
            }
        }
        if m.kind == MutationKind::Create {
            let number = self.history.next_number.max(1);
            let mut title_buf = [0u8; 32];
            let Some(title_len) = format_title(number, &mut title_buf) else {
                self.save = Save::Failed;
                self.save_error = ErrorKind::TooLarge;
                return false;
            };
            let Some(content_len) = build_new_content(
                &title_buf[..title_len],
                wall,
                &self.text[..text_len],
                &mut self.doc_content,
            ) else {
                self.save = Save::Failed;
                self.save_error = ErrorKind::TooLarge;
                return false;
            };
            if content_len > rpc::DOC_CONTENT_MAX {
                self.save = Save::Failed;
                self.save_error = ErrorKind::TooLarge;
                return false;
            }
            let Some(name_len) = format_file_name(number, &mut m.name) else {
                self.save = Save::Failed;
                self.save_error = ErrorKind::TooLarge;
                return false;
            };
            m.name_len = name_len as u8;
            m.content_len = content_len as u16;
            self.history.next_number = number.saturating_add(1);
        }
        self.set_mutation_total(&mut m);
        self.mutation = Some(m);
        self.save_error = ErrorKind::None;
        self.begin_mutation_send(now);
        true
    }

    pub fn start_delete(&mut self, now: u32) -> bool {
        if self.mutation.is_some() || self.screen != Screen::ConfirmDelete {
            return false;
        }
        let Some(doc) = self.selected else {
            return false;
        };
        if doc == [0; 16] || is_local_cache_doc(doc) {
            return false;
        }
        let wall = self.wall;
        let mut m = Mutation {
            kind: MutationKind::Delete,
            original: MutationKind::Delete,
            op: self.new_operation(wall, now),
            doc,
            revision: self.selected_revision,
            name: [0; rpc::DOC_NAME_INPUT_MAX],
            name_len: self.selected_name_len,
            content_len: 0,
            wall,
            req_id: 0,
            step: 0,
            total: 1,
            sending: false,
            awaiting: false,
            deadline: 0,
            failed: false,
            conflict_retries: 0,
            pending_retries: 0,
            retry_at: 0,
            r_seen: 0,
            r_total: 0,
            r_head: false,
            refreshed_rev: 0,
        };
        let nl = m.name_len as usize;
        m.name[..nl].copy_from_slice(&self.selected_name[..nl]);
        self.mutation = Some(m);
        self.begin_mutation_send(now);
        true
    }

    fn retry_save(&mut self, now: u32) -> bool {
        if self.save != Save::Failed {
            return false;
        }
        let Some(mut m) = self.mutation else { return false };
        if !m.failed || m.original == MutationKind::Delete {
            self.mutation = Some(m);
            return false;
        }
        m.kind = m.original;
        m.failed = false;
        m.sending = true;
        m.awaiting = false;
        m.retry_at = 0;
        m.conflict_retries = 0;
        m.pending_retries = 0;
        m.r_seen = 0;
        m.r_total = 0;
        m.r_head = false;
        m.step = 0;
        self.set_mutation_total(&mut m);
        self.mutation = Some(m);
        self.save = Save::Pending;
        self.save_error = ErrorKind::None;
        self.begin_mutation_send(now);
        true
    }

    fn retry_delete(&mut self, now: u32) -> bool {
        let Some(mut m) = self.mutation else { return false };
        if m.original != MutationKind::Delete || !m.failed {
            self.mutation = Some(m);
            return false;
        }
        m.kind = m.original;
        m.failed = false;
        m.sending = true;
        m.awaiting = false;
        m.retry_at = 0;
        m.conflict_retries = 0;
        m.pending_retries = 0;
        m.r_seen = 0;
        m.r_total = 0;
        m.r_head = false;
        m.step = 0;
        m.total = 1;
        self.mutation = Some(m);
        self.begin_mutation_send(now);
        true
    }

    fn mutation_poll(&mut self) -> Option<rpc::Msg> {
        let m = self.mutation?;
        if !m.sending {
            return None;
        }
        let msg = match m.kind {
            MutationKind::Create => {
                let name = core::str::from_utf8(&m.name[..m.name_len as usize]).ok();
                name.and_then(|name| rpc::documents_create(m.req_id, m.op, name))
            }
            MutationKind::Delete => rpc::documents_delete(m.req_id, m.op, m.doc, m.revision),
            MutationKind::Refresh => Some(rpc::documents_read(m.req_id, m.doc, 0)),
            MutationKind::Write | MutationKind::Append => {
                let content = &self.doc_content[..m.content_len as usize];
                let parts = if m.kind == MutationKind::Write {
                    rpc::documents_write_parts(m.req_id, m.op, m.doc, m.revision, content, &mut self.doc_buf)
                } else {
                    rpc::documents_append_parts(m.req_id, m.op, m.doc, m.revision, content, &mut self.doc_buf)
                };
                parts.and_then(|mut parts| parts.nth(m.step as usize))
            }
        };
        if msg.is_none() {
            self.mutation = Some(m);
            self.mutation_fail(ErrorKind::Protocol);
            return None;
        }
        msg
    }

    fn mutation_sent(&mut self, rc: i32) {
        let Some(mut m) = self.mutation else { return };
        if !m.sending {
            self.mutation = Some(m);
            return;
        }
        if rc == -11 {
            self.mutation = Some(m);
            return;
        }
        if rc != 0 {
            self.mutation = Some(m);
            self.mutation_fail(ErrorKind::NoPhone);
            return;
        }
        m.step = m.step.saturating_add(1);
        if m.step >= m.total {
            m.step = m.total;
            m.sending = false;
            m.awaiting = true;
        }
        self.mutation = Some(m);
    }

    fn mutation_fail(&mut self, kind: ErrorKind) {
        let Some(mut m) = self.mutation else { return };
        m.failed = true;
        m.sending = false;
        m.awaiting = false;
        m.retry_at = 0;
        m.deadline = 0;
        self.mutation = Some(m);
        if m.original == MutationKind::Delete {
            return;
        }
        self.save = Save::Failed;
        self.save_error = kind;
    }

    fn mutation_tick(&mut self, now: u32) {
        let Some(mut m) = self.mutation else { return };
        if m.failed {
            self.mutation = Some(m);
            return;
        }
        if m.awaiting && reached(now, m.deadline) {
            self.mutation = Some(m);
            self.mutation_fail(ErrorKind::Timeout);
            return;
        }
        if !m.sending && !m.awaiting && m.retry_at != 0 && reached(now, m.retry_at) {
            m.retry_at = 0;
            m.req_id = self.next_mutation_id();
            m.step = 0;
            m.sending = true;
            m.deadline = now.wrapping_add(SAVE_TIMEOUT_MS);
        }
        self.mutation = Some(m);
    }

    fn mutation_status_error(&mut self, status: u8, now: u32) {
        let Some(m) = self.mutation else { return };
        if status == rpc::CONFLICT
            && m.original != MutationKind::Create
            && m.conflict_retries < 2
        {
            self.mutation_refresh(m, now);
            return;
        }
        let kind = if status == rpc::BAD_REQUEST {
            ErrorKind::BadRequest
        } else {
            status_error(status)
        };
        self.mutation = Some(m);
        self.mutation_fail(kind);
    }

    fn mutation_refresh(&mut self, mut m: Mutation, now: u32) {
        m.conflict_retries = m.conflict_retries.saturating_add(1);
        m.kind = MutationKind::Refresh;
        m.r_seen = 0;
        m.r_total = 0;
        m.r_head = false;
        m.refreshed_rev = 0;
        m.sending = false;
        m.awaiting = false;
        m.failed = false;
        m.retry_at = 0;
        m.step = 0;
        m.total = 1;
        self.mutation = Some(m);
        self.begin_mutation_send(now);
    }

    fn mutation_retry_later(&mut self, mut m: Mutation, now: u32) {
        m.pending_retries = m.pending_retries.saturating_add(1);
        if m.pending_retries > PENDING_RETRIES {
            self.mutation = Some(m);
            self.mutation_fail(ErrorKind::Timeout);
            return;
        }
        m.sending = false;
        m.awaiting = false;
        m.failed = false;
        m.retry_at = now.wrapping_add(PENDING_RETRY_MS);
        m.deadline = 0;
        self.mutation = Some(m);
    }

    fn mutation_reply(&mut self, r: rpc::Reply<'_>, now: u32) -> bool {
        let Some(m) = self.mutation else { return false };
        if !m.awaiting || r.id != m.req_id {
            return false;
        }
        if r.status != rpc::OK {
            self.mutation_status_error(r.status, now);
            return true;
        }
        if m.kind == MutationKind::Refresh {
            return self.mutation_refresh_reply(m, r, now);
        }
        if r.total != 1 || r.index != 0 {
            self.mutation_fail(ErrorKind::Protocol);
            return true;
        }
        let Some(change) = rpc::DocChange::decode(r.record) else {
            self.mutation_fail(ErrorKind::Protocol);
            return true;
        };
        if change.pending {
            self.mutation_retry_later(m, now);
            return true;
        }
        match m.kind {
            MutationKind::Delete => {
                if change.id != m.doc {
                    self.mutation_fail(ErrorKind::Protocol);
                    return true;
                }
                self.mutation = None;
                self.finish_delete(m);
                true
            }
            MutationKind::Create => {
                if change.id == [0; 16] {
                    self.mutation_fail(ErrorKind::Protocol);
                    return true;
                }
                let mut next = m;
                next.doc = change.id;
                next.revision = change.revision;
                if !change.name.is_empty() {
                    let nb = change.name.as_str().as_bytes();
                    if nb.len() > rpc::DOC_NAME_INPUT_MAX {
                        self.mutation_fail(ErrorKind::Protocol);
                        return true;
                    }
                    next.name = [0; rpc::DOC_NAME_INPUT_MAX];
                    next.name_len = nb.len() as u8;
                    next.name[..nb.len()].copy_from_slice(nb);
                }
                next.kind = MutationKind::Write;
                next.original = MutationKind::Write;
                next.op = self.new_operation(next.wall, now);
                next.step = 0;
                next.pending_retries = 0;
                next.retry_at = 0;
                next.conflict_retries = 0;
                self.set_mutation_total(&mut next);
                self.mutation = Some(next);
                self.begin_mutation_send(now);
                true
            }
            MutationKind::Write | MutationKind::Append => {
                if change.id != m.doc {
                    self.mutation_fail(ErrorKind::Protocol);
                    return true;
                }
                let mut done = m;
                done.revision = change.revision;
                if !change.name.is_empty() {
                    let nb = change.name.as_str().as_bytes();
                    if nb.len() <= rpc::DOC_NAME_INPUT_MAX {
                        done.name = [0; rpc::DOC_NAME_INPUT_MAX];
                        done.name_len = nb.len() as u8;
                        done.name[..nb.len()].copy_from_slice(nb);
                    }
                }
                self.mutation = None;
                self.finish_save(done);
                true
            }
            MutationKind::Refresh => false,
        }
    }

    fn mutation_refresh_reply(&mut self, mut m: Mutation, r: rpc::Reply<'_>, now: u32) -> bool {
        if r.total == 0 || r.total > 21 || r.index >= r.total {
            self.mutation_fail(ErrorKind::Protocol);
            return true;
        }
        if r.index == 0 {
            let Some(head) = rpc::DocReadHead::decode(r.record) else {
                self.mutation_fail(ErrorKind::Protocol);
                return true;
            };
            m.refreshed_rev = head.revision;
            m.r_head = true;
        }
        if m.r_total != 0 && m.r_total != r.total {
            self.mutation_fail(ErrorKind::Protocol);
            return true;
        }
        if m.r_seen & (1 << r.index) != 0 {
            self.mutation_fail(ErrorKind::Protocol);
            return true;
        }
        m.r_total = r.total;
        m.r_seen |= 1 << r.index;
        if m.r_seen != (1u32 << m.r_total) - 1 {
            m.awaiting = false;
            m.sending = false;
            // Return to awaiting while the remaining records arrive.
            m.awaiting = true;
            self.mutation = Some(m);
            return true;
        }
        if !m.r_head {
            self.mutation_fail(ErrorKind::Protocol);
            return true;
        }
        m.revision = m.refreshed_rev;
        m.kind = m.original;
        m.r_seen = 0;
        m.r_total = 0;
        m.r_head = false;
        m.step = 0;
        m.failed = false;
        self.set_mutation_total(&mut m);
        self.mutation = Some(m);
        self.begin_mutation_send(now);
        true
    }

    fn finish_save(&mut self, m: Mutation) {
        let name = &m.name[..m.name_len as usize];
        if let Some((slot, evicted)) = self.history.add_doc(
            m.doc,
            m.revision,
            m.wall,
            name,
            &self.text[..self.text_len],
        ) {
            self.cache_update = Some(CacheUpdate {
                write_slot: Some(slot),
                delete_slot: evicted,
            });
        }
        if self.selected == Some(m.doc) {
            self.selected_revision = m.revision;
            self.selected_name_len = m.name_len;
            self.selected_name[..m.name_len as usize]
                .copy_from_slice(&m.name[..m.name_len as usize]);
        }
        self.save = Save::Saved;
        self.save_error = ErrorKind::None;
        self.mutation = None;
    }

    fn finish_delete(&mut self, m: Mutation) {
        let slot = self.history.remove_doc(m.doc);
        self.browser.history.remove_doc(m.doc);
        self.cache_update = Some(CacheUpdate {
            write_slot: None,
            delete_slot: slot,
        });
        if self.selected == Some(m.doc) {
            self.selected = None;
            self.selected_revision = 0;
            self.selected_name_len = 0;
        }
        self.reading = false;
        self.text_len = 0;
        self.save = Save::None;
        self.save_error = ErrorKind::None;
        self.error = ErrorKind::None;
        self.retry = Retry::None;
        self.screen = Screen::History;
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
