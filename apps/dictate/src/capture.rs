//! The watch microphone as 8 kHz IMA ADPCM blocks of the largest size `audio.chunk` takes.

use crate::model::{BLOCK_BYTES, BLOCK_SAMPLES, MAX_SAMPLES};
use cmf_wp2_app::Api;
use cmf_wp2_app::adpcm::{self, State};
use cmf_wp2_app::mic::Voice;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Svc {
    Run,
    /// The longest recording is complete; the caller flushes and closes.
    Full,
    MicFailed,
}

pub struct Mic {
    voice: Option<Voice>,
    fifo: [i16; BLOCK_SAMPLES],
    len: usize,
    state: State,
    total: u32,
}

impl Mic {
    pub const fn new() -> Mic {
        Mic {
            voice: None,
            fifo: [0; BLOCK_SAMPLES],
            len: 0,
            state: State {
                predictor: 0,
                index: 0,
            },
            total: 0,
        }
    }

    pub fn running(&self) -> bool {
        self.voice.is_some()
    }

    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn start(&mut self, api: &Api) -> bool {
        self.close(api);
        #[cfg_attr(wp2_sim, allow(unused_mut))]
        let (mut v, rc) = Voice::start(api);
        if rc < 0 {
            Voice::stop(api);
            return false;
        }
        // The real watch's mic always gives two channels (measured 2026-11-26); skipping the 400 ms measurement
        // keeps the first words. The simulator gives 16 kHz mono, so there the measurement is needed.
        #[cfg(not(wp2_sim))]
        {
            v.channels = 2;
        }
        self.voice = Some(v);
        self.len = 0;
        self.state = State {
            predictor: 0,
            index: 0,
        };
        self.total = 0;
        true
    }

    pub fn service(&mut self, api: &Api, mut out: impl FnMut(&[u8; BLOCK_BYTES])) -> Svc {
        let Self {
            voice,
            fifo,
            len,
            state,
            total,
        } = self;
        let Some(v) = voice else { return Svc::Run };
        let rc = v.pump(api, |s| {
            if *total >= MAX_SAMPLES {
                return;
            }
            fifo[*len] = s;
            *len += 1;
            *total += 1;
            if *len == BLOCK_SAMPLES {
                let mut block = [0u8; BLOCK_BYTES];
                let n = adpcm::encode_block(state, fifo, &mut block);
                debug_assert_eq!(n, BLOCK_BYTES);
                *len = 0;
                out(&block);
            }
        });
        if rc < 0 {
            Svc::MicFailed
        } else if *total >= MAX_SAMPLES {
            Svc::Full
        } else {
            Svc::Run
        }
    }

    /// Pads the last short block with silence and sends it.
    pub fn flush(&mut self, mut out: impl FnMut(&[u8; BLOCK_BYTES])) {
        if self.len == 0 {
            return;
        }
        self.fifo[self.len..].fill(0);
        self.len = 0;
        let mut block = [0u8; BLOCK_BYTES];
        let n = adpcm::encode_block(&mut self.state, &self.fifo, &mut block);
        debug_assert_eq!(n, BLOCK_BYTES);
        out(&block);
    }

    pub fn close(&mut self, api: &Api) {
        if self.voice.take().is_some() {
            Voice::stop(api);
        }
        self.len = 0;
        self.state = State {
            predictor: 0,
            index: 0,
        };
        self.total = 0;
    }
}
