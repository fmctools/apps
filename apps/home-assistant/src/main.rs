//! home-assistant: Home Assistant devices the user picked on the phone. A tap turns one on or off or runs it, a long
//! press on a light opens its brightness, on an air conditioner its temperature.
//!
//! `settings.html` signs in at Home Assistant and stores the address and the devices on the phone. The watch reads them
//! and calls Home Assistant through FMC Companion (`link.rs`); the sign-in never comes here.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod home;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod link;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// the check of the dial and the exclamation mark
cmf_look::glyph_slots!(2);

#[cfg(target_os = "none")]
mod device {
    use crate::home::BLOB;
    use crate::link::{Did, Link, Status};
    use crate::view::{Dial, Digits, View, message};
    use cmf_look::{self as look, Batch, LvError, Obj, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, LV, MSG_MAX, PAUSE, RESUME};
    use cmf_wp2_ui::haptic::{DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::PAGE);

    /// `Event.y` of LVGL's `LONG_PRESSED`.
    const LONG_PRESSED: i16 = 5;
    /// `api.send` with no room in the outbox.
    const FULL: i32 = -11;

    static mut LINK: Link = Link::new();
    static mut DIGITS: Digits = Digits::new();

    /// The error text over the list, and what it says.
    type Cover = Option<(Obj, Status)>;

    /// Puts the right cover over the list, or none.
    fn cover(b: &mut Batch, on: &mut Cover, link: &Link, view: &View) -> Result<(), LvError> {
        // the saved list can show while the first states come
        let hide = link.status == Status::Ready || link.status == Status::Connecting && link.count > 0;
        let want = (!hide).then_some(link.status);
        if on.map(|(_, s)| s) == want {
            return Ok(());
        }
        if let Some((o, _)) = on.take() {
            b.del(o)?;
            view.front(b)?;
        }
        if let Some(s) = want {
            *on = Some((message(b, s)?, s));
        }
        Ok(())
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        // SAFETY: `main` runs once per load of the image, on one thread; this is the only reference
        let link = unsafe { &mut *core::ptr::addr_of_mut!(LINK) };
        // a link has room for the saved settings; they don't fit on the 8 KiB stack with everything else
        let blob = unsafe {
            static mut SAVED: [u8; BLOB] = [0; BLOB];
            &mut *core::ptr::addr_of_mut!(SAVED)
        };
        let n = api.load(blob).clamp(0, BLOB as i32) as usize;
        link.load(&blob[..n]);
        link.start(api.now());

        let mut submit = |b: &mut Batch| b.submit(&lv);
        let accent = look::accent(api);
        let page = api.on_page();
        if look::theme(&mut b).is_err() {
            return 2;
        }
        let Ok(mut view) = View::new(&mut b, link.list(), accent, &mut submit) else { return 2 };
        let mut on: Cover = None;
        let mut dim: Option<Dial> = None;
        // when to send the value the crown is at
        let mut rest: Option<u32> = None;
        let mut taps = Taps::new();
        let mut motor = Motor::new(api);
        let mut paused = false;
        let mut msg = [0u8; MSG_MAX];
        loop {
            motor.update();
            let now = api.now();
            if let (Some(at), Some(d)) = (rest, &dim) {
                if (now.wrapping_sub(at) as i32) >= 0 {
                    link.command(d.device, d.want(), now);
                    rest = None;
                }
            }
            if !paused {
                while let Some(m) = link.poll(api.now()) {
                    // -107, no phone: the retry timer asks again
                    if api.send(&m) == FULL {
                        link.unsend();
                        break;
                    }
                }
                // an error, or other devices: the dial has nothing to set any more
                if link.status != Status::Ready {
                    if let Some(d) = dim.take() {
                        rest = None;
                        if d.close(&mut b).and_then(|_| view.front(&mut b)).is_err() {
                            return 3;
                        }
                    }
                }
                let drawn = view
                    .update(&mut b, link.list(), link.status == Status::Ready)
                    .and_then(|_| cover(&mut b, &mut on, link, &view))
                    .and_then(|_| submit(&mut b));
                if drawn.is_err() {
                    return 3; // the SDK's handles no longer match the loader's
                }
            }

            let now = api.now();
            let mut wait = if paused { u32::MAX } else { link.wait(now) };
            if let Some(at) = rest {
                wait = wait.min((at.wrapping_sub(now) as i32).max(0) as u32);
            }
            let e = api.event(wait.min(motor.wait().unwrap_or(u32::MAX)));
            // every turn: the inbox holds 4 messages
            while let Some(m) = api.recv(&mut msg) {
                match link.reply(m, api.now()) {
                    Did::Nothing | Did::Command(true) => {}
                    Did::Command(false) => motor.play(DOUBLE),
                    Did::Settings => {
                        api.save(&link.config.blob);
                        // the covers are on top of the old list: they go with it
                        let gone = on.take().map_or(Ok(()), |(o, _)| b.del(o));
                        let gone = gone.and_then(|_| dim.take().map_or(Ok(()), |d| d.close(&mut b)));
                        rest = None;
                        taps.cancel();
                        let new = gone.and_then(|_| view.close(&mut b)).and_then(|_| View::new(&mut b, link.list(), accent, &mut submit));
                        match new {
                            Ok(v) => view = v,
                            Err(_) => return 3,
                        }
                    }
                }
            }
            let Some(e) = e else { continue };
            let now = api.now();
            let mut leave = false;
            match e.kind {
                BUTTON => {
                    taps.cancel();
                    if dim.is_none() {
                        motor.off();
                        return 0;
                    }
                    leave = true;
                }
                PAUSE => {
                    taps.cancel();
                    motor.off();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    link.start(now);
                }
                CROWN => match &mut dim {
                    Some(d) => {
                        if d.turn(&mut b, e.delta).is_err() {
                            return 3;
                        }
                        rest = Some(now.wrapping_add(d.rest_ms()));
                    }
                    // the loader had the crown as the app opened
                    None if on.is_none() => {
                        let _ = view.front(&mut b);
                    }
                    None => {}
                },
                LV if e.y == LONG_PRESSED && dim.is_none() => {
                    taps.cancel(); // the lift is no tap: a hold that opens nothing doesn't turn anything on
                    let Some(i) = view.device(Obj(e.x as u16)) else { continue };
                    let d = &link.devices[i];
                    // on the page the crown is the watch's, so there would be nothing to turn
                    if link.status == Status::Ready && !page && Dial::has(d) {
                        // SAFETY: one dial at a time, and the last one's image is deleted
                        let px = unsafe { &mut *core::ptr::addr_of_mut!(DIGITS) };
                        let Ok(s) = Dial::new(&mut b, i, d, accent, px) else { return 3 };
                        dim = Some(s);
                        // and never off again: the loader would stop the app 1 s after the BUTTON that closes this
                        api.own_back(true);
                        taps.screen_changed(now);
                        motor.play(TICK);
                    }
                }
                LV => {
                    let Some(o) = taps.event(&e, now) else { continue };
                    match &dim {
                        Some(d) => leave = o == d.done.obj,
                        None => {
                            if view.device(o).is_some_and(|i| link.tap(i, now)) {
                                motor.play(TICK);
                            }
                        }
                    }
                }
                _ => {}
            }
            if leave {
                if let Some(d) = dim.take() {
                    if rest.take().is_some() {
                        link.command(d.device, d.want(), now);
                    }
                    taps.screen_changed(now);
                    if d.close(&mut b).and_then(|_| view.front(&mut b)).is_err() {
                        return 3;
                    }
                }
            }
        }
    }
}
