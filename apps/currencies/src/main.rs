//! currencies: an amount in up to eight currencies at once. They're picked on the phone (`settings.html`); the rates
//! come from frankfurter.dev through FMC Companion (`link.rs`). A tap on the first card changes the amount, a tap on
//! another one makes it the one the amount is in. The last rates are kept, so it works without the phone too.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod link;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// the picker's check
cmf_look::glyph_slots!(1);

#[cfg(target_os = "none")]
mod device {
    use crate::link::{Did, Link};
    use crate::model::{BLOB_MAX, Line, Model};
    use crate::view::{Picker, Pixels, View, widget};
    use cmf_look::{self as look, Batch, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET);

    // off the 8 KiB stack
    static mut MODEL: Model = Model::EMPTY;
    static mut LINK: Link = Link::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut PIXELS: Pixels = Pixels::new();

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        // SAFETY: `main` runs once per load of the image, on one thread; these are the only references
        let (m, link, blob) = unsafe {
            (&mut *core::ptr::addr_of_mut!(MODEL), &mut *core::ptr::addr_of_mut!(LINK), &mut *core::ptr::addr_of_mut!(BLOB))
        };
        let n = api.load(blob).clamp(0, BLOB_MAX as i32) as usize;
        m.load(&blob[..n]);
        let accent = look::accent(api);
        if look::theme(&mut b).is_err() {
            return 2;
        }
        let mut submit = |b: &mut Batch| b.submit(&lv);
        let Ok(mut view) = View::new(&mut b, m, link.status, accent, &mut submit) else { return 2 };
        link.start(api.now());
        let mut card: Option<(Line<23>, Line<39>)> = None;
        let mut picker: Option<Picker> = None;
        let mut taps = Taps::new();
        let (mut paused, mut save, mut relist, mut redraw) = (false, false, false, false);
        let mut msg = [0u8; MSG_MAX];
        loop {
            if save {
                let n = m.save(blob);
                api.save(&blob[..n]);
                save = false;
            }
            let new = widget(m);
            if new.is_some() && new != card {
                if let Some((title, value)) = &new {
                    api.widget(title.as_str(), value.as_str()); // -22 on a loader without widgets
                }
                card = new;
            }
            let mut wait = u32::MAX;
            if !paused {
                let was = link.status;
                if let Some(q) = link.due(m, api.now()) {
                    api.send(q.as_bytes()); // no phone, a full outbox: the retry timer asks again
                }
                redraw |= link.status != was;
                if relist {
                    // an open picker has the amount of a currency that may be gone
                    let gone = picker.take().map_or(Ok(()), |p| p.close(&mut b, view.list));
                    taps.cancel();
                    match gone.and_then(|_| view.close(&mut b)).and_then(|_| View::new(&mut b, m, link.status, accent, &mut submit)) {
                        Ok(v) => view = v,
                        Err(_) => return 3,
                    }
                } else if redraw && view.update(&mut b, m, link.status).is_err() {
                    return 3;
                }
                (relist, redraw) = (false, false);
                if submit(&mut b).is_err() {
                    return 3; // the SDK's handles no longer match the loader's
                }
                wait = link.wait(api.now());
            }
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages, the rates come in up to 7
            while let Some(r) = api.recv(&mut msg) {
                let was = link.status;
                let did = link.take(r, m, api.now());
                save |= did != Did::Nothing;
                relist |= did == Did::List;
                redraw |= did == Did::Rates || link.status != was;
            }
            let Some(e) = e else { continue };
            let now = api.now();
            let mut leave = false;
            let drawn = match (e.kind, &mut picker) {
                (BUTTON, None) => return 0,
                (BUTTON, _) => {
                    leave = true;
                    Ok(())
                }
                (PAUSE, _) => {
                    taps.cancel();
                    paused = true;
                    Ok(())
                }
                (RESUME, _) => {
                    paused = false;
                    link.start(now);
                    Ok(())
                }
                (CROWN, Some(p)) => p.turn(&mut b, e.delta),
                // a list scrolls by itself: the loader had the crown as the app opened
                (CROWN, None) => b.knob(view.list),
                (TOUCH_DOWN, Some(p)) if taps.settled(now) => p.touch(&mut b, i32::from(e.x), i32::from(e.y)),
                _ => match (taps.event(&e, now), &picker) {
                    (Some(o), Some(p)) => {
                        if o == p.done.obj {
                            m.amount = p.amount();
                            save = true;
                            leave = true;
                        }
                        Ok(())
                    }
                    (Some(o), None) => match view.row(o) {
                        Some(0) => {
                            // SAFETY: one picker at a time, and the last one's images are deleted
                            let px = unsafe { &mut *core::ptr::addr_of_mut!(PIXELS) };
                            // back closes the picker. Never off again: the loader would stop the app 1 s after the
                            // BUTTON that closes it
                            api.own_back(true);
                            taps.screen_changed(now);
                            Picker::new(&mut b, m.amount, m.list[m.from].code(), accent, px).map(|p| picker = Some(p))
                        }
                        Some(r) if r < m.count => {
                            m.from = m.at(r);
                            save = true;
                            redraw = true;
                            Ok(())
                        }
                        _ => Ok(()),
                    },
                    _ => Ok(()),
                },
            };
            if drawn.is_err() {
                return 3;
            }
            if leave && let Some(p) = picker.take() {
                taps.screen_changed(now);
                redraw = true;
                if p.close(&mut b, view.list).is_err() {
                    return 3;
                }
            }
        }
    }
}
