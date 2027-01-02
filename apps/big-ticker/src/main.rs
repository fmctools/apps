//! Big Ticker: one stock price, huge on the wrist, from FMC Companion's `http.get` on the phone.
//!
//! - Menu app / page / watch face (`WIDGET | PAGE | FACE`): the time, the ticker, a huge dot-matrix price, the change
//!   in green or red, and how fresh the quote is. Turn the crown to switch tickers, tap the screen to ask the phone
//!   now. BUTTON exits from Apps; as the watch face the button stays with the watch.
//! - Always-on display (`AOD`): the face dims time, ticker, price and change to grey and keeps asking the phone for
//!   quotes at the refresh interval, redrawing as answers arrive.
//! - Widget card: the active ticker's price and change, written whenever they change.
//!
//! Settings (tickers, provider, refresh interval, optional Alpaca headers) are read from the phone's store with
//! `storage.get`; the last quotes are kept in the watch's own storage so it opens at once without the phone.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod parse;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

// the app has no kit buttons
cmf_look::glyph_slots!(0);

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{BLOB_MAX, Buf, Got, Model, wall_min};
    use crate::view::{BIG_PX, Screen};
    use cmf_look::{self as look, Taps, dots};
    use cmf_wp2_app::lv::{Batch, Lv};
    use cmf_wp2_app::{AOD, Api, BUTTON, CROWN, LV, PAUSE, RESUME};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE | cmf_wp2_app::FACE);

    /// How often to look at the clock: the status line ages and quotes go stale.
    const TICK_MS: u32 = 30_000;

    /// Milliseconds until the next minute starts, at least 1.
    fn minute_wait(api: &Api) -> u32 {
        api.time().map_or(60_000, |t| {
            let s = u32::from(t.second.min(59));
            let ms = u32::from(t.millis.min(999));
            ((60 - s) * 1000).saturating_sub(ms).max(1)
        })
    }

    static mut MODEL: Model = Model::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut PX: dots::Pixels<BIG_PX> = dots::Pixels::new();

    fn wall(api: &Api) -> i32 {
        api.time().map_or(0, |t| {
            wall_min(t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32)
        })
    }

    struct App {
        api: &'static Api,
        lv: Lv,
        b: Batch,
        s: Screen,
        m: &'static mut Model,
        card: Option<(Buf<23>, Buf<39>)>,
        ambient: bool,
    }

    impl App {
        fn draw(&mut self) {
            let wall = wall(self.api);
            let time = self.api.time().map(|t| (t.hour, t.minute));
            let shown = self.s.update(&mut self.b, self.m, wall, time, self.ambient);
            if shown.is_ok() {
                let _ = self.b.submit(&self.lv);
            }
            self.b.clear();
        }

        fn keep(&mut self) {
            if self.m.take_dirty() {
                let blob = unsafe { &mut *addr_of_mut!(BLOB) };
                let n = self.m.save(blob);
                self.api.save(&blob[..n]);
            }
            if !self.ambient {
                let card = self.m.widget(wall(self.api));
                if self.card != Some(card) {
                    let _ = self.api.widget(card.0.as_str(), card.1.as_str());
                    self.card = Some(card);
                }
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let _ = api.status_bar(false); // the app draws its own time (the watch face must)
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font_layer(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let m = unsafe { &mut *addr_of_mut!(MODEL) };
        let blob = unsafe { &mut *addr_of_mut!(BLOB) };
        let n = api.load(blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        m.start(api.now());
        // SAFETY: PX is handed out once, here, to the readout that draws into it
        let px = unsafe { &mut (*addr_of_mut!(PX)).0 };
        let Ok(s) = Screen::new(&mut b, px) else { return 2 };
        if Screen::tappable(&mut b, s.layer()).is_err() {
            return 3;
        }
        if b.submit(&lv).is_err() {
            return 5;
        }
        b.clear();
        let mut app = App { api, lv, b, s, m, card: None, ambient: false };
        app.draw();
        let mut paused = false;
        let mut settings_pending = false;
        let mut taps = Taps::new();
        let mut msg = [0u8; cmf_wp2_app::MSG_MAX];
        let mut shown_min: Option<(u8, u8)> = None;
        loop {
            let wait = if paused {
                u32::MAX
            } else if app.ambient {
                app.m.wait(api.now()).min(minute_wait(api))
            } else {
                app.m.wait(api.now()).min(TICK_MS)
            };
            let e = api.event(wait);
            let running = !paused;
            let awake = running && !app.ambient;
            if running {
                if let Some(req) = app.m.poll(api.now()) {
                    let _ = api.send(&req);
                }
            }
            // every turn: the inbox holds 4 messages and an answer is up to 18
            let mut settings_changed = false;
            while let Some(r) = api.recv(&mut msg) {
                if r.starts_with(b"R1C") {
                    settings_changed = true;
                    settings_pending = true;
                }
                if running && app.m.reply(r, api.now(), wall(api)) == Got::Changed {
                    app.draw();
                }
            }
            if settings_changed && running {
                app.m.start(api.now());
                settings_pending = false;
            }
            let Some(e) = e else {
                if running {
                    if app.ambient {
                        let now_min = api.time().map(|t| (t.hour, t.minute));
                        if now_min.is_some() && now_min != shown_min {
                            shown_min = now_min;
                            app.draw();
                        }
                    } else {
                        app.draw();
                    }
                }
                app.keep();
                continue;
            };
            match e.kind {
                BUTTON => {
                    taps.cancel();
                    app.keep();
                    return 0;
                }
                PAUSE => {
                    taps.cancel();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    app.ambient = false;
                    shown_min = None;
                    if settings_pending {
                        settings_pending = false;
                        app.m.start(api.now());
                    } else {
                        app.m.resume(api.now(), wall(api));
                    }
                    app.draw();
                }
                AOD if !paused => {
                    let ambient = e.delta != 0;
                    if ambient != app.ambient {
                        if ambient {
                            app.keep();
                            app.ambient = true;
                            shown_min = api.time().map(|t| (t.hour, t.minute));
                            app.m.refresh(api.now());
                        } else {
                            app.ambient = false;
                            shown_min = None;
                            if settings_pending {
                                settings_pending = false;
                                app.m.start(api.now());
                            } else {
                                app.m.resume(api.now(), wall(api));
                            }
                        }
                        app.draw();
                    }
                }
                CROWN if awake => {
                    if app.m.turn(e.delta, api.now()) {
                        taps.cancel();
                        app.draw();
                    }
                }
                LV if awake => {
                    if let Some(obj) = taps.event(&e, api.now()) {
                        if obj == app.s.layer() {
                            app.m.refresh(api.now());
                            app.draw();
                        }
                    }
                }
                _ => {}
            }
            app.keep();
        }
    }
}
