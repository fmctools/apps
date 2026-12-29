//! Media Pilot: controls the phone's media (Spotify, YouTube, any player with an Android media session) through FMC
//! Companion: previous, play/pause and next, with the track, the artist and the progress while the app or its page is
//! shown. A widget card left of the watch face keeps the last track.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// the previous and next buttons' glyphs
cmf_look::glyph_slots!(2);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{self, Remote};
    use crate::view::View;
    use cmf_look::{self as look, Batch, Taps};
    use cmf_wp2_app::{Api, BUTTON, LV, MSG_MAX, PAUSE, RESUME};
    use cmf_wp2_ui::haptic::{Motor, TICK};
    use companion_rpc as rpc;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than 1.2
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let accent = look::accent(api);
        static mut REMOTE: Remote = Remote::new();
        // SAFETY: `main` runs once per load of the image, on one thread, and this is the only reference.
        let remote = unsafe { &mut *core::ptr::addr_of_mut!(REMOTE) };
        remote.refresh(api.now());
        let Ok(v) = View::new(&mut b, accent) else { return 2 };
        if v.show(&mut b, remote).is_err() || b.submit(&lv).is_err() {
            return 3;
        }
        let mut taps = Taps::new();
        let mut motor = Motor::new(api);
        // what the screen was last drawn for: the silent flag too, the words change with it
        let mut shown = Some((remote.state, remote.now, remote.silent()));
        let mut paused = false;
        // the 64-byte widget record last sent (title[24] ‖ value[40]); written only when the text changes
        let mut wlast = [0u8; 64];
        let mut wbuf = [0u8; 64];
        let mut msg = [0u8; MSG_MAX];
        loop {
            if !paused {
                motor.update();
                if let Some(req) = remote.poll(api.now()) {
                    api.send(&req); // -107 without the phone, -11 outbox full: the retry timer asks again
                }
            }
            // every turn: the inbox holds 4 messages
            while let Some(r) = api.recv(&mut msg) {
                if !paused {
                    remote.reply(r, api.now());
                }
            }
            if !paused {
                let key = (remote.state, remote.now, remote.silent());
                if shown != Some(key) {
                    // a refused batch leaves the screen as it was; the next change draws it again
                    if v.show(&mut b, remote).is_err() || b.submit(&lv).is_err() {
                        b.clear();
                    }
                    shown = Some(key);
                }
                let (tl, vl) = model::widget(&mut wbuf, remote);
                if wbuf != wlast {
                    let title = core::str::from_utf8(&wbuf[..tl]).unwrap_or("");
                    let value = core::str::from_utf8(&wbuf[24..24 + vl]).unwrap_or("");
                    api.widget(title, value);
                    wlast = wbuf;
                }
            }
            let wait = if paused {
                u32::MAX
            } else {
                remote.wait(api.now()).min(motor.wait().unwrap_or(u32::MAX)).max(1)
            };
            let Some(e) = api.event(wait) else { continue };
            if matches!(e.kind, BUTTON | PAUSE) {
                taps.cancel();
            }
            match e.kind {
                BUTTON => {
                    motor.off();
                    return 0;
                }
                PAUSE => {
                    paused = true;
                    motor.off();
                }
                RESUME => {
                    paused = false;
                    taps.cancel();
                    remote.refresh(api.now());
                }
                LV if !paused => {
                    let Some(o) = taps.event(&e, api.now()) else { continue };
                    let action = if o == v.play {
                        rpc::media::PLAY_PAUSE
                    } else if o == v.prev {
                        rpc::media::PREVIOUS
                    } else if o == v.next {
                        rpc::media::NEXT
                    } else {
                        continue;
                    };
                    motor.play(TICK);
                    remote.control(action, api.now());
                }
                _ => {}
            }
        }
    }
}
