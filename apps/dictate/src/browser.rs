//! Bounded directory pages and note-reader requests. The phone retains the file bindings.
use crate::model::{Entry, History, NAME_MAX, PAGE_SIZE, PREVIEW_MAX};
use companion_rpc as rpc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    List(u32),
    Read(rpc::NoteId, u32),
    Delete(rpc::NoteId),
}

pub struct Browser {
    pub history: History,
    pub online: bool,
    pub total: u32,
    pub offset: u32,
    page_stride: u8,
    pub text_offset: u32,
    pub more: bool,
    pub busy: bool,
    pub failed: bool,
    pub action: Action,
    id: u8,
    send: bool,
    deadline: u32,
    seen: u32,
    count: u8,
    list_step: u8,
    staged: History,
    staged_total: u32,
    transcript: rpc::Transcript,
}
impl Browser {
    pub const fn new() -> Self {
        Self {
            history: History::new(),
            online: false,
            total: 0,
            offset: 0,
            page_stride: PAGE_SIZE as u8,
            text_offset: 0,
            more: false,
            busy: false,
            failed: false,
            action: Action::List(0),
            id: 128,
            send: false,
            deadline: 0,
            seen: 0,
            count: 0,
            list_step: 9,
            staged: History::new(),
            staged_total: 0,
            transcript: rpc::Transcript::EMPTY,
        }
    }
    pub fn start(&mut self, action: Action, now: u32) {
        self.begin(action, now);
    }
    #[cfg(test)]
    pub fn start_list(&mut self, offset: u32, now: u32) {
        self.begin(Action::List(offset), now);
    }
    pub fn retry(&mut self, now: u32) {
        let action = self.action;
        self.begin(action, now);
    }
    pub fn prev_offset(&self) -> u32 {
        self.offset.saturating_sub(self.page_stride as u32)
    }
    fn begin(&mut self, action: Action, now: u32) {
        self.action = action;
        if let Action::Read(_, offset) = action {
            self.text_offset = offset;
            self.more = false;
        }
        self.id = self.id.wrapping_add(1) | 128;
        self.busy = true;
        self.failed = false;
        self.send = true;
        self.deadline = now.wrapping_add(10000);
        self.seen = 0;
        self.count = 0;
        self.staged.clear();
        self.transcript.clear();
    }
    pub fn poll(&self) -> Option<rpc::Msg> {
        if !self.busy || !self.send {
            return None;
        }
        let mut a = [0u8; 21];
        let n = match self.action {
            Action::List(offset) => {
                a[0] = self.list_step;
                a[1..5].copy_from_slice(&offset.to_le_bytes());
                5
            }
            Action::Read(id, offset) => {
                a[0] = 7;
                a[1..17].copy_from_slice(&id);
                a[17..21].copy_from_slice(&offset.to_le_bytes());
                21
            }
            Action::Delete(id) => {
                a[0] = 8;
                a[1..17].copy_from_slice(&id);
                17
            }
        };
        rpc::request(self.id, rpc::method::AUDIO_TRANSCRIBE, &a[..n])
    }
    pub fn sent(&mut self, rc: i32) {
        if rc == -11 {
            return;
        }
        self.send = false;
        if rc != 0 {
            self.fail();
        }
    }
    pub fn tick(&mut self, now: u32) {
        if self.busy && now.wrapping_sub(self.deadline) as i32 >= 0 {
            self.fail();
        }
    }
    fn fail(&mut self) {
        self.busy = false;
        self.failed = true;
    }
    /// Returns the completed operation. Invalid, stale and incomplete responses never change the visible page.
    pub fn reply(
        &mut self,
        msg: &[u8],
        text: &mut [u8; rpc::TRANSCRIPT_MAX],
        len: &mut usize,
    ) -> Option<Action> {
        let r = rpc::reply(msg)?;
        if !self.busy || r.id != self.id {
            return None;
        }
        if r.status != rpc::OK {
            if r.status == rpc::BAD_REQUEST
                && self.list_step == 9
                && matches!(self.action, Action::List(_))
            {
                self.list_step = 6;
                self.id = self.id.wrapping_add(1) | 128;
                self.send = true;
                self.seen = 0;
                self.count = 0;
                self.staged.clear();
                self.deadline = self.deadline.saturating_add(10000);
                return None;
            }
            self.fail();
            return None;
        }
        if matches!(self.action, Action::Delete(_)) {
            if r.total != 0 {
                self.fail();
                return None;
            }
            self.busy = false;
            return Some(self.action);
        }
        if r.total == 0
            || r.total > 24
            || r.index >= r.total
            || (self.count != 0 && self.count != r.total)
        {
            self.fail();
            return None;
        }
        self.count = r.total;
        match self.action {
            Action::List(_) => {
                if r.total > PAGE_SIZE as u8 + 1 {
                    self.fail();
                    return None;
                }
                if r.index == 0 {
                    if r.record.len() != 4 {
                        self.fail();
                        return None;
                    }
                    // Publish only after all the entries have arrived.
                    self.staged_total = u32::from_le_bytes(r.record.try_into().unwrap());
                } else {
                    let mut entry = Entry::EMPTY;
                    if self.list_step == 9 {
                        if !(19..=114).contains(&r.record.len()) {
                            self.fail();
                            return None;
                        }
                        let name_len = r.record[16] as usize;
                        if name_len == 0 || name_len > NAME_MAX || r.record.len() < 18 + name_len {
                            self.fail();
                            return None;
                        }
                        let line_at = 17 + name_len;
                        let line_len = r.record[line_at] as usize;
                        if line_len > PREVIEW_MAX
                            || r.record.len() != line_at + 1 + line_len
                            || core::str::from_utf8(&r.record[17..17 + name_len]).is_err()
                            || core::str::from_utf8(&r.record[line_at + 1..]).is_err()
                        {
                            self.fail();
                            return None;
                        }
                        entry.note.copy_from_slice(&r.record[..16]);
                        entry.name_len = name_len as u8;
                        entry.name[..name_len].copy_from_slice(&r.record[17..17 + name_len]);
                        entry.preview_len = line_len as u8;
                        entry.preview[..line_len].copy_from_slice(&r.record[line_at + 1..]);
                    } else {
                        if !(16..=64).contains(&r.record.len())
                            || core::str::from_utf8(&r.record[16..]).is_err()
                        {
                            self.fail();
                            return None;
                        }
                        entry.note.copy_from_slice(&r.record[..16]);
                        entry.name_len = (r.record.len() - 16) as u8;
                        entry.name[..entry.name_len as usize].copy_from_slice(&r.record[16..]);
                    }
                    self.staged.entries[r.index as usize - 1] = entry;
                }
            }
            Action::Read(_, _) => {
                let record = if r.index == 0 {
                    if r.record.len() != 5 || r.record[0] > 1 {
                        self.fail();
                        return None;
                    }
                    self.more = r.record[0] == 1;
                    self.text_offset = u32::from_le_bytes(r.record[1..5].try_into().unwrap());
                    &[][..]
                } else {
                    r.record
                };
                if !self.transcript.put(r.index, r.total, record) {
                    self.fail();
                    return None;
                }
            }
            _ => {}
        }
        self.seen |= 1 << r.index;
        if self.seen != (1u32 << r.total) - 1 {
            return None;
        }
        match self.action {
            Action::List(offset) => {
                self.staged.len = r.total - 1;
                let page_len = self.staged.len as usize;
                self.history.copy_from(&self.staged);
                self.offset = offset;
                self.total = self.staged_total;
                if offset == 0
                    && page_len > 0
                    && page_len < PAGE_SIZE
                    && (page_len as u32) < self.total
                {
                    self.page_stride = page_len as u8;
                } else if page_len == PAGE_SIZE {
                    self.page_stride = PAGE_SIZE as u8;
                }
                self.online = true;
            }
            Action::Read(_, _) => {
                let Some(value) = self.transcript.text(text) else {
                    self.fail();
                    return None;
                };
                *len = value.len();
            }
            _ => {}
        }
        self.busy = false;
        Some(self.action)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;
    fn answer(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
        let mut out = std::vec![b'R', b'1', b'A', id, status, index, total];
        out.extend_from_slice(record);
        out
    }
    fn entry(note: [u8; 16], name: &str, line: &str) -> Vec<u8> {
        let mut out = note.to_vec();
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.push(line.len() as u8);
        out.extend_from_slice(line.as_bytes());
        out
    }
    #[test]
    fn directory_pages_publish_only_complete_replies_and_ignore_stale_requests() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::List(12), 100);
        let id = b.poll().unwrap().as_bytes()[3];
        let record = entry([9; 16], "External.md", "hello world");
        assert!(
            b.reply(&answer(id, rpc::OK, 1, 2, &record), &mut text, &mut len)
                .is_none()
        );
        assert!(!b.online);
        assert!(
            b.reply(
                &answer(id - 1, rpc::OK, 0, 2, &25u32.to_le_bytes()),
                &mut text,
                &mut len
            )
            .is_none()
        );
        assert!(matches!(
            b.reply(
                &answer(id, rpc::OK, 0, 2, &25u32.to_le_bytes()),
                &mut text,
                &mut len
            ),
            Some(Action::List(12))
        ));
        assert_eq!(b.offset, 12);
        assert_eq!(b.total, 25);
        assert_eq!(b.history.len, 1);
        assert_eq!(b.history.entries[0].name(), "External.md");
        assert_eq!(b.history.entries[0].preview(), "hello world");
    }
    #[test]
    fn old_companions_fall_back_to_plain_names() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::List(0), 0);
        let first = b.poll().unwrap();
        assert_eq!(first.as_bytes()[5], 9);
        let id = first.as_bytes()[3];
        assert!(
            b.reply(
                &answer(id, rpc::BAD_REQUEST, 0, 0, &[]),
                &mut text,
                &mut len
            )
            .is_none()
        );
        let second = b.poll().unwrap();
        assert_eq!(second.as_bytes()[5], 6);
        let id = second.as_bytes()[3];
        let record = [[7; 16].as_slice(), b"Plain.md"].concat();
        assert!(
            b.reply(&answer(id, rpc::OK, 1, 2, &record), &mut text, &mut len)
                .is_none()
        );
        assert!(matches!(
            b.reply(
                &answer(id, rpc::OK, 0, 2, &1u32.to_le_bytes()),
                &mut text,
                &mut len
            ),
            Some(Action::List(0))
        ));
        assert_eq!(b.history.entries[0].name(), "Plain.md");
        assert_eq!(b.history.entries[0].preview(), "");
    }
    #[test]
    fn reader_joins_out_of_order_text_and_records_continuation_offset() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::Read([3; 16], 2400), 0);
        let id = b.id;
        b.reply(
            &answer(id, rpc::OK, 1, 2, "Hello 🌍".as_bytes()),
            &mut text,
            &mut len,
        );
        let meta = [std::vec![1], 2399u32.to_le_bytes().to_vec()].concat();
        assert!(matches!(
            b.reply(&answer(id, rpc::OK, 0, 2, &meta), &mut text, &mut len),
            Some(Action::Read(_, 2400))
        ));
        assert_eq!(&text[..len], "Hello 🌍".as_bytes());
        assert!(b.more);
        assert_eq!(b.text_offset, 2399);
        b.start(Action::Read([4; 16], 0), 10);
        assert!(!b.more);
        assert_eq!(b.text_offset, 0);
    }
    #[test]
    fn failures_keep_visible_history_and_delete_waits_for_acknowledgement() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.history.len = 1;
        b.start(Action::Delete([3; 16]), 0);
        b.reply(
            &answer(b.id, rpc::UNAVAILABLE, 0, 0, &[]),
            &mut text,
            &mut len,
        );
        assert!(b.failed);
        assert_eq!(b.history.len, 1);
        b.start(Action::Delete([3; 16]), 0);
        b.sent(-11);
        assert!(b.poll().is_some());
        b.sent(0);
        assert!(b.poll().is_none());
        assert!(b.busy);
        assert!(matches!(
            b.reply(&answer(b.id, rpc::OK, 0, 0, &[]), &mut text, &mut len),
            Some(Action::Delete(_))
        ));
        b.start(Action::List(0), 0);
        b.tick(10000);
        assert!(b.failed);
        assert!(!b.busy);
    }
    #[test]
    fn explicit_pages_replace_the_visible_window_and_keep_a_stride() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        fn page(
            b: &mut Browser,
            text: &mut [u8; rpc::TRANSCRIPT_MAX],
            len: &mut usize,
            start: u8,
            count: u8,
            total: u32,
        ) {
            let id = b.poll().unwrap().as_bytes()[3];
            assert!(
                b.reply(
                    &answer(id, rpc::OK, 0, count + 1, &total.to_le_bytes()),
                    text,
                    len
                )
                .is_none()
            );
            for i in 0..count {
                let n = start + i;
                let record = entry([n; 16], &std::format!("N{n}.md"), "body");
                assert_eq!(
                    b.reply(&answer(id, rpc::OK, i + 1, count + 1, &record), text, len)
                        .is_some(),
                    i + 1 == count
                );
            }
        }
        b.start(Action::List(0), 0);
        page(&mut b, &mut text, &mut len, 0, 15, 31);
        assert_eq!((b.history.len, b.offset, b.total), (15, 0, 31));
        assert_eq!(b.history.entries[0].name(), "N0.md");
        assert_eq!(b.prev_offset(), 0);

        b.start(Action::List(15), 0);
        page(&mut b, &mut text, &mut len, 15, 15, 31);
        assert_eq!((b.history.len, b.offset), (15, 15));
        assert_eq!(b.history.entries[0].name(), "N15.md");
        assert_eq!(b.history.entries[14].name(), "N29.md");
        assert_eq!(b.prev_offset(), 0);

        b.start(Action::List(30), 0);
        page(&mut b, &mut text, &mut len, 30, 1, 31);
        assert_eq!((b.history.len, b.offset), (1, 30));
        assert_eq!(b.history.entries[0].name(), "N30.md");
        assert_eq!(b.prev_offset(), 15);

        b.start(Action::List(0), 0);
        page(&mut b, &mut text, &mut len, 0, 15, 25);
        assert_eq!((b.history.len, b.offset, b.total), (15, 0, 25));
    }

    #[test]
    fn old_companion_pages_of_twelve_set_the_previous_offset_stride() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.list_step = 6;
        b.start_list(0, 0);
        let id = b.poll().unwrap().as_bytes()[3];
        b.reply(
            &answer(id, rpc::OK, 0, 13, &25u32.to_le_bytes()),
            &mut text,
            &mut len,
        );
        for i in 0..12u8 {
            let record = [i; 16];
            b.reply(
                &answer(id, rpc::OK, i + 1, 13, &record),
                &mut text,
                &mut len,
            );
        }
        assert_eq!((b.history.len, b.offset), (12, 0));
        b.start(Action::List(12), 0);
        page_plain(&mut b, &mut text, &mut len, 12, 12, 25);
        assert_eq!(b.prev_offset(), 0);
        b.start(Action::List(24), 0);
        page_plain(&mut b, &mut text, &mut len, 24, 1, 25);
        assert_eq!(b.prev_offset(), 12);
    }

    fn page_plain(
        b: &mut Browser,
        text: &mut [u8; rpc::TRANSCRIPT_MAX],
        len: &mut usize,
        start: u8,
        count: u8,
        total: u32,
    ) {
        let id = b.poll().unwrap().as_bytes()[3];
        b.reply(
            &answer(id, rpc::OK, 0, count + 1, &total.to_le_bytes()),
            text,
            len,
        );
        for i in 0..count {
            let record = [start + i; 16];
            b.reply(&answer(id, rpc::OK, i + 1, count + 1, &record), text, len);
        }
    }

    #[test]
    fn malformed_pages_never_publish() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::List(0), 0);
        b.reply(&answer(b.id, rpc::OK, 1, 2, &[1; 15]), &mut text, &mut len);
        assert!(b.failed);
        assert!(!b.online);
    }
}
