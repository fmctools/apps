extern crate std;

use super::*;
use std::vec;
use std::vec::Vec;

const T0: u32 = 1_000;
const OP: rpc::OperationId = [7; 16];
const DOC1: rpc::DocumentId = [1; 16];
const DOC2: rpc::DocumentId = [2; 16];
const WALL: Wall = Wall {
    year: 2026,
    month: 12,
    day: 15,
    hour: 14,
    minute: 5,
};

fn answer(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
    let mut v = vec![b'R', b'1', b'A', id, status, index, total];
    v.extend_from_slice(record);
    v
}

fn start_sent(m: &mut Model, now: u32) -> u8 {
    m.begin_recording(now, WALL);
    let start = m.poll(now).expect("start");
    let id = start.as_bytes()[3];
    assert_eq!(&start.as_bytes()[..6], &[b'R', b'1', b'Q', id, 0x42, 0]);
    assert_eq!(&start.as_bytes()[5..], &[0, 1]);
    m.sent(0);
    id
}

fn started(m: &mut Model, now: u32) -> u8 {
    let id = start_sent(m, now);
    assert!(m.reply(&answer(id, rpc::OK, 0, 1, &OP), now));
    assert_eq!(m.phase, Phase::Streaming);
    id
}

fn finished_sent(m: &mut Model, now: u32) -> (u8, u8) {
    let id = started(m, now);
    assert!(!m.on_samples(16_000));
    let block = [0u8; BLOCK_BYTES];
    m.on_block(&block);
    assert!(m.release());
    m.input_done();
    assert_eq!(m.phase, Phase::Ending);
    let chunk = m.poll(now).expect("chunk");
    assert_eq!(&chunk.as_bytes()[..5], &[b'R', b'1', b'Q', id, 0x42]);
    assert_eq!(&chunk.as_bytes()[5..8], &[1, 0, 0]);
    assert_eq!(&chunk.as_bytes()[8..], &block);
    m.sent(0);
    let finish = m.poll(now).expect("finish");
    let finish_id = finish.as_bytes()[3];
    assert_eq!(finish.as_bytes(), rpc::audio_finish(finish_id, OP).as_bytes());
    m.sent(0);
    assert_eq!(m.phase, Phase::Finishing);
    (id, finish_id)
}

fn final_reply(m: &mut Model, id: u8, text: &[u8], now: u32) -> bool {
    let mut total = 2u8;
    let mut parts: Vec<&[u8]> = vec![text];
    if text.len() > rpc::RECORD_MAX {
        parts.clear();
        let mut at = 0;
        while at < text.len() {
            let end = (at + rpc::RECORD_MAX).min(text.len());
            parts.push(&text[at..end]);
            at = end;
        }
        total = parts.len() as u8 + 1;
    }
    assert!(m.reply(&answer(id, rpc::OK, 0, total, &[rpc::SPEECH_FINAL]), now));
    for (i, part) in parts.iter().enumerate() {
        assert!(m.reply(&answer(id, rpc::OK, (i + 1) as u8, total, part), now));
    }
    m.screen == Screen::Result
}

fn complete_speech(m: &mut Model, now: u32, text: &[u8]) {
    let (_, finish_id) = finished_sent(m, now);
    assert!(final_reply(m, finish_id, text, now));
    assert_eq!(m.save, Save::Pending);
    assert_eq!(&m.text[..m.text_len], text);
}

fn change_record(pending: bool, id: rpc::DocumentId, rev: u32, name: &str) -> Vec<u8> {
    let mut v = vec![pending as u8];
    v.extend_from_slice(&id);
    v.extend_from_slice(&rev.to_le_bytes());
    v.push(name.len() as u8);
    v.extend_from_slice(name.as_bytes());
    v
}

fn read_head(more: bool, offset: u32, rev: u32) -> Vec<u8> {
    let mut v = vec![more as u8];
    v.extend_from_slice(&offset.to_le_bytes());
    v.extend_from_slice(&rev.to_le_bytes());
    v
}

