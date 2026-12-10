//! What the CMFX watch apps (apps/cmfx-*) use from a newer cmf-watch-sdk (InukaAsith/cmf-watch-sdk, wp2-apps) than
//! the one this repository pins, carried here until the pin moves: the rotary dial keyboard, voice typing, key
//! repeat, palette RLE pictures, and the newer loader's switches. Each switch answers -22 on a loader that hasn't
//! got it, and the apps then do without (no drag scrolling, no status bar …), so they run on the store's loader too.
#![no_std]

#[cfg(test)]
extern crate std;

pub mod dial;
pub mod dictate;
pub mod repeat;
pub mod rle;

use core::sync::atomic::{AtomicBool, Ordering};

use cmf_wp2_app::{Api, Event, BUTTON};

/// A finger moving on the screen, between `TOUCH_DOWN` and `TOUCH_UP` (`touch_moves(true)` first).
pub const TOUCH_MOVE: u8 = 12;
/// `BUTTON`'s `x` when it is the loader's swipe from the left edge rather than the button.
pub const FROM_SWIPE: i16 = 1;

static SWIPE_BACK: AtomicBool = AtomicBool::new(true);

static STATUS_ON: &[u8] = &[0x1C, 1, 0, 0, 1];
static STATUS_OFF: &[u8] = &[0x1C, 1, 0, 0, 0];
static MOVES_ON: &[u8] = &[0x1D, 1, 0, 0, 1];
static MOVES_OFF: &[u8] = &[0x1D, 1, 0, 0, 0];
static FRAMES_ON: &[u8] = &[0x1E, 1, 0, 0, 1];
static FRAMES_OFF: &[u8] = &[0x1E, 1, 0, 0, 0];

/// The newer loader's calls, on the pinned SDK's `Api`.
pub trait ApiExt {
    /// The next event; the loader's edge swipe dropped while [`ApiExt::swipe_back`] is off.
    fn event_ext(&self, timeout_ms: u32) -> Option<Event>;
    /// The edge swipe as BUTTON (on, the default) or ignored (off: the app uses horizontal swipes itself).
    fn swipe_back(&self, on: bool);
    /// TOUCH_MOVE events while a finger moves. -22 on an older loader.
    fn touch_moves(&self, on: bool) -> i32;
    /// Every frame written whole (no partial updates). -22 on an older loader.
    fn whole_frames(&self, on: bool) -> i32;
    /// The loader's status bar over the app. -22 on an older loader.
    fn status_bar(&self, on: bool) -> i32;
    /// A block of the loader's spare memory, kept until the app exits. None on an older loader.
    fn memory(&self, size: usize) -> Option<&'static mut [u8]>;
}

impl ApiExt for Api {
    fn event_ext(&self, timeout_ms: u32) -> Option<Event> {
        loop {
            let got = self.event(timeout_ms)?;
            if got.kind != BUTTON || got.x != FROM_SWIPE || SWIPE_BACK.load(Ordering::Relaxed) {
                return Some(got);
            }
        }
    }

    fn swipe_back(&self, on: bool) {
        SWIPE_BACK.store(on, Ordering::Relaxed);
    }

    fn touch_moves(&self, on: bool) -> i32 {
        self.switch(if on { MOVES_ON } else { MOVES_OFF })
    }

    fn whole_frames(&self, on: bool) -> i32 {
        self.switch(if on { FRAMES_ON } else { FRAMES_OFF })
    }

    fn status_bar(&self, on: bool) -> i32 {
        self.switch(if on { STATUS_ON } else { STATUS_OFF })
    }

    fn memory(&self, size: usize) -> Option<&'static mut [u8]> {
        if self.abi_minor < 2 || size > 1024 * 1024 {
            return None;
        }
        #[cfg(not(wp2_sim))]
        {
            static mut REC: [u8; 8] = [0x1F, 4, 0, 0, 0, 0, 0, 0];
            let rec = unsafe { &mut *core::ptr::addr_of_mut!(REC) };
            rec[4..].copy_from_slice(&(size as u32).to_le_bytes());
            let at = (self.lv_submit)(rec.as_ptr(), rec.len());
            if at <= 0 || size == 0 {
                return None;
            }
            Some(unsafe { core::slice::from_raw_parts_mut(at as usize as *mut u8, size) })
        }
        #[cfg(wp2_sim)]
        {
            static mut SIM_MEM: [u8; 1024 * 1024] = [0; 1024 * 1024];
            (size > 0).then(|| unsafe { &mut (&mut *core::ptr::addr_of_mut!(SIM_MEM))[..size] })
        }
    }
}

trait Switch {
    fn switch(&self, rec: &[u8]) -> i32;
}

impl Switch for Api {
    fn switch(&self, rec: &[u8]) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        (self.lv_submit)(rec.as_ptr(), rec.len())
    }
}

/// The lines `font::wrap` makes, all of them, one at a time (no array to size): for a text that scrolls.
pub fn lines(text: &str, px: i32) -> impl Iterator<Item = &str> {
    let mut rest = text.trim_start_matches(' ');
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (line, next) = split(rest, px);
        rest = next.trim_start_matches(' ');
        Some(line.trim_end_matches(' '))
    })
}

/// `font::wrap`'s line break (private in the pinned SDK).
fn split(s: &str, px: i32) -> (&str, &str) {
    let (mut space, mut w) = (None, 0);
    for (i, ch) in s.char_indices() {
        if ch == '\n' {
            return (&s[..i], &s[i + 1..]);
        }
        w += cmf_wp2_ui::font::advance(ch);
        if w > px {
            if ch == ' ' {
                return (&s[..i], &s[i..]);
            }
            return match space {
                Some(j) if j > 0 => (&s[..j], &s[j..]),
                _ => {
                    let k = if i == 0 { ch.len_utf8() } else { i };
                    (&s[..k], &s[k..])
                }
            };
        }
        if ch == ' ' {
            space = Some(i);
        }
    }
    (s, "")
}
