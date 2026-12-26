//! Bounded document list/read requests. The phone owns file bindings, names and revisions.

use crate::model::{Entry, History, PAGE_SIZE};
use companion_rpc as rpc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    List { offset: u32, snapshot: u32 },
    Read { doc: rpc::DocumentId, offset: u32 },
}

pub struct Browser {
    pub history: History,
    pub online: bool,
    pub total: u32,
    pub offset: u32,
    pub snapshot: u32,
    page_stride: u8,
    pub text_offset: u32,
    pub more: bool,
    pub revision: u32,
    pub busy: bool,
    pub failed: bool,
    pub action: Action,
    id: u8,
    send: bool,
    deadline: u32,
    seen: u32,
    count: u8,
    staged: History,
    staged_total: u32,
    staged_snapshot: u32,
    head_more: bool,
    head_offset: u32,
    head_revision: u32,
    read_parts: [[u8; rpc::DOC_READ_RECORD]; 20],
    read_lens: [u8; 20],
}

impl Browser {
    pub const fn new() -> Self {
        Self {
            history: History::new(),
            online: false,
            total: 0,
            offset: 0,
            snapshot: 0,
            page_stride: PAGE_SIZE as u8,
            text_offset: 0,
            more: false,
            revision: 0,
            busy: false,
            failed: false,
            action: Action::List { offset: 0, snapshot: 0 },
            id: 127,
            send: false,
            deadline: 0,
            seen: 0,
            count: 0,
            staged: History::new(),
            staged_total: 0,
            staged_snapshot: 0,
            head_more: false,
            head_offset: 0,
            head_revision: 0,
            read_parts: [[0; rpc::DOC_READ_RECORD]; 20],
            read_lens: [0; 20],
        }
    }

    pub fn start(&mut self, action: Action, now: u32) {
        self.begin(action, now);
    }

    #[cfg(test)]
    pub fn start_list(&mut self, offset: u32, now: u32) {
        self.begin(Action::List { offset, snapshot: 0 }, now);
    }

    pub fn retry(&mut self, now: u32) {
        let action = match self.action {
            Action::List { offset, .. } => Action::List { offset, snapshot: 0 },
            Action::Read { doc, offset } => Action::Read { doc, offset },
        };
        self.begin(action, now);
    }

    pub fn prev_offset(&self) -> u32 {
        self.offset.saturating_sub(self.page_stride as u32)
    }

    fn begin(&mut self, action: Action, now: u32) {
        self.action = action;
        if let Action::Read { offset, .. } = action {
            self.text_offset = offset;
            self.more = false;
            self.revision = 0;
        }
        self.id = if self.id >= 128 && self.id <= 252 {
            self.id.wrapping_add(2)
        } else {
            129
        };
        self.busy = true;
        self.failed = false;
        self.send = true;
        self.deadline = now.wrapping_add(10000);
        self.seen = 0;
        self.count = 0;
        self.staged.clear();
        self.staged_total = 0;
        self.staged_snapshot = 0;
        self.head_more = false;
        self.head_offset = 0;
        self.head_revision = 0;
        self.read_lens = [0; 20];
    }

