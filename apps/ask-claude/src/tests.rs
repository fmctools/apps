use crate::claude::{self, Context, Outcome};
use crate::history::{self, History};
use crate::json;
use crate::session::{self, Fault, Retry, Session, Stage};
use crate::text::{self, Buf};
use companion_rpc as rpc;
use std::string::String;
use std::vec::Vec;

// ---- text

fn plain(s: &str) -> String {
    let mut b = Buf::<800>::new();
    text::plain(s, &mut b);
    b.as_str().into()
}

#[test]
fn plain_drops_markdown_and_keeps_the_words() {
    assert_eq!(plain("**Paris** is the `capital`.\n\n- It has the Seine."), "Paris is the capital. It has the Seine.");
    assert_eq!(plain("# Title\nBody"), "Title Body");
    assert_eq!(plain("  snake_case stays  "), "snake_case stays");
}

#[test]
fn plain_makes_punctuation_ascii_and_keeps_cyrillic() {
    assert_eq!(plain("It\u{2019}s 20\u{00B0} \u{2014} caf\u{00E9}\u{2026}"), "It's 20 degrees - cafe...");
    assert_eq!(plain("Привет, мир"), "Привет, мир");
    assert_eq!(plain("emoji \u{1F600} gone"), "emoji gone");
}

#[test]
fn labels_fit_and_lose_nothing() {
    let s = "One sentence here. ".repeat(20);
    let s = s.trim();
    let mut pieces: Vec<String> = Vec::new();
    text::labels(s, |p| pieces.push(p.into()));
    assert!(pieces.len() > 2);
    assert!(pieces.iter().all(|p| p.len() <= text::LABEL_MAX && !p.is_empty()));
    assert!(pieces.iter().all(|p| p.ends_with('.')), "cut at sentence ends: {pieces:?}");
    assert_eq!(pieces.join(" "), s);
    // one long word run with no spaces at all still fits
    let w = "x".repeat(300);
    let mut n = 0;
    text::labels(&w, |p| {
        assert!(p.len() <= text::LABEL_MAX);
        n += p.len();
    });
    assert_eq!(n, 300);
}

#[test]
fn short_cuts_at_a_word() {
    let mut b = Buf::<40>::new();
    text::short("The quick brown fox jumps over the lazy dog again", 30, &mut b);
    assert_eq!(b.as_str(), "The quick brown fox jumps...");
    text::short("short", 30, &mut b);
    assert_eq!(b.as_str(), "short");
    assert_eq!(text::first_sentence("Yes. It does. "), "Yes.");
    assert_eq!(text::first_sentence("Version 1.5 is out"), "Version 1.5 is out");
}

#[test]
fn the_widget_line_takes_two_lines() {
    let mut b = Buf::<39>::new();
    text::two_lines("Most expeditions take about two months, mostly to get used to the thin air.", 19, 39, &mut b);
    assert_eq!(b.as_str(), "Most expeditions\ntake about two...");
    assert!(b.n <= 39);
    text::two_lines("Yes.", 19, 39, &mut b);
    assert_eq!(b.as_str(), "Yes.");
}

// ---- json and the answer

const ANSWER: &str = r#"{"id":"msg_01","type":"message","role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"Paris is the capital of France. It sits on the Seine.\nCafés line its streets \"everywhere\"."}],"stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":80,"output_tokens":30}}"#;

#[test]
fn reads_the_text_blocks_by_type() {
    let mut out = [0u8; 400];
    let Outcome::Text { len, cut } = claude::read(200, ANSWER.as_bytes(), &mut out) else { panic!() };
    assert!(!cut);
    assert_eq!(
        std::str::from_utf8(&out[..len]).unwrap(),
        "Paris is the capital of France. It sits on the Seine.\nCafés line its streets \"everywhere\"."
    );
    // a thinking block first, two text blocks
    let two = r#"{"content":[{"type":"thinking","thinking":"","signature":"abc"},{"type":"text","text":"A."},{"type":"text","text":"B."}],"stop_reason":"max_tokens"}"#;
    let Outcome::Text { len, cut } = claude::read(200, two.as_bytes(), &mut out) else { panic!() };
    assert!(cut);
    assert_eq!(std::str::from_utf8(&out[..len]).unwrap(), "A. B.");
}

