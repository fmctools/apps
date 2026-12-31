//! One question from the mic to the answer: the speech streamed to FMC Companion's `audio.transcribe` (8 kHz IMA
//! ADPCM blocks on a [`rpc::SpeechSession`], then `finish` and, while the phone still works on it, `result` for the
//! transcript), then the transcript sent to the Messages API through
//! `http.request`, then the answer read. Pure logic, driven by the device loop: [`Session::poll`] gives the next
//! message to send and [`Session::sent`] takes `api.send`'s result, [`Session::reply`] each message from the phone,
//! [`Session::tick`] the timers.

use crate::claude::{self, Context, Outcome};
use crate::text::{self, Buf};
use companion_rpc as rpc;

/// One ADPCM block: 3 header bytes and 117 code bytes, 234 samples, 29.25 ms at 8 kHz.
pub const BLOCK_SAMPLES: usize = 234;
pub const BLOCK_BYTES: usize = 120;
/// The longest question: 20 s.
pub const MAX_SAMPLES: u32 = 20 * 8000;
/// Blocks kept while `start` is unanswered or the outbox is full: 4.7 s.
const QUEUE: usize = 160;
const START_RETRY_MS: u32 = 3_000;
const START_TIMEOUT_MS: u32 = 8_000;
/// No answer to `finish` or `result` for this long: the phone is gone or stuck.
const FINISH_TIMEOUT_MS: u32 = 30_000;
/// While the phone says the transcript is pending, ask for it this often (`result`, each with a new id).
const RESULT_POLL_MS: u32 = 500;
/// The phone gives up on a request after 6 s; its answer comes in up to 32 messages.
const ASK_TIMEOUT_MS: u32 = 15_000;
/// While the phone asks the user to allow something, ask again this often.
const ALLOW_RETRY_MS: u32 = 4_000;
/// Follow-ups in a row before only a new question is offered.
pub const FOLLOW_UPS: u8 = 3;
pub const QUESTION_MAX: usize = 600;
pub const ANSWER_MAX: usize = 800;
const REPLY_MAX: usize = 3751;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Idle,
    /// The mic is on.
    Listening,
    /// The speech is with the phone; the transcript is on its way.
    Transcribing,
    /// The question is with the API.
    Asking,
    Answer,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    None,
    /// The mic would not open.
    Mic,
    /// This watch's loader has no mic for apps.
    MicOld,
    TooShort,
    NoSpeech,
    /// No answer from the phone at all.
    NoPhone,
    /// The phone is asking the user to allow voice for this app.
    AllowVoice,
    /// Speech transcription is off for this app, or speech recognition on the phone.
    VoiceOff,
    /// The companion has no `audio.transcribe`.
    UpdateCompanion,
    /// The phone couldn't transcribe this recording: it keeps no result to ask for again.
    Transcribe,
    /// No answer to `finish` or `result` in time: the phone may still have the transcript.
    TranscribeLate,
    /// The phone is asking the user to allow api.anthropic.com.
    AllowWeb,
    /// Requests to api.anthropic.com are off for this app.
    WebOff,
    /// No API key, or one the API refuses.
    Key,
    /// The API account has no credit.
    Credit,
    Busy,
    /// No network on the phone, or no answer in time.
    Network,
    Refused,
    /// Anything else: an HTTP status, an answer that isn't one.
    Failed,
}