fn send_one(m: &mut Model, now: u32) -> (u8, rpc::Msg) {
    let msg = m.poll(now).expect("request");
    let id = msg.as_bytes()[3];
    m.sent(0);
    (id, msg)
}

fn payload_after(msg: &rpc::Msg, at: usize) -> &[u8] {
    &msg.as_bytes()[at..]
}

#[test]
fn full_session_handles_pending_and_out_of_order_final_records() {
    let mut m = Model::new();
    let (_, finish_id) = finished_sent(&mut m, T0);
    assert!(m.reply(&answer(finish_id, rpc::OK, 0, 1, &[rpc::SPEECH_PENDING]), T0));
    assert_eq!(m.screen, Screen::Processing);
    assert!(m.poll(T0 + RESULT_POLL_MS - 1).is_none());
    let poll = m.poll(T0 + RESULT_POLL_MS).expect("result poll");
    assert_eq!(poll.as_bytes(), rpc::audio_result(finish_id, OP).as_bytes());
    m.sent(0);
    assert!(m.reply(&answer(finish_id, rpc::OK, 1, 2, b"world"), T0 + RESULT_POLL_MS));
    assert_eq!(m.screen, Screen::Processing);
    assert!(m.reply(&answer(finish_id, rpc::OK, 0, 2, &[rpc::SPEECH_FINAL]), T0 + RESULT_POLL_MS));
    assert_eq!(m.screen, Screen::Result);
    assert_eq!(m.save, Save::Pending);
    assert_eq!(&m.text[..m.text_len], b"world");
    assert_eq!(m.phase, Phase::Idle);
    assert!(!m.wants_capture());
    let create = m.poll(T0 + RESULT_POLL_MS).expect("create");
    assert_eq!(create.as_bytes()[4], rpc::method::DOC_CREATE);
}

#[test]
fn empty_success_is_no_speech_and_errors_are_not_result() {
    let mut m = Model::new();
    let (_, finish_id) = finished_sent(&mut m, T0);
    assert!(m.reply(&answer(finish_id, rpc::OK, 0, 1, &[rpc::SPEECH_EMPTY]), T0));
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::NoSpeech);
    assert!(!m.can_retry());
    assert!(!m.wants_capture());
    assert!(m.poll(T0).is_none());
}

#[test]
fn start_ask_keeps_the_preroll_for_retry_with_a_new_id() {
    let mut m = Model::new();
    let id = start_sent(&mut m, T0);
    assert!(!m.on_samples(12_000));
    let block = [7u8; BLOCK_BYTES];
    m.on_block(&block);
    assert!(m.release());
    m.input_done();
    assert_eq!(m.phase, Phase::Starting);
    assert!(m.reply(&answer(id, rpc::ASK, 0, 0, &[]), T0));
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::Ask);
    assert_eq!(m.retry, Retry::Start);
    assert!(m.retry(T0 + 100));
    assert_eq!(m.screen, Screen::Processing);
    assert_eq!(m.phase, Phase::Starting);
    let start = m.poll(T0 + 100).unwrap();
    let id2 = start.as_bytes()[3];
    assert_ne!(id2, id);
    m.sent(0);
    assert!(!m.reply(&answer(id, rpc::OK, 0, 1, &OP), T0 + 100));
    assert!(m.reply(&answer(id2, rpc::OK, 0, 1, &OP), T0 + 100));
    assert_eq!(m.phase, Phase::Ending);
    let chunk = m.poll(T0 + 100).unwrap();
    assert_eq!(chunk.as_bytes()[3], id2);
    assert_eq!(&chunk.as_bytes()[8..], &block);
}