#[test]
fn reads_refusals_and_errors() {
    let mut out = [0u8; 100];
    let refusal = r#"{"content":[],"stop_reason":"refusal","stop_details":{"type":"refusal","category":null}}"#;
    assert_eq!(claude::read(200, refusal.as_bytes(), &mut out), Outcome::Refused);
    let err = r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
    assert_eq!(claude::read(401, err.as_bytes(), &mut out), Outcome::Key);
    assert_eq!(claude::read(402, b"{}", &mut out), Outcome::Credit);
    assert_eq!(claude::read(529, b"{}", &mut out), Outcome::Busy);
    assert_eq!(claude::read(500, b"", &mut out), Outcome::Failed(500));
    assert_eq!(claude::read(200, b"<html>", &mut out), Outcome::Failed(200));
}

#[test]
fn json_strings_decode_surrogates() {
    let s = "\"a\\ud83d\\ude00b\\u0416\\\\\"".as_bytes();
    let mut out = [0u8; 20];
    let n = json::string(s, 0, &mut out).unwrap();
    assert_eq!(std::str::from_utf8(&out[..n]).unwrap(), "a\u{1F600}bЖ\\");
}

fn body(q: &str, c: Option<Context>) -> String {
    let mut b = Buf::<{ claude::BODY_MAX }>::new();
    claude::body(q, c, &mut b).unwrap();
    b.as_str().into()
}

#[test]
fn the_body_is_the_messages_request() {
    let b = body("What is the capital of \"France\"?", None);
    assert!(b.len() <= claude::BODY_MAX);
    let at = |k: &[u8]| json::get(b.as_bytes(), 0, k).unwrap();
    assert!(json::is_str(b.as_bytes(), at(b"model"), claude::MODEL.as_bytes()));
    assert!(b.contains(&format!("\"max_tokens\":{}", claude::MAX_TOKENS)));
    assert!(b.contains("\"thinking\":{\"type\":\"disabled\"}"));
    assert!(b.contains("\"output_config\":{\"effort\":\"low\"}"));
    assert!(!b.contains("temperature"));
    let mut sys = [0u8; 400];
    let n = json::string(b.as_bytes(), at(b"system"), &mut sys).unwrap();
    assert_eq!(&sys[..n], claude::SYSTEM.as_bytes());
    let mut roles = Vec::new();
    json::items(b.as_bytes(), at(b"messages"), |i| {
        let mut r = [0u8; 16];
        let n = json::string(b.as_bytes(), json::get(b.as_bytes(), i, b"role").unwrap(), &mut r).unwrap();
        roles.push(String::from_utf8(r[..n].to_vec()).unwrap());
    });
    assert_eq!(roles, ["user"]);
    assert!(b.contains("capital of \\\"France\\\"?"));
    assert!(b.starts_with('{'), "the companion sets Content-Type: application/json for a body starting with {{");
}

