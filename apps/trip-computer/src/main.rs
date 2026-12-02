//! trip-computer: a GPS speedometer and trip computer on the watch's own GPS (loader of 2026-11-19).
//!
//! - Menu app: the speed screen (speed, GPS status, trip distance, moving time, average, maximum) and, a crown turn
//!   or a tap away, the details (altitude, ascent, elapsed time) with the unit switch and the trip reset (confirmed).
//! - Page next to the watch face (`app_features!(PAGE)`): the compact speed screen. Swiped away = `PAUSE`: the loader
//!   turns the GPS off, the app draws nothing and the time in between is not counted.
//! - Widget card (`app_features!(WIDGET)`): distance, moving time, average and maximum; written at start, at most once
//!   a minute while it changes, and on `PAUSE` and exit.
//!
//! The maths (distance, speed, filter, totals, storage) is in `trip.rs`, the text in `fmt.rs`, the screens in
//! `view.rs`, all host-tested. Positions stay in RAM: storage holds totals and the unit setting only.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod fmt;
#[cfg(any(wp2_sim, test))]
mod sim_track;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod trip;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::fmt::{self, WidgetGate};
    use crate::trip::{self, Sample, SaveGate, Totals, Trip};
    use crate::view::{Action, Frame, Screen, View};
    use cmf_wp2_app::{Api, Event, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// Redraw at least this often (the clock and the GPS status), even without GPS events.
    const TICK_MS: u32 = 1_000;

    /// The watch: a `GPS` event about once a second, then `gps_fix()`.
    #[cfg(not(wp2_sim))]
    struct Source;

    #[cfg(not(wp2_sim))]
    impl Source {
        fn new() -> Self {
            Source
        }

        fn start(&mut self, api: &Api) -> bool {
            api.gps(true) == 0
        }

        fn wait(&self, _now: u32) -> u32 {
            TICK_MS
        }

        fn poll(&mut self, api: &Api, e: Option<&Event>, _now: u32) -> Option<Sample> {
            if e.is_none_or(|e| e.kind != cmf_wp2_app::GPS) {
                return None;
            }
            api.gps_fix().map(|f| Sample {
                lat_e7: f.lat_e7,
                lon_e7: f.lon_e7,
                alt_dm: f.alt_dm,
                ms: f.ms,
                fix: f.fix,
                sats: f.sats,
            })
        }
    }

    /// The simulator has no GPS: a synthetic ride, one reading a second (`sim_track.rs`).
    #[cfg(wp2_sim)]
    struct Source {
        track: crate::sim_track::Track,
        next: Option<u32>,
    }

    #[cfg(wp2_sim)]
    impl Source {
        fn new() -> Self {
            Source { track: crate::sim_track::Track::new(), next: None }
        }

        fn start(&mut self, _api: &Api) -> bool {
            true
        }

        fn wait(&self, now: u32) -> u32 {
            self.next.map_or(0, |n| (n.wrapping_sub(now) as i32).clamp(0, TICK_MS as i32) as u32)
        }

        fn poll(&mut self, _api: &Api, _e: Option<&Event>, now: u32) -> Option<Sample> {
            if self.next.is_some_and(|n| (now.wrapping_sub(n) as i32) < 0) {
                return None;
            }
            // a steady 1 Hz, as the receiver: from the due time, not from when the loop got here
            let due = self.next.unwrap_or(now).wrapping_add(TICK_MS);
            self.next = Some(if (now.wrapping_sub(due) as i32) >= 0 { now.wrapping_add(TICK_MS) } else { due });
            Some(self.track.at(now))
        }
    }

    struct App {
        api: &'static Api,
        trip: Trip,
        save: SaveGate,
        card: WidgetGate,
    }

    impl App {
        /// Writes the totals when [`SaveGate`] says so: every minute while moving, or now when `force`d.
        fn persist(&mut self, now: u32, force: bool) {
            let (t, imp) = (self.trip.totals, self.trip.imperial);
            if self.save.due(&t, imp, now, force) && self.api.save(&trip::encode(&t, imp)) == 0 {
                self.save.saved(&t, imp, now);
            }
        }

        /// Writes the widget card when its text changed (at most once a minute unless `force`d).
        fn card(&mut self, now: u32, force: bool) {
            let card = fmt::widget(&self.trip.totals, self.trip.imperial);
            if self.card.due(&card, now, force) {
                // -22 (a loader without widgets) is final too: no retry every tick
                self.api.widget(card.0.as_str(), card.1.as_str());
                self.card.wrote(&card, now);
            }
        }

        /// Recording stops (pause, exit): save and update the card now.
        fn stop(&mut self) {
            let now = self.api.now();
            self.trip.clock(now);
            self.trip.gap();
            self.persist(now, true);
            self.card(now, true);
        }
    }

    fn load(api: &Api) -> (Totals, bool) {
        let mut buf = [0u8; 64];
        let n = api.load(&mut buf);
        if n > 0 && (n as usize) <= buf.len() {
            if let Some(stored) = trip::decode(&buf[..n as usize]) {
                return stored;
            }
        }
        (Totals::default(), false)
    }

    /// Blocks until `RESUME` (`true`) or `BUTTON` (`false`).
    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let now = api.now();
        let (totals, imperial) = load(api);
        let mut app = App { api, trip: Trip::new(totals, imperial), save: SaveGate::loaded(totals, imperial, now), card: WidgetGate::default() };
        let mut source = Source::new();
        let gps_ok = source.start(api);
        // the simulator is never on the page: TRIP_PAGE=1 shows the page's layout there
        #[cfg(wp2_sim)]
        let page = std::env::var_os("TRIP_PAGE").is_some();
        #[cfg(not(wp2_sim))]
        let page = api.on_page();
        let mut view = View::new(page);
        let mut motor = Motor::new(api);
        let mut screen = api;
        app.card(now, true);

        loop {
            let now = api.now();
            app.trip.clock(now);
            app.persist(now, false);
            app.card(now, false);
            motor.update();
            if view.draw(&mut screen, &Frame::of(&app.trip, gps_ok, now), now) {
                api.show();
            }
            let mut wait = source.wait(now);
            for w in [view.wait(now), motor.wait()].into_iter().flatten() {
                wait = wait.min(w);
            }
            let e = api.event(wait);
            let now = api.now();
            if let Some(s) = source.poll(api, e.as_ref(), now) {
                app.trip.feed(s);
            }
            let Some(e) = e else { continue };
            let action = match e.kind {
                BUTTON => break,
                PAUSE => {
                    motor.off();
                    app.stop();
                    if !paused(api) {
                        return 0; // stop() saved already; the loader turns the GPS off
                    }
                    app.trip.gap(); // nothing between PAUSE and RESUME counts
                    view.invalidate();
                    Action::None
                }
                RESUME => {
                    view.invalidate();
                    Action::None
                }
                TOUCH_DOWN => view.tap(e.x.into(), e.y.into(), now),
                CROWN => view.crown(e.delta),
                _ => Action::None,
            };
            match action {
                Action::None => {}
                Action::Show(s) => {
                    motor.play(TICK);
                    view.go(s);
                }
                Action::ToggleUnits => {
                    motor.play(TICK);
                    app.trip.imperial = !app.trip.imperial;
                    app.persist(now, true);
                    app.card(now, true);
                }
                Action::Reset => {
                    motor.play(TICK);
                    app.trip.reset();
                    app.persist(now, true);
                    app.card(now, true);
                    view.go(Screen::Speed);
                }
            }
        }

        motor.off();
        api.gps(false);
        app.stop();
        0
    }
}