impl Fault {
    /// What "Try again" does for it, if anything.
    #[inline(never)]
    pub fn retry(self) -> Retry {
        match self {
            Fault::TranscribeLate => Retry::Finish,
            Fault::AllowWeb | Fault::WebOff | Fault::Key | Fault::Credit | Fault::Busy | Fault::Network | Fault::Failed => Retry::Ask,
            Fault::Refused | Fault::MicOld | Fault::UpdateCompanion | Fault::None => Retry::None,
            _ => Retry::Listen,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Retry {
    None,
    /// Record again.
    Listen,
    /// Ask the phone for the transcript again (the recording is still there).
    Finish,
    /// Send the same question again.
    Ask,
}

#[derive(Clone, Copy)]
enum Out {
    Start,
    Chunk { seq: u16, block: [u8; BLOCK_BYTES] },
    Finish,
    Result,
    Cancel(rpc::SpeechSession),
    Part(u8),
}

struct Queue {
    blocks: [[u8; BLOCK_BYTES]; QUEUE],
    head: usize,
    len: usize,
}

impl Queue {
    const fn new() -> Queue {
        Queue { blocks: [[0; BLOCK_BYTES]; QUEUE], head: 0, len: 0 }
    }

    fn push(&mut self, b: &[u8; BLOCK_BYTES]) -> bool {
        if self.len == QUEUE {
            return false;
        }
        self.blocks[(self.head + self.len) % QUEUE] = *b;
        self.len += 1;
        true
    }

    fn pop(&mut self) -> Option<[u8; BLOCK_BYTES]> {
        if self.len == 0 {
            return None;
        }
        let b = self.blocks[self.head];
        self.head = (self.head + 1) % QUEUE;
        self.len -= 1;
        Some(b)
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

fn reached(now: u32, at: u32) -> bool {
    (now.wrapping_sub(at) as i32) >= 0
}

fn left(now: u32, at: u32) -> u32 {
    (at.wrapping_sub(now) as i32).max(0) as u32
}

pub struct Session {
    pub stage: Stage,
    pub fault: Fault,
    /// The question as heard, plain.
    pub question: Buf<QUESTION_MAX>,
    /// The answer, plain.
    pub answer: Buf<ANSWER_MAX>,
    /// The answer was cut by the token limit.
    pub cut: bool,
    /// The exchange a follow-up builds on, and how many follow-ups led to it.
    context: Option<(Buf<QUESTION_MAX>, Buf<ANSWER_MAX>)>,
    pub follow_ups: u8,
    /// Set once per new answer, for the device loop to save it.
    pub fresh: bool,
    // speech
    pub samples: u32,
    queue: Queue,
    /// The id of the `start`; chunks go with it.
    stream_id: u8,
    /// The recording the phone took (its operation id), from the answer to `start`.
    speech: Option<rpc::SpeechSession>,
    released: bool,
    finishing: bool,
    /// The id of the last `finish` or `result`; only its answer counts.
    finish_id: u8,
    /// When to ask for a pending transcript again; `None` while waiting for an answer.
    result_at: Option<u32>,
    /// Record 0 said the transcript follows.
    speech_final: bool,
    next_seq: u16,
    transcript: rpc::Transcript,
    scratch: [u8; rpc::TRANSCRIPT_MAX],
    // the request
    ask_id: u8,
    body: Buf<{ claude::BODY_MAX }>,
    payload: [u8; rpc::JOINED_MAX],
    payload_len: usize,
    parts: u8,
    reply: [u8; REPLY_MAX],
    got: u32,
    total: u8,
    /// The API's HTTP status; 0 until it answers.
    pub code: u16,
    /// What the API said was wrong, with [`Fault::Failed`]; empty when it said nothing.
    pub said: Buf<400>,
    length: usize,
    // both
    out: Option<Out>,
    next_id: u8,
    retry_at: u32,
    deadline: u32,
    pub started_at: u32,
}

impl Session {
    pub const fn new() -> Session {
        Session {
            stage: Stage::Idle,
            fault: Fault::None,
            question: Buf::new(),
            answer: Buf::new(),
            cut: false,
            context: None,
            follow_ups: 0,
            fresh: false,
            samples: 0,
            queue: Queue::new(),
            stream_id: 0,
            speech: None,
            released: false,
            finishing: false,
            finish_id: 0,
            result_at: None,
            speech_final: false,
            next_seq: 0,
            transcript: rpc::Transcript::EMPTY,
            scratch: [0; rpc::TRANSCRIPT_MAX],
            ask_id: 0,
            body: Buf::new(),
            payload: [0; rpc::JOINED_MAX],
            payload_len: 0,
            parts: 0,
            reply: [0; REPLY_MAX],
            got: 0,
            total: 0,
            code: 0,
            said: Buf::new(),
            length: 0,
            out: None,
            next_id: 0,
            retry_at: 0,
            deadline: 0,
            started_at: 0,
        }
    }

    fn id(&mut self) -> u8 {
        self.next_id = (self.next_id + 1) & 127;
        self.next_id
    }

    /// Whether a follow-up can be asked now.
    pub fn can_follow_up(&self) -> bool {
        self.stage == Stage::Answer && self.follow_ups < FOLLOW_UPS
    }

    /// A new question; `follow_up` builds on the answer on screen.
    pub fn listen(&mut self, now: u32, follow_up: bool) {
        if follow_up && self.can_follow_up() {
            let mut q = Buf::new();
            q.push(self.question.as_str());
            let mut a = Buf::new();
            a.push(self.answer.as_str());
            self.context = Some((q, a));
            self.follow_ups += 1;
        } else {
            self.context = None;
            self.follow_ups = 0;
        }
        self.listen_again(now);
    }

    /// Records again for the same question (after an error), on the same context.
    #[inline(never)]
    pub fn listen_again(&mut self, now: u32) {
        self.stage = Stage::Listening;
        self.fault = Fault::None;
        self.question.clear();
        self.answer.clear();
        self.cut = false;
        self.samples = 0;
        self.queue.clear();
        self.transcript.clear();
        self.speech = None;
        self.released = false;
        self.finishing = false;
        self.result_at = None;
        self.speech_final = false;
        self.next_seq = 0;
        self.stream_id = self.id();
        self.out = Some(Out::Start);
        self.retry_at = now.wrapping_add(START_RETRY_MS);
        self.deadline = now.wrapping_add(START_TIMEOUT_MS);
        self.started_at = now;
    }

    /// Opens an answer from the history, to read or follow up on.
    #[inline(never)]
    pub fn show(&mut self, q: &str, a: &str) {
        self.reset();
        self.question.set(q);
        self.answer.set(a);
        self.stage = Stage::Answer;
        self.follow_ups = 0;
    }

    /// One ADPCM block from the mic.
    pub fn block(&mut self, b: &[u8; BLOCK_BYTES]) {
        if self.stage != Stage::Listening || self.released {
            return;
        }
        self.samples += BLOCK_SAMPLES as u32;
        if !self.queue.push(b) {
            // the phone isn't taking them: it isn't there
            self.fail(Fault::NoPhone);
        }
    }

    /// Whether the mic should stop by itself: the longest question is in.
    pub fn full(&self) -> bool {
        self.samples >= MAX_SAMPLES
    }

    /// The person let go, or tapped send: what was heard goes to the phone.
    pub fn release(&mut self) {
        if self.stage != Stage::Listening || self.released {
            return;
        }
        self.released = true;
        if self.samples < rpc::AUDIO_SAMPLES_MIN {
            self.fail(Fault::TooShort);
            return;
        }
        self.stage = Stage::Transcribing;
    }

    pub fn mic_failed(&mut self, old_loader: bool) {
        self.fail(if old_loader { Fault::MicOld } else { Fault::Mic });
    }

    /// Back, or the app paused: drops whatever is under way; a `cancel` for the phone if it took a recording.
    #[inline(never)]
    pub fn abandon(&mut self) -> Option<rpc::Msg> {
        let id = self.id();
        let cancel = self.speech.map(|s| s.cancel(id));
        self.reset();
        self.stage = Stage::Idle;
        cancel
    }

    fn reset(&mut self) {
        self.out = None;
        self.speech = None;
        self.finishing = false;
        self.result_at = None;
        self.queue.clear();
        self.transcript.clear();
        self.fault = Fault::None;
        self.fresh = false;
    }

    fn fail(&mut self, f: Fault) {
        // a late transcript keeps the recording on the phone, for `finish` again
        let cancel = if f == Fault::TranscribeLate { None } else { self.speech.take() };
        self.queue.clear();
        self.stage = Stage::Error;
        self.fault = f;
        self.finishing = false;
        self.result_at = None;
        self.out = cancel.map(Out::Cancel);
        self.retry_at = 0;
    }

    /// Try again after an error; `false` when there is nothing to try (the caller listens again instead).
    pub fn retry(&mut self, now: u32) -> bool {
        match self.fault.retry() {
            Retry::Finish => {
                self.stage = Stage::Transcribing;
                self.fault = Fault::None;
                self.begin_finish(now);
                true
            }
            Retry::Ask => {
                self.ask(now);
                true
            }
            _ => false,
        }
    }

    /// `finish` with a new id: the phone keeps the recording, or its transcript, under the operation id.
    fn begin_finish(&mut self, now: u32) {
        self.transcript.clear();
        self.speech_final = false;
        self.finishing = true;
        self.result_at = None;
        self.finish_id = self.id();
        self.out = Some(Out::Finish);
        self.deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
    }

    /// The question to the API: the request built into the payload (`method url_len url body`, as
    /// `rpc::http_request` joins it) and its parts queued.
    #[inline(never)]
    fn ask(&mut self, now: u32) {
        let ctx = self.context.as_ref().map(|(q, a)| Context { question: q.as_str(), answer: a.as_str() });
        if claude::body(self.question.as_str(), ctx, &mut self.body).is_none() {
            // only a question of hundreds of words: keep its start
            let q = &self.question.as_str()[..text::floor_char(self.question.as_str(), 300)];
            if claude::body(q, None, &mut self.body).is_none() {
                self.fail(Fault::Failed);
                return;
            }
        }
        let url = claude::URL.as_bytes();
        let n = 2 + url.len() + self.body.n;
        self.payload[0] = rpc::http::POST;
        self.payload[1] = url.len() as u8;
        self.payload[2..2 + url.len()].copy_from_slice(url);
        self.payload[2 + url.len()..n].copy_from_slice(self.body.bytes());
        self.payload_len = n;
        self.parts = n.div_ceil(rpc::CHUNK_MAX) as u8;
        self.ask_id = self.id();
        self.got = 0;
        self.total = 0;
        self.length = 0;
        self.code = 0;
        self.said.clear();
        self.stage = Stage::Asking;
        self.fault = Fault::None;
        self.out = Some(Out::Part(0));
        self.deadline = now.wrapping_add(ASK_TIMEOUT_MS);
    }

    /// Timers: an unanswered `start`, `finish` or request; asking again while the phone waits for the user to allow
    /// requests to the API.
    #[inline(never)]
    pub fn tick(&mut self, now: u32) {
        match self.stage {
            Stage::Listening | Stage::Transcribing if self.speech.is_none() && reached(now, self.deadline) => {
                self.fail(Fault::NoPhone)
            }
            Stage::Transcribing if self.finishing && reached(now, self.deadline) => self.fail(Fault::TranscribeLate),
            Stage::Asking if reached(now, self.deadline) => self.fail(Fault::Network),
            Stage::Error if self.fault == Fault::AllowWeb && self.retry_at != 0 && reached(now, self.retry_at) => {
                self.retry_at = 0;
                self.ask(now);
            }
            _ => {}
        }
    }

    /// The next message for the phone; then [`Session::sent`] with what `api.send` said.
    #[inline(never)]
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if self.out.is_none() {
            match self.stage {
                Stage::Listening | Stage::Transcribing if self.speech.is_none() => {
                    if reached(now, self.retry_at) {
                        // no answer to start yet: ask again with a new id
                        self.stream_id = self.id();
                        self.out = Some(Out::Start);
                        self.retry_at = now.wrapping_add(START_RETRY_MS);
                    }
                }
                Stage::Listening | Stage::Transcribing if self.queue.len > 0 => {
                    let block = self.queue.pop()?;
                    self.out = Some(Out::Chunk { seq: self.next_seq, block });
                }
                Stage::Transcribing if !self.finishing => self.begin_finish(now),
                Stage::Transcribing if self.result_at.is_some_and(|at| reached(now, at)) => {
                    // still pending: ask for it again, with a new id
                    self.result_at = None;
                    self.finish_id = self.id();
                    self.out = Some(Out::Result);
                }
                _ => {}
            }
        }
        Some(match self.out? {
            Out::Start => rpc::audio_start(self.stream_id),
            Out::Chunk { seq, block } => self.speech?.chunk(seq, &block)?,
            Out::Finish => self.speech?.finish(self.finish_id),
            Out::Result => self.speech?.result(self.finish_id),
            Out::Cancel(s) => s.cancel(self.id()),
            Out::Part(i) => {
                let mut p = rpc::parts(self.ask_id, rpc::method::HTTP_REQUEST, &self.payload[..self.payload_len])?;
                p.nth(i as usize)?
            }
        })
    }

    /// What `api.send` said to the last [`Session::poll`]: `-11` (outbox full) keeps it for the next turn, another
    /// error means no phone.
    #[inline(never)]
    pub fn sent(&mut self, rc: i32) {
        let Some(o) = self.out else { return };
        if rc == -11 {
            return;
        }
        self.out = None;
        if rc != 0 {
            if !matches!(o, Out::Cancel(_)) {
                self.fail(Fault::NoPhone);
            }
            return;
        }
        match o {
            Out::Chunk { .. } => self.next_seq = self.next_seq.wrapping_add(1),
            Out::Part(i) if i + 1 < self.parts => self.out = Some(Out::Part(i + 1)),
            _ => {}
        }
    }

    /// A message from the phone; `true` if it changed what is shown.
    #[inline(never)]
    pub fn reply(&mut self, msg: &[u8], now: u32) -> bool {
        let Some(r) = rpc::reply(msg) else { return false };
        match self.stage {
            Stage::Listening | Stage::Transcribing if self.speech.is_none() && r.id == self.stream_id => {
                match r.status {
                    rpc::OK => match rpc::SpeechSession::from_start(self.stream_id, r) {
                        Some(s) => {
                            self.speech = Some(s);
                            return false;
                        }
                        // no operation id: a companion from before the asynchronous transcript
                        None => self.fail(Fault::UpdateCompanion),
                    },
                    rpc::ASK => self.fail(Fault::AllowVoice),
                    rpc::DENIED => self.fail(Fault::VoiceOff),
                    rpc::BAD_REQUEST => self.fail(Fault::UpdateCompanion),
                    _ => self.fail(Fault::Transcribe),
                }
                // the phone took no recording
                self.out = None;
                true
            }
            Stage::Transcribing if self.finishing && r.id == self.finish_id => self.transcript_reply(r, now),
            Stage::Asking if r.id == self.ask_id => {
                if r.status != rpc::OK || r.total == 0 {
                    let f = match r.status {
                        rpc::ASK => Fault::AllowWeb,
                        rpc::DENIED => Fault::WebOff,
                        rpc::UNAVAILABLE => Fault::Network,
                        _ => Fault::Failed,
                    };
                    self.fail(f);
                    if f == Fault::AllowWeb {
                        self.retry_at = now.wrapping_add(ALLOW_RETRY_MS);
                    }
                    return true;
                }
                let bit = 1u32.checked_shl(r.index as u32).unwrap_or(0);
                if r.index >= r.total || r.total > 32 || (self.got != 0 && r.total != self.total) || self.got & bit != 0 {
                    return false;
                }
                if r.index == 0 {
                    if r.record.len() < 4 {
                        self.fail(Fault::Failed);
                        return true;
                    }
                    self.code = u16::from_le_bytes([r.record[0], r.record[1]]);
                    self.length = (u16::from_le_bytes([r.record[2], r.record[3]]) as usize).min(REPLY_MAX);
                } else {
                    let at = (r.index as usize - 1) * rpc::RECORD_MAX;
                    let n = r.record.len().min(REPLY_MAX.saturating_sub(at));
                    self.reply[at..at + n].copy_from_slice(&r.record[..n]);
                }
                self.total = r.total;
                self.got |= bit;
                if self.got != u32::MAX >> (32 - r.total as u32) {
                    return false;
                }
                self.answered();
                true
            }
            _ => false,
        }
    }

    /// An answer to `finish` or `result`: record 0 is the state, a final transcript follows it.
    #[inline(never)]
    fn transcript_reply(&mut self, r: rpc::Reply<'_>, now: u32) -> bool {
        if r.status != rpc::OK {
            self.fail(match r.status {
                rpc::DENIED => Fault::VoiceOff,
                rpc::BAD_REQUEST => Fault::NoSpeech,
                _ => Fault::Transcribe,
            });
            return true;
        }
        if r.total < 1 || r.index >= r.total {
            self.fail(Fault::Transcribe);
            return true;
        }
        if r.index == 0 {
            match rpc::speech_state(r.record) {
                Some(rpc::SPEECH_PENDING) if r.total == 1 => {
                    self.result_at = Some(now.wrapping_add(RESULT_POLL_MS));
                    self.deadline = now.wrapping_add(FINISH_TIMEOUT_MS);
                    return false;
                }
                Some(rpc::SPEECH_EMPTY) if r.total == 1 => {
                    self.speech = None;
                    self.fail(Fault::NoSpeech);
                    return true;
                }
                Some(rpc::SPEECH_FINAL) if r.total >= 2 => self.speech_final = true,
                _ => {
                    self.fail(Fault::Transcribe);
                    return true;
                }
            }
        } else if r.total < 2 || !self.transcript.put(r.index - 1, r.total - 1, r.record) {
            return false;
        }
        if !self.speech_final || !self.transcript.complete() {
            return false;
        }
        // the phone dropped the recording with the transcript
        self.speech = None;
        self.finishing = false;
        let heard = self.transcript.text(&mut self.scratch).unwrap_or("");
        text::plain(heard, &mut self.question);
        if self.question.is_empty() {
            self.fail(Fault::NoSpeech);
        } else {
            self.ask(now);
        }
        true
    }

    #[inline(never)]
    fn answered(&mut self) {
        let raw = &mut self.scratch[..ANSWER_MAX + 200];
        match claude::read(self.code, &self.reply[..self.length], raw) {
            Outcome::Text { len, cut } => {
                let s = core::str::from_utf8(&raw[..len]).unwrap_or("");
                text::plain(s, &mut self.answer);
                if self.answer.is_empty() {
                    self.fail(Fault::Refused);
                    return;
                }
                self.cut = cut;
                self.stage = Stage::Answer;
                self.fault = Fault::None;
                self.out = None;
                self.fresh = true;
            }
            Outcome::Refused => self.fail(Fault::Refused),
            Outcome::Key => self.fail(Fault::Key),
            Outcome::Credit => self.fail(Fault::Credit),
            Outcome::Busy => self.fail(Fault::Busy),
            Outcome::Failed(_) => {
                let n = claude::complaint(&self.reply[..self.length], raw);
                text::plain(core::str::from_utf8(&raw[..n]).unwrap_or(""), &mut self.said);
                self.fail(Fault::Failed);
            }
        }
    }

    /// Ms until there is something to do.
    pub fn wait(&self, now: u32) -> u32 {
        if self.out.is_some() {
            return 5;
        }
        match self.stage {
            Stage::Listening if self.queue.len > 0 && self.speech.is_some() => 5,
            Stage::Listening => 20,
            Stage::Transcribing if self.speech.is_some() && (self.queue.len > 0 || !self.finishing) => 0,
            Stage::Transcribing if self.speech.is_none() => left(now, self.retry_at).min(left(now, self.deadline)),
            Stage::Transcribing if self.result_at.is_some() => {
                self.result_at.map_or(0, |at| left(now, at)).min(left(now, self.deadline))
            }
            Stage::Transcribing | Stage::Asking => left(now, self.deadline),
            Stage::Error if self.retry_at != 0 => left(now, self.retry_at),
            _ => u32::MAX,
        }
    }
}