#[test]
fn a_follow_up_carries_the_last_exchange_and_fits() {
    let b = body("And its population?", Some(Context { question: "Capital of France?", answer: "Paris." }));
    assert!(b.contains(r#"{"role":"user","content":"Capital of France?"},{"role":"assistant","content":"Paris."},{"role":"user","content":"And its population?"}"#));
    // a long answer is cut to fit, the question stays whole
    let long = "word ".repeat(300);
    let b = body("Why?", Some(Context { question: "Q?", answer: &long }));
    assert!(b.len() <= claude::BODY_MAX);
    assert!(b.contains("\"content\":\"Why?\"}]}"));
    assert!(b.contains("assistant"));
    // the whole payload goes in at most 9 parts
    let mut out = [0u8; rpc::JOINED_MAX];
    assert!(rpc::http_request(1, rpc::http::POST, claude::URL, b.as_bytes(), &mut out).is_some());
}

// ---- history

#[test]
fn history_keeps_ten_newest_first_and_survives_a_save() {
    let mut h = History::new();
    for i in 0..12 {
        h.add(&format!("question {i}"), &"An answer that is long enough to need cutting. ".repeat(10));
    }
    assert_eq!(h.len, history::LEN);
    assert_eq!(h.get(0).unwrap().q.as_str(), "question 11");
    assert_eq!(h.get(9).unwrap().q.as_str(), "question 2");
    assert!(h.get(0).unwrap().a.n <= history::A_MAX && h.get(0).unwrap().a.as_str().ends_with("..."));
    let mut blob = [0u8; history::BLOB_MAX];
    let n = h.save(&mut blob);
    assert!(n <= cmf_wp2_app::STORE_MAX);
    let mut back = History::new();
    back.load(&blob[..n]);
    assert_eq!(back.len, 10);
    for i in 0..10 {
        assert_eq!(back.get(i).unwrap().q.as_str(), h.get(i).unwrap().q.as_str());
        assert_eq!(back.get(i).unwrap().a.as_str(), h.get(i).unwrap().a.as_str());
    }
    // a blob cut short gives what came before the cut
    let mut half = History::new();
    half.load(&blob[..n / 2]);
    assert!(half.len > 0 && half.len < 10);
    assert_eq!(half.get(0).unwrap().q.as_str(), "question 11");
    half.load(b"nope");
    assert_eq!(half.len, 0);
}

// ---- session, against a phone that answers as FMC Companion does

struct Phone {
    sent: Vec<Vec<u8>>,
}

fn reply(id: u8, status: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
    let mut m = vec![b'R', b'1', b'A', id, status, index, total];
    m.extend_from_slice(record);
    m
}

impl Phone {
    /// Sends everything the session has, as the device loop does.
    fn drain(&mut self, s: &mut Session, now: u32) {
        while let Some(m) = s.poll(now) {
            self.sent.push(m.as_bytes().to_vec());
            s.sent(0);
        }
    }

    fn last(&self, method: u8) -> &Vec<u8> {
        self.sent.iter().rev().find(|m| m[4] == method).unwrap()
    }
}

fn session() -> Box<Session> {
    Box::new(Session::new())
}

/// The http.request payload the session sent, joined.
fn joined(p: &Phone) -> Vec<u8> {
    let parts: Vec<&Vec<u8>> = p.sent.iter().filter(|m| m[4] == rpc::method::HTTP_REQUEST).collect();
    let total = parts.last().unwrap()[6] as usize;
    let last: Vec<&&Vec<u8>> = parts.iter().rev().take(total).collect();
    let mut out = Vec::new();
    for m in last.iter().rev() {
        out.extend_from_slice(&m[7..]);
    }
    out
}

/// The phone's answer to the http.request: code + length, then the body in 121-byte records.
fn http_answer(s: &mut Session, id: u8, code: u16, body: &[u8]) {
    let chunks: Vec<&[u8]> = body.chunks(rpc::RECORD_MAX).collect();
    let total = 1 + chunks.len() as u8;
    let mut head = code.to_le_bytes().to_vec();
    head.extend_from_slice(&(body.len() as u16).to_le_bytes());
    s.reply(&reply(id, rpc::OK, 0, total, &head), 0);
    for (i, c) in chunks.iter().enumerate() {
        s.reply(&reply(id, rpc::OK, 1 + i as u8, total, c), 0);
    }
}

/// The phone's operation id for a recording.
const OP: [u8; 16] = [9; 16];

/// The phone takes the recording `start` asked for: one record, the operation id.
fn take(s: &mut Session, id: u8) {
    s.reply(&reply(id, rpc::OK, 0, 1, &OP), 0);
}

/// Records `blocks` blocks; the id of the start.
fn speak(s: &mut Session, p: &mut Phone, blocks: usize) -> u8 {
    s.listen(0, false);
    p.drain(s, 0);
    let start = p.last(rpc::method::AUDIO_TRANSCRIBE).clone();
    assert_eq!(&start[5..], &[0, 1], "start");
    let id = start[3];
    take(s, id);
    for _ in 0..blocks {
        s.block(&[0u8; session::BLOCK_BYTES]);
    }
    p.drain(s, 0);
    id
}

/// The last audio.transcribe step sent with `step` (2 finish, 3 cancel, 4 result) on [`OP`]; its request id.
fn step(p: &Phone, step: u8) -> u8 {
    let m = p.last(rpc::method::AUDIO_TRANSCRIBE);
    assert_eq!(m[5], step, "step");
    assert_eq!(&m[6..], &OP, "operation id");
    m[3]
}

/// A final transcript for request `id`: record 0 the state, then the text.
fn heard(s: &mut Session, id: u8, text: &[u8], now: u32) {
    s.reply(&reply(id, rpc::OK, 0, 2, &[rpc::SPEECH_FINAL]), now);
    s.reply(&reply(id, rpc::OK, 1, 2, text), now);
}

#[test]
fn a_question_goes_from_speech_to_answer() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let id = speak(&mut s, &mut p, 40);
    let chunks = p.sent.iter().filter(|m| m[4] == rpc::method::AUDIO_TRANSCRIBE && m[5] == 1).count();
    assert_eq!(chunks, 40);
    s.release();
    assert_eq!(s.stage, Stage::Transcribing);
    p.drain(&mut s, 0);
    let fin = step(&p, 2);
    assert_ne!(fin, id, "finish has an id of its own");
    heard(&mut s, fin, b" What is the capital of France?", 0);
    assert_eq!(s.stage, Stage::Asking);
    assert_eq!(s.question.as_str(), "What is the capital of France?");
    p.drain(&mut s, 0);
    let payload = joined(&p);
    assert_eq!(payload[0], rpc::http::POST);
    let url_len = payload[1] as usize;
    assert_eq!(&payload[2..2 + url_len], claude::URL.as_bytes());
    let body = &payload[2 + url_len..];
    assert!(std::str::from_utf8(body).unwrap().contains("capital of France?"));
    let ask_id = p.last(rpc::method::HTTP_REQUEST)[3];
    http_answer(&mut s, ask_id, 200, ANSWER.as_bytes());
    assert_eq!(s.stage, Stage::Answer);
    assert!(s.answer.as_str().starts_with("Paris is the capital of France."));
    assert!(s.fresh);
    assert!(s.can_follow_up());
}

#[test]
fn a_follow_up_sends_the_last_exchange() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    s.show("Capital of France?", "Paris.");
    s.listen(0, true);
    assert_eq!(s.follow_ups, 1);
    p.drain(&mut s, 0);
    let id = p.last(rpc::method::AUDIO_TRANSCRIBE)[3];
    take(&mut s, id);
    for _ in 0..40 {
        s.block(&[0u8; session::BLOCK_BYTES]);
    }
    p.drain(&mut s, 0);
    s.release();
    p.drain(&mut s, 0);
    let fin = step(&p, 2);
    heard(&mut s, fin, b"And how many people live there?", 0);
    p.drain(&mut s, 0);
    let body = String::from_utf8(joined(&p)).unwrap();
    assert!(body.contains(r#""content":"Capital of France?"},{"role":"assistant","content":"Paris."}"#));
    // three follow-ups in a row, then only a new question
    s.show("q", "a");
    for _ in 0..session::FOLLOW_UPS {
        assert!(s.can_follow_up());
        s.listen(0, true);
        s.stage = Stage::Answer;
    }
    assert!(!s.can_follow_up());
}

#[test]
fn too_short_and_no_speech() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let _ = speak(&mut s, &mut p, 10); // 0.3 s
    s.release();
    assert_eq!((s.stage, s.fault), (Stage::Error, Fault::TooShort));
    p.drain(&mut s, 0);
    step(&p, 3);
    let _ = speak(&mut s, &mut p, 40);
    s.release();
    p.drain(&mut s, 0);
    let fin = step(&p, 2);
    s.reply(&reply(fin, rpc::OK, 0, 1, &[rpc::SPEECH_EMPTY]), 0);
    assert_eq!(s.fault, Fault::NoSpeech);
    assert_eq!(s.fault.retry(), Retry::Listen);
}

#[test]
fn the_phone_says_why_not() {
    for (status, fault) in [
        (rpc::ASK, Fault::AllowVoice),
        (rpc::DENIED, Fault::VoiceOff),
        (rpc::BAD_REQUEST, Fault::UpdateCompanion),
    ] {
        let mut s = session();
        let mut p = Phone { sent: Vec::new() };
        s.listen(0, false);
        p.drain(&mut s, 0);
        let id = p.last(rpc::method::AUDIO_TRANSCRIBE)[3];
        s.reply(&reply(id, status, 0, 0, &[]), 0);
        assert_eq!((s.stage, s.fault), (Stage::Error, fault));
    }
}

#[test]
fn no_phone_at_all() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    s.listen(0, false);
    p.drain(&mut s, 0);
    // asked again after 3 s with a new id
    p.drain(&mut s, 3_000);
    let starts = p.sent.iter().filter(|m| m[5] == 0).count();
    assert_eq!(starts, 2);
    s.tick(8_000);
    assert_eq!(s.fault, Fault::NoPhone);
    // a link that refuses to send
    let mut s = session();
    s.listen(0, false);
    let _ = s.poll(0);
    s.sent(-107);
    assert_eq!(s.fault, Fault::NoPhone);
}

