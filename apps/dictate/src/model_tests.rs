extern crate std;

use super::*;
use std::vec;
use std::vec::Vec;

const T0: u32 = 1_000;
const OP: rpc::NoteId = [7; 16];

fn finish_meta(id: u8, total: u8, pending: bool) -> Vec<u8> {
    let mut record = [7; 17];
    record[0] = pending as u8;
    answer(id, rpc::OK, 0, total, &record)
}

fn answer(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
    let mut v = vec![b'R', b'1', b'A', id, status, index, total];
    v.extend_from_slice(record);
    v
}

fn start_sent(m: &mut Model, now: u32) -> u8 {
    m.begin_recording(now);
    let start = m.poll(now).expect("start");
    let id = start.as_bytes()[3];
    assert_eq!(&start.as_bytes()[..6], &[b'R', b'1', b'Q', id, 0x42, 4]);
    assert_eq!(&start.as_bytes()[5..], &[4, 1]);
    m.sent(0);
    id
}

fn started(m: &mut Model, now: u32) -> u8 {
    let id = start_sent(m, now);
    assert!(m.reply(&answer(id, rpc::OK, 0, 1, &OP), now));
    assert_eq!(m.phase, Phase::Streaming);
    id
}

fn finished_sent(m: &mut Model, now: u32) -> u8 {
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
    assert_eq!(finish.as_bytes(), rpc::audio_note_finish(id, OP).as_bytes());
    m.sent(0);
    assert_eq!(m.phase, Phase::Finishing);
    id
}

#[test]
fn full_session_collects_out_of_order_records_and_ends_in_result() {
    let mut m = Model::new();
    let id = started(&mut m, T0);
    assert_eq!(m.screen, Screen::Recording);
    assert!(!m.on_samples(16_000));
    let b1 = [1u8; BLOCK_BYTES];
    let b2 = [2u8; BLOCK_BYTES];
    m.on_block(&b1);
    m.on_block(&b2);
    assert!(m.release());
    assert_eq!(m.screen, Screen::Processing);
    m.input_done();
    assert_eq!(m.phase, Phase::Ending);

    let c0 = m.poll(T0).unwrap();
    assert_eq!(c0.as_bytes()[3], id);
    assert_eq!(&c0.as_bytes()[5..8], &[1, 0, 0]);
    assert_eq!(&c0.as_bytes()[8..], &b1);
    m.sent(0);
    let c1 = m.poll(T0).unwrap();
    assert_eq!(&c1.as_bytes()[5..8], &[1, 1, 0]);
    assert_eq!(&c1.as_bytes()[8..], &b2);
    m.sent(0);
    let f = m.poll(T0).unwrap();
    assert_eq!(f.as_bytes(), rpc::audio_note_finish(id, OP).as_bytes());
    m.sent(0);
    assert_eq!(m.phase, Phase::Finishing);

    assert!(m.reply(&answer(id, rpc::OK, 2, 3, b"world"), T0));
    assert_eq!(m.screen, Screen::Processing);
    assert!(m.reply(&answer(id, rpc::OK, 1, 3, b"hello "), T0));
    assert!(m.reply(&finish_meta(id, 3, true), T0));
    assert!(m.export_pending);
    assert_eq!(m.screen, Screen::Result);
    assert_eq!(m.save, Save::Pending);
    assert_eq!(&m.text[..m.text_len], b"hello world");
    assert_eq!(m.phase, Phase::Idle);
    assert!(!m.wants_capture());
}

#[test]
fn empty_success_is_no_speech_and_errors_are_not_result() {
    let mut m = Model::new();
    let id = finished_sent(&mut m, T0);
    assert!(m.reply(&answer(id, rpc::OK, 0, 0, &[]), T0));
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::NoSpeech);
    assert!(!m.can_retry());
    assert!(!m.wants_capture());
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
    assert!(
        !m.reply(&answer(id, rpc::OK, 0, 0, &[]), T0 + 100),
        "old id ignored"
    );
    assert!(m.reply(&answer(id2, rpc::OK, 0, 1, &OP), T0 + 100));
    assert_eq!(m.phase, Phase::Ending);
    let chunk = m.poll(T0 + 100).unwrap();
    assert_eq!(chunk.as_bytes()[3], id2);
    assert_eq!(&chunk.as_bytes()[8..], &block);
}

#[test]
fn finish_ask_keeps_operation_when_retry_uses_a_new_request_id() {
    let mut m = Model::new();
    let id = finished_sent(&mut m, T0);
    assert!(m.reply(&answer(id, rpc::ASK, 0, 0, &[]), T0 + 10));
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::Ask);
    assert_eq!(m.retry, Retry::Finish);
    assert_eq!(m.phase, Phase::Idle);
    assert!(m.retry(T0 + 20));
    assert_eq!(m.screen, Screen::Processing);
    assert_eq!(m.phase, Phase::Finishing);
    let f = m.poll(T0 + 20).unwrap();
    let retry_id = f.as_bytes()[3];
    assert_ne!(id, retry_id);
    assert_eq!(
        f.as_bytes(),
        rpc::audio_note_finish(retry_id, OP).as_bytes()
    );
    m.sent(0);
    assert!(!m.reply(&finish_meta(id, 2, false), T0 + 30));
    assert!(m.reply(&finish_meta(retry_id, 2, false), T0 + 30));
    assert!(m.reply(&answer(retry_id, rpc::OK, 1, 2, b"ok"), T0 + 30));
    assert_eq!(m.screen, Screen::Result);
    assert_eq!(&m.text[..m.text_len], b"ok");
}

