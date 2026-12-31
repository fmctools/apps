//! markets: stock indices and crypto prices from the web, through FMC Companion's `http.get` on the phone.
//!
//! - The menu app: the nine instruments in a list the crown scrolls (`screen::menu`); a tap on a row pins it for the
//!   page and the widget card, the Refresh pill asks the phone now. BUTTON exits.
//! - The page next to the watch face (`app_features!(PAGE)`): the pinned instrument big and four others
//!   (`screen::page`). A tap on one of them pins it, anywhere else refreshes. Swiped away (PAUSE) it draws and asks
//!   nothing; back (RESUME) it asks again if the prices are older than 5 minutes.
//! - The widget card (`WIDGET`): the pinned instrument's change and price, and Bitcoin's (or the S&P 500's), written
//!   at start and whenever the text changes.
//!
//! The phone is asked when the app starts and every 5 minutes while it is shown (`model.rs`); the last quotes and
//! the pin are kept in storage, so the list, the page and the card show at once without the phone.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod format;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod parse;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod screen;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::format::Line;
    use crate::model::{BLOB_MAX, Model, wall_min};
    use crate::screen::{self, Hit, Ui};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, TICK};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// How often to look at the clock: the status line ages, quotes go stale.
    const TICK_MS: u32 = 30_000;
    /// Longest press that still counts as a tap.
    const TAP_MS: u32 = 600;

    // the model holds a 2 KiB body buffer: off the 8 KiB stack
    static mut MODEL: Model = Model::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];

    fn wall(api: &Api) -> i32 {
        api.time().map_or(0, |t| wall_min(t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32))
    }

    struct App {
        api: &'static Api,
        m: &'static mut Model,
        ui: Ui,
        on_page: bool,
        /// The clock-dependent part of the last drawn screen.
        shown: (Line, u16),
        /// The card as last written.
        card: Option<(Line, Line)>,
    }

    impl App {
        fn draw(&mut self) {
            let w = wall(self.api);
            let mut s = self.api;
            if self.on_page {
                screen::page(&mut s, self.m, w);
            } else {
                screen::menu(&mut s, self.m, &self.ui, w);
            }
            self.api.show();
            self.shown = screen::clock_key(self.m, w);
        }

        /// The clock moved the status line or a quote's age.
        fn ticked(&self) -> bool {
            screen::clock_key(self.m, wall(self.api)) != self.shown
        }

        /// Storage and the card, when they changed.
        fn keep(&mut self) {
            if self.m.take_dirty() {
                let blob = unsafe { &mut *addr_of_mut!(BLOB) };
                let n = self.m.save(blob);
                self.api.save(&blob[..n]); // on change: the app can end without notice
            }
            let card = self.m.widget();
            if self.card != Some(card) {
                self.api.widget(card.0.as_str(), card.1.as_str()); // -22 on a loader without widgets
                self.card = Some(card);
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let m = unsafe { &mut *addr_of_mut!(MODEL) };
        let blob = unsafe { &mut *addr_of_mut!(BLOB) };
        let n = api.load(blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        m.hours = api.hour_format().unwrap_or(cmf_wp2_app::HourFormat::TwentyFour);
        let mut app = App { api, m, ui: Ui::new(), on_page: api.on_page(), shown: (Line::new(), 0), card: None };
        let mut motor = Motor::new(api);
        app.m.refresh(api.now());
        let mut paused = false;
        let mut redraw = true;
        let mut touch: Option<(i32, i32, u32)> = None;
        let mut msg = [0u8; MSG_MAX];
        loop {
            motor.update();
            if !paused {
                if let Some(req) = app.m.poll(api.now()) {
                    api.send(&req); // -107 with no phone, -11 outbox full: the retry timer asks again
                }
                // a round that started or ended, a silent phone, the clock: the status line and the pill change too
                if redraw || app.ticked() {
                    app.draw();
                }
            }
            redraw = false;
            app.keep();
            let wait = if paused { u32::MAX } else { app.m.wait(api.now()).min(TICK_MS).min(motor.wait().unwrap_or(u32::MAX)) };
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages and an answer is up to 18
            while let Some(r) = api.recv(&mut msg) {
                if app.m.reply(r, api.now(), wall(api)) == crate::model::Got::Changed {
                    redraw = true;
                }
            }
            if let Some(e) = e {
                match e.kind {
                    BUTTON => {
                        motor.off();
                        app.m.flush();
                        app.keep();
                        return 0;
                    }
                    PAUSE => {
                        touch = None;
                        motor.off();
                        app.m.flush(); // swiped away or a popup: the app may not come back
                        paused = true;
                    }
                    RESUME => {
                        paused = false;
                        // the watch's 12 or 24 hours may have changed meanwhile; the redraw below follows it
                        app.m.hours = api.hour_format().unwrap_or(cmf_wp2_app::HourFormat::TwentyFour);
                        app.m.resume(api.now(), wall(api));
                        redraw = true; // the loader repainted the old frame
                    }
                    CROWN if !paused && !app.on_page => redraw |= app.ui.crown(e.delta),
                    // A tap acts on the finger's lift, at the place it went down (UP's x/y are unreliable). A swipe
                    // away from the page starts with a DOWN on a row and ends in PAUSE, which drops it: no stray pin.
                    TOUCH_DOWN if !paused => touch = Some((e.x as i32, e.y as i32, api.now())),
                    TOUCH_UP if !paused => {
                        let Some((x, y, at)) = touch.take() else { continue };
                        if api.now().wrapping_sub(at) > TAP_MS {
                            continue;
                        }
                        let hit =
                            if app.on_page { screen::page_hit(app.m, x, y) } else { screen::menu_hit(app.m, &app.ui, x, y) };
                        match hit {
                            Hit::Pin(i) => {
                                if app.m.pin(i) {
                                    motor.play(TICK);
                                    redraw = true;
                                }
                            }
                            Hit::Refresh => {
                                if !app.m.busy() {
                                    motor.play(TICK);
                                    app.m.refresh(api.now());
                                    redraw = true;
                                }
                            }
                            Hit::Nothing => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
