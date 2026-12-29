//! Scoped document methods (`0xA0`–`0xA5`): direct children of one package-granted folder.
//!
//! The phone owns id allocation, UTF-8-safe reads, previews, revisions, atomic/idempotent mutations and conflict
//! detection. The watch only sees opaque ids, display names, bounded previews and byte windows, never paths.

use crate::{
    ARGS_MAX, CHUNK_MAX, DocumentId, Msg, OperationId, RECORD_MAX, Text, method, parts_limit, request, Parts,
};

pub const DOC_PAGE_SIZE: usize = 15;
pub const DOC_NAME_MAX: usize = 48;
pub const DOC_PREVIEW_MAX: usize = 48;
/// Largest proposed name in `create`; the phone normalizes and clips the stored name to [`DOC_NAME_MAX`].
pub const DOC_NAME_INPUT_MAX: usize = 96;
/// One `read` returns at most this many UTF-8 bytes after its head record.
pub const DOC_READ_MAX: usize = 2400;
pub const DOC_READ_RECORD: usize = 120;
/// Document mutations may use more parts than older methods, but stay bounded to 32 messages.
pub const DOC_PARTS_MAX: usize = 32;
pub const DOC_JOINED_MAX: usize = DOC_PARTS_MAX * CHUNK_MAX;
/// `operation:16 ‖ id:16 ‖ expected_revision:u32`
pub const DOC_MUTATION_HEAD: usize = 36;
pub const DOC_CONTENT_MAX: usize = DOC_JOINED_MAX - DOC_MUTATION_HEAD;
/// Largest complete document the phone accepts after `write` or `append`.
pub const DOCUMENT_MAX: usize = 65_536;
/// [`DocChange::pending`] false: committed and readable; true: still queued.
pub const DOC_COMMITTED: u8 = 0;
pub const DOC_PENDING: u8 = 1;

fn list_msg(id: u8, offset: u32, snapshot: u32) -> Msg {
    let mut args = [0u8; 8];
    args[..4].copy_from_slice(&offset.to_le_bytes());
    args[4..].copy_from_slice(&snapshot.to_le_bytes());
    request(id, method::DOC_LIST, &args).unwrap()
}

/// `documents.list`: entries `offset..offset+15`; `snapshot` 0 rescans and returns a fresh token in record 0.
pub fn documents_list(id: u8, offset: u32, snapshot: u32) -> Msg {
    list_msg(id, offset, snapshot)
}

/// `documents.read`: up to 2400 UTF-8 bytes from a byte `offset`; reject if the offset is over the file.
pub fn documents_read(id: u8, doc: DocumentId, offset: u32) -> Msg {
    let mut args = [0u8; 20];
    args[..16].copy_from_slice(&doc);
    args[16..].copy_from_slice(&offset.to_le_bytes());
    request(id, method::DOC_READ, &args).unwrap()
}

/// `documents.create`: an idempotent new file with a suggested display name.
pub fn documents_create(id: u8, operation: OperationId, name: &str) -> Option<Msg> {
    if name.is_empty() || name.len() > DOC_NAME_INPUT_MAX {
        return None;
    }
    let mut args = [0u8; ARGS_MAX];
    args[..16].copy_from_slice(&operation);
    args[16] = name.len() as u8;
    args[17..17 + name.len()].copy_from_slice(name.as_bytes());
    request(id, method::DOC_CREATE, &args[..17 + name.len()])
}

/// `documents.write`: replaces the whole document with `content`, checking `expected_revision`.
pub fn documents_write_parts<'a>(
    id: u8,
    operation: OperationId,
    doc: DocumentId,
    expected_revision: u32,
    content: &[u8],
    out: &'a mut [u8; DOC_JOINED_MAX],
) -> Option<Parts<'a>> {
    mutation_parts(
        id,
        method::DOC_WRITE,
        operation,
        doc,
        expected_revision,
        content,
        out,
    )
}

/// `documents.append`: adds `content` to the document, checking `expected_revision`.
pub fn documents_append_parts<'a>(
    id: u8,
    operation: OperationId,
    doc: DocumentId,
    expected_revision: u32,
    content: &[u8],
    out: &'a mut [u8; DOC_JOINED_MAX],
) -> Option<Parts<'a>> {
    mutation_parts(
        id,
        method::DOC_APPEND,
        operation,
        doc,
        expected_revision,
        content,
        out,
    )
}

fn mutation_parts<'a>(
    id: u8,
    method: u8,
    operation: OperationId,
    doc: DocumentId,
    expected_revision: u32,
    content: &[u8],
    out: &'a mut [u8; DOC_JOINED_MAX],
) -> Option<Parts<'a>> {
    if content.len() > DOC_CONTENT_MAX {
        return None;
    }
    out[..16].copy_from_slice(&operation);
    out[16..32].copy_from_slice(&doc);
    out[32..36].copy_from_slice(&expected_revision.to_le_bytes());
    out[DOC_MUTATION_HEAD..DOC_MUTATION_HEAD + content.len()].copy_from_slice(content);
    parts_limit(
        id,
        method,
        &out[..DOC_MUTATION_HEAD + content.len()],
        DOC_PARTS_MAX,
    )
}

