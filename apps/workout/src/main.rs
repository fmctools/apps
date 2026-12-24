//! workout: live heart rate with its zone, elapsed time and, on an outdoor run, distance and pace from the watch's
//! own GPS. Start, pause, resume and end with the crown; a summary at the end; a buzz when the zone changes.
//!
//! - Setup: Run outside, Indoor, the age (the crown sets it; zones come from 220 minus age) and the unit. It opens
//!   with no row selected: the first crown turn selects one, a press before that leaves.
//! - Running: crown press pauses, and so does a popup until it closes. The back swipe does nothing while a workout
//!   runs or is paused.
//! - Paused: the crown picks Resume or End, a press confirms (or tap one).
//! - Summary: time, distance, average pace, average and maximum heart rate, time in each zone.
//!
//! The model is in `workout.rs`, the text in `fmt.rs`, the screens in `view.rs`, all host-tested. Heart rate and
//! positions stay in RAM; storage holds the age and the unit only.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod fmt;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod workout;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::press::Press;
    use crate::view::{hit, setup_press, setup_turn, Frame, Gps, Hit, Screen, SetupPress, View, NO_FOCUS};
    use crate::workout::{max_hr, setup_idle, Phase, Sample, Settings, Workout, SETUP_SENSOR_MS, STORE_LEN};
    use cmf_wp2_app::{Api, BUTTON, CROWN, FROM_SWIPE, GPS, HEART, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, DONE, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Redraw at least this often while a workout runs (the clock).
    const TICK_MS: u32 = 1_000;
    /// Into a higher zone: two short pulses. Into a lower one: one longer pulse.
    const ZONE_UP: Pattern = Pattern::new(&[(900, 70), (0, 90), (900, 70), (0, 0)]);
    const ZONE_DOWN: Pattern = Pattern::new(&[(900, 220), (0, 0)]);

    struct App {
        api: &'static Api,
        settings: Settings,
        screen: Screen,
        workout: Option<Workout>,
        gps: Gps,
        motor: Motor,
        /// The heart-rate sensor is on.
        heart: bool,
        /// The last touch or crown input, for [`setup_idle`].
        input_at: u32,
    }

    impl App {
        fn save(&self) {
            self.api.save(&self.settings.encode());
        }

        fn heart_on(&mut self, on: bool) {
            if self.heart != on {
                self.heart = on;
                self.api.heart_rate(on);
            }
        }

        /// A touch or crown input: on setup it turns the sensor back on after [`setup_idle`] turned it off.
        fn input(&mut self, now: u32) {
            self.input_at = now;
            if matches!(self.screen, Screen::Setup { .. }) {
                self.heart_on(true);
            }
        }

        fn start(&mut self, outdoor: bool, now: u32) {
            self.heart_on(true);
            self.workout = Some(Workout::start(outdoor, max_hr(self.settings.age), now));
            self.gps = match (outdoor, outdoor && self.api.gps(true) == 0) {
                (false, _) => Gps::Off,
                (true, true) => Gps::Waiting,
                (true, false) => Gps::Unavailable,
            };
            self.go(Screen::Running);
            self.motor.play(DONE);
        }

        fn go(&mut self, screen: Screen) {
            // the back swipe leaves the app from setup and the summary, never in the middle of a workout
            self.api.swipe_back(!matches!(screen, Screen::Running | Screen::Paused { .. }));
            self.screen = screen;
        }

        fn pause(&mut self, now: u32) {
            if let Some(w) = self.workout.as_mut() {
                w.pause(now);
            }
            self.motor.play(TICK);
            self.go(Screen::Paused { end: false });
        }

        fn resume(&mut self, now: u32) {
            if let Some(w) = self.workout.as_mut() {
                w.resume(now);
            }
            self.motor.play(TICK);
            self.go(Screen::Running);
        }

        fn end(&mut self, now: u32) {
            if let Some(w) = self.workout.as_mut() {
                w.end(now);
            }
            self.api.gps(false);
            self.heart_on(false);
            self.motor.play(DONE);
            self.go(Screen::Summary);
        }

        /// Activates the setup row `r`.
        fn row(&mut self, r: u8, now: u32) {
            match r {
                0 => self.start(true, now),
                1 => self.start(false, now),
                2 => {
                    self.motor.play(TICK);
                    self.go(Screen::Setup { focus: 2, editing: true });
                }
                _ => {
                    self.settings.miles = !self.settings.miles;
                    self.save();
                    self.motor.play(TICK);
                    self.go(Screen::Setup { focus: 3, editing: false });
                }
            }
        }

        /// Crown press (or the back swipe where it reaches the app). `false`: leave the app.
        fn press(&mut self, swipe: bool, now: u32) -> bool {
            match self.screen {
                Screen::Setup { focus: 2, editing: true } => {
                    self.save();
                    self.go(Screen::Setup { focus: 2, editing: false });
                }
                Screen::Setup { .. } | Screen::NoHeart | Screen::Summary if swipe => return false,
                Screen::Setup { focus, .. } => match setup_press(focus) {
                    SetupPress::Leave => return false,
                    SetupPress::Row(r) => self.row(r, now),
                },
                Screen::NoHeart | Screen::Summary => return false,
                Screen::Running => self.pause(now),
                Screen::Paused { end: false } => self.resume(now),
                Screen::Paused { end: true } => self.end(now),
            }
            true
        }

        fn crown(&mut self, delta: i32) {
            match self.screen {
                Screen::Setup { focus: 2, editing: true } => {
                    self.settings.turn_age(delta);
                    self.go(Screen::Setup { focus: 2, editing: true });
                }
                Screen::Setup { focus, editing: false } => {
                    self.go(Screen::Setup { focus: setup_turn(focus, delta), editing: false });
                }
                Screen::Paused { end } => {
                    let e = if delta > 0 { true } else if delta < 0 { false } else { end };
                    self.go(Screen::Paused { end: e });
                }
                _ => {}
            }
        }

        /// A tap. `false`: leave the app.
        fn tap(&mut self, x: i32, y: i32, now: u32) -> bool {
            match (self.screen, hit(self.screen, x, y)) {
                (Screen::Setup { focus: 2, editing: true }, Some(Hit::Row(2))) => {
                    self.save();
                    self.go(Screen::Setup { focus: 2, editing: false });
                }
                (Screen::Setup { .. }, Some(Hit::Row(r))) => self.row(r, now),
                (_, Some(Hit::Resume)) => self.resume(now),
                (_, Some(Hit::End)) => self.end(now),
                (_, Some(Hit::Done)) => return false,
                _ => {}
            }
            true
        }

        fn quit(&mut self) -> i32 {
            self.motor.off();
            self.api.gps(false);
            self.heart_on(false);
            0
        }
    }

    fn load(api: &Api) -> Settings {
        let mut buf = [0u8; 16];
        let n = api.load(&mut buf);
        if n as usize == STORE_LEN {
            if let Some(s) = Settings::decode(&buf[..STORE_LEN]) {
                return s;
            }
        }
        Settings::default()
    }

    fn main(api: &'static Api) -> i32 {
        api.own_back(true);
        // the sensor starts now: a reading needs a few seconds with the panel lit, so it is there by Start
        let heart = api.heart_rate(true) == 0;
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe is no tap
        api.touch_moves(true);
        let mut app = App {
            api,
            settings: load(api),
            screen: Screen::NoHeart,
            workout: None,
            gps: Gps::Off,
            motor: Motor::new(api),
            heart,
            input_at: api.now(),
        };
        app.go(if heart { Screen::Setup { focus: NO_FOCUS, editing: false } } else { Screen::NoHeart });
        let mut view = View::default();
        let mut paused = false;
        let mut press = Press::default();

        loop {
            let now = api.now();
            if let Some(w) = app.workout.as_mut() {
                w.clock(now);
                if w.outdoor && app.gps != Gps::Unavailable {
                    app.gps = if w.track.has_fix(now) { Gps::Fix } else { Gps::Waiting };
                }
            }
            app.motor.update();
            if !paused {
                let f = Frame { settings: app.settings, workout: app.workout.as_ref(), gps: app.gps, now };
                let mut screen = api;
                if view.draw(&mut screen, app.screen, &f) {
                    api.show();
                }
            }
            let running = app.workout.as_ref().is_some_and(|w| w.phase == Phase::Running);
            let mut wait = if running && !paused { TICK_MS } else { u32::MAX };
            if app.heart && matches!(app.screen, Screen::Setup { .. }) {
                if setup_idle(app.input_at, now) {
                    app.heart_on(false);
                } else {
                    wait = wait.min(SETUP_SENSOR_MS - now.wrapping_sub(app.input_at));
                }
            }
            if let Some(m) = app.motor.wait() {
                wait = wait.min(m);
            }
            let Some(e) = api.event(wait) else { continue };
            let now = api.now();
            let go_on = match e.kind {
                HEART => {
                    if let Some(w) = app.workout.as_mut() {
                        if let Some((from, to)) = w.heart(e.x != 0, e.delta.max(0) as u32, now) {
                            app.motor.play(if to > from { ZONE_UP } else { ZONE_DOWN });
                        }
                    }
                    true
                }
                GPS => {
                    if let (Some(w), Some(f)) = (app.workout.as_mut(), api.gps_fix()) {
                        w.gps(Sample { lat_e7: f.lat_e7, lon_e7: f.lon_e7, ms: f.ms, fix: f.fix, sats: f.sats });
                    }
                    true
                }
                BUTTON => {
                    press.cancel();
                    app.input(now);
                    app.press(e.x == FROM_SWIPE, now)
                }
                CROWN => {
                    app.input(now);
                    app.crown(e.delta.into());
                    true
                }
                TOUCH_DOWN => {
                    app.input(now);
                    press.down(e.x.into(), e.y.into());
                    true
                }
                TOUCH_MOVE => {
                    press.moved(e.x.into(), e.y.into());
                    true
                }
                TOUCH_UP => match press.up(e.x.into(), e.y.into()) {
                    Some((x, y)) => app.tap(x, y, now),
                    None => true,
                },
                PAUSE => {
                    // a popup over the app: the loader stops the sensors until RESUME; the workout pauses with them
                    // and goes on when the popup goes, unless the user paused it
                    press.cancel();
                    app.motor.off();
                    if app.workout.as_mut().is_some_and(|w| w.popup(now)) {
                        app.go(Screen::Paused { end: false });
                    }
                    paused = true;
                    true
                }
                RESUME => {
                    paused = false;
                    if app.workout.as_mut().is_some_and(|w| w.popup_gone(now)) {
                        app.go(Screen::Running);
                    }
                    view.invalidate();
                    true
                }
                _ => true,
            };
            if !go_on {
                return app.quit();
            }
        }
    }
}