#[test]
fn finish_ask_keeps_operation_and_retry_uses_a_new_request_id() {
    let mut m = Model::new();
    let (_, finish_id) = finished_sent(&mut m, T0);
    assert!(m.reply(&answer(finish_id, rpc::ASK, 0, 0, &[]), T0 + 10));
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::Ask);
    assert_eq!(m.retry, Retry::Finish);
    assert!(m.retry(T0 + 20));
    assert_eq!(m.screen, Screen::Processing);
    assert_eq!(m.phase, Phase::Finishing);
    let f = m.poll(T0 + 20).unwrap();
    let retry_id = f.as_bytes()[3];
    assert_ne!(finish_id, retry_id);
    assert_eq!(f.as_bytes(), rpc::audio_finish(retry_id, OP).as_bytes());
    m.sent(0);
    assert!(!m.reply(&answer(finish_id, rpc::OK, 0, 2, &[rpc::SPEECH_FINAL]), T0 + 30));
    assert!(final_reply(&mut m, retry_id, b"ok", T0 + 30));
}

#[test]
fn finish_timeout_accepts_a_late_answer_or_retries_with_a_new_id() {
    let mut m = Model::new();
    let (_, finish_id) = finished_sent(&mut m, T0);
    m.tick(T0 + FINISH_TIMEOUT_MS + 1);
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::Timeout);
    assert_eq!(m.retry, Retry::Finish);
    assert!(final_reply(&mut m, finish_id, b"late", T0 + FINISH_TIMEOUT_MS + 2));

    let mut m = Model::new();
    let (_, finish_id) = finished_sent(&mut m, T0);
    m.tick(T0 + FINISH_TIMEOUT_MS + 1);
    assert!(m.retry(T0 + FINISH_TIMEOUT_MS + 2));
    let f = m.poll(T0 + FINISH_TIMEOUT_MS + 2).unwrap();
    let retry_id = f.as_bytes()[3];
    assert_ne!(retry_id, finish_id);
    m.sent(0);
    assert!(final_reply(&mut m, retry_id, b"again", T0 + FINISH_TIMEOUT_MS + 3));
}

#[test]
fn too_short_cancels_only_after_start_returned_an_operation() {
    let mut m = Model::new();
    let id = started(&mut m, T0);
    assert!(!m.on_samples(100));
    assert!(m.release());
    m.input_done();
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::TooShort);
    let c = m.poll(T0).expect("cancel");
    assert_eq!(c.as_bytes(), rpc::audio_cancel(id, OP).as_bytes());
    m.sent(0);
    assert!(m.poll(T0).is_none());

    let mut m = Model::new();
    let _ = start_sent(&mut m, T0);
    assert!(!m.on_samples(100));
    assert!(m.release());
    m.input_done();
    assert_eq!(m.error, ErrorKind::TooShort);
    assert!(m.poll(T0).is_none());
}

#[test]
fn overflow_before_start_is_unknown_cannot_cancel() {
    let mut m = Model::new();
    let _ = start_sent(&mut m, T0);
    assert!(!m.on_samples(16_000));
    let block = [0u8; BLOCK_BYTES];
    for _ in 0..PREROLL_CAP {
        m.on_block(&block);
    }
    assert_eq!(m.screen, Screen::Recording);
    m.on_block(&block);
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::NoPhone);
    assert!(!m.can_retry());
    assert!(m.poll(T0).is_none());
}

#[test]
fn outbox_full_retries_same_message_and_no_host_fails() {
    let mut m = Model::new();
    m.begin_recording(T0, WALL);
    let a = m.poll(T0).unwrap();
    m.sent(-11);
    let b = m.poll(T0).unwrap();
    assert_eq!(a.as_bytes(), b.as_bytes());
    m.sent(-107);
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::NoPhone);
    assert!(m.poll(T0).is_none());
}

#[test]
fn start_retries_get_a_fresh_id_and_old_replies_are_ignored() {
    let mut m = Model::new();
    let id1 = start_sent(&mut m, T0);
    assert!(m.poll(T0 + START_RETRY_MS - 1).is_none());
    let s2 = m.poll(T0 + START_RETRY_MS).unwrap();
    let id2 = s2.as_bytes()[3];
    assert_ne!(id1, id2);
    m.sent(0);
    assert!(!m.reply(&answer(id1, rpc::OK, 0, 1, &OP), T0 + START_RETRY_MS));
    assert_eq!(m.phase, Phase::Starting);
    assert!(m.reply(&answer(id2, rpc::OK, 0, 1, &OP), T0 + START_RETRY_MS));
    assert_eq!(m.phase, Phase::Streaming);
}