/// `documents.delete`: idempotently removes the document, checking `expected_revision`.
pub fn documents_delete(
    id: u8,
    operation: OperationId,
    doc: DocumentId,
    expected_revision: u32,
) -> Option<Msg> {
    let mut args = [0u8; DOC_MUTATION_HEAD];
    args[..16].copy_from_slice(&operation);
    args[16..32].copy_from_slice(&doc);
    args[32..].copy_from_slice(&expected_revision.to_le_bytes());
    request(id, method::DOC_DELETE, &args)
}

fn take_id(r: &mut Rd<'_>) -> Option<DocumentId> {
    let b = r.take(16)?;
    let mut id = [0u8; 16];
    id.copy_from_slice(b);
    Some(id)
}

fn take_text(r: &mut Rd<'_>, max: usize) -> Option<Text> {
    let n = r.u8()? as usize;
    if n > max {
        return None;
    }
    let b = r.take(n)?;
    if core::str::from_utf8(b).is_err() {
        return None;
    }
    Some(Text::new(b))
}

/// First record of `documents.list`: total documents and the snapshot token for later pages.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct DocListHead {
    pub total: u32,
    pub snapshot: u32,
}

impl DocListHead {
    pub const RECORD_MAX: usize = 8;

    pub fn decode(record: &[u8]) -> Option<DocListHead> {
        let mut r = Rd(record);
        let total = r.u32()?;
        let snapshot = r.u32()?;
        r.done()?;
        if snapshot == 0 {
            return None;
        }
        Some(DocListHead { total, snapshot })
    }
}

/// One `documents.list` entry after the head record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DocEntry {
    pub id: DocumentId,
    pub revision: u32,
    pub name: Text,
    pub preview: Text,
}

impl DocEntry {
    pub const RECORD_MAX: usize = 16 + 4 + 1 + DOC_NAME_MAX + 1 + DOC_PREVIEW_MAX;

    pub fn decode(record: &[u8]) -> Option<DocEntry> {
        let mut r = Rd(record);
        let id = take_id(&mut r)?;
        let revision = r.u32()?;
        let name = take_text(&mut r, DOC_NAME_MAX)?;
        let preview = take_text(&mut r, DOC_PREVIEW_MAX)?;
        r.done()?;
        Some(DocEntry {
            id,
            revision,
            name,
            preview,
        })
    }
}

/// First record of `documents.read`: whether more bytes remain, the actual UTF-8-aligned offset, and revision.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct DocReadHead {
    pub more: bool,
    pub offset: u32,
    pub revision: u32,
}

impl DocReadHead {
    pub const RECORD_MAX: usize = 9;

    pub fn decode(record: &[u8]) -> Option<DocReadHead> {
        let mut r = Rd(record);
        let more = match r.u8()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let offset = r.u32()?;
        let revision = r.u32()?;
        r.done()?;
        Some(DocReadHead {
            more,
            offset,
            revision,
        })
    }
}

/// The single record of `create`, `write`, `append` and `delete`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DocChange {
    pub pending: bool,
    pub id: DocumentId,
    pub revision: u32,
    pub name: Text,
}

impl DocChange {
    pub const RECORD_MAX: usize = 1 + 16 + 4 + 1 + DOC_NAME_MAX;

    pub fn decode(record: &[u8]) -> Option<DocChange> {
        let mut r = Rd(record);
        let pending = match r.u8()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let id = take_id(&mut r)?;
        let revision = r.u32()?;
        let name = take_text(&mut r, DOC_NAME_MAX)?;
        r.done()?;
        Some(DocChange {
            pending,
            id,
            revision,
            name,
        })
    }
}

