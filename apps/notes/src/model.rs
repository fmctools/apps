//! Pure `no_std` data model for the `notes` watch app: sticky notes, checklists, Keep-style AMOLED colors,
//! first-launch demo seeding, and compact variable-length persistence inside the watch's 4096-byte storage limit.

pub const APP_VERSION: &str = "0.3.0";
/// Watch persistent storage ceiling (`docs/abi-1.1.md`).
pub const BLOB_MAX: usize = 4096;
/// Maximum number of notes held in memory and persisted.
pub const MAX_NOTES: usize = 40;
/// Maximum number of editable user templates persisted in flash.
pub const MAX_TEMPLATES: usize = 8;
/// Maximum UTF-8 bytes in a note title.
pub const TITLE_MAX: usize = 40;
/// Maximum UTF-8 bytes in a text note body (also the packed checklist payload buffer).
pub const BODY_MAX: usize = 240;
/// Maximum checklist items in one checklist note.
pub const MAX_CHECK_ITEMS: usize = 12;
/// Maximum UTF-8 bytes in a single checklist item.
pub const ITEM_MAX: usize = 40;

const MAGIC: [u8; 4] = *b"NT01";
const MAGIC_SETTINGS: [u8; 4] = *b"ST01";
const MAGIC_TEMPLATES: [u8; 4] = *b"TP01";
const HEADER_LEN: usize = 8; // MAGIC(4) + next_id(u16) + count(u8) + flags(u8)
const NOTE_OVERHEAD: usize = 5; // id(u16) + flags(u8) + title_len(u8) + body_len(u8)

const FLAG_PINNED: u8 = 1 << 7;
const FLAG_CHECKLIST: u8 = 1 << 6;
const COLOR_MASK: u8 = 0x07;

const ITEM_DONE_BIT: u8 = 0x80;
const ITEM_LEN_MASK: u8 = 0x7F;

/// Converts 8-bit RGB to 16-bit RGB565 (`i32` for LVGL style props).
pub const fn rgb565(r: u8, g: u8, b: u8) -> i32 {
    (((r as i32 >> 3) << 11) | ((g as i32 >> 2) << 5) | (b as i32 >> 3)) & 0xFFFF
}

/// Six Google Keep–inspired colors tuned for crisp contrast on the watch's AMOLED screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NoteColor {
    Amber = 0,
    Coral = 1,
    Mint = 2,
    Sky = 3,
    Lavender = 4,
    Slate = 5,
}

impl NoteColor {
    pub const ALL: [NoteColor; 6] = [
        NoteColor::Amber,
        NoteColor::Coral,
        NoteColor::Mint,
        NoteColor::Sky,
        NoteColor::Lavender,
        NoteColor::Slate,
    ];

    pub const fn from_u8(v: u8) -> NoteColor {
        match v {
            0 => NoteColor::Amber,
            1 => NoteColor::Coral,
            2 => NoteColor::Mint,
            3 => NoteColor::Sky,
            4 => NoteColor::Lavender,
            _ => NoteColor::Slate,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            NoteColor::Amber => "Amber",
            NoteColor::Coral => "Coral",
            NoteColor::Mint => "Mint",
            NoteColor::Sky => "Sky",
            NoteColor::Lavender => "Lavender",
            NoteColor::Slate => "Slate",
        }
    }

    /// Dark tinted card background so white text remains easy to read.
    pub const fn card_bg(self) -> i32 {
        match self {
            NoteColor::Amber => rgb565(74, 56, 16),
            NoteColor::Coral => rgb565(78, 32, 28),
            NoteColor::Mint => rgb565(22, 63, 46),
            NoteColor::Sky => rgb565(22, 50, 78),
            NoteColor::Lavender => rgb565(52, 32, 78),
            NoteColor::Slate => 0x2966, // stock::ROW_BG
        }
    }

    /// Lighter card background when pressed.
    pub const fn card_pressed(self) -> i32 {
        match self {
            NoteColor::Amber => rgb565(104, 78, 24),
            NoteColor::Coral => rgb565(108, 44, 38),
            NoteColor::Mint => rgb565(32, 88, 64),
            NoteColor::Sky => rgb565(32, 72, 110),
            NoteColor::Lavender => rgb565(74, 46, 110),
            NoteColor::Slate => 0x4229, // stock::ROW_PRESSED
        }
    }

    /// Vibrant accent color for strips, checkboxes, badges, and swatches (Dark mode).
    pub const fn accent(self) -> i32 {
        match self {
            NoteColor::Amber => rgb565(255, 184, 28),
            NoteColor::Coral => rgb565(255, 107, 90),
            NoteColor::Mint => rgb565(56, 217, 150),
            NoteColor::Sky => rgb565(72, 168, 255),
            NoteColor::Lavender => rgb565(180, 124, 255),
            NoteColor::Slate => rgb565(158, 164, 174),
        }
    }

    /// Deeper saturated accent for crisp contrast on Light mode backgrounds.
    pub const fn light_accent(self) -> i32 {
        match self {
            NoteColor::Amber => rgb565(198, 118, 0),
            NoteColor::Coral => rgb565(212, 58, 44),
            NoteColor::Mint => rgb565(16, 146, 94),
            NoteColor::Sky => rgb565(22, 112, 216),
            NoteColor::Lavender => rgb565(118, 66, 206),
            NoteColor::Slate => rgb565(84, 92, 106),
        }
    }

    /// Soft pastel sticky-note background for Light mode.
    pub const fn light_card_bg(self) -> i32 {
        match self {
            NoteColor::Amber => rgb565(254, 240, 206),
            NoteColor::Coral => rgb565(254, 224, 220),
            NoteColor::Mint => rgb565(214, 246, 232),
            NoteColor::Sky => rgb565(216, 236, 254),
            NoteColor::Lavender => rgb565(234, 222, 254),
            NoteColor::Slate => rgb565(226, 230, 238),
        }
    }

    /// Slightly deeper pastel when pressed in Light mode.
    pub const fn light_card_pressed(self) -> i32 {
        match self {
            NoteColor::Amber => rgb565(244, 220, 168),
            NoteColor::Coral => rgb565(244, 198, 192),
            NoteColor::Mint => rgb565(184, 232, 210),
            NoteColor::Sky => rgb565(186, 216, 246),
            NoteColor::Lavender => rgb565(212, 194, 246),
            NoteColor::Slate => rgb565(202, 208, 220),
        }
    }

