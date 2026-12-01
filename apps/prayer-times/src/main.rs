//! prayer-times: the day's five prayers worked out on the watch, offline, from a location its own GPS found once.
//!
//! - Menu app: the next prayer and a dot-matrix countdown to it, the day's six times (passed ones dimmed, the next
//!   on the stock row grey), the Hijri and the Gregorian date. A tap or a crown turn opens the settings: method,
//!   Asr school, the high-latitude rule, the Hijri day, a minute adjustment per time, the location. BUTTON exits.
//! - Page next to the watch face (`app_features!(PAGE)`): the next prayer, the countdown and the day's remaining
//!   times. No settings there. Swiped away = `PAUSE`: nothing is drawn, the card is kept current.
//! - Widget card (`WIDGET`): the next prayer as the title, the two after it below; written at start and whenever it
//!   changes (the next prayer came), also while the page waits behind the face.
//!
//! At a prayer's minute, while the app or its page is on screen, one short buzz. A watch app can't wake itself, so
//! there is no alert otherwise. The maths is in `astro.rs` and `hijri.rs`, the plan, storage and card in `model.rs`,
//! the screens in `view.rs`, all host-tested. The location stays on the watch, rounded to 0.1°.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod astro;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod hijri;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod text;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{self, Clock, Location, Plan, Stored};
    use crate::text::Text;
    use crate::view::{self, Missing, Parts, SetHit, Tap, View, LEFT_PILL, MAX_SCROLL, ONE_PILL, RIGHT_PILL};
    use cmf_wp2_app::{Api, BUTTON, CROWN, GPS, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, DONE, TICK};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// Give up looking for a fix after this long.
    const LOCATE_MS: u32 = 180_000;
    /// A fix counts with this many satellites.
    const MIN_SATS: u8 = 4;
    /// While paused, look at the clock at least this often (a zone change, a new day).
    const PAUSED_MAX_MS: u32 = 30 * 60_000;

    // two part lists of ~1 KiB each: off the 8 KiB stack
    static mut VIEW: View = View::new();
    static mut PARTS: Parts = Parts::new();

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Main,
        Settings,
        Locating { since: u32, sats: u8 },
        Failed,
        NoGps,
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

    /// Today, zone or not (the day a location was found).
    fn today(api: &Api) -> i64 {
        api.time().map_or(0, |t| crate::astro::days_from_civil(t.year as i32, t.month as u32, t.day as u32))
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
        /// The card as last written.
        card: Option<(Text<24>, Text<40>)>,
        /// The next prayer's minute (from 1970, local) as last seen: when it changes because the prayer came, a buzz.
        next_abs: Option<i64>,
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
                if live && abs != prev && prev <= c.abs() && c.abs() - prev <= 1 {
                    motor.play(DONE);
                }
            }
            self.next_abs = abs;
            p
        }

        /// The widget card, when its text changed.
        fn card(&mut self, plan: Option<&Plan>) {
            let card = model::widget(plan, &self.stored, clock(self.api).is_some());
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
            let days = clock(self.api).map(|c| c.days);
            if self.page {
                match (loc, days, plan) {
                    (None, ..) => view::page_empty(parts, Missing::Location),
                    (_, None, _) => view::page_empty(parts, Missing::Zone),
                    (_, _, None) => view::page_empty(parts, Missing::Sun),
                    (_, Some(d), Some(p)) => view::page_screen(parts, p, &s, d),
                }
            } else {
                match self.mode {
                    Mode::Locating { sats, .. } => view::locating(parts, sats),
                    Mode::Failed => view::failed(parts),
                    Mode::NoGps => view::no_gps(parts),
                    Mode::Settings => view::settings_screen(parts, &s, loc.as_ref(), self.scroll),
                    Mode::Main => match (loc, days, plan) {
                        (None, ..) => view::first_run(parts),
                        (_, None, _) => view::no_zone(parts),
                        (Some(l), _, None) => view::polar(parts, &l),
                        (_, Some(d), Some(p)) => view::main_screen(parts, p, &s, d),
                    },
                }
            }
            let mut screen = self.api;
            if view.show(&mut screen, parts) {
                self.api.show();
            }
        }

        fn locate(&mut self, now: u32) {
            self.mode = if self.api.gps(true) == 0 { Mode::Locating { since: now, sats: 0 } } else { Mode::NoGps };
        }

        /// A `GPS` event while locating: a fix with enough satellites becomes the location.
        fn gps(&mut self, motor: &mut Motor) {
            let Mode::Locating { since, .. } = self.mode else { return };
            let Some(f) = self.api.gps_fix() else { return };
            if f.fix > 0 && f.sats >= MIN_SATS {
                if let Some(l) = Location::from_fix(f.lat_e7, f.lon_e7, today(self.api)) {
                    self.api.gps(false);
                    self.stored.location = Some(l);
                    self.save();
                    self.next_abs = None;
                    self.mode = Mode::Main;
                    motor.play(TICK);
                    return;
                }
            }
            self.mode = Mode::Locating { since, sats: f.sats };
        }

        /// A tap in the menu app.
        fn tap(&mut self, x: i32, y: i32, now: u32, motor: &mut Motor) {
            let before = (self.mode, self.stored, self.scroll);
            match self.mode {
                Mode::Main if self.stored.location.is_none() => {
                    if view::hit(ONE_PILL, x, y) {
                        self.locate(now);
                    }
                }
                Mode::Main => {
                    self.mode = Mode::Settings;
                    self.scroll = 0;
                }
                Mode::Settings => match view::settings_hit(self.scroll, x, y) {
                    SetHit::Back => self.mode = Mode::Main,
                    SetHit::Locate => self.locate(now),
                    SetHit::Nothing => {}
                    h => {
                        if view::apply(&mut self.stored.settings, h) {
                            self.save();
                            self.next_abs = None; // new times are no prayer coming
                        }
                    }
                },
                Mode::Locating { .. } => {
                    if view::hit(ONE_PILL, x, y) {
                        self.api.gps(false);
                        self.mode = Mode::Main;
                    }
                }
                Mode::Failed => {
                    if view::hit(LEFT_PILL, x, y) {
                        self.mode = Mode::Main;
                    } else if view::hit(RIGHT_PILL, x, y) {
                        self.locate(now);
                    }
                }
                Mode::NoGps => {
                    if view::hit(ONE_PILL, x, y) {
                        self.mode = Mode::Main;
                    }
                }
            }
            if (self.mode, self.stored, self.scroll) != before {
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
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut buf = [0u8; model::BLOB];
        let n = api.load(&mut buf);
        let stored = if n as usize == model::BLOB { Stored::decode(&buf).unwrap_or(Stored::EMPTY) } else { Stored::EMPTY };
        let mut app = App { api, stored, mode: Mode::Main, scroll: 0, page: api.on_page(), card: None, next_abs: None };
        let mut motor = Motor::new(api);
        let mut tap = Tap::default();
        loop {
            let now = api.now();
            if let Mode::Locating { since, .. } = app.mode {
                if now.wrapping_sub(since) >= LOCATE_MS {
                    api.gps(false);
                    app.mode = Mode::Failed;
                }
            }
            let plan = app.plan(&mut motor, true);
            app.card(plan.as_ref());
            motor.update();
            app.draw(plan.as_ref());
            let mut wait = to_next_minute(api);
            if let Some(w) = motor.wait() {
                wait = wait.min(w);
            }
            if matches!(app.mode, Mode::Locating { .. }) {
                wait = wait.min(1_000);
            }
            let Some(e) = api.event(wait) else { continue };
            let now = api.now();
            match e.kind {
                BUTTON => break,
                PAUSE => {
                    tap.cancel();
                    motor.off();
                    // swiped away (or a popup): draw nothing, keep the card current until RESUME
                    loop {
                        let plan = app.plan(&mut motor, false);
                        app.card(plan.as_ref());
                        let wait = plan.map_or(PAUSED_MAX_MS, |p| (p.left.max(1) as u32 - 1) * 60_000 + to_next_minute(api));
                        match api.event(wait.min(PAUSED_MAX_MS)).map(|e| e.kind) {
                            Some(RESUME) => break,
                            Some(BUTTON) => {
                                if matches!(app.mode, Mode::Locating { .. }) {
                                    api.gps(false);
                                }
                                return 0;
                            }
                            _ => {}
                        }
                    }
                    // the loader turned the GPS on again: a whole new try
                    if let Mode::Locating { sats, .. } = app.mode {
                        app.mode = Mode::Locating { since: api.now(), sats };
                    }
                    unsafe { (*addr_of_mut!(VIEW)).invalidate() };
                }
                RESUME => unsafe { (*addr_of_mut!(VIEW)).invalidate() },
                GPS => app.gps(&mut motor),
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
                        app.tap(x, y, now, &mut motor);
                    }
                }
                _ => {}
            }
        }
        motor.off();
        if matches!(app.mode, Mode::Locating { .. }) {
            api.gps(false);
        }
        let plan = app.plan(&mut motor, false);
        app.card(plan.as_ref());
        0
    }
}
