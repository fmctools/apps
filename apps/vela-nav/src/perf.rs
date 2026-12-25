//! The `perf` build: `VELA_PERF=1 make build APP=vela-nav` shows frames per second and what a frame takes to draw.
//! Every other build compiles it out.

use crate::view::Buf;
use core::fmt::Write;

pub const ON: bool = option_env!("VELA_PERF").is_some();

/// Averages over a window of two seconds.
pub struct Perf {
    since: u32,
    frames: u32,
    busy: u32,
    worst: u32,
    text: Buf,
}

impl Perf {
    pub fn new() -> Perf {
        Perf { since: 0, frames: 0, busy: 0, worst: 0, text: Buf::new() }
    }

    /// A frame that took `ms` to draw ended at `now`.
    pub fn frame(&mut self, now: u32, ms: u32) {
        (self.frames, self.busy, self.worst) = (self.frames + 1, self.busy + ms, self.worst.max(ms));
        let span = now.wrapping_sub(self.since);
        if span >= 2000 {
            let (f, b) = (self.frames * 10_000 / span, self.busy * 10 / self.frames);
            let mut t = Buf::new();
            let _ = write!(t, "{}.{}fps {}.{}ms <{}", f / 10, f % 10, b / 10, b % 10, self.worst);
            *self = Perf { since: now, text: t, ..Perf::new() };
        }
    }

    pub fn text(&self) -> &str {
        self.text.as_str()
    }
}
