//! The watch's own microphone, streamed to the phone: 8 kHz speech as IMA ADPCM blocks, one block to a message.
//! The phone decodes them and feeds its speech recognizer; the text comes back as `r1T`, as before.
//!
//! Wire (watch -> phone): `r1a` seq block; the block is `adpcm::encode_block` of `BLOCK_SAMPLES` samples
//! (3 header bytes + 120 code bytes), so a message is 127 bytes. 33 messages a second, about 4.2 KB/s.

use cmf_wp2_app::adpcm::{self, State, BLOCK_HEADER};
use cmf_wp2_app::mic::Voice;
use cmf_wp2_app::{Api, MSG_MAX};

/// Samples (8 kHz) in one message.
pub const BLOCK_SAMPLES: usize = 240;
const BLOCK_BYTES: usize = BLOCK_HEADER + BLOCK_SAMPLES / 2;
const _: () = assert!(4 + BLOCK_BYTES <= MSG_MAX);
/// One block plus one read of slack; while the outbox is full, newer samples are dropped (the RAM of the app is tight).
const CAP: usize = BLOCK_SAMPLES + 64;
/// The real watch's mic always gives two channels (measured 2026-11-26), so skip the 400 ms of measuring that
/// `Voice` does, which would swallow the first words. Set to false to measure (the emulator gives one channel).
const ASSUME_STEREO: bool = true;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Svc {
    /// Streaming (or nothing to do).
    Run,
    /// Stop was asked and every sample is sent: send the stop message to the phone, then call `close`.
    Drained,
    /// The mic could not be read.
    MicFailed,
}

pub struct Stream {
    voice: Option<Voice>,
    samples: [i16; CAP],
    len: usize,
    state: State,
    seq: u8,
    /// `r1a` seq block, built once and kept until the outbox takes it.
    msg: [u8; MSG_MAX],
    pending: usize,
    stopping: bool,
    /// The language byte the phone was asked to listen in (for the stop message).
    pub lang: u8,
}

impl Stream {
    pub const fn new() -> Stream {
        Stream {
            voice: None,
            samples: [0; CAP],
            len: 0,
            state: State { predictor: 0, index: 0 },
            seq: 0,
            msg: [0; MSG_MAX],
            pending: 0,
            stopping: false,
            lang: 0,
        }
    }

    pub fn running(&self) -> bool {
        self.voice.is_some()
    }

    /// Opens the mic. False if it would not open.
    pub fn start(&mut self, api: &Api, lang: u8) -> bool {
        self.close(api);
        let (mut v, rc) = Voice::start(api);
        if rc < 0 {
            Voice::stop(api);
            return false;
        }
        if ASSUME_STEREO {
            v.channels = 2;
        }
        self.voice = Some(v);
        self.len = 0;
        self.pending = 0;
        self.seq = 0;
        self.state = State { predictor: 0, index: 0 };
        self.stopping = false;
        self.lang = lang;
        self.msg[..3].copy_from_slice(b"r1a");
        true
    }

    /// The person is done talking: what is already recorded still goes out, then `service` says `Drained`.
    pub fn request_stop(&mut self) {
        self.stopping = true;
    }

    /// Closes the mic and drops what has not been sent.
    pub fn close(&mut self, api: &Api) {
        if self.voice.take().is_some() {
            Voice::stop(api);
        }
        self.len = 0;
        self.pending = 0;
        self.stopping = false;
    }

    /// Call often (every 25 ms or less while `running`): takes what the mic has and sends what the outbox allows.
    pub fn service(&mut self, api: &Api) -> Svc {
        let Self { voice, samples, len, .. } = self;
        let Some(v) = voice else { return Svc::Run };
        let rc = v.pump(api, |s| {
            if *len < CAP {
                samples[*len] = s;
                *len += 1;
            }
        });
        if rc < 0 {
            return Svc::MicFailed;
        }
        self.flush(api);
        if self.stopping && self.pending == 0 {
            if self.len > 0 {
                // the last, short block: padded with silence
                self.samples[self.len..BLOCK_SAMPLES].fill(0);
                self.len = BLOCK_SAMPLES;
                self.flush(api);
            }
            if self.pending == 0 && self.len == 0 {
                return Svc::Drained;
            }
        }
        Svc::Run
    }

    fn flush(&mut self, api: &Api) {
        loop {
            if self.pending == 0 {
                if self.len < BLOCK_SAMPLES {
                    return;
                }
                self.msg[3] = self.seq;
                let n = adpcm::encode_block(&mut self.state, &self.samples[..BLOCK_SAMPLES], &mut self.msg[4..]);
                debug_assert_eq!(n, BLOCK_BYTES);
                self.samples.copy_within(BLOCK_SAMPLES..self.len, 0);
                self.len -= BLOCK_SAMPLES;
                self.pending = 4 + n;
            }
            if api.send(&self.msg[..self.pending]) < 0 {
                return; // outbox full (-11): the same message goes out next time
            }
            self.pending = 0;
            self.seq = self.seq.wrapping_add(1);
        }
    }
}