fn asked(s: &mut Session, p: &mut Phone) -> u8 {
    let _ = speak(s, p, 40);
    s.release();
    p.drain(s, 0);
    let fin = step(p, 2);
    heard(s, fin, b"Hi?", 0);
    p.drain(s, 0);
    p.last(rpc::method::HTTP_REQUEST)[3]
}

#[test]
fn api_errors_and_try_again() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let id = asked(&mut s, &mut p);
    http_answer(&mut s, id, 401, br#"{"type":"error","error":{"type":"authentication_error","message":"x"}}"#);
    assert_eq!(s.fault, Fault::Key);
    assert!(s.retry(0));
    assert_eq!(s.stage, Stage::Asking);
    p.drain(&mut s, 0);
    let id = p.last(rpc::method::HTTP_REQUEST)[3];
    http_answer(&mut s, id, 200, ANSWER.as_bytes());
    assert_eq!(s.stage, Stage::Answer);

    let id = asked(&mut s, &mut p);
    let e = br#"{"type":"error","error":{"type":"invalid_request_error","message":"anthropic-version: header is required"}}"#;
    http_answer(&mut s, id, 400, e);
    assert_eq!((s.fault, s.code, s.said.as_str()), (Fault::Failed, 400, "anthropic-version: header is required"));

    let id = asked(&mut s, &mut p);
    s.reply(&reply(id, rpc::ASK, 0, 0, &[]), 1_000);
    assert_eq!(s.fault, Fault::AllowWeb);
    // asked again by itself while the phone waits for the user
    s.tick(5_000);
    assert_eq!(s.stage, Stage::Asking);

    let _ = asked(&mut s, &mut p);
    s.tick(20_000);
    assert_eq!(s.fault, Fault::Network);

    let id = asked(&mut s, &mut p);
    http_answer(&mut s, id, 200, br#"{"content":[],"stop_reason":"refusal"}"#);
    assert_eq!(s.fault, Fault::Refused);
    assert_eq!(s.fault.retry(), Retry::None);
}

#[test]
fn a_pending_transcript_is_asked_for_again_with_new_ids() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let _ = speak(&mut s, &mut p, 40);
    s.release();
    p.drain(&mut s, 0);
    let fin = step(&p, 2);
    s.reply(&reply(fin, rpc::OK, 0, 1, &[rpc::SPEECH_PENDING]), 0);
    assert_eq!(s.stage, Stage::Transcribing);
    let before = p.sent.len();
    p.drain(&mut s, 100);
    assert_eq!(p.sent.len(), before, "not before the poll interval");
    p.drain(&mut s, 500);
    let first = step(&p, 4);
    assert_ne!(first, fin);
    s.reply(&reply(first, rpc::OK, 0, 1, &[rpc::SPEECH_PENDING]), 600);
    p.drain(&mut s, 1_100);
    let second = step(&p, 4);
    assert_ne!(second, first, "each result has a new id");
    // an answer to an older request doesn't count
    heard(&mut s, first, b"Old?", 1_200);
    assert_eq!(s.stage, Stage::Transcribing);
    heard(&mut s, second, b"How tall is Everest?", 1_200);
    assert_eq!(s.stage, Stage::Asking);
    assert_eq!(s.question.as_str(), "How tall is Everest?");
}

