//! Signal Pilot: the Signal notifications now on the phone, on the wrist. FMC Companion's `notifications` call
//! answers what hangs in the phone's notification shade while the app or its page is shown; the Signal ones are
//! listed: sender over message and age. A tap asks the phone again. The widget card keeps only the count.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::model::{self, Feed, Screen};
    use crate::view::View;
    use cmf_look::{self as look, Batch, Lv, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, LV, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// Takes the old list away and builds the new one; false when a batch was refused (the next change draws it
    /// again).
    fn build(b: &mut Batch, lv: &Lv, view: &mut Option<View>, s: &Screen, accent: i32) -> bool {
        if let Some(old) = view.take() {
            if old.close(b).is_err() {
                b.clear();
                return false;
            }
        }
        let mut submit = |b: &mut Batch| b.submit(lv);
        match View::new(b, s, accent, &mut submit) {
            Ok(v) => match b.submit(lv) {
                Ok(()) => {
                    *view = Some(v);
                    true
                }
                Err(_) => {
                    b.clear();
                    false
                }
            },
            Err(_) => {
                b.clear();
                false
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than 1.2
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let accent = look::accent(api);
        static mut FEED: Feed = Feed::new();
        // SAFETY: `main` runs once per load of the image, on one thread, and this is the only reference.
        let feed = unsafe { &mut *core::ptr::addr_of_mut!(FEED) };
        feed.refresh(api.now());
        let mut view: Option<View> = None;
        let mut shown: Option<Screen> = None;
        let mut taps = Taps::new();
        let mut paused = false;
        // the 64-byte widget record last sent (title[24] ‖ value[40]); written only when the text changes
        let mut wlast = [0u8; 64];
        let mut wbuf = [0u8; 64];
        let mut msg = [0u8; MSG_MAX];
        loop {
            if !paused {
                if let Some(req) = feed.poll(api.now()) {
                    api.send(&req); // -107 without the phone, -11 outbox full: the retry timer asks again
                }
            }
            // every turn: the inbox holds 4 messages
            while let Some(r) = api.recv(&mut msg) {
                if !paused {
                    feed.reply(r, api.now());
                }
            }
            if !paused {
                let s = feed.screen();
                if shown != Some(s) && build(&mut b, &lv, &mut view, &s, accent) {
                    shown = Some(s);
                }
                let (tl, vl) = model::widget(&mut wbuf, feed);
                if wbuf != wlast {
                    let title = core::str::from_utf8(&wbuf[..tl]).unwrap_or("");
                    let value = core::str::from_utf8(&wbuf[24..24 + vl]).unwrap_or("");
                    api.widget(title, value);
                    wlast = wbuf;
                }
            }
            let wait = if paused { u32::MAX } else { feed.wait(api.now()).max(1) };
            let Some(e) = api.event(wait) else { continue };
            if matches!(e.kind, BUTTON | PAUSE) {
                taps.cancel();
            }
            match e.kind {
                BUTTON => return 0,
                PAUSE => paused = true,
                RESUME => {
                    paused = false;
                    taps.cancel();
                    feed.refresh(api.now());
                }
                CROWN => {
                    // a list scrolls by itself and sends none: the loader took the crown as the app opened, give it back
                    if let Some(v) = &view {
                        if b.knob(v.list).and_then(|_| b.submit(&lv)).is_err() {
                            b.clear();
                        }
                    }
                }
                LV if !paused => {
                    let Some(o) = taps.event(&e, api.now()) else { continue };
                    if view.as_ref().is_some_and(|v| v.has_card(o)) {
                        feed.refresh(api.now());
                    }
                }
                _ => {}
            }
        }
    }
}