    /// Short swatch label for compact 3-column pickers.
    pub const fn short_name(self) -> &'static str {
        match self {
            NoteColor::Amber => "Amber",
            NoteColor::Coral => "Coral",
            NoteColor::Mint => "Mint",
            NoteColor::Sky => "Sky",
            NoteColor::Lavender => "Lav",
            NoteColor::Slate => "Slate",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Text,
    Checklist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Pinned,
    Lists,
}

/// Fixed-capacity UTF-8 scratch string (no heap).
#[derive(Clone, Copy)]
pub struct StrBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StrBuf<N> {
    pub const fn new() -> Self {
        Self { buf: [0; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub fn push_str(&mut self, s: &str) {
        let avail = N.saturating_sub(self.len);
        let n = floor_char_boundary(s, avail);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
    }

    pub fn push_byte(&mut self, b: u8) {
        if self.len < N {
            self.buf[self.len] = b;
            self.len += 1;
        }
    }

    pub fn push_usize(&mut self, mut v: usize) {
        let mut digits = [0u8; 10];
        let mut n = 0;
        if v == 0 {
            self.push_byte(b'0');
            return;
        }
        while v > 0 && n < digits.len() {
            digits[n] = b'0' + (v % 10) as u8;
            v /= 10;
            n += 1;
        }
        while n > 0 {
            n -= 1;
            self.push_byte(digits[n]);
        }
    }
}

/// Largest byte index `<= max` on a UTF-8 char boundary in `s`.
pub fn floor_char_boundary(s: &str, max: usize) -> usize {
    let mut n = s.len().min(max);
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    n
}

/// A parsed view of one checklist item inside a `Note`'s packed `body` buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckItemRef<'a> {
    pub done: bool,
    pub text: &'a str,
}

/// One sticky note (either plain text or an interactive checklist).
#[derive(Clone, Copy)]
pub struct Note {
    pub id: u16,
    pub color: NoteColor,
    pub pinned: bool,
    pub kind: NoteKind,
    title: [u8; TITLE_MAX],
    title_len: u8,
    /// For `NoteKind::Text`: UTF-8 body text.
    /// For `NoteKind::Checklist`: sequence of `[done_bit | len, utf8_bytes...]` records.
    body: [u8; BODY_MAX],
    body_len: u8,
}

impl Note {
    pub const fn empty() -> Self {
        Self {
            id: 0,
            color: NoteColor::Amber,
            pinned: false,
            kind: NoteKind::Text,
            title: [0; TITLE_MAX],
            title_len: 0,
            body: [0; BODY_MAX],
            body_len: 0,
        }
    }

    pub fn title(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len as usize]).unwrap_or("")
    }

    pub fn set_title(&mut self, text: &str) {
        let n = floor_char_boundary(text, TITLE_MAX);
        self.title[..n].copy_from_slice(&text.as_bytes()[..n]);
        self.title_len = n as u8;
    }

    /// Plain-text body (empty string for checklists).
    pub fn text_body(&self) -> &str {
        if self.kind != NoteKind::Text {
            return "";
        }
        core::str::from_utf8(&self.body[..self.body_len as usize]).unwrap_or("")
    }

    pub fn set_text_body(&mut self, text: &str) {
        self.kind = NoteKind::Text;
        let n = floor_char_boundary(text, BODY_MAX);
        self.body[..n].copy_from_slice(&text.as_bytes()[..n]);
        self.body_len = n as u8;
    }

    /// Encoded size of this note in the flash blob.
    pub fn encoded_len(&self) -> usize {
        NOTE_OVERHEAD + self.title_len as usize + self.body_len as usize
    }

    /// Number of checklist items (0 for plain text notes).
    pub fn item_count(&self) -> usize {
        if self.kind != NoteKind::Checklist {
            return 0;
        }
        let mut pos = 0;
        let end = self.body_len as usize;
        let mut count = 0;
        while pos < end && count < MAX_CHECK_ITEMS {
            let len = (self.body[pos] & ITEM_LEN_MASK) as usize;
            if pos + 1 + len > end {
                break;
            }
            pos += 1 + len;
            count += 1;
        }
        count
    }

    /// Reads checklist item `idx`.
    pub fn item(&self, idx: usize) -> Option<CheckItemRef<'_>> {
        if self.kind != NoteKind::Checklist {
            return None;
        }
        let mut pos = 0;
        let end = self.body_len as usize;
        let mut cur = 0;
        while pos < end && cur < MAX_CHECK_ITEMS {
            let hdr = self.body[pos];
            let len = (hdr & ITEM_LEN_MASK) as usize;
            if pos + 1 + len > end {
                break;
            }
            if cur == idx {
                let text = core::str::from_utf8(&self.body[pos + 1..pos + 1 + len]).unwrap_or("");
                return Some(CheckItemRef { done: (hdr & ITEM_DONE_BIT) != 0, text });
            }
            pos += 1 + len;
            cur += 1;
        }
        None
    }

    /// Returns `(done_count, total_count)` for a checklist note.
    pub fn checklist_progress(&self) -> (usize, usize) {
        let total = self.item_count();
        let mut done = 0;
        for i in 0..total {
            if self.item(i).is_some_and(|it| it.done) {
                done += 1;
            }
        }
        (done, total)
    }

    /// Toggles checklist item `idx`. Returns the new `done` state, or `None` if out of bounds.
    pub fn toggle_item(&mut self, idx: usize) -> Option<bool> {
        if self.kind != NoteKind::Checklist {
            return None;
        }
        let mut pos = 0;
        let end = self.body_len as usize;
        let mut cur = 0;
        while pos < end && cur < MAX_CHECK_ITEMS {
            let len = (self.body[pos] & ITEM_LEN_MASK) as usize;
            if pos + 1 + len > end {
                break;
            }
            if cur == idx {
                self.body[pos] ^= ITEM_DONE_BIT;
                return Some((self.body[pos] & ITEM_DONE_BIT) != 0);
            }
            pos += 1 + len;
            cur += 1;
        }
        None
    }