#[test]
fn max_samples_releases_and_stays_within_the_protocol_limit() {
    assert!(MAX_SAMPLES <= rpc::AUDIO_SAMPLES_MAX);
    assert!(MAX_SAMPLES >= rpc::AUDIO_SAMPLES_MIN);
    assert!(BLOCK_SAMPLES % 2 == 0);
    assert_eq!(adpcm_block_len(), BLOCK_BYTES);
    const { assert!(MAX_SAMPLES >= 479_000) };
    let mut m = Model::new();
    let _ = started(&mut m, T0);
    assert!(!m.on_samples(MAX_SAMPLES - 1));
    assert!(m.on_samples(MAX_SAMPLES));
    assert_eq!(m.screen, Screen::Processing);
    assert!(!m.wants_capture());
    assert!(!m.release());
}

fn adpcm_block_len() -> usize {
    cmf_wp2_app::adpcm::BLOCK_HEADER + BLOCK_SAMPLES / 2
}

#[test]
fn note_number_and_markdown_use_headings_and_legacy_title() {
    assert_eq!(note_number("Dictate #7.md"), Some(7));
    assert_eq!(note_number("Dicate #12.markdown"), Some(12));
    assert_eq!(note_number("Dictate #0.md"), Some(0));
    assert_eq!(note_number("Notes #7.md"), None);
    let mut title = [0u8; 32];
    let n = format_title(12, &mut title).unwrap();
    assert_eq!(&title[..n], b"Dictate #12");
    let mut content = [0u8; rpc::DOCUMENT_MAX];
    let n = build_new_content(b"Dictate #12", WALL, b"hello", &mut content).unwrap();
    assert_eq!(
        &content[..n],
        b"# Dictate #12\n\n## December 15, 2026\n\nhello\n"
    );
    let mut append = [0u8; 256];
    let n = build_append_content(WALL, b"more", &mut append).unwrap();
    assert_eq!(&append[..n], b"\n\n## December 15, 2026\n\nmore\n");
    let mut h = History::new();
    h.observe_name(b"Dictate #7.md");
    assert_eq!(h.next_number, 8);
}

#[test]
fn history_roundtrips_evicts_and_cleans_previews() {
    let mut h = History::new();
    let (h1, ev) = h
        .with_added(0, DOC1, 11, WALL, b"Dictate #1.md", b"  hello\n\tworld  ")
        .unwrap();
    assert_eq!(ev, None);
    assert_eq!(h1.entries[0].preview(), "hello world");
    assert_eq!(h1.entries[0].doc, DOC1);
    assert_eq!(h1.entries[0].revision, 11);
    assert_eq!(h1.next_number, 2);
    h = h1;
    for i in 1..HISTORY_MAX as u8 {
        let doc = [i + 1; 16];
        let name = std::format!("Dictate #{}.md", i + 1);
        let (next, ev) = h.with_added(i, doc, 1, WALL, name.as_bytes(), b"line").unwrap();
        assert_eq!(ev, None);
        h = next;
    }
    assert_eq!(h.len as usize, HISTORY_MAX);
    assert_eq!(h.free_slot(), Some(HISTORY_MAX as u8));
    let doc16 = [16; 16];
    let (next, ev) = h
        .with_added(HISTORY_MAX as u8, doc16, 2, WALL, b"Dictate #16.md", b"newest")
        .unwrap();
    assert_eq!(ev, Some(0));
    assert_eq!(next.entries[0].preview(), "newest");
    assert_eq!(next.entries[HISTORY_MAX - 1].slot, 1);
    assert_eq!(next.free_slot(), Some(0));
    assert_eq!(next.next_number, 17);
    let mut blob = [0u8; META_LEN];
    let n = next.save(&mut blob).unwrap();
    assert_eq!(n, META_LEN);
    assert_eq!(History::load(&blob), next);
    let mut wb = [0u8; 16];
    assert_eq!(WALL.text(&mut wb), "2026-12-15 14:05");
    assert_eq!(Wall::ZERO.text(&mut wb), "--");

    let text = "€€€€€€€€€€€€€€€€€€€€€€€€€€€€€€€€";
    let (h, _) = History::new()
        .with_added(0, DOC2, 1, WALL, b"Dictate #1.md", text.as_bytes())
        .unwrap();
    let p = h.entries[0].preview();
    assert!(p.len() <= PREVIEW_MAX && p.is_char_boundary(p.len()));
    assert!(History::new().with_added(0, DOC2, 1, WALL, b"n", b"").is_none());
    assert!(History::new().with_added(0, [0; 16], 1, WALL, b"n", b"x").is_none());
    assert!(History::new().with_added(SLOTS as u8, DOC2, 1, WALL, b"n", b"x").is_none());
}