    pub fn poll(&self) -> Option<rpc::Msg> {
        if !self.busy || !self.send {
            return None;
        }
        match self.action {
            Action::List { offset, snapshot } => {
                Some(rpc::documents_list(self.id, offset, snapshot))
            }
            Action::Read { doc, offset } => Some(rpc::documents_read(self.id, doc, offset)),
        }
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
        self.send = false;
    }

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
            self.fail();
            return None;
        }
        if r.total == 0 || r.index >= r.total || (self.count != 0 && self.count != r.total) {
            self.fail();
            return None;
        }
        if self.seen & (1 << r.index) != 0 {
            self.fail();
            return None;
        }
        self.count = r.total;
        match self.action {
            Action::List { .. } => {
                if r.total > PAGE_SIZE as u8 + 1 {
                    self.fail();
                    return None;
                }
                if r.index == 0 {
                    let Some(head) = rpc::DocListHead::decode(r.record) else {
                        self.fail();
                        return None;
                    };
                    self.staged_total = head.total;
                    self.staged_snapshot = head.snapshot;
                } else {
                    let Some(d) = rpc::DocEntry::decode(r.record) else {
                        self.fail();
                        return None;
                    };
                    let mut e = Entry::EMPTY;
                    e.doc = d.id;
                    e.revision = d.revision;
                    let name = d.name.as_str().as_bytes();
                    let prev = d.preview.as_str().as_bytes();
                    if name.len() > e.name.len() || prev.len() > e.preview.len() {
                        self.fail();
                        return None;
                    }
                    e.name_len = name.len() as u8;
                    e.name[..name.len()].copy_from_slice(name);
                    e.preview_len = prev.len() as u8;
                    e.preview[..prev.len()].copy_from_slice(prev);
                    self.staged.entries[r.index as usize - 1] = e;
                }
            }
            Action::Read { offset, .. } => {
                if r.total > 21 {
                    self.fail();
                    return None;
                }
                if r.index == 0 {
                    let Some(head) = rpc::DocReadHead::decode(r.record) else {
                        self.fail();
                        return None;
                    };
                    if head.offset > offset || (offset == 0 && head.offset != 0) {
                        self.fail();
                        return None;
                    }
                    self.head_more = head.more;
                    self.head_offset = head.offset;
                    self.head_revision = head.revision;
                } else {
                    let i = r.index as usize - 1;
                    if i >= self.read_parts.len() || r.record.len() > rpc::DOC_READ_RECORD {
                        self.fail();
                        return None;
                    }
                    self.read_parts[i][..r.record.len()].copy_from_slice(r.record);
                    self.read_lens[i] = r.record.len() as u8;
                }
            }
        }
        self.seen |= 1 << r.index;
        if self.seen != (1u32 << r.total) - 1 {
            return None;
        }
        match self.action {
            Action::List { offset, .. } => {
                if self.staged_total == 0 && r.total > 1 {
                    self.fail();
                    return None;
                }
                self.staged.len = r.total - 1;
                let page_len = self.staged.len as usize;
                self.history.copy_from(&self.staged);
                self.offset = offset;
                self.snapshot = self.staged_snapshot;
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
            Action::Read { .. } => {
                let mut n = 0;
                for i in 0..r.total as usize - 1 {
                    let l = self.read_lens[i] as usize;
                    if n + l > text.len() || n + l > rpc::DOC_READ_MAX {
                        self.fail();
                        return None;
                    }
                    text[n..n + l].copy_from_slice(&self.read_parts[i][..l]);
                    n += l;
                }
                if core::str::from_utf8(&text[..n]).is_err() {
                    self.fail();
                    return None;
                }
                *len = n;
                self.more = self.head_more;
                self.text_offset = self.head_offset;
                self.revision = self.head_revision;
            }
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

    fn list_head(total: u32, snapshot: u32) -> Vec<u8> {
        let mut v = total.to_le_bytes().to_vec();
        v.extend_from_slice(&snapshot.to_le_bytes());
        v
    }

    fn list_entry(id: rpc::DocumentId, rev: u32, name: &str, preview: &str) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&rev.to_le_bytes());
        v.push(name.len() as u8);
        v.extend_from_slice(name.as_bytes());
        v.push(preview.len() as u8);
        v.extend_from_slice(preview.as_bytes());
        v
    }

    fn read_head(more: bool, offset: u32, rev: u32) -> Vec<u8> {
        let mut v = std::vec![more as u8];
        v.extend_from_slice(&offset.to_le_bytes());
        v.extend_from_slice(&rev.to_le_bytes());
        v
    }

    #[test]
    fn directory_pages_publish_only_complete_replies_and_keep_snapshot() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::List { offset: 15, snapshot: 7 }, 100);
        let id = b.poll().unwrap().as_bytes()[3];
        let record = list_entry([9; 16], 42, "External.md", "hello world");
        assert!(b.reply(&answer(id, rpc::OK, 1, 2, &record), &mut text, &mut len).is_none());
        assert!(!b.online);
        assert!(b.reply(&answer(id - 1, rpc::OK, 0, 2, &list_head(31, 8)), &mut text, &mut len).is_none());
        assert!(matches!(
            b.reply(&answer(id, rpc::OK, 0, 2, &list_head(31, 8)), &mut text, &mut len),
            Some(Action::List { offset: 15, snapshot: 7 })
        ));
        assert_eq!(b.offset, 15);
        assert_eq!(b.snapshot, 8);
        assert_eq!(b.total, 31);
        assert_eq!(b.history.len, 1);
        assert_eq!(b.history.entries[0].name(), "External.md");
        assert_eq!(b.history.entries[0].preview(), "hello world");
        assert_eq!(b.history.entries[0].revision, 42);
    }

    #[test]
    fn reader_joins_out_of_order_utf8_records_and_records_continuation_offset() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::Read { doc: [3; 16], offset: 2400 }, 0);
        let id = b.id;
        b.reply(&answer(id, rpc::OK, 1, 2, "Hello 🌍".as_bytes()), &mut text, &mut len);
        assert!(matches!(
            b.reply(&answer(id, rpc::OK, 0, 2, &read_head(true, 2399, 9)), &mut text, &mut len),
            Some(Action::Read { doc, offset: 2400 }) if doc == [3; 16]
        ));
        assert_eq!(&text[..len], "Hello 🌍".as_bytes());
        assert!(b.more);
        assert_eq!(b.text_offset, 2399);
        assert_eq!(b.revision, 9);
    }

    #[test]
    fn failures_keep_visible_history_and_timeout_clears_busy() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.history.len = 1;
        b.start(Action::List { offset: 0, snapshot: 0 }, 0);
        b.reply(&answer(b.id, rpc::UNAVAILABLE, 0, 0, &[]), &mut text, &mut len);
        assert!(b.failed);
        assert_eq!(b.history.len, 1);
        b.start(Action::List { offset: 0, snapshot: 0 }, 0);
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
            assert!(b.reply(&answer(id, rpc::OK, 0, count + 1, &list_head(total, 5)), text, len).is_none());
            for i in 0..count {
                let n = start + i;
                let record = list_entry([n; 16], 1, &std::format!("N{n}.md"), "body");
                assert_eq!(
                    b.reply(&answer(id, rpc::OK, i + 1, count + 1, &record), text, len).is_some(),
                    i + 1 == count
                );
            }
        }
        b.start(Action::List { offset: 0, snapshot: 0 }, 0);
        page(&mut b, &mut text, &mut len, 0, 15, 31);
        assert_eq!((b.history.len, b.offset, b.total), (15, 0, 31));
        assert_eq!(b.prev_offset(), 0);
        b.start(Action::List { offset: 15, snapshot: 5 }, 0);
        page(&mut b, &mut text, &mut len, 15, 15, 31);
        assert_eq!((b.history.len, b.offset), (15, 15));
        assert_eq!(b.history.entries[0].name(), "N15.md");
        assert_eq!(b.prev_offset(), 0);
        b.start(Action::List { offset: 30, snapshot: 5 }, 0);
        page(&mut b, &mut text, &mut len, 30, 1, 31);
        assert_eq!((b.history.len, b.offset), (1, 30));
        assert_eq!(b.prev_offset(), 15);
    }

    #[test]
    fn malformed_pages_never_publish() {
        let mut b = Browser::new();
        let mut text = [0; rpc::TRANSCRIPT_MAX];
        let mut len = 0;
        b.start(Action::List { offset: 0, snapshot: 0 }, 0);
        b.reply(&answer(b.id, rpc::OK, 1, 2, &[1; 15]), &mut text, &mut len);
        assert!(b.failed);
        assert!(!b.online);
    }
}