#[test]
fn finish_bad_request_is_final_but_timeout_allows_late_or_retried_answer() {
    let mut m = Model::new();
    let id = finished_sent(&mut m, T0);
    assert!(m.reply(&answer(id, rpc::BAD_REQUEST, 0, 0, &[]), T0));
    assert_eq!(m.error, ErrorKind::BadRequest);
    assert!(!m.can_retry());
    assert!(m.abandon().is_none());

    let mut m = Model::new();
    let id = finished_sent(&mut m, T0);
    m.tick(T0 + FINISH_TIMEOUT_MS - 1);
    assert_eq!(m.screen, Screen::Processing);
    m.tick(T0 + FINISH_TIMEOUT_MS);
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::Timeout);
    assert_eq!(m.retry, Retry::Finish);
    // A late answer still completes without another round trip.
    assert!(m.reply(&finish_meta(id, 2, false), T0 + FINISH_TIMEOUT_MS + 1));
    assert!(m.reply(
        &answer(id, rpc::OK, 1, 2, b"late"),
        T0 + FINISH_TIMEOUT_MS + 1
    ));
    assert_eq!(m.screen, Screen::Result);
    assert_eq!(&m.text[..m.text_len], b"late");

    let mut m = Model::new();
    let id = finished_sent(&mut m, T0);
    m.tick(T0 + FINISH_TIMEOUT_MS);
    assert!(m.retry(T0 + FINISH_TIMEOUT_MS + 1));
    let f = m.poll(T0 + FINISH_TIMEOUT_MS + 1).unwrap();
    let retry_id = f.as_bytes()[3];
    assert_ne!(retry_id, id);
    m.sent(0);
    assert!(m.reply(&finish_meta(retry_id, 2, false), T0 + FINISH_TIMEOUT_MS + 2));
    assert!(m.reply(
        &answer(retry_id, rpc::OK, 1, 2, b"again"),
        T0 + FINISH_TIMEOUT_MS + 2
    ));
    assert_eq!(&m.text[..m.text_len], b"again");
}

#[test]
fn too_short_cancels_only_if_start_was_sent() {
    let mut m = Model::new();
    let id = start_sent(&mut m, T0);
    assert!(!m.on_samples(100));
    assert!(m.release());
    m.input_done();
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::TooShort);
    let c = m.poll(T0).expect("cancel");
    assert_eq!(c.as_bytes(), &[b'R', b'1', b'Q', id, 0x42, 3]);
    m.sent(0);
    assert!(m.poll(T0).is_none());

    let mut m = Model::new();
    m.begin_recording(T0);
    assert!(!m.on_samples(100));
    assert!(m.release());
    m.input_done();
    assert_eq!(m.error, ErrorKind::TooShort);
    assert!(m.poll(T0).is_none());
}

#[test]
fn overflow_blocks_while_start_is_unknown_and_cancels() {
    let mut m = Model::new();
    let id = start_sent(&mut m, T0);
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
    let c = m.poll(T0).unwrap();
    assert_eq!(c.as_bytes(), &[b'R', b'1', b'Q', id, 0x42, 3]);
}

#[test]
fn outbox_full_retries_same_message_and_no_host_fails() {
    let mut m = Model::new();
    m.begin_recording(T0);
    let a = m.poll(T0).unwrap();
    let id = a.as_bytes()[3];
    m.sent(-11);
    let b = m.poll(T0).unwrap();
    assert_eq!(a.as_bytes(), b.as_bytes());
    m.sent(-107);
    assert_eq!(m.screen, Screen::Error);
    assert_eq!(m.error, ErrorKind::NoPhone);
    assert!(m.poll(T0).is_none());
    assert_eq!(id, a.as_bytes()[3]);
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
    assert!(!m.reply(&answer(id1, rpc::OK, 0, 0, &[]), T0 + START_RETRY_MS));
    assert_eq!(m.phase, Phase::Starting);
    assert!(m.reply(&answer(id2, rpc::OK, 0, 1, &OP), T0 + START_RETRY_MS));
    assert_eq!(m.phase, Phase::Streaming);
    m.tick(T0 + START_TIMEOUT_MS);
    assert_eq!(m.screen, Screen::Recording);
}