#[test]
fn bad_history_blobs_are_ignored() {
    let mut blob = [0xff; META_LEN];
    History::new().save(&mut blob).unwrap();
    assert_eq!(History::load(&blob).len, 0);
    assert!(blob[META_HEAD..].iter().all(|&b| b == 0));
    blob[0] = b'X';
    assert_eq!(History::load(&blob).len, 0);
    let h = History::new();
    let (a, _) = h.with_added(0, DOC1, 1, WALL, b"Dictate #1.md", b"a").unwrap();
    let (b, _) = a.with_added(1, DOC2, 1, WALL, b"Dictate #2.md", b"b").unwrap();
    b.save(&mut blob).unwrap();
    let second = META_HEAD + ENTRY_BYTES;
    blob[second] = 1;
    assert_eq!(History::load(&blob).len, 0);
    b.save(&mut blob).unwrap();
    let preview_at = META_HEAD + 31 + NAME_MAX;
    blob[preview_at] = 0xff;
    blob[META_HEAD + 30] = 1;
    assert_eq!(History::load(&blob).len, 0);
    b.save(&mut blob).unwrap();
    blob[4] = HISTORY_MAX as u8 + 1;
    assert_eq!(History::load(&blob).len, 0);
    b.save(&mut blob).unwrap();
    blob[META_HEAD + 27] = 0;
    blob[META_HEAD + 28] = 0;
    assert_eq!(History::load(&blob).len, 0);
    assert_eq!(History::load(&blob[..META_LEN - 1]).len, 0);
}

#[test]
fn new_note_create_then_write_populates_cache_and_history() {
    let mut m = Model::new();
    complete_speech(&mut m, T0, b"hello");
    let (req, create) = send_one(&mut m, T0);
    assert_eq!(create.as_bytes()[4], rpc::method::DOC_CREATE);
    assert_eq!(&payload_after(&create, 5)[..16], &m.mutation.unwrap().op);
    assert_eq!(&payload_after(&create, 21), b"\x0dDictate #1.md");
    assert_eq!(&payload_after(&create, 5)[16..17], &[13]);
    let name = b"Dictate #1.md";
    assert!(m.reply(&answer(req, rpc::OK, 0, 1, &change_record(false, DOC1, 3, &std::str::from_utf8(name).unwrap())), T0));
    let (req2, write) = send_one(&mut m, T0 + 1);
    assert_eq!(write.as_bytes()[4], rpc::method::DOC_WRITE);
    assert_eq!(&payload_after(&write, 7 + 16)[..16], &DOC1);
    assert_eq!(&payload_after(&write, 7 + 32)[..4], &3u32.to_le_bytes());
    assert_eq!(
        &payload_after(&write, 7 + 36),
        b"# Dictate #1\n\n## December 15, 2026\n\nhello\n"
    );
    assert!(m.reply(
        &answer(
            req2,
            rpc::OK,
            0,
            1,
            &change_record(false, DOC1, 4, std::str::from_utf8(name).unwrap()),
        ),
        T0 + 2,
    ));
    assert_eq!(m.save, Save::Saved);
    assert_eq!(m.mutation.is_none(), true);
    assert_eq!(m.history.len, 1);
    assert_eq!(m.history.entries[0].doc, DOC1);
    assert_eq!(m.history.entries[0].revision, 4);
    assert_eq!(m.history.entries[0].name(), "Dictate #1.md");
    assert_eq!(m.history.entries[0].preview(), "hello");
    assert!(m.take_cache_update().unwrap().write_slot.is_some());
}

