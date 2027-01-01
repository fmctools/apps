//! tech-news: the Hacker News front page, through FMC Companion's `http.request` on the phone.
//!
//! - The menu app: the 8 top stories in a list the crown scrolls (`screen::menu`); a tap opens one (its whole title,
//!   points, comments, age; the crown steps to the next, a tap or back returns), the Refresh pill asks the phone now.
//!   BUTTON closes a story, else exits.
//! - The page next to the watch face (`app_features!(PAGE)`): "Top on HN" and three headlines (`screen::page`); a tap
//!   shows the next three. Swiped away (PAUSE) it draws and asks nothing; back (RESUME) it asks again if the headlines
//!   are older than 10 minutes.
//! - The widget card (`WIDGET`): the top story's points and its headline on two lines, written at start and whenever
//!   the text changes.
//!
//! The phone is asked when the app starts and every 15 minutes while it is shown (`model.rs`); the last headlines are
//! kept in storage, so the list, the page and the card show at once without the phone.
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
    use crate::model::{BLOB_MAX, Clock, Got, Model, wall_min};
    use crate::parse::N;
    use crate::screen::{self, Hit, Ui};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, TICK};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// How often to look at the clock: the status line and the ages move.
    const TICK_MS: u32 = 30_000;
    /// Longest press that still counts as a tap.
    const TAP_MS: u32 = 600;

    // the model holds a 2 KiB body buffer: off the 8 KiB stack
    static mut MODEL: Model = Model::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];

    fn clock(api: &Api) -> Clock {
        api.time().map_or(Clock::new(0, 0), |t| {
            let wall = wall_min(t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32);
            Clock::new(wall, t.utc_offset_min)
        })
    }

    struct App {
        api: &'static Api,
        m: &'static mut Model,
        ui: Ui,
        on_page: bool,
        /// The clock-dependent part of the last drawn screen.
        shown: (Line, [u32; N]),
        /// The card as last written.
        card: Option<(Line, Line)>,
    }

    impl App {
        fn draw(&mut self) {
            let c = clock(self.api);
            self.ui.fit(self.m);
            let mut s = self.api;
            if self.on_page {
                screen::page(&mut s, self.m, &self.ui, c);
            } else {
                screen::menu(&mut s, self.m, &self.ui, c);
            }
            self.api.show();
            self.shown = screen::clock_key(self.m, c);
        }

        /// The clock moved the status line or an age.
        fn ticked(&self) -> bool {
            screen::clock_key(self.m, clock(self.api)) != self.shown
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
        let on_page = api.on_page();
        if !on_page {
            api.own_back(true); // BUTTON closes a story first; a no-op on a loader before ABI 1.3
        }
        m.hours = api.hour_format().unwrap_or(cmf_wp2_app::HourFormat::TwentyFour);
        let mut app = App { api, m, ui: Ui::new(), on_page, shown: (Line::new(), [0; N]), card: None };
        let mut motor = Motor::new(api);
        app.m.refresh(api.now());
        let mut paused = false;
        let mut redraw = true;
        let mut touch: Option<(i32, i32, u32)> = None;
        let mut msg = [0u8; MSG_MAX];
        loop {
            motor.update();
            if !paused {
                // a request is two parts: both go now, unless the outbox is full (then again in 100 ms)
                while let Some(req) = app.m.poll(api.now()) {
                    let r = api.send(&req); // -107 with no phone: the retry timer asks again
                    app.m.sent(r, api.now());
                    if r < 0 {
                        break;
                    }
                    redraw = true; // "Updating..."
                }
                // an answer, a silent phone, the clock: the status line and the pill change too
                if redraw || app.ticked() {
                    app.draw();
                }
            }
            redraw = false;
            app.keep();
            let wait = if paused { u32::MAX } else { app.m.wait(api.now()).min(TICK_MS).min(motor.wait().unwrap_or(u32::MAX)) };
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages and an answer is about 14
            while let Some(r) = api.recv(&mut msg) {
                if app.m.reply(r, api.now(), clock(api).wall) == Got::Changed {
                    redraw = true;
                }
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON if app.ui.detail.is_some() => {
                    app.ui.detail = None;
                    redraw = true;
                }
                BUTTON => {
                    motor.off();
                    app.keep();
                    return 0;
                }
                PAUSE => {
                    touch = None; // a swipe away from the page starts with a TOUCH_DOWN
                    motor.off();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    // the watch's 12 or 24 hours may have changed meanwhile; the redraw below follows it
                    app.m.hours = api.hour_format().unwrap_or(cmf_wp2_app::HourFormat::TwentyFour);
                    app.m.resume(api.now(), clock(api).wall);
                    redraw = true; // the loader repainted the old frame
                }
                CROWN if !paused && !app.on_page => redraw |= app.ui.crown(app.m, e.delta),
                // A tap acts on the finger's lift, at the place it went down (UP's x/y are unreliable).
                TOUCH_DOWN if !paused => touch = Some((e.x as i32, e.y as i32, api.now())),
                TOUCH_UP if !paused => {
                    let Some((x, y, at)) = touch.take() else { continue };
                    if api.now().wrapping_sub(at) > TAP_MS {
                        continue;
                    }
                    let hit = if app.on_page { screen::page_hit(app.m) } else { screen::menu_hit(app.m, &app.ui, x, y) };
                    match hit {
                        Hit::Open(i) => {
                            motor.play(TICK);
                            app.ui.detail = Some(i);
                            redraw = true;
                        }
                        Hit::Back => {
                            app.ui.detail = None;
                            redraw = true;
                        }
                        Hit::Next => {
                            app.ui.group = (app.ui.group + 1) % screen::groups(app.m);
                            redraw = true;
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