#[test]
fn max_samples_releases_and_stays_within_the_protocol_limit() {
    assert!(MAX_SAMPLES <= rpc::AUDIO_SAMPLES_MAX);
    assert!(MAX_SAMPLES >= rpc::AUDIO_SAMPLES_MIN);
    assert!(BLOCK_SAMPLES % 2 == 0);
    assert_eq!(adpcm_block_len(), BLOCK_BYTES);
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
fn history_roundtrips_evicts_and_cleans_previews() {
    let mut h = History::new();
    let wall = Wall {
        year: 2026,
        month: 12,
        day: 15,
        hour: 14,
        minute: 5,
    };
    let (h1, ev) = h
        .with_added(0, [0; 16], wall, b"  hello\n\tworld  ")
        .unwrap();
    assert_eq!(ev, None);
    assert_eq!(h1.entries[0].preview(), "hello world");
    h = h1;
    for i in 1..HISTORY_MAX as u8 {
        let (next, ev) = h.with_added(i, [i; 16], wall, b"line").unwrap();
        assert_eq!(ev, None);
        h = next;
    }
    assert_eq!(h.len as usize, HISTORY_MAX);
    assert_eq!(h.free_slot(), Some(HISTORY_MAX as u8));
    let (next, ev) = h
        .with_added(
            HISTORY_MAX as u8,
            [(HISTORY_MAX as u8) as u8; 16],
            wall,
            b"newest",
        )
        .unwrap();
    assert_eq!(ev, Some(0));
    assert_eq!(next.entries[0].preview(), "newest");
    assert_eq!(next.entries[HISTORY_MAX - 1].slot, 1);
    assert_eq!(next.free_slot(), Some(0));
    let mut blob = [0u8; META_LEN];
    let n = next.save(&mut blob).unwrap();
    assert_eq!(n, META_LEN);
    assert_eq!(History::load(&blob), next);
    let mut wb = [0u8; 16];
    assert_eq!(wall.text(&mut wb), "2026-12-15 14:05");
    assert_eq!(Wall::ZERO.text(&mut wb), "--");

    // UTF-8 is cut on a character boundary, never in the middle.
    let text = "€€€€€€€€€€€€€€€€€€€€€€€€€€€€€€€€";
    let (h, _) = History::new()
        .with_added(0, [0; 16], wall, text.as_bytes())
        .unwrap();
    let p = h.entries[0].preview();
    assert!(p.len() <= PREVIEW_MAX && p.is_char_boundary(p.len()));
    assert!(core::str::from_utf8(p.as_bytes()).is_ok());
    assert!(History::new().with_added(0, [0; 16], wall, b"").is_none());
    assert!(
        History::new()
            .with_added(SLOTS as u8, [(SLOTS as u8) as u8; 16], wall, b"x")
            .is_none()
    );
}

#[test]
fn bad_history_blobs_are_ignored() {
    let mut blob = [0xff; META_LEN];
    History::new().save(&mut blob).unwrap();
    assert_eq!(History::load(&blob).len, 0);
    assert!(blob[5..].iter().all(|&b| b == 0));
    blob[0] = b'X';
    assert_eq!(History::load(&blob).len, 0);
    // duplicate slot
    let wall = Wall::ZERO;
    let h = History::new();
    let (a, _) = h.with_added(0, [0; 16], wall, b"a").unwrap();
    let (b, _) = a.with_added(1, [1; 16], wall, b"b").unwrap();
    b.save(&mut blob).unwrap();
    let n = b.len as usize;
    assert_eq!(n, 2);
    let second = 5 + ENTRY_BYTES;
    blob[second] = 1;
    assert_eq!(History::load(&blob).len, 0);
    // bad UTF-8 in preview
    b.save(&mut blob).unwrap();
    blob[5 + 26] = 0xff;
    blob[5 + 9] = 1;
    blob[5 + 7] = 1;
    assert_eq!(History::load(&blob).len, 0);
    // bad count and bad length
    b.save(&mut blob).unwrap();
    blob[4] = HISTORY_MAX as u8 + 1;
    assert_eq!(History::load(&blob).len, 0);
    b.save(&mut blob).unwrap();
    blob[5 + 7] = 0;
    blob[5 + 8] = 0;
    assert_eq!(History::load(&blob).len, 0);
    assert_eq!(History::load(&blob[..META_LEN - 1]).len, 0);
}

#[test]
fn append_reuses_note_id_and_promotes_one_history_row() {
    let mut m = Model::new();
    let wall = Wall::ZERO;
    let first = [1; 16];
    let second = [2; 16];
    m.history = m.history.with_added(0, first, wall, b"first").unwrap().0;
    m.history = m.history.with_added(1, second, wall, b"second").unwrap().0;
    m.select_note(1).unwrap();
    assert_eq!(m.selected, Some(first));
    m.begin_recording(T0);
    let start = m.poll(T0).unwrap();
    assert_eq!(&start.as_bytes()[7..], &first);
    let (history, removed) = m.history.with_added(2, first, wall, b"appended").unwrap();
    assert_eq!(removed, Some(0));
    m.history = history;
    assert_eq!(m.history.len, 2);
    assert_eq!(m.history.entries[0].slot, 2);
    assert_eq!(m.selected_entry().unwrap().preview(), "appended");
    m.abandon();
    assert_eq!(m.selected, Some(first));
    m.select_note(1).unwrap();
    assert_eq!(m.selected, Some(second));
    m.new_note();
    assert!(m.selected.is_none());
    m.select_note(1).unwrap();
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
