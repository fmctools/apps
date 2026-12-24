//! claude-usage: how much of the Claude plan's limits is used, on the wrist and on the page next to the watch face.
//!
//! The phone asks Anthropic with the user's sign-in, which stays there (`settings.html`), through FMC Companion's
//! `http.get` (`link.rs`): at start and every 5 minutes while it's shown. Or it reads a gist `claude-usage.sh` fills. The
//! last numbers are kept in storage. A tap on a limit asks again, BUTTON exits.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod link;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod usage;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::link::Link;
    use crate::usage::{self, BLOB, Clock};
    use crate::screen;
    use cmf_wp2_app::lv::{Batch, ROOT};
    use cmf_wp2_app::{Api, BUTTON, LV, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::PAGE);

    /// How often to look at the clock: the time left goes down.
    const TICK_MS: u32 = 30_000;
    /// LVGL's `LV_EVENT_CLICKED`, in an `LV` event's `y`. Only the two rows send it.
    const CLICKED: i16 = 7;

    fn clock(api: &Api) -> Option<Clock> {
        let t = api.time()?;
        Clock::new(t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32, t.utc_offset_min as i32)
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than ABI 1.2
        let Some(mut b) = Batch::new() else { return -1 };
        if screen::fonts(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let mut blob = [0u8; BLOB];
        let n = api.load(&mut blob);
        // 2 KiB of body: not on the 8 KiB stack
        static mut LINK: Link = Link::new(None);
        // SAFETY: `main` runs once per load of the image, on one thread, and this is the only reference.
        let link = unsafe { &mut *core::ptr::addr_of_mut!(LINK) };
        link.usage = usage::load(&blob[..n.clamp(0, BLOB as i32) as usize]);
        link.refresh(api.now());
        let mut shown = None;
        let mut root = ROOT;
        let mut paused = false;
        let mut msg = [0u8; MSG_MAX];
        loop {
            if !paused {
                if let Some(req) = link.poll(api.now()) {
                    api.send(&req); // -107 with no phone, -11 outbox full: the retry timer asks again
                }
                let v = screen::view(link, clock(api));
                if shown != Some(v) {
                    match screen::frame(&mut b, root, &v).and_then(|r| b.submit(&lv).map(|_| r)) {
                        Ok(r) => root = r,
                        Err(_) => return 2, // the SDK's handles no longer match the loader's
                    }
                    shown = Some(v);
                }
            }
            let e = api.event(if paused { u32::MAX } else { link.wait(api.now()).min(TICK_MS) });
            // every turn: the inbox holds 4 messages
            while let Some(r) = api.recv(&mut msg) {
                if link.reply(r, api.now(), clock(api)) {
                    // NAND: only for numbers that differ
                    let new = link.usage.map(|u| usage::save(&u));
                    // but for `at`: it's new every time
                    if let Some(b) = new.filter(|b| b[7..] != blob[7..]) {
                        blob = b;
                        api.save(&blob); // on change: the app can end without notice
                    }
                }
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON => return 0,
                PAUSE => paused = true,
                RESUME => {
                    paused = false;
                    link.resume(api.now());
                }
                LV if !paused && e.y == CLICKED => link.refresh(api.now()),
                _ => {}
            }
        }
    }
}
