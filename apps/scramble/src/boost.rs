//! WP2 input boost renewal, same firmware checks as GBC v22 and DOOM.
use core::{arch::asm, ptr::read_volatile as read};

pub struct Boost {
    supported: bool,
    last: u32,
}

impl Boost {
    pub fn new(now: u32) -> Self {
        // SAFETY: fixed aligned read-only WP2 firmware signature locations.
        let supported = cfg!(feature="performance-boost") && unsafe {
            read(0x1014a978 as *const u32) == 0x38013078
                && read(0x1014a946 as *const u16) == 0x6828
                && read(0x1014a948 as *const u16) == 0x490c
                && read(0x1014a770 as *const u32) == 0xf04fb538
                && read(0x101be230 as *const u32) == 0xea21bf13
        };
        Self { supported, last: now }
    }

    pub fn tick(&mut self, now: u32, activity: u32) {
        // Leave three seconds of the configured ten-second timeout free.
        if !self.supported || now.wrapping_sub(activity) >= 7000
            || now.wrapping_sub(self.last) < 450 { return; }
        self.last = now;
        // SAFETY: match the stock work pointer, callback and pending state.
        // Only extend a live request. No app-owned callback survives exit.
        unsafe {
            let old: u32;
            asm!("mrs {}, BASEPRI", "msr BASEPRI_MAX, {}", "isb",
                 out(reg) old, in(reg) 0x20u32, options(nostack));
            if read(0x38037d74 as *const u32) == 0x38013078
                && read(0x380131e4 as *const u32) == 0x1014a771
                && read(0x380131da as *const u8) == 0
                && read(0x380131db as *const u8) == 1
                && read(0x380131ec as *const u32) & 8 != 0 {
                let renew: unsafe extern "C" fn(*mut u8,i32)->i32 =
                    core::mem::transmute(0x101be22fusize);
                renew(0x380131e0 as *mut u8, 2000);
            }
            asm!("msr BASEPRI, {}", "isb", in(reg) old, options(nostack));
        }
    }
}
