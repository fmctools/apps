//! prayer-times: the day's five prayers worked out on the watch, offline, from a location the phone gives.
//!
//! - Menu app: the next prayer and a dot-matrix countdown to it, the day's six times (passed ones dimmed, the next
//!   on the stock row grey), the Hijri and the Gregorian date, where the location is from. A tap or a crown turn
//!   opens the settings: method, Asr school, the high-latitude rule, the Hijri day, a minute adjustment per time, the
//!   location and "Update location". BUTTON exits.
//! - Page next to the watch face (`app_features!(PAGE)`): the next prayer, the countdown and the day's remaining
//!   times. No settings there. Swiped away = `PAUSE`: nothing is drawn, the card is kept current.
//! - Widget card (`WIDGET`): the next prayer as the title, the two after it below; written at start and whenever it
//!   changes (the next prayer came), also while the page waits behind the face.
//!
//! The location comes from FMC Companion on the phone (`phone.rs`, its `location` method): asked at start and on
//! `RESUME` when there is none or it is a day old, and from the settings. An answer 0.2° or more from the stored one
//! is stored with its town and the times change; a nearer one only marks the location as current, without a storage
//! write. With no answer the times come from the stored location. The watch keeps the 0.1° latitude and longitude
//! and the town's name (folded to what its font draws) on the watch only, and never logs them.
//!
//! At a prayer's minute the watch rings: `Api::alarm` opens the app, which shows a notification. Between prayers a chip
//! on the watch face runs down to the next one (`Api::ongoing`). "Alerts" in the settings turns both off. On a watch
//! or a loader without them one short buzz while the app or its page is on screen is all there is. The maths is in `astro.rs` and `hijri.rs`, the plan, storage and card in `model.rs`,
//! the screens in `view.rs`, all host-tested.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod astro;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod hijri;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod phone;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod text;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{self, Clock, Location, Plan, Stored, Took};
    use crate::phone::Phone;
    use crate::text::Text;
    use crate::view::{self, Missing, Parts, SetHit, Tap, View, LEFT_PILL, MAX_SCROLL, ONE_PILL, RIGHT_PILL};
    use cmf_wp2_app::{Api, Ongoing, ALARM, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, DONE, TICK};
    use cmf_wp2_app::HourFormat;
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// While paused, look at the clock at least this often (a zone change, a new day).
    const PAUSED_MAX_MS: u32 = 30 * 60_000;

    // two part lists of ~1 KiB each: off the 8 KiB stack
    static mut VIEW: View = View::new();
    static mut PARTS: Parts = Parts::new();

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Main,
        Settings,
        /// "Update location": what the phone says, Back and Retry.
        Phone,
    }

    /// Local time with a known zone; `None` before the phone set one.
    fn clock(api: &Api) -> Option<Clock> {
        let t = api.time()?;
        let offset = t.utc_offset_min as i32;
        // the simulator's Windows build gives the zone in hours (sim/src/out.rs divides the minutes bias by 60); no
        // zone is 1..14 minutes off UTC, so this changes nothing elsewhere
        #[cfg(wp2_sim)]
        let offset = if offset.abs() <= 14 { offset * 60 } else { offset };
        (t.utc_offset_min != i16::MIN).then(|| Clock::new(t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32, offset))
    }

    /// The local wall-clock minute, zone or not.
    fn wall(api: &Api) -> Option<i64> {
        api.time().map(|t| model::wall_min(t.year as i32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32))
    }

    /// ms to the next minute on the clock.
    fn to_next_minute(api: &Api) -> u32 {
        api.time().map_or(60_000, |t| (60_000 - (t.second as u32 * 1000 + t.millis as u32).min(59_999)) + 30)
    }

    struct App {
        api: &'static Api,
        stored: Stored,
        mode: Mode,
        scroll: usize,
        page: bool,
        phone: Phone,
        /// The card as last written.
        card: Option<(Text<24>, Text<40>)>,
        /// The next prayer's minute (from 1970, local) as last seen: when it changes because the prayer came, a buzz.
        next_abs: Option<i64>,
        /// The next prayer's UTC minute the watch has as its alarm and chip; 0: none; -1: not known yet.
        set: i64,
        /// The minute of the last prayer that rang.
        rang: i64,
        /// The watch's 12 or 24 hour setting, read on start and `RESUME`; 24 hours when the loader can't say.
        hours: HourFormat,
    }

    impl App {
        /// The plan now; `live`: on screen, so a prayer that just came buzzes.
        fn plan(&mut self, motor: &mut Motor, live: bool) -> Option<Plan> {
            let (Some(c), Some(loc)) = (clock(self.api), self.stored.location) else {
                self.next_abs = None;
                return None;
            };
            let p = model::plan(&self.stored.settings, &loc, &c);
            let abs = p.map(|p| p.next_abs(&c));
            if let (Some(prev), Some(abs)) = (self.next_abs, abs) {
                if abs != prev && prev <= c.abs() && c.abs() - prev <= 1 && !self.ring(false) && live {
                    motor.play(DONE);
                }
            }
            self.next_abs = abs;
            p
        }

        /// Tells that a prayer has come, once; `told`: the watch did it already. False when nothing was shown.
        fn ring(&mut self, told: bool) -> bool {
            let (Some(c), Some(loc), false) = (clock(self.api), self.stored.location, self.stored.settings.quiet) else {
                return false;
            };
            let Some((at, idx)) = model::came(&self.stored.settings, &loc, &c) else { return false };
            if at == self.rang {
                return true;
            }
            self.rang = at;
            told || self.api.notify(model::NAMES[idx], "It's time to pray.") == 0
        }

        /// `ALARM`, its `x` 1 when the watch told over another app. The next one is set either way.
        fn alarm(&mut self, x: i16) {
            self.ring(x == 1);
            self.set = -1;
        }

        /// The watch's alarm at the next prayer and the chip on the face that runs down to it, when they change.
        fn hand_over(&mut self, plan: Option<&Plan>) {
            let next = plan.zip(clock(self.api)).filter(|_| !self.stored.settings.quiet);
            let at = next.map_or(0, |(p, c)| p.next_abs(&c) - c.offset_min as i64);
            if self.set == at {
                return;
            }
            self.set = at;
            let to_go = to_next_minute(self.api);
            let left = next.map_or(0, |(p, _)| (p.left as u32 - 1) * 60_000 + to_go);
            // -95 on the Watch 3 Pro, -22 on an older loader: the times on the screen are all there is
            self.api.alarm(left);
            self.api.ongoing(next.map(|(p, _)| Ongoing::Countdown { total_ms: (p.gap as u32 * 60_000).max(left), left_ms: left }));
        }

        /// The widget card, when its text changed.
        fn card(&mut self, plan: Option<&Plan>) {
            let card = model::widget(plan, &self.stored, clock(self.api).is_some(), self.hours);
            if self.card != Some(card) {
                // -22 on a loader without widgets: final, no retry every turn
                self.api.widget(card.0.as_str(), card.1.as_str());
                self.card = Some(card);
            }
        }

        fn save(&self) {
            self.api.save(&self.stored.encode());
        }

        fn draw(&mut self, plan: Option<&Plan>) {
            let parts = unsafe { &mut *addr_of_mut!(PARTS) };
            let view = unsafe { &mut *addr_of_mut!(VIEW) };
            let s = self.stored.settings;
            let loc = self.stored.location;
            let st = self.phone.state();
            let days = clock(self.api).map(|c| c.days);
            if self.page {
                match (loc, days, plan) {
                    (None, ..) => view::page_empty(parts, Missing::Location(st)),
                    (_, None, _) => view::page_empty(parts, Missing::Zone),
                    (_, _, None) => view::page_empty(parts, Missing::Sun),
                    (Some(l), Some(d), Some(p)) => view::page_screen(parts, p, &s, d, &l, self.hours),
                }
            } else {
                match self.mode {
                    Mode::Phone => view::phone_screen(parts, st),
                    Mode::Settings => view::settings_screen(parts, &s, loc.as_ref(), self.scroll),
                    Mode::Main => match (loc, days, plan) {
                        (None, ..) => view::first_run(parts, st),
                        (_, None, _) => view::no_zone(parts),
                        (Some(l), _, None) => view::polar(parts, &l),
                        (Some(l), Some(d), Some(p)) => view::main_screen(parts, p, &s, d, &l, st, self.hours),
                    },
                }
            }
            let mut screen = self.api;
            if view.show(&mut screen, parts) {
                self.api.show();
            }
        }

        /// Ask the phone when there is no location or it is a day old (and nothing is asked already).
        fn ask_if_stale(&mut self) {
            if !self.phone.busy() && model::stale(self.stored.location.as_ref(), wall(self.api)) {
                self.phone.ask(self.api.now());
            }
        }

        /// Every message in the inbox (it holds 4): the phone's answer becomes the location. `live`: on screen.
        fn messages(&mut self, msg: &mut [u8; MSG_MAX], motor: &mut Motor, live: bool) {
            let api = self.api;
            while let Some(m) = api.recv(msg) {
                let Some(f) = self.phone.reply(m, api.now()) else { continue };
                let Some(l) = Location::from_phone(f.lat, f.lon, f.place, wall(api).unwrap_or(0)) else { continue };
                let first = self.stored.location.is_none();
                if self.stored.take(l) == Took::Saved {
                    self.save();
                    self.next_abs = None; // new times are no prayer coming
                }
                let shown = self.mode == Mode::Phone || (first && !self.page);
                if self.mode == Mode::Phone {
                    self.mode = Mode::Main;
                }
                if shown && live {
                    motor.play(TICK);
                }
            }
        }

        /// A tap in the menu app.
        fn tap(&mut self, x: i32, y: i32, motor: &mut Motor) {
            let before = (self.mode, self.stored, self.scroll);
            let mut asked = false;
            match self.mode {
                Mode::Main if self.stored.location.is_none() => {
                    if view::hit(ONE_PILL, x, y) {
                        self.phone.ask(self.api.now());
                        asked = true;
                    }
                }
                Mode::Main => {
                    self.mode = Mode::Settings;
                    self.scroll = 0;
                }
                Mode::Settings => match view::settings_hit(self.scroll, x, y) {
                    SetHit::Back => self.mode = Mode::Main,
                    SetHit::Update => {
                        self.mode = Mode::Phone;
                        self.phone.ask(self.api.now());
                    }
                    SetHit::Nothing => {}
                    h => {
                        if view::apply(&mut self.stored.settings, h) {
                            self.save();
                            self.next_abs = None; // new times are no prayer coming
                        }
                    }
                },
                Mode::Phone => {
                    if view::hit(LEFT_PILL, x, y) {
                        self.mode = Mode::Settings;
                    } else if view::hit(RIGHT_PILL, x, y) {
                        self.phone.ask(self.api.now());
                        asked = true;
                    }
                }
            }
            if asked || (self.mode, self.stored, self.scroll) != before {
                motor.play(TICK);
            }
        }

        fn crown(&mut self, delta: i16) {
            match self.mode {
                Mode::Main if delta > 0 => {
                    self.mode = Mode::Settings;
                    self.scroll = 0;
                }
                Mode::Settings if delta > 0 => self.scroll = (self.scroll + 1).min(MAX_SCROLL),
                Mode::Settings if delta < 0 && self.scroll == 0 => self.mode = Mode::Main,
                Mode::Settings if delta < 0 => self.scroll -= 1,
                Mode::Phone if delta < 0 => self.mode = Mode::Settings,
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut buf = [0u8; model::BLOB];
        // version 3 fills the buffer, the blob of versions 1 and 2 (no town) is shorter
        let n = api.load(&mut buf).clamp(0, model::BLOB as i32) as usize;
        let stored = Stored::decode(&buf[..n]).unwrap_or(Stored::EMPTY);
        let mut app =
            App { api, stored, mode: Mode::Main, scroll: 0, page: api.on_page(), phone: Phone::new(), card: None, next_abs: None, set: -1, rang: 0,
                hours: api.hour_format().unwrap_or(HourFormat::TwentyFour) };
        let mut motor = Motor::new(api);
        let mut tap = Tap::default();
        let mut msg = [0u8; MSG_MAX];
        app.ask_if_stale();
        loop {
            if let Some(req) = app.phone.poll(api.now()) {
                api.send(&req); // -107 with no phone, -11 outbox full: the retry timer asks again
            }
            let plan = app.plan(&mut motor, true);
            app.card(plan.as_ref());
            app.hand_over(plan.as_ref());
            motor.update();
            app.draw(plan.as_ref());
            let mut wait = to_next_minute(api).min(app.phone.wait(api.now()));
            if let Some(w) = motor.wait() {
                wait = wait.min(w);
            }
            let e = api.event(wait);
            app.messages(&mut msg, &mut motor, true);
            let Some(e) = e else {
                // a new minute: a location that turned a day old is asked for again
                if wall(api).is_some() {
                    app.ask_if_stale();
                }
                continue;
            };
            let now = api.now();
            match e.kind {
                BUTTON => break,
                PAUSE => {
                    tap.cancel();
                    motor.off();
                    // swiped away (or a popup): draw nothing, ask nothing, keep the card current until RESUME
                    loop {
                        let plan = app.plan(&mut motor, false);
                        app.card(plan.as_ref());
                        app.hand_over(plan.as_ref());
                        let wait = plan.map_or(PAUSED_MAX_MS, |p| (p.left.max(1) as u32 - 1) * 60_000 + to_next_minute(api));
                        let e = api.event(wait.min(PAUSED_MAX_MS));
                        app.messages(&mut msg, &mut motor, false);
                        match e.map(|e| (e.kind, e.x)) {
                            Some((RESUME, _)) => break,
                            Some((BUTTON, _)) => return 0,
                            Some((ALARM, x)) => app.alarm(x),
                            _ => {}
                        }
                    }
                    app.hours = api.hour_format().unwrap_or(HourFormat::TwentyFour);
                    app.phone.resume(api.now());
                    app.ask_if_stale();
                    unsafe { (*addr_of_mut!(VIEW)).invalidate() };
                }
                ALARM => app.alarm(e.x),
                RESUME => {
                    app.hours = api.hour_format().unwrap_or(HourFormat::TwentyFour);
                    app.phone.resume(now);
                    app.ask_if_stale();
                    unsafe { (*addr_of_mut!(VIEW)).invalidate() }
                }
                CROWN if !app.page => {
                    let before = (app.mode, app.scroll);
                    app.crown(e.delta);
                    if (app.mode, app.scroll) != before {
                        motor.play(TICK);
                    }
                }
                TOUCH_DOWN if !app.page => tap.down(e.x as i32, e.y as i32, now),
                TOUCH_UP if !app.page => {
                    if let Some((x, y)) = tap.up(now) {
                        app.tap(x, y, &mut motor);
                    }
                }
                _ => {}
            }
        }
        motor.off();
        let plan = app.plan(&mut motor, false);
        app.card(plan.as_ref());
        app.hand_over(plan.as_ref());
        0
    }
}
