//! `audio.transcribe` (0x42): IMA ADPCM speech blocks streamed from the watch, and an asynchronous transcript result.
//!
//! Grant `transcription` on the phone. Cloud access is a separate user choice.
//! Keep the start request ID for chunks and the returned operation ID for finish, cancel and result.
//!
//! `start` opens one stream per package for a request id and returns a 16-byte operation id. Chunks use the start
//! request id. `finish` starts finalization and returns pending or final; `result` polls the operation id; `cancel`
//! drops the stream and its cached result.

use crate::{ARGS_MAX, Msg, OperationId, RECORD_MAX, method, request};

/// Smallest and largest ADPCM block a chunk carries: header 3 bytes plus at least one code byte, at most 120.
pub const AUDIO_BLOCK_MIN: usize = 4;
pub const AUDIO_BLOCK_MAX: usize = 120;
/// Shortest and longest stream `finish` takes, at 8 kHz.
pub const AUDIO_SAMPLES_MIN: u32 = 8_000;
pub const AUDIO_SAMPLES_MAX: u32 = 480_000;
/// Transcript records per result: 24 × 121 bytes = 2904 bytes of UTF-8.
pub const TRANSCRIPT_RECORDS: usize = 24;
pub const TRANSCRIPT_MAX: usize = TRANSCRIPT_RECORDS * RECORD_MAX;
/// Result record 0 state byte.
pub const SPEECH_PENDING: u8 = 0;
pub const SPEECH_FINAL: u8 = 1;
pub const SPEECH_EMPTY: u8 = 2;

/// `start`: opens a stream; returns the operation id. A new start drops the package's open stream and old result.
pub fn audio_start(id: u8) -> Msg {
    request(id, method::AUDIO_TRANSCRIBE, &[0, 1]).unwrap()
}

/// One ADPCM block; `seq` counts the blocks sent (gaps are allowed). `None` for a block outside 4..=120 bytes
/// or with an index over 88, which the phone refuses with `BAD_REQUEST`.
pub fn audio_chunk(id: u8, seq: u16, block: &[u8]) -> Option<Msg> {
    if !(AUDIO_BLOCK_MIN..=AUDIO_BLOCK_MAX).contains(&block.len()) || block[2] > 88 {
        return None;
    }
    let mut args = [0u8; ARGS_MAX];
    args[0] = 1;
    args[1..3].copy_from_slice(&seq.to_le_bytes());
    args[3..3 + block.len()].copy_from_slice(block);
    request(id, method::AUDIO_TRANSCRIBE, &args[..3 + block.len()])
}

/// Record 0 of `finish`/`result`: [`SPEECH_PENDING`], [`SPEECH_FINAL`] (transcript records follow), or
/// [`SPEECH_EMPTY`].
pub fn speech_state(record: &[u8]) -> Option<u8> {
    match record {
        [state @ (SPEECH_PENDING | SPEECH_FINAL | SPEECH_EMPTY)] => Some(*state),
        _ => None,
    }
}

/// `finish`: ends input on `operation` and starts finalization; result is pending or final.
pub fn audio_finish(id: u8, operation: OperationId) -> Msg {
    let mut args = [2u8; 17];
    args[1..].copy_from_slice(&operation);
    request(id, method::AUDIO_TRANSCRIBE, &args).unwrap()
}

/// `result`: polls the operation; idempotent until replaced, cancelled or expired.
pub fn audio_result(id: u8, operation: OperationId) -> Msg {
    let mut args = [4u8; 17];
    args[1..].copy_from_slice(&operation);
    request(id, method::AUDIO_TRANSCRIBE, &args).unwrap()
}

/// `cancel`: drops the stream and any cached result for `operation`.
pub fn audio_cancel(id: u8, operation: OperationId) -> Msg {
    let mut args = [3u8; 17];
    args[1..].copy_from_slice(&operation);
    request(id, method::AUDIO_TRANSCRIBE, &args).unwrap()
}

/// A result answer's records: record 0 is a [`SPEECH_*`] state; final results follow with transcript records.
#[derive(Clone)]
pub struct Transcript {
    records: [[u8; RECORD_MAX]; TRANSCRIPT_RECORDS],
    lens: [u8; TRANSCRIPT_RECORDS],
    total: u8,
    got: u32,
}

impl Transcript {
    pub const EMPTY: Transcript = Transcript {
        records: [[0; RECORD_MAX]; TRANSCRIPT_RECORDS],
        lens: [0; TRANSCRIPT_RECORDS],
        total: 0,
        got: 0,
    };

    pub fn clear(&mut self) {
        self.total = 0;
        self.got = 0;
    }

    /// Takes record `index` of `total`; `false` for a bad index, total, length, a changed total or a repeat.
    pub fn put(&mut self, index: u8, total: u8, record: &[u8]) -> bool {
        if total == 0
            || total as usize > TRANSCRIPT_RECORDS
            || index >= total
            || record.len() > RECORD_MAX
        {
            return false;
        }
        if (self.total != 0 && self.total != total) || self.got & (1 << index) != 0 {
            return false;
        }
        self.total = total;
        self.records[index as usize][..record.len()].copy_from_slice(record);
        self.lens[index as usize] = record.len() as u8;
        self.got |= 1 << index;
        true
    }

    pub fn total(&self) -> u8 {
        self.total
    }

    pub fn complete(&self) -> bool {
        self.total != 0 && self.got == (1u32 << self.total) - 1
    }

    /// Joins every record into `out` as UTF-8, or `None` until all have arrived or if `out` is too short.
    pub fn text<'a>(&self, out: &'a mut [u8]) -> Option<&'a str> {
        if !self.complete() {
            return None;
        }
        let mut n = 0;
        for i in 0..self.total as usize {
            let len = self.lens[i] as usize;
            out.get_mut(n..n + len)?
                .copy_from_slice(&self.records[i][..len]);
            n += len;
        }
        core::str::from_utf8(out.get(..n)?).ok()
    }
}

impl Default for Transcript {
    fn default() -> Transcript {
        Transcript::EMPTY
    }
}
