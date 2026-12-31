//! The watch mic as 8 kHz IMA ADPCM blocks of the largest size `audio.transcribe` takes. Whether the loader gives
//! one or two channels is told from the byte rate of the first [`MEASURE_MS`]: the Watch 3 Pro's has not been
//! measured on a real watch yet, so nothing is assumed. `mic::Voice` measures it too, but only finishes after a read
//! that is short and not empty; a loader that hands PCM over in steps of 512 bytes (the emulator's) never gives one,
//! so the rate is read here and set on it.

use crate::session::{BLOCK_BYTES, BLOCK_SAMPLES};
use cmf_wp2_app::Api;
use cmf_wp2_app::adpcm::{self, State};
use cmf_wp2_app::mic::Voice;

/// 16-bit 16 kHz: 32000 B/s for one channel, 64000 for two.
const STEREO_RATE: u32 = 48_000;
const MEASURE_MS: u32 = 450;

pub struct Mic {
    voice: Option<Voice>,
    fifo: [i16; BLOCK_SAMPLES],
    len: usize,
    state: State,
    level: i32,
    started: u32,
}

impl Mic {
    pub const fn new() -> Mic {
        Mic { voice: None, fifo: [0; BLOCK_SAMPLES], len: 0, state: State { predictor: 0, index: 0 }, level: 0, started: 0 }
    }

    pub fn running(&self) -> bool {
        self.voice.is_some()
    }

    /// Opens the mic: `0`, or the loader's error (`-95` on a Watch 3 Pro loader without the mic, `-22` on a loader
    /// older than 6).
    pub fn start(&mut self, api: &Api) -> i32 {
        self.close(api);
        let (v, rc) = Voice::start(api);
        if rc < 0 {
            Voice::stop(api);
            return rc;
        }
        self.voice = Some(v);
        self.started = api.now();
        0
    }

    /// Whether samples are coming yet (the channel count is measured).
    pub fn live(&self) -> bool {
        self.voice.as_ref().is_some_and(|v| v.channels != 0)
    }

    /// The loudest since the last call, 0-100.
    pub fn take_level(&mut self) -> i32 {
        let l = self.voice.as_mut().map_or(0, |v| v.take_level());
        self.level = (l * 100 / 22_000).clamp(0, 100);
        self.level
    }

    /// Takes what the mic has, each whole block to `out`; `false` when the mic failed.
    pub fn service(&mut self, api: &Api, mut out: impl FnMut(&[u8; BLOCK_BYTES])) -> bool {
        let Self { voice, fifo, len, state, started, .. } = self;
        let Some(v) = voice else { return true };
        if v.channels == 0 && api.now().wrapping_sub(*started) >= MEASURE_MS {
            v.channels = if v.rate(api) > STEREO_RATE { 2 } else { 1 };
        }
        let rc = v.pump(api, |s| {
            fifo[*len] = s;
            *len += 1;
            if *len == BLOCK_SAMPLES {
                let mut block = [0u8; BLOCK_BYTES];
                adpcm::encode_block(state, fifo, &mut block);
                *len = 0;
                out(&block);
            }
        });
        rc >= 0
    }

    /// The last short block, padded with silence.
    pub fn flush(&mut self, mut out: impl FnMut(&[u8; BLOCK_BYTES])) {
        if self.len == 0 {
            return;
        }
        self.fifo[self.len..].fill(0);
        self.len = 0;
        let mut block = [0u8; BLOCK_BYTES];
        adpcm::encode_block(&mut self.state, &self.fifo, &mut block);
        out(&block);
    }

    pub fn close(&mut self, api: &Api) {
        if self.voice.take().is_some() {
            Voice::stop(api);
        }
        self.len = 0;
        self.state = State { predictor: 0, index: 0 };
    }
}
