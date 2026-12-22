//! `audio.transcribe` (0x42): IMA ADPCM blocks streamed from the watch, and the transcript answer.
//!
//! A stream is `start`, chunks, then `finish` or `cancel`, all with the same request id. The phone answers
//! `finish` with up to 24 records of at most 121 bytes each; [`Transcript`] collects them in order and joins
//! them only when every one has arrived.

use crate::{ARGS_MAX, Msg, RECORD_MAX, method, request};

/// Smallest and largest ADPCM block a chunk carries: header 3 bytes plus at least one code byte, at most 120.
pub const AUDIO_BLOCK_MIN: usize = 4;
pub const AUDIO_BLOCK_MAX: usize = 120;
/// Shortest and longest stream `finish` takes, at 8 kHz.
pub const AUDIO_SAMPLES_MIN: u32 = 8_000;
pub const AUDIO_SAMPLES_MAX: u32 = 480_000;
/// Transcript records per answer: 24 × 121 bytes = 2904 bytes of UTF-8.
pub const TRANSCRIPT_RECORDS: usize = 24;
pub const TRANSCRIPT_MAX: usize = TRANSCRIPT_RECORDS * RECORD_MAX;

/// `start`: opens a stream; a new start drops the previous open stream and the phone's cached transcript.
pub fn audio_start(id: u8) -> Msg {
    request(id, method::AUDIO_TRANSCRIBE, &[0, 1]).unwrap()
}

pub type NoteId = [u8; 16];

/// Note mode v1 uses the same ADPCM chunks as the legacy stream.
pub fn audio_note_start(id: u8, note: Option<NoteId>) -> Msg {
    let mut args = [4; 18];
    args[1] = 1;
    let len = if let Some(note) = note {
        args[2..].copy_from_slice(&note);
        18
    } else {
        2
    };
    request(id, method::AUDIO_TRANSCRIBE, &args[..len]).unwrap()
}

/// The operation returned at start identifies a finish independently of the request id.
pub fn audio_note_finish(id: u8, operation: NoteId) -> Msg {
    let mut args = [5; 17];
    args[1..].copy_from_slice(&operation);
    request(id, method::AUDIO_TRANSCRIBE, &args).unwrap()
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

/// `finish`: transcribes the stream; retrying it with the same id returns the cached transcript after success.
pub fn audio_finish(id: u8) -> Msg {
    request(id, method::AUDIO_TRANSCRIBE, &[2]).unwrap()
}

/// `cancel`: drops the open stream and the cached transcript.
pub fn audio_cancel(id: u8) -> Msg {
    request(id, method::AUDIO_TRANSCRIBE, &[3]).unwrap()
}

/// A `finish` answer's records (at most 24, each at most 121 bytes), kept in index order.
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