#[test]
fn append_conflict_refreshes_revision_and_retries() {
    let mut m = Model::new();
    let (h, _) = History::new()
        .with_added(0, DOC1, 5, WALL, b"Dictate #5.md", b"old")
        .unwrap();
    m.history = h;
    assert!(m.select_doc(0).is_some());
    complete_speech(&mut m, T0, b"more");
    let (req, append) = send_one(&mut m, T0);
    assert_eq!(append.as_bytes()[4], rpc::method::DOC_APPEND);
    assert_eq!(&payload_after(&append, 7 + 32)[..4], &5u32.to_le_bytes());
    assert_eq!(
        &payload_after(&append, 7 + 36),
        b"\n\n## December 15, 2026\n\nmore\n"
    );
    assert!(m.reply(&answer(req, rpc::CONFLICT, 0, 0, &[]), T0 + 1));
    assert_eq!(m.save, Save::Pending);
    let (rreq, refresh) = send_one(&mut m, T0 + 2);
    assert_eq!(refresh.as_bytes()[4], rpc::method::DOC_READ);
    assert_eq!(&payload_after(&refresh, 5)[..16], &DOC1);
    assert!(m.reply(&answer(rreq, rpc::OK, 0, 1, &read_head(false, 0, 9)), T0 + 3));
    let (areq, append2) = send_one(&mut m, T0 + 4);
    assert_eq!(append2.as_bytes()[4], rpc::method::DOC_APPEND);
    assert_eq!(&payload_after(&append2, 7 + 32)[..4], &9u32.to_le_bytes());
    assert!(m.reply(&answer(areq, rpc::OK, 0, 1, &change_record(false, DOC1, 10, "Dictate #5.md")), T0 + 5));
    assert_eq!(m.save, Save::Saved);
    assert_eq!(m.history.len, 1);
    assert_eq!(m.history.entries[0].revision, 10);
    assert_eq!(m.history.entries[0].preview(), "more");
    assert_eq!(m.selected_revision, 10);
}

#[test]
fn create_pending_and_save_failure_retry_are_idempotent() {
    let mut m = Model::new();
    complete_speech(&mut m, T0, b"ok");
    let (req, create) = send_one(&mut m, T0);
    let op = payload_after(&create, 5)[..16].to_vec();
    assert!(m.reply(&answer(req, rpc::OK, 0, 1, &change_record(true, DOC1, 0, "Dictate #1.md")), T0 + 1));
    assert_eq!(m.save, Save::Pending);
    assert!(m.poll(T0 + 2).is_none());
    m.tick(T0 + PENDING_RETRY_MS + 2);
    let (req_pending, create2) = send_one(&mut m, T0 + PENDING_RETRY_MS + 2);
    assert_eq!(create2.as_bytes()[4], rpc::method::DOC_CREATE);
    assert_eq!(&payload_after(&create2, 5)[..16], &op[..]);
    assert_ne!(req_pending, req);
    assert!(m.reply(&answer(req_pending, rpc::UNAVAILABLE, 0, 0, &[]), T0 + 2000));
    assert_eq!(m.save, Save::Failed);
    assert_eq!(m.save_error, ErrorKind::Unavailable);
    assert!(m.retry(T0 + 2001));
    assert_eq!(m.save, Save::Pending);
    let (req3, create3) = send_one(&mut m, T0 + 2001);
    assert_eq!(create3.as_bytes()[4], rpc::method::DOC_CREATE);
    assert_eq!(&payload_after(&create3, 5)[..16], &op[..]);
    assert!(m.reply(&answer(req3, rpc::OK, 0, 1, &change_record(false, DOC1, 2, "Dictate #1.md")), T0 + 2002));
    let (_, write) = send_one(&mut m, T0 + 2003);
    assert_eq!(write.as_bytes()[4], rpc::method::DOC_WRITE);
}