#[test]
fn a_transcription_error_records_again() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let _ = speak(&mut s, &mut p, 40);
    s.release();
    p.drain(&mut s, 0);
    let fin = step(&p, 2);
    s.reply(&reply(fin, rpc::UNAVAILABLE, 0, 0, &[]), 0);
    assert_eq!(s.fault, Fault::Transcribe);
    assert_eq!(s.fault.retry(), Retry::Listen, "the operation is over on the phone");
    p.drain(&mut s, 0);
    step(&p, 3);
    assert!(!s.retry(0));
}

#[test]
fn a_late_transcript_can_finish_again() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let _ = speak(&mut s, &mut p, 40);
    s.release();
    p.drain(&mut s, 0);
    let fin = step(&p, 2);
    s.tick(31_000);
    assert_eq!(s.fault, Fault::TranscribeLate);
    let before = p.sent.len();
    p.drain(&mut s, 31_000);
    assert_eq!(p.sent.len(), before, "no cancel: the phone keeps the recording for another finish");
    assert!(s.retry(31_000));
    p.drain(&mut s, 31_000);
    let again = step(&p, 2);
    assert_ne!(again, fin);
    heard(&mut s, again, b"Hello?", 31_000);
    assert_eq!(s.stage, Stage::Asking);
}

#[test]
fn an_old_companion_gives_no_operation_id() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    s.listen(0, false);
    p.drain(&mut s, 0);
    let id = p.last(rpc::method::AUDIO_TRANSCRIBE)[3];
    s.reply(&reply(id, rpc::OK, 0, 0, &[]), 0);
    assert_eq!(s.fault, Fault::UpdateCompanion);
}

#[test]
fn back_cancels_an_open_stream() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let _ = speak(&mut s, &mut p, 5);
    let c = s.abandon().unwrap();
    assert_eq!(c.as_bytes()[5], 3, "cancel");
    assert_eq!(&c.as_bytes()[6..], &OP);
    assert_eq!(s.stage, Stage::Idle);
    assert!(s.poll(0).is_none());
}

#[test]
fn the_longest_question_stops_itself() {
    let mut s = session();
    let mut p = Phone { sent: Vec::new() };
    let _ = speak(&mut s, &mut p, 0);
    let mut n = 0;
    while !s.full() {
        s.block(&[0u8; session::BLOCK_BYTES]);
        p.drain(&mut s, 0);
        n += 1;
    }
    assert_eq!(n, (session::MAX_SAMPLES as usize).div_ceil(session::BLOCK_SAMPLES));
}
