//! HA Link: the devices of a Home Assistant home as tiles on the wrist. A tap switches one, a tap on a light, a fan,
//! a blind or a thermostat opens a dial the crown turns, and a tile shows the new state only once Home Assistant
//! says so. Favorites come first, and alone on the page next to the watch face.
//!
//! FMC Companion holds the address, the picks and, on the phone alone, the token; the user sets them on the phone
//! page. Every question to Home Assistant goes through the companion's HTTP call (`link.rs`), and what the wrist
//! shows is built from cmf-look's tiles and dial (`view.rs`).
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod home;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod link;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod state;

#[cfg(not(target_os = "none"))]
fn main() {}

// the empty state's plus and the dial's back pill
cmf_look::glyph_slots!(2);

#[cfg(target_os = "none")]
mod device {
    use crate::link::{Link, Out, BLOB};
    use crate::screen::{Screen, Sink};
    use cmf_look::{self as look, Batch, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::PAGE);

    /// How long the crown rests before a dial's value goes to Home Assistant.
    const REST_MS: u32 = 600;
    /// Wake at least this often while shown: changes that waited too long give up.
    const TICK_MS: u32 = 1_000;

    fn send(api: &Api, out: Out<'_>) {
        // -107 with no phone, -11 outbox full: the call's retry asks again
        match out {
            Out::One(m) => {
                api.send(&m);
            }
            Out::Parts(parts) => {
                for m in parts {
                    if api.send(&m) != 0 {
                        break;
                    }
                }
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(mut lv) = api.lv() else { return -95 };
        let Some(mut frame) = Batch::new() else { return -1 };
        if look::font(&mut frame).and_then(|_| frame.submit(&lv)).is_err() {
            return 1;
        }
        // the body of an answer and the setup: not on the 8 KiB stack
        static mut LINK: Link = Link::new();
        static mut SCREEN: Screen = Screen::new();
        static mut BLOB_BUF: [u8; BLOB] = [0; BLOB];
        // SAFETY: `main` runs once per load of the image, on one thread, and these are the only references.
        let (link, view, blob) = unsafe {
            (&mut *core::ptr::addr_of_mut!(LINK), &mut *core::ptr::addr_of_mut!(SCREEN), &mut *core::ptr::addr_of_mut!(BLOB_BUF))
        };
        let n = api.load(blob).clamp(0, BLOB as i32) as usize;
        link.load_blob(&blob[..n]);
        link.refresh(api.now());
        let on_page = api.on_page();
        let mut accent = look::accent(api);
        let mut taps = Taps::new();
        let mut paused = false;
        let mut shown_title = (link.trouble, link.silent());
        let mut msg = [0u8; MSG_MAX];
        loop {
            let now = api.now();
            if !paused {
                if let Some(out) = link.poll(now) {
                    send(api, out);
                }
                link.tick(now);
            }
            // a dial's value, once the crown rests
            if let Some(o) = view.dial.as_mut() {
                if o.turned.is_some_and(|t| now.wrapping_sub(t) >= REST_MS) {
                    o.turned = None;
                    let (i, want) = (o.device, o.value.want());
                    link.ask(i, want, now);
                }
            }
            let redraw = if link.rebuilt {
                link.rebuilt = false;
                link.dirty = 0;
                view.build(&mut frame, &mut lv as &mut dyn Sink, link, on_page, accent).is_err()
            } else if link.dirty != 0 || shown_title != (link.trouble, link.silent()) {
                let dirty = core::mem::take(&mut link.dirty);
                view.update(&mut frame, link, dirty).and_then(|_| frame.submit(&lv)).is_err()
            } else {
                false
            };
            if redraw {
                // a refused frame leaves the screen as it was; build it again next turn
                frame.clear();
                link.rebuilt = true;
            }
            shown_title = (link.trouble, link.silent());
            if link.save {
                link.save = false;
                let n = link.save_blob(blob);
                api.save(&blob[..n]); // NAND: only when the setup changed
            }
            let wait = if paused {
                u32::MAX
            } else {
                let rest = view.dial.as_ref().and_then(|o| o.turned).map_or(u32::MAX, |t| REST_MS.saturating_sub(now.wrapping_sub(t)));
                link.wait(now).min(rest).min(TICK_MS)
            };
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages
            while let Some(r) = api.recv(&mut msg) {
                link.reply(r, api.now());
            }
            let Some(e) = e else { continue };
            if matches!(e.kind, BUTTON | PAUSE) {
                taps.cancel();
            }
            match e.kind {
                BUTTON if view.dial.is_some() => {
                    if view.close(&mut frame).and_then(|_| frame.submit(&lv)).is_err() {
                        frame.clear();
                    }
                    taps.screen_changed(api.now());
                }
                BUTTON => return 0,
                PAUSE => paused = true,
                RESUME => {
                    paused = false;
                    let a = look::accent(api);
                    if a != accent {
                        accent = a;
                        link.rebuilt = true;
                    }
                    link.resume(api.now());
                }
                CROWN if view.dial.is_some() => {
                    if view.turn(&mut frame, e.delta, api.now()).and_then(|_| frame.submit(&lv)).is_err() {
                        frame.clear();
                    }
                }
                CROWN => {
                    // the loader took the crown as the app opened: give it back to the grid
                    if let Some(g) = view.grid() {
                        if frame.knob(g).and_then(|_| frame.submit(&lv)).is_err() {
                            frame.clear();
                        }
                    }
                }
                _ => {
                    let Some(o) = taps.event(&e, api.now()) else { continue };
                    let now = api.now();
                    if let Some(d) = view.dial.as_ref() {
                        if o == d.dial.back.obj {
                            if view.close(&mut frame).and_then(|_| frame.submit(&lv)).is_err() {
                                frame.clear();
                            }
                            taps.screen_changed(now);
                        }
                        continue;
                    }
                    let Some((chip, i)) = view.hit(o) else { continue };
                    if !chip && link.devices[i].pick.kind.has_dial() {
                        match view.open(&mut frame, link, i).and_then(|opened| frame.submit(&lv).map(|_| opened)) {
                            Ok(true) => taps.screen_changed(now),
                            Ok(false) => {} // not read yet: nothing to set
                            Err(_) => frame.clear(),
                        }
                    } else {
                        link.tap(i, now);
                    }
                }
            }
        }
    }
}