#[test]
fn delete_refreshes_conflict_and_removes_cache_entry() {
    let mut m = Model::new();
    let (h, _) = History::new()
        .with_added(0, DOC1, 5, WALL, b"Dictate #5.md", b"old")
        .unwrap();
    m.history = h;
    m.browser.history.copy_from(&m.history);
    assert!(m.select_doc(0).is_some());
    m.screen = Screen::ConfirmDelete;
    assert!(m.start_delete(T0));
    let (req, del) = send_one(&mut m, T0);
    assert_eq!(del.as_bytes()[4], rpc::method::DOC_DELETE);
    assert_eq!(&payload_after(&del, 5)[..16], &m.mutation.unwrap().op);
    assert_eq!(&payload_after(&del, 21)[..16], &DOC1);
    assert_eq!(&payload_after(&del, 37), &5u32.to_le_bytes());
    assert!(m.reply(&answer(req, rpc::CONFLICT, 0, 0, &[]), T0 + 1));
    let (rreq, refresh) = send_one(&mut m, T0 + 2);
    assert_eq!(refresh.as_bytes()[4], rpc::method::DOC_READ);
    assert!(m.reply(&answer(rreq, rpc::OK, 0, 1, &read_head(false, 0, 8)), T0 + 3));
    let (dreq, del2) = send_one(&mut m, T0 + 4);
    assert_eq!(del2.as_bytes()[4], rpc::method::DOC_DELETE);
    assert_eq!(&payload_after(&del2, 37), &8u32.to_le_bytes());
    assert!(m.reply(&answer(dreq, rpc::OK, 0, 1, &change_record(false, DOC1, 0, "")), T0 + 5));
    assert_eq!(m.screen, Screen::History);
    assert_eq!(m.history.len, 0);
    assert_eq!(m.browser.history.len, 0);
    let update = m.take_cache_update().unwrap();
    assert_eq!(update.write_slot, None);
    assert_eq!(update.delete_slot, Some(0));
}

#[test]
fn append_reuses_selected_document_and_new_note_clears_it() {
    let mut m = Model::new();
    let (h, _) = History::new()
        .with_added(0, DOC1, 1, WALL, b"Dictate #1.md", b"first")
        .unwrap();
    let (h, _) = h.with_added(1, DOC2, 1, WALL, b"Dictate #2.md", b"second").unwrap();
    m.history = h;
    m.select_doc(1).unwrap();
    assert_eq!(m.selected, Some(DOC1));
    m.new_note();
    assert!(m.selected.is_none());
    m.select_doc(1).unwrap();
    m.new_note();
    assert!(m.selected.is_none());
}

#[test]
fn legacy_companion_requires_update() {
    let mut m = Model::new();
    let id = start_sent(&mut m, T0);
    assert!(m.reply(&answer(id, rpc::BAD_REQUEST, 0, 0, &[]), T0));
    assert_eq!(m.error, ErrorKind::UpdateCompanion);
}

#[test]
fn history_tracks_document_identity_and_revisions() {
    let (h, _) = History::new()
        .with_added(0, DOC1, 1, WALL, b"Dictate #1.md", b"a")
        .unwrap();
    let (h, ev) = h
        .with_added(1, DOC2, 2, WALL, b"Dictate #2.md", b"b")
        .unwrap();
    assert_eq!(ev, None);
    assert_eq!((h.len, h.entries[0].doc), (2, DOC2));
    let mut h = h;
    let (slot, ev) = h
        .add_doc(DOC2, 3, WALL, b"Dictate #2.md", b"updated")
        .unwrap();
    assert_eq!(ev, None);
    assert_eq!(slot, 1);
    assert_eq!(h.len, 2);
    assert_eq!(h.entries[0].doc, DOC2);
    assert_eq!(h.entries[0].revision, 3);
    assert_eq!(h.entries[0].slot, 1);
    assert_eq!(h.entries[1].doc, DOC1);
}