    /// Appends a new checklist item. Returns `false` if full (item count or byte limit) or empty.
    pub fn add_item(&mut self, text: &str, done: bool) -> bool {
        if self.kind != NoteKind::Checklist {
            return false;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() || self.item_count() >= MAX_CHECK_ITEMS {
            return false;
        }
        let n = floor_char_boundary(trimmed, ITEM_MAX);
        let end = self.body_len as usize;
        if end + 1 + n > BODY_MAX {
            return false;
        }
        self.body[end] = (n as u8) | if done { ITEM_DONE_BIT } else { 0 };
        self.body[end + 1..end + 1 + n].copy_from_slice(&trimmed.as_bytes()[..n]);
        self.body_len = (end + 1 + n) as u8;
        true
    }

    /// Replaces checklist item `idx`'s text while preserving its `done` state.
    pub fn set_item(&mut self, idx: usize, text: &str) -> bool {
        if self.kind != NoteKind::Checklist {
            return false;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        let new_n = floor_char_boundary(trimmed, ITEM_MAX);
        let mut out = [0u8; BODY_MAX];
        let mut w = 0usize;
        let mut pos = 0usize;
        let end = self.body_len as usize;
        let mut cur = 0usize;
        let mut found = false;

        while pos < end && cur < MAX_CHECK_ITEMS {
            let hdr = self.body[pos];
            let len = (hdr & ITEM_LEN_MASK) as usize;
            let next = pos + 1 + len;
            if next > end {
                break;
            }
            if cur == idx {
                if w + 1 + new_n > BODY_MAX {
                    return false;
                }
                out[w] = (new_n as u8) | (hdr & ITEM_DONE_BIT);
                out[w + 1..w + 1 + new_n].copy_from_slice(&trimmed.as_bytes()[..new_n]);
                w += 1 + new_n;
                found = true;
            } else {
                if w + 1 + len > BODY_MAX {
                    return false;
                }
                out[w..w + 1 + len].copy_from_slice(&self.body[pos..next]);
                w += 1 + len;
            }
            pos = next;
            cur += 1;
        }
        if !found {
            return false;
        }
        self.body[..w].copy_from_slice(&out[..w]);
        self.body_len = w as u8;
        true
    }

    /// Converts a plain-text note into a checklist by splitting its body on newlines or commas.
    pub fn convert_to_checklist(&mut self) {
        if self.kind == NoteKind::Checklist {
            return;
        }
        let mut src = [0u8; BODY_MAX];
        let src_len = self.body_len as usize;
        src[..src_len].copy_from_slice(&self.body[..src_len]);
        self.kind = NoteKind::Checklist;
        self.body_len = 0;
        let text = core::str::from_utf8(&src[..src_len]).unwrap_or("");
        for part in text.split(|c: char| c == '\n' || c == ',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() && !self.add_item(trimmed, false) {
                break;
            }
        }
    }

    /// Converts a checklist note into a plain-text note by joining its items with `", "`.
    pub fn convert_to_text(&mut self) {
        if self.kind == NoteKind::Text {
            return;
        }
        let mut out = [0u8; BODY_MAX];
        let mut w = 0usize;
        let count = self.item_count();
        for i in 0..count {
            if let Some(it) = self.item(i) {
                if w > 0 {
                    if w + 2 > BODY_MAX {
                        break;
                    }
                    out[w..w + 2].copy_from_slice(b", ");
                    w += 2;
                }
                let avail = BODY_MAX - w;
                let n = floor_char_boundary(it.text, avail);
                out[w..w + n].copy_from_slice(&it.text.as_bytes()[..n]);
                w += n;
            }
        }
        self.kind = NoteKind::Text;
        self.body[..w].copy_from_slice(&out[..w]);
        self.body_len = w as u8;
    }

    /// Deletes checklist item `idx`. Returns `true` if removed.
    pub fn remove_item(&mut self, idx: usize) -> bool {
        if self.kind != NoteKind::Checklist {
            return false;
        }
        let mut pos = 0;
        let end = self.body_len as usize;
        let mut cur = 0;
        while pos < end && cur < MAX_CHECK_ITEMS {
            let len = (self.body[pos] & ITEM_LEN_MASK) as usize;
            let next = pos + 1 + len;
            if next > end {
                break;
            }
            if cur == idx {
                self.body.copy_within(next..end, pos);
                self.body_len = (end - (next - pos)) as u8;
                return true;
            }
            pos = next;
            cur += 1;
        }
        false
    }

    /// Removes all checked items. Returns how many were removed.
    pub fn clear_done_items(&mut self) -> usize {
        if self.kind != NoteKind::Checklist {
            return 0;
        }
        let mut out = [0u8; BODY_MAX];
        let mut w = 0usize;
        let mut pos = 0usize;
        let end = self.body_len as usize;
        let mut cur = 0usize;
        let mut removed = 0usize;
        while pos < end && cur < MAX_CHECK_ITEMS {
            let hdr = self.body[pos];
            let len = (hdr & ITEM_LEN_MASK) as usize;
            let next = pos + 1 + len;
            if next > end {
                break;
            }
            if (hdr & ITEM_DONE_BIT) != 0 {
                removed += 1;
            } else {
                out[w..w + 1 + len].copy_from_slice(&self.body[pos..next]);
                w += 1 + len;
            }
            pos = next;
            cur += 1;
        }
        if removed > 0 {
            self.body[..w].copy_from_slice(&out[..w]);
            self.body_len = w as u8;
        }
        removed
    }

    /// One-line card preview for the Home screen (<= 64 bytes, safe for `Batch::text`).
    pub fn preview(&self) -> StrBuf<64> {
        let mut s = StrBuf::new();
        match self.kind {
            NoteKind::Text => {
                let body = self.text_body().trim();
                if body.is_empty() {
                    s.push_str("Empty note");
                } else {
                    for b in body.bytes() {
                        if s.len >= 60 {
                            break;
                        }
                        if b == b'\n' || b == b'\r' {
                            s.push_byte(b' ');
                        } else {
                            s.push_byte(b);
                        }
                    }
                    // Ensure valid UTF-8 boundary if truncated mid-char
                    while s.len > 0 && core::str::from_utf8(&s.buf[..s.len]).is_err() {
                        s.len -= 1;
                    }
                }
            }
            NoteKind::Checklist => {
                let (done, total) = self.checklist_progress();
                if total == 0 {
                    s.push_str("Empty checklist");
                } else {
                    s.push_usize(done);
                    s.push_byte(b'/');
                    s.push_usize(total);
                    s.push_str(" done");
                    let mut first = true;
                    for i in 0..total {
                        if let Some(it) = self.item(i) {
                            if !it.done {
                                if first {
                                    s.push_str(" - ");
                                    first = false;
                                } else {
                                    s.push_str(", ");
                                }
                                s.push_str(it.text);
                                if s.len >= 56 {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        s
    }

    /// Display title (falls back to `"Untitled"` if empty).
    pub fn display_title(&self) -> &str {
        let t = self.title().trim();
        if t.is_empty() { "Untitled" } else { t }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SortOrder {
    PinnedFirst = 0,
    Newest = 1,
    TitleAZ = 2,
}

impl SortOrder {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => SortOrder::PinnedFirst,
            1 => SortOrder::Newest,
            _ => SortOrder::TitleAZ,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            SortOrder::PinnedFirst => SortOrder::Newest,
            SortOrder::Newest => SortOrder::TitleAZ,
            SortOrder::TitleAZ => SortOrder::PinnedFirst,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            SortOrder::PinnedFirst => "Pinned",
            SortOrder::Newest => "Newest",
            SortOrder::TitleAZ => "A-Z",
        }
    }
}

const SETTINGS_TRAILER_LEN: usize = 8; // MAGIC_SETTINGS(4) + flags(1) + default_color(1) + accent_color(1) + sort_order(1)

/// Resolved UI colors for the active Theme (`Dark` / `Light`) and `Accent Color`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiPalette {
    pub light_mode: bool,
    pub bg: i32,
    pub surface: i32,
    pub surface_pressed: i32,
    pub key_fn: i32,
    pub text: i32,
    pub muted: i32,
    pub done_text: i32,
    pub accent: i32,
    pub accent_pressed: i32,
    pub accent_fg: i32,
    pub danger: i32,
    pub danger_pressed: i32,
}

impl UiPalette {
    pub const fn card_bg(self, c: NoteColor) -> i32 {
        if self.light_mode { c.light_card_bg() } else { c.card_bg() }
    }

    pub const fn card_pressed(self, c: NoteColor) -> i32 {
        if self.light_mode { c.light_card_pressed() } else { c.card_pressed() }
    }

    pub const fn card_accent(self, c: NoteColor) -> i32 {
        if self.light_mode { c.light_accent() } else { c.accent() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub light_mode: bool,
    pub accent_color: NoteColor,
    pub default_color: NoteColor,
    pub large_text: bool,
    pub sort_order: SortOrder,
    pub auto_caps: bool,
    pub haptics: bool,
    pub keep_screen_on: bool,
}

impl Settings {
    pub const fn default() -> Self {
        Self {
            light_mode: false,
            accent_color: NoteColor::Amber,
            default_color: NoteColor::Amber,
            large_text: false,
            sort_order: SortOrder::PinnedFirst,
            auto_caps: false,
            haptics: true,
            keep_screen_on: true,
        }
    }

    pub const fn palette(self) -> UiPalette {
        if self.light_mode {
            UiPalette {
                light_mode: true,
                bg: rgb565(242, 244, 248),
                surface: rgb565(222, 226, 234),
                surface_pressed: rgb565(194, 200, 212),
                key_fn: rgb565(202, 208, 220),
                text: rgb565(20, 24, 30),
                muted: rgb565(88, 94, 106),
                done_text: rgb565(134, 140, 152),
                accent: self.accent_color.light_accent(),
                accent_pressed: self.accent_color.accent(),
                accent_fg: 0xFFFF,
                danger: rgb565(204, 48, 44),
                danger_pressed: rgb565(172, 36, 32),
            }
        } else {
            UiPalette {
                light_mode: false,
                bg: 0x0000,
                surface: 0x2966,
                surface_pressed: 0x4229,
                key_fn: 0x18E3,
                text: 0xFFFF,
                muted: rgb565(188, 194, 204),
                done_text: rgb565(132, 138, 148),
                accent: self.accent_color.accent(),
                accent_pressed: self.accent_color.card_pressed(),
                accent_fg: 0x0000,
                danger: rgb565(204, 52, 48),
                danger_pressed: rgb565(235, 82, 76),
            }
        }
    }

    fn to_flags(self) -> u8 {
        let mut f = 0u8;
        if self.light_mode { f |= 1 << 0; }
        if self.large_text { f |= 1 << 1; }
        if self.auto_caps { f |= 1 << 2; }
        if self.haptics { f |= 1 << 3; }
        if self.keep_screen_on { f |= 1 << 4; }
        f
    }

    fn from_bytes(flags: u8, default_color: u8, accent_color: u8, sort: u8) -> Self {
        Self {
            light_mode: (flags & (1 << 0)) != 0,
            large_text: (flags & (1 << 1)) != 0,
            auto_caps: (flags & (1 << 2)) != 0,
            haptics: (flags & (1 << 3)) != 0,
            keep_screen_on: (flags & (1 << 4)) != 0,
            default_color: NoteColor::from_u8(default_color),
            accent_color: NoteColor::from_u8(accent_color),
            sort_order: SortOrder::from_u8(sort),
        }
    }
}

/// Complete app state persisted in `/NAND:/wp2apps/N.dat`.
pub struct Model {
    pub settings: Settings,
    pub notes: [Note; MAX_NOTES],
    pub count: usize,
    pub templates: [Note; MAX_TEMPLATES],
    pub template_count: usize,
    pub next_id: u16,
    /// `true` once loaded from flash or seeded with demo notes.
    pub initialized: bool,
}

impl Model {
    pub const fn new() -> Self {
        Self {
            settings: Settings::default(),
            notes: [Note::empty(); MAX_NOTES],
            count: 0,
            templates: [Note::empty(); MAX_TEMPLATES],
            template_count: 0,
            next_id: 1,
            initialized: false,
        }
    }

    /// Seeds the 4 default editable templates (Todo, Shopping, Meeting, Remember).
    pub fn init_default_templates(&mut self) {
        self.template_count = 0;
        let mut t0 = Note::empty();
        t0.kind = NoteKind::Checklist;
        t0.color = NoteColor::Sky;
        t0.set_title("Todo");
        t0.add_item("top priority", false);
        t0.add_item("follow up", false);
        self.templates[0] = t0;

        let mut t1 = Note::empty();
        t1.kind = NoteKind::Checklist;
        t1.color = NoteColor::Mint;
        t1.set_title("Shopping");
        t1.add_item("milk", false);
        t1.add_item("bread", false);
        t1.add_item("eggs", false);
        self.templates[1] = t1;

        let mut t2 = Note::empty();
        t2.kind = NoteKind::Text;
        t2.color = NoteColor::Amber;
        t2.set_title("Meeting");
        t2.set_text_body("notes: ");
        self.templates[2] = t2;

        let mut t3 = Note::empty();
        t3.kind = NoteKind::Text;
        t3.color = NoteColor::Coral;
        t3.pinned = true;
        t3.set_title("Remember");
        self.templates[3] = t3;

        self.template_count = 4;
    }

    pub fn create_from_user_template(&mut self, tmpl_idx: usize) -> Option<usize> {
        if tmpl_idx >= self.template_count || self.count >= MAX_NOTES {
            return None;
        }
        let mut note = self.templates[tmpl_idx];
        note.id = self.alloc_id();
        if self.encoded_len() + note.encoded_len() > BLOB_MAX {
            return None;
        }
        for i in (0..self.count).rev() {
            self.notes[i + 1] = self.notes[i];
        }
        self.notes[0] = note;
        self.count += 1;
        Some(0)
    }

    pub fn save_note_as_template(&mut self, note_id: u16) -> bool {
        if self.template_count >= MAX_TEMPLATES {
            return false;
        }
        let Some(idx) = self.find(note_id) else { return false };
        let mut tmpl = self.notes[idx];
        tmpl.id = 0;
        let need = 3 + tmpl.title_len as usize + tmpl.body_len as usize;
        if self.encoded_len() + need > BLOB_MAX {
            return false;
        }
        for i in (0..self.template_count).rev() {
            self.templates[i + 1] = self.templates[i];
        }
        self.templates[0] = tmpl;
        self.template_count += 1;
        true
    }

    pub fn add_custom_template(&mut self, kind: NoteKind, color: NoteColor, title: &str, body: &str) -> bool {
        if self.template_count >= MAX_TEMPLATES {
            return false;
        }
        let mut tmpl = Note::empty();
        tmpl.kind = kind;
        tmpl.color = color;
        tmpl.set_title(title);
        if kind == NoteKind::Text {
            tmpl.set_text_body(body);
        }
        let need = 3 + tmpl.title_len as usize + tmpl.body_len as usize;
        if self.encoded_len() + need > BLOB_MAX {
            return false;
        }
        for i in (0..self.template_count).rev() {
            self.templates[i + 1] = self.templates[i];
        }
        self.templates[0] = tmpl;
        self.template_count += 1;
        true
    }

    pub fn remove_template(&mut self, idx: usize) -> bool {
        if idx >= self.template_count {
            return false;
        }
        for i in idx + 1..self.template_count {
            self.templates[i - 1] = self.templates[i];
        }
        self.template_count -= 1;
        true
    }

    pub fn clear_all_notes(&mut self) {
        self.count = 0;
    }

    /// Seeds initial demo sticky notes and a checklist on first launch (when storage is empty).
    pub fn seed_demo(&mut self) {
        self.count = 0;
        self.next_id = 1;
        self.initialized = true;

        if let Some(idx) = self.create_note(NoteKind::Text, NoteColor::Amber, "Welcome!") {
            self.notes[idx].pinned = true;
            self.notes[idx].set_text_body(
                "Tap + Note or + List to add sticky notes. Turn the crown to scroll, tap a note to edit or recolor.",
            );
        }

        if let Some(idx) = self.create_note(NoteKind::Checklist, NoteColor::Mint, "Groceries") {
            let n = &mut self.notes[idx];
            n.add_item("milk", false);
            n.add_item("coffee", true);
            n.add_item("bread", false);
            n.add_item("apples", false);
        }

        if let Some(idx) = self.create_note(NoteKind::Text, NoteColor::Sky, "Quick tip") {
            self.notes[idx].set_text_body(
                "Pin important notes to keep them at the top. Changes save locally on your watch.",
            );
        }
    }

    /// Current total encoded byte length in the 4 KB storage blob (notes + settings + templates).
    pub fn encoded_len(&self) -> usize {
        let mut total = HEADER_LEN + SETTINGS_TRAILER_LEN + 5;
        for i in 0..self.count {
            total += self.notes[i].encoded_len();
        }
        for i in 0..self.template_count {
            let t = &self.templates[i];
            total += 3 + t.title_len as usize + t.body_len as usize;
        }
        total
    }

    /// Storage usage percentage (`0..=100`).
    pub fn storage_pct(&self) -> usize {
        (self.encoded_len() * 100 / BLOB_MAX).min(100)
    }

    /// Finds a note's index by its stable `id`.
    pub fn find(&self, id: u16) -> Option<usize> {
        (0..self.count).find(|&i| self.notes[i].id == id)
    }

    /// Returns indices of notes in Home screen order filtered by `filter`: pinned first, then unpinned.
    pub fn filtered_indices(&self, filter: Filter) -> ([usize; MAX_NOTES], usize) {
        let mut out = [0usize; MAX_NOTES];
        let mut n = 0;
        let matches = |note: &Note| match filter {
            Filter::All => true,
            Filter::Pinned => note.pinned,
            Filter::Lists => note.kind == NoteKind::Checklist,
        };
        match self.settings.sort_order {
            SortOrder::PinnedFirst => {
                for i in 0..self.count {
                    if self.notes[i].pinned && matches(&self.notes[i]) {
                        out[n] = i;
                        n += 1;
                    }
                }
                for i in 0..self.count {
                    if !self.notes[i].pinned && matches(&self.notes[i]) {
                        out[n] = i;
                        n += 1;
                    }
                }
            }
            SortOrder::Newest => {
                for i in 0..self.count {
                    if matches(&self.notes[i]) {
                        out[n] = i;
                        n += 1;
                    }
                }
            }
            SortOrder::TitleAZ => {
                for i in 0..self.count {
                    if matches(&self.notes[i]) {
                        out[n] = i;
                        n += 1;
                    }
                }
                // Simple insertion sort by case-insensitive ASCII display_title
                for i in 1..n {
                    let mut j = i;
                    while j > 0 {
                        let a = self.notes[out[j - 1]].display_title().as_bytes();
                        let b = self.notes[out[j]].display_title().as_bytes();
                        if cmp_ascii_ci(a, b) == core::cmp::Ordering::Greater {
                            out.swap(j - 1, j);
                            j -= 1;
                        } else {
                            break;
                        }
                    }
                }
            }
        }
        (out, n)
    }

    /// Returns indices of notes in Home screen order: pinned first, then unpinned (preserving relative order).
    pub fn ordered_indices(&self) -> ([usize; MAX_NOTES], usize) {
        self.filtered_indices(Filter::All)
    }

    /// Creates a new note at the top of the list (index 0) so newly created notes are immediately visible.
    /// Returns its index, or `None` if `MAX_NOTES` or storage budget is reached.
    pub fn create_note(&mut self, kind: NoteKind, color: NoteColor, title: &str) -> Option<usize> {
        if self.count >= MAX_NOTES {
            return None;
        }
        let mut note = Note::empty();
        note.id = self.alloc_id();
        note.kind = kind;
        note.color = color;
        note.set_title(title);
        if self.encoded_len() + note.encoded_len() > BLOB_MAX {
            return None;
        }
        // Insert at front so newest notes appear first within their pinned/unpinned group.
        for i in (0..self.count).rev() {
            self.notes[i + 1] = self.notes[i];
        }
        self.notes[0] = note;
        self.count += 1;
        Some(0)
    }

    /// Updates a text note's title and body if it fits in the 4 KB storage blob.
    pub fn update_text_note(&mut self, id: u16, title: &str, body: &str) -> bool {
        let Some(idx) = self.find(id) else { return false };
        let old_len = self.notes[idx].encoded_len();
        let mut updated = self.notes[idx];
        updated.set_title(title);
        updated.set_text_body(body);
        if self.encoded_len() - old_len + updated.encoded_len() > BLOB_MAX {
            return false;
        }
        self.notes[idx] = updated;
        true
    }

    /// Updates any note's title if it fits in the 4 KB storage blob.
    pub fn update_title(&mut self, id: u16, title: &str) -> bool {
        let Some(idx) = self.find(id) else { return false };
        let old_len = self.notes[idx].encoded_len();
        let mut updated = self.notes[idx];
        updated.set_title(title);
        if self.encoded_len() - old_len + updated.encoded_len() > BLOB_MAX {
            return false;
        }
        self.notes[idx] = updated;
        true
    }

    /// Adds a checklist item to note `id` if it fits in both the note and the 4 KB storage blob.
    pub fn add_check_item(&mut self, id: u16, text: &str) -> bool {
        let Some(idx) = self.find(id) else { return false };
        let old_len = self.notes[idx].encoded_len();
        let mut updated = self.notes[idx];
        if !updated.add_item(text, false) {
            return false;
        }
        if self.encoded_len() - old_len + updated.encoded_len() > BLOB_MAX {
            return false;
        }
        self.notes[idx] = updated;
        true
    }

    /// Updates checklist item `item_idx` on note `id` if it fits in the 4 KB storage blob.
    pub fn update_check_item(&mut self, id: u16, item_idx: usize, text: &str) -> bool {
        let Some(idx) = self.find(id) else { return false };
        let old_len = self.notes[idx].encoded_len();
        let mut updated = self.notes[idx];
        if !updated.set_item(item_idx, text) {
            return false;
        }
        if self.encoded_len() - old_len + updated.encoded_len() > BLOB_MAX {
            return false;
        }
        self.notes[idx] = updated;
        true
    }

    /// Converts note `id` between plain-text and checklist if the result fits in the 4 KB storage blob.
    pub fn toggle_kind(&mut self, id: u16) -> bool {
        let Some(idx) = self.find(id) else { return false };
        let old_len = self.notes[idx].encoded_len();
        let mut updated = self.notes[idx];
        match updated.kind {
            NoteKind::Text => updated.convert_to_checklist(),
            NoteKind::Checklist => updated.convert_to_text(),
        }
        if self.encoded_len() - old_len + updated.encoded_len() > BLOB_MAX {
            return false;
        }
        self.notes[idx] = updated;
        true
    }

    /// Aggregate stats for the stub 10+ multi-column widget card: `(total_notes, pinned_count, tasks_done, tasks_total)`.
    pub fn widget_stats(&self) -> (usize, usize, usize, usize) {
        let mut pinned = 0usize;
        let mut done = 0usize;
        let mut total = 0usize;
        for i in 0..self.count {
            let n = &self.notes[i];
            if n.pinned {
                pinned += 1;
            }
            if n.kind == NoteKind::Checklist {
                let (d, t) = n.checklist_progress();
                done += d;
                total += t;
            }
        }
        (self.count, pinned, done, total)
    }

    /// Deletes note `id`. Returns `true` if found and deleted.
    pub fn delete_note(&mut self, id: u16) -> bool {
        let Some(idx) = self.find(id) else { return false };
        for i in idx + 1..self.count {
            self.notes[i - 1] = self.notes[i];
        }
        self.count -= 1;
        true
    }

    /// Toggles pinned state of note `id`. Returns new pinned state.
    pub fn toggle_pin(&mut self, id: u16) -> Option<bool> {
        let idx = self.find(id)?;
        self.notes[idx].pinned = !self.notes[idx].pinned;
        Some(self.notes[idx].pinned)
    }

    /// Sets color of note `id`.
    pub fn set_color(&mut self, id: u16, color: NoteColor) -> bool {
        let Some(idx) = self.find(id) else { return false };
        self.notes[idx].color = color;
        true
    }

    /// Summary string for the optional watch widget card (at most 39 bytes).
    pub fn widget_summary(&self) -> StrBuf<39> {
        let mut s = StrBuf::new();
        let (order, n) = self.ordered_indices();
        if n == 0 {
            s.push_str("No notes");
            return s;
        }
        let top = &self.notes[order[0]];
        s.push_str(top.display_title());
        if top.kind == NoteKind::Checklist {
            let (done, total) = top.checklist_progress();
            s.push_str(" (");
            s.push_usize(done);
            s.push_byte(b'/');
            s.push_usize(total);
            s.push_byte(b')');
        }
        s
    }

    /// Serializes all notes into `out` (at most `BLOB_MAX` bytes). Returns bytes written.
    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[0..4].copy_from_slice(&MAGIC);
        out[4..6].copy_from_slice(&self.next_id.to_le_bytes());
        out[6] = self.count as u8;
        out[7] = if self.initialized { 1 } else { 0 };
        let mut w = HEADER_LEN;
        let mut written = 0u8;
        for i in 0..self.count {
            let n = &self.notes[i];
            let need = n.encoded_len();
            if w + need > BLOB_MAX {
                break;
            }
            out[w..w + 2].copy_from_slice(&n.id.to_le_bytes());
            let mut flags = (n.color as u8) & COLOR_MASK;
            if n.pinned {
                flags |= FLAG_PINNED;
            }
            if n.kind == NoteKind::Checklist {
                flags |= FLAG_CHECKLIST;
            }
            out[w + 2] = flags;
            out[w + 3] = n.title_len;
            let tl = n.title_len as usize;
            out[w + 4..w + 4 + tl].copy_from_slice(&n.title[..tl]);
            let bp = w + 4 + tl;
            out[bp] = n.body_len;
            let bl = n.body_len as usize;
            out[bp + 1..bp + 1 + bl].copy_from_slice(&n.body[..bl]);
            w = bp + 1 + bl;
            written += 1;
        }
        out[6] = written;

        // Append optional `ST01` settings trailer (8 bytes)
        if w + SETTINGS_TRAILER_LEN <= BLOB_MAX {
            out[w..w + 4].copy_from_slice(&MAGIC_SETTINGS);
            out[w + 4] = self.settings.to_flags();
            out[w + 5] = self.settings.default_color as u8;
            out[w + 6] = self.settings.accent_color as u8;
            out[w + 7] = self.settings.sort_order as u8;
            w += SETTINGS_TRAILER_LEN;
        }

        // Append optional `TP01` editable templates trailer
        if w + 5 <= BLOB_MAX {
            let tp_start = w;
            out[w..w + 4].copy_from_slice(&MAGIC_TEMPLATES);
            w += 5;
            let mut tp_written = 0u8;
            for i in 0..self.template_count {
                let n = &self.templates[i];
                let need = 3 + n.title_len as usize + n.body_len as usize;
                if w + need > BLOB_MAX {
                    break;
                }
                let mut flags = (n.color as u8) & COLOR_MASK;
                if n.pinned { flags |= FLAG_PINNED; }
                if n.kind == NoteKind::Checklist { flags |= FLAG_CHECKLIST; }
                out[w] = flags;
                out[w + 1] = n.title_len;
                let tl = n.title_len as usize;
                out[w + 2..w + 2 + tl].copy_from_slice(&n.title[..tl]);
                let bp = w + 2 + tl;
                out[bp] = n.body_len;
                let bl = n.body_len as usize;
                out[bp + 1..bp + 1 + bl].copy_from_slice(&n.body[..bl]);
                w = bp + 1 + bl;
                tp_written += 1;
            }
            out[tp_start + 4] = tp_written;
        }
        w
    }

    /// Deserializes from a flash blob. Returns `true` if a valid `NT01` blob was loaded.
    pub fn load(&mut self, data: &[u8]) -> bool {
        if data.len() < HEADER_LEN || data[0..4] != MAGIC {
            return false;
        }
        let next_id = u16::from_le_bytes([data[4], data[5]]);
        let count = (data[6] as usize).min(MAX_NOTES);
        let initialized = data[7] != 0;
        let mut pos = HEADER_LEN;
        let mut loaded = 0usize;
        let mut max_id = 0u16;

        for _ in 0..count {
            if pos + 4 > data.len() {
                break;
            }
            let id = u16::from_le_bytes([data[pos], data[pos + 1]]);
            let flags = data[pos + 2];
            let tl = data[pos + 3] as usize;
            if tl > TITLE_MAX || pos + 4 + tl + 1 > data.len() {
                break;
            }
            let bp = pos + 4 + tl;
            let bl = data[bp] as usize;
            if bl > BODY_MAX || bp + 1 + bl > data.len() {
                break;
            }
            let mut note = Note::empty();
            note.id = id;
            note.color = NoteColor::from_u8(flags & COLOR_MASK);
            note.pinned = (flags & FLAG_PINNED) != 0;
            note.kind = if (flags & FLAG_CHECKLIST) != 0 {
                NoteKind::Checklist
            } else {
                NoteKind::Text
            };
            note.title[..tl].copy_from_slice(&data[pos + 4..pos + 4 + tl]);
            note.title_len = tl as u8;
            note.body[..bl].copy_from_slice(&data[bp + 1..bp + 1 + bl]);
            note.body_len = bl as u8;

            // Validate UTF-8 for text notes (corrupt tail protection)
            if core::str::from_utf8(&note.title[..tl]).is_err() {
                note.title_len = 0;
            }
            if note.kind == NoteKind::Text && core::str::from_utf8(&note.body[..bl]).is_err() {
                note.body_len = 0;
            }

            if id > max_id {
                max_id = id;
            }
            self.notes[loaded] = note;
            loaded += 1;
            pos = bp + 1 + bl;
        }

        self.count = loaded;
        self.next_id = next_id.max(max_id.wrapping_add(1)).max(1);
        self.initialized = initialized || loaded > 0;

        // Read optional `ST01` settings trailer (supports 8-byte v0.3+ and legacy 7-byte format)
        if pos + 7 <= data.len() && data[pos..pos + 4] == MAGIC_SETTINGS {
            let is_legacy_7 = pos + 7 == data.len()
                || (pos + 11 <= data.len() && data[pos + 7..pos + 11] == MAGIC_TEMPLATES);
            if is_legacy_7 {
                self.settings = Settings::from_bytes(
                    data[pos + 4],
                    data[pos + 5],
                    data[pos + 5],
                    data[pos + 6],
                );
                pos += 7;
            } else if pos + SETTINGS_TRAILER_LEN <= data.len() {
                self.settings = Settings::from_bytes(
                    data[pos + 4],
                    data[pos + 5],
                    data[pos + 6],
                    data[pos + 7],
                );
                pos += SETTINGS_TRAILER_LEN;
            }
        }

        // Read optional `TP01` editable templates trailer
        if pos + 5 <= data.len() && data[pos..pos + 4] == MAGIC_TEMPLATES {
            let tc = (data[pos + 4] as usize).min(MAX_TEMPLATES);
            pos += 5;
            self.template_count = 0;
            for _ in 0..tc {
                if pos + 2 > data.len() { break; }
                let flags = data[pos];
                let tl = data[pos + 1] as usize;
                if tl > TITLE_MAX || pos + 2 + tl + 1 > data.len() { break; }
                let bp = pos + 2 + tl;
                let bl = data[bp] as usize;
                if bl > BODY_MAX || bp + 1 + bl > data.len() { break; }
                let mut tmpl = Note::empty();
                tmpl.color = NoteColor::from_u8(flags & COLOR_MASK);
                tmpl.pinned = (flags & FLAG_PINNED) != 0;
                tmpl.kind = if (flags & FLAG_CHECKLIST) != 0 { NoteKind::Checklist } else { NoteKind::Text };
                tmpl.title[..tl].copy_from_slice(&data[pos + 2..pos + 2 + tl]);
                tmpl.title_len = tl as u8;
                tmpl.body[..bl].copy_from_slice(&data[bp + 1..bp + 1 + bl]);
                tmpl.body_len = bl as u8;
                self.templates[self.template_count] = tmpl;
                self.template_count += 1;
                pos = bp + 1 + bl;
            }
        }
        true
    }

    fn alloc_id(&mut self) -> u16 {
        let mut id = self.next_id.max(1);
        while self.find(id).is_some() {
            id = id.wrapping_add(1).max(1);
        }
        self.next_id = id.wrapping_add(1).max(1);
        id
    }
}

fn cmp_ascii_ci(a: &[u8], b: &[u8]) -> core::cmp::Ordering {
    let len = a.len().min(b.len());
    for i in 0..len {
        let ca = a[i].to_ascii_lowercase();
        let cb = b[i].to_ascii_lowercase();
        if ca != cb {
            return ca.cmp(&cb);
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_seeding_and_roundtrip() {
        let mut m = Model::new();
        m.seed_demo();
        assert!(m.initialized);
        assert_eq!(m.count, 3);
        let (ord, n) = m.ordered_indices();
        assert_eq!(n, 3);
        // Welcome note is pinned so it must be first in display order
        assert_eq!(m.notes[ord[0]].title(), "Welcome!");
        assert!(m.notes[ord[0]].pinned);

        let mut blob = [0u8; BLOB_MAX];
        let written = m.save(&mut blob);
        assert!(written > HEADER_LEN && written < BLOB_MAX);

        let mut m2 = Model::new();
        assert!(m2.load(&blob[..written]));
        assert_eq!(m2.count, m.count);
        assert!(m2.initialized);
        for i in 0..m.count {
            assert_eq!(m2.notes[i].id, m.notes[i].id);
            assert_eq!(m2.notes[i].title(), m.notes[i].title());
            assert_eq!(m2.notes[i].color, m.notes[i].color);
            assert_eq!(m2.notes[i].pinned, m.notes[i].pinned);
            assert_eq!(m2.notes[i].kind, m.notes[i].kind);
            assert_eq!(m2.notes[i].text_body(), m.notes[i].text_body());
            assert_eq!(m2.notes[i].item_count(), m.notes[i].item_count());
        }
    }

    #[test]
    fn deleting_all_notes_preserves_initialized_flag() {
        let mut m = Model::new();
        m.seed_demo();
        while m.count > 0 {
            let id = m.notes[0].id;
            assert!(m.delete_note(id));
        }
        assert_eq!(m.count, 0);
        let mut blob = [0u8; BLOB_MAX];
        let len = m.save(&mut blob);
        assert_eq!(len, HEADER_LEN + SETTINGS_TRAILER_LEN + 5);

        let mut m2 = Model::new();
        assert!(m2.load(&blob[..len]));
        assert!(m2.initialized);
        assert_eq!(m2.count, 0);
        assert_eq!(m2.widget_summary().as_str(), "No notes");
    }

    #[test]
    fn checklist_operations() {
        let mut note = Note::empty();
        note.kind = NoteKind::Checklist;
        assert!(note.add_item("buy milk", false));
        assert!(note.add_item("walk dog", true));
        assert!(note.add_item("call mom", false));
        assert!(!note.add_item("   ", false)); // blank rejected
        assert_eq!(note.checklist_progress(), (1, 3));
        assert_eq!(note.item(0), Some(CheckItemRef { done: false, text: "buy milk" }));
        assert_eq!(note.item(1), Some(CheckItemRef { done: true, text: "walk dog" }));

        assert_eq!(note.toggle_item(0), Some(true));
        assert_eq!(note.checklist_progress(), (2, 3));

        assert_eq!(note.clear_done_items(), 2);
        assert_eq!(note.item_count(), 1);
        assert_eq!(note.item(0), Some(CheckItemRef { done: false, text: "call mom" }));

        assert!(note.remove_item(0));
        assert_eq!(note.item_count(), 0);
        assert_eq!(note.preview().as_str(), "Empty checklist");
    }

    #[test]
    fn storage_budget_enforced() {
        let mut m = Model::new();
        let long_body = "x".repeat(BODY_MAX);
        let long_title = "t".repeat(TITLE_MAX);
        let mut created = 0;
        for _ in 0..MAX_NOTES {
            if let Some(idx) = m.create_note(NoteKind::Text, NoteColor::Coral, &long_title) {
                let id = m.notes[idx].id;
                if m.update_text_note(id, &long_title, &long_body) {
                    created += 1;
                } else {
                    m.delete_note(id);
                    break;
                }
            } else {
                break;
            }
        }
        assert!(created >= 12);
        assert!(m.encoded_len() <= BLOB_MAX);
        let mut blob = [0u8; BLOB_MAX];
        let written = m.save(&mut blob);
        assert!(written <= BLOB_MAX);
    }

    #[test]
    fn pin_and_color_and_ordering() {
        let mut m = Model::new();
        let a = m.notes[m.create_note(NoteKind::Text, NoteColor::Amber, "First").unwrap()].id;
        let b = m.notes[m.create_note(NoteKind::Text, NoteColor::Mint, "Second").unwrap()].id;
        assert!(m.set_color(a, NoteColor::Lavender));
        assert_eq!(m.toggle_pin(a), Some(true));

        let (ord, n) = m.ordered_indices();
        assert_eq!(n, 2);
        assert_eq!(m.notes[ord[0]].id, a);
        assert_eq!(m.notes[ord[0]].color, NoteColor::Lavender);
        assert_eq!(m.notes[ord[1]].id, b);
    }

    #[test]
    fn filters_templates_conversion_and_item_editing() {
        let mut m = Model::new();
        m.seed_demo();
        assert_eq!(m.widget_stats(), (3, 1, 1, 4));

        // Filter: Pinned -> 1, Lists -> 1, All -> 3
        assert_eq!(m.filtered_indices(Filter::Pinned).1, 1);
        assert_eq!(m.filtered_indices(Filter::Lists).1, 1);
        assert_eq!(m.filtered_indices(Filter::All).1, 3);

        // Edit existing checklist item while preserving its done flag
        let list_idx = m.filtered_indices(Filter::Lists).0[0];
        let list_id = m.notes[list_idx].id;
        assert!(m.update_check_item(list_id, 1, "oat milk"));
        let updated = m.notes[m.find(list_id).unwrap()].item(1).unwrap();
        assert_eq!(updated.text, "oat milk");
        assert!(updated.done);

        // Convert checklist -> text -> checklist
        assert!(m.toggle_kind(list_id));
        assert_eq!(m.notes[m.find(list_id).unwrap()].kind, NoteKind::Text);
        assert!(m.notes[m.find(list_id).unwrap()].text_body().contains("oat milk"));
        assert!(m.toggle_kind(list_id));
        assert_eq!(m.notes[m.find(list_id).unwrap()].kind, NoteKind::Checklist);
        assert_eq!(m.notes[m.find(list_id).unwrap()].item_count(), 4);

        // Editable user templates (default seeding, create from template, custom add, save as tpl, remove, round-trip)
        m.init_default_templates();
        assert_eq!(m.template_count, 4);
        for i in 0..4 {
            let idx = m.create_from_user_template(i).unwrap();
            assert!(!m.notes[idx].title().is_empty());
        }
        assert_eq!(m.count, 7);
        assert!(m.add_custom_template(NoteKind::Text, NoteColor::Lavender, "Standup", "Yesterday / Today"));
        assert_eq!(m.template_count, 5);
        assert!(m.save_note_as_template(list_id));
        assert_eq!(m.template_count, 6);
        assert!(m.remove_template(0));
        assert_eq!(m.template_count, 5);

        // Settings round-trip with separate accent_color & default_color + Light mode palette
        m.settings.light_mode = true;
        m.settings.accent_color = NoteColor::Sky;
        m.settings.default_color = NoteColor::Mint;
        m.settings.large_text = true;
        m.settings.sort_order = SortOrder::TitleAZ;
        m.settings.auto_caps = true;
        m.settings.haptics = false;
        m.settings.keep_screen_on = false;
        let pal_light = m.settings.palette();
        assert!(pal_light.light_mode);
        assert_eq!(pal_light.accent, NoteColor::Sky.light_accent());
        assert_ne!(pal_light.bg, 0x0000);

        let mut blob = [0u8; BLOB_MAX];
        let n = m.save(&mut blob);
        assert_eq!(n, m.encoded_len());
        let mut m2 = Model::new();
        assert!(m2.load(&blob[..n]));
        assert_eq!(m2.settings, m.settings);
        assert_eq!(m2.template_count, m.template_count);
        assert_eq!(m2.templates[0].title(), "Standup");
    }
}