struct Rd<'a>(&'a [u8]);

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn done(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

const _: () = assert!(DOC_MUTATION_HEAD <= ARGS_MAX);
const _: () = assert!(DocEntry::RECORD_MAX <= RECORD_MAX);
const _: () = assert!(DocChange::RECORD_MAX <= RECORD_MAX);
const _: () = assert!(DOC_CONTENT_MAX > 0);

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    fn doc(n: u8) -> DocumentId {
        [n; 16]
    }

    fn op(n: u8) -> OperationId {
        [n; 16]
    }

    #[test]
    fn document_requests() {
        let mut m = documents_list(1, 15, 7);
        assert_eq!(&m[..], &[b'R', b'1', b'Q', 1, method::DOC_LIST, 15, 0, 0, 0, 7, 0, 0, 0]);
        m = documents_read(2, doc(9), 2400);
        assert_eq!(&m[..5], &[b'R', b'1', b'Q', 2, method::DOC_READ]);
        assert_eq!(&m[5..21], &[9; 16]);
        assert_eq!(&m[21..], &2400u32.to_le_bytes());

        assert!(documents_create(3, op(4), "").is_none());
        assert!(documents_create(3, op(4), &"x".repeat(DOC_NAME_INPUT_MAX + 1)).is_none());
        let m = documents_create(3, op(4), "Notes.md").unwrap();
        assert_eq!(&m[5..21], &[4; 16]);
        assert_eq!(m[21], 8);
        assert_eq!(&m[22..], b"Notes.md");
    }

    #[test]
    fn document_mutations_chunk_to_32_parts_and_check_limits() {
        let mut out = [0u8; DOC_JOINED_MAX];
        let content = [b'x'; DOC_CONTENT_MAX];
        let parts = documents_write_parts(5, op(1), doc(2), 0x12345678, &content, &mut out).unwrap();
        assert_eq!(parts.total(), 32);
        let messages = alloc_vec(&parts);
        assert_eq!(messages.len(), 32);
        assert_eq!(&messages[0][5..7], &[0, 32]);
        assert_eq!(&messages[0][7..23], &[1; 16]);
        assert_eq!(&messages[0][23..39], &[2; 16]);
        assert_eq!(&messages[0][39..43], &0x12345678u32.to_le_bytes());
        assert_eq!(messages[0].len(), 128);
        assert_eq!(messages[31].len(), 128);
        let mut joined = alloc_vec_iter(messages.iter().flat_map(|m| m[7..].iter().copied()));
        let mut want = [0u8; DOC_JOINED_MAX];
        want[..16].copy_from_slice(&[1; 16]);
        want[16..32].copy_from_slice(&[2; 16]);
        want[32..36].copy_from_slice(&0x12345678u32.to_le_bytes());
        want[36..].copy_from_slice(&content);
        assert_eq!(joined, want);
        joined.clear();
        assert!(documents_write_parts(5, op(1), doc(2), 0, &[0; DOC_CONTENT_MAX + 1], &mut out).is_none());

        let append = documents_append_parts(5, op(1), doc(2), 0, b"hi", &mut out).unwrap();
        assert_eq!(append.total(), 1);
        let delete = documents_delete(5, op(1), doc(2), 9).unwrap();
        assert_eq!(&delete[5..21], &[1; 16]);
        assert_eq!(&delete[21..37], &[2; 16]);
        assert_eq!(&delete[37..], &9u32.to_le_bytes());
    }

    fn alloc_vec(parts: &Parts<'_>) -> std::vec::Vec<std::vec::Vec<u8>> {
        parts.clone().map(|m| m.to_vec()).collect()
    }

    fn alloc_vec_iter(it: impl Iterator<Item = u8>) -> std::vec::Vec<u8> {
        it.collect()
    }

    #[test]
    fn document_records_decode_strictly() {
        let mut list = [0u8; DocListHead::RECORD_MAX];
        list[..4].copy_from_slice(&30u32.to_le_bytes());
        list[4..].copy_from_slice(&99u32.to_le_bytes());
        assert_eq!(DocListHead::decode(&list), Some(DocListHead { total: 30, snapshot: 99 }));
        list[4..].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(DocListHead::decode(&list), None);

        let mut entry = [0u8; DocEntry::RECORD_MAX];
        entry[..16].copy_from_slice(&doc(7));
        entry[16..20].copy_from_slice(&42u32.to_le_bytes());
        entry[20] = 8;
        entry[21..29].copy_from_slice(b"Notes.md");
        entry[29] = 5;
        entry[30..35].copy_from_slice(b"hello");
        let e = DocEntry::decode(&entry[..35]).unwrap();
        assert_eq!((e.id, e.revision, e.name.as_str(), e.preview.as_str()), (doc(7), 42, "Notes.md", "hello"));
        assert_eq!(DocEntry::decode(&entry[..34]), None);
        entry[20] = DOC_NAME_MAX as u8 + 1;
        assert_eq!(DocEntry::decode(&entry), None);

        assert_eq!(
            DocReadHead::decode(&[1, 0x10, 0, 0, 0, 5, 0, 0, 0]),
            Some(DocReadHead { more: true, offset: 16, revision: 5 })
        );
        assert_eq!(DocReadHead::decode(&[2, 0, 0, 0, 0, 5, 0, 0, 0]), None);

        let mut change = [0u8; DocChange::RECORD_MAX];
        change[0] = 1;
        change[1..17].copy_from_slice(&doc(8));
        change[17..21].copy_from_slice(&3u32.to_le_bytes());
        change[21] = 4;
        change[22..26].copy_from_slice(b"a.md");
        let c = DocChange::decode(&change[..26]).unwrap();
        assert!(c.pending);
        assert_eq!((c.id, c.revision, c.name.as_str()), (doc(8), 3, "a.md"));
        change[0] = 2;
        assert_eq!(DocChange::decode(&change[..26]), None);
    }
}
