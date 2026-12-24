//! backtrack: drops GPS points while you walk and points the way back to the start, on the watch's own GPS.
//!
//! - Trail screen: GPS status, distance walked, points, distance to the start; Back, Clear (confirmed) and the unit.
//! - Back screen (a crown turn or Back): an arrow to the start, or back along the trail point by point (Retrace),
//!   and the distance. Recording goes on underneath: the trail is the whole walk.
//! - Arriving within 20 m of the start after having been 50 m away buzzes three times; each retrace point reached
//!   gives a short double tick.
//!
//! The watch has no compass: the arrow is aimed by the direction of travel from successive fixes, so it needs you
//! to walk. Standing still it shows the start's compass point instead. The maths is in `geo.rs` and `trail.rs`, the
//! screens in `view.rs`, all host-tested. Points are saved to the app's storage blob (at most 4096 bytes), so
//! closing the app or a restart keeps the trail; nothing is logged or sent.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod fmt;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod geo;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod trail;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::geo::{bearing, distance_m, Pos};
    use crate::press::Press;
    use crate::trail::{Cue, Fix, Guide, Reopen, SaveGate, Tracker, Trail};
    use crate::view::{Action, Frame, Screen, Target, View};
    use cmf_wp2_app::{Api, BUTTON, CROWN, GPS, PAUSE, RESUME, STORE_MAX, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, DOUBLE, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Redraw at least this often, even without GPS events (the status turns "lost").
    const TICK_MS: u32 = 1_000;
    /// Back at the start: three long pulses, felt through a sleeve.
    const HOME: Pattern = Pattern::new(&[(1000, 400), (0, 160), (1000, 400), (0, 160), (1000, 400), (0, 0)]);

    // 4 KiB each: too big for the 8 KiB stack
    static mut TRAIL: Trail = Trail::new();
    static mut BLOB: [u8; STORE_MAX] = [0; STORE_MAX];

    struct App {
        api: &'static Api,
        trail: &'static mut Trail,
        blob: &'static mut [u8; STORE_MAX],
        tracker: Tracker,
        guide: Guide,
        gate: SaveGate,
        imperial: bool,
    }

    impl App {
        fn save(&mut self) {
            let n = self.trail.encode(self.guide.mode, self.imperial, &mut self.blob[..]);
            if self.api.save(&self.blob[..n]) == 0 {
                self.gate.saved();
            } else {
                // the points stay in the trail and unsaved; the gate waits before the next try
                self.gate.failed(self.api.now());
            }
        }

        fn load(&mut self) {
            let n = self.api.load(&mut self.blob[..]);
            if n > 0
                && (n as usize) <= self.blob.len()
                && let Some((mode, imperial)) = self.trail.decode(&self.blob[..n as usize])
            {
                self.guide.mode = mode;
                self.imperial = imperial;
            }
        }

        fn frame(&self, available: bool, now: u32) -> Frame {
            let here = self.tracker.here(now);
            let target = self.guide.target(self.trail).map(|(idx, p)| {
                let (dist_m, b) = here.map_or((0, 0), |h: Pos| (distance_m(h, p), bearing(h, p)));
                Target { dist_m, bearing: b, idx, len: self.trail.len() }
            });
            Frame {
                available,
                gps: self.tracker.gps(now),
                points: self.trail.len(),
                walked_m: self.trail.walked_m(),
                to_start_m: here.zip(self.trail.start()).map(|(h, s)| distance_m(h, s)),
                target,
                course: self.tracker.course(now),
                mode: self.guide.mode,
                home: self.guide.home,
                imperial: self.imperial,
            }
        }
    }

    /// Adds a recordable fix to the trail and moves the guide on.
    fn record(app: &mut App, p: Pos, back: bool, motor: &mut Motor, now: u32) {
        let spacing = app.trail.spacing_m;
        if app.trail.offer(p) {
            if app.trail.spacing_m != spacing {
                app.guide.thinned();
            }
            app.gate.changed(now);
        }
        match app.guide.update(app.trail, p, back) {
            Cue::Home => motor.play(HOME),
            Cue::Step => motor.play(DOUBLE),
            Cue::None => {}
        }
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
        // SAFETY: main runs once, on the app's only thread; these are its only references
        let (trail, blob) = unsafe { (&mut *(&raw mut TRAIL), &mut *(&raw mut BLOB)) };
        let mut app =
            App { api, trail, blob, tracker: Tracker::default(), guide: Guide::default(), gate: SaveGate::default(), imperial: false };
        app.load();
        // 0 on a loader with GPS; anything else (-95, or -22 / -19 on older loaders) leaves only a message
        let available = api.gps(true) == 0;
        let mut view = View::new();
        let mut motor = Motor::new(api);
        let mut screen = api;
        let mut reopen = Reopen::default();
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe presses nothing
        api.touch_moves(true);
        let mut press = Press::default();

        loop {
            let now = api.now();
            if app.gate.due(now) {
                app.save();
            }
            motor.update();
            if view.draw(&mut screen, &app.frame(available, now)) {
                api.show();
            }
            let wait = motor.wait().map_or(TICK_MS, |w| w.min(TICK_MS));
            let Some(e) = api.event(wait) else { continue };
            let now = api.now();
            let action = match e.kind {
                BUTTON => break,
                GPS => {
                    let back = view.screen == Screen::Back;
                    let fix = api.gps_fix().map(|f| Fix { pos: Pos::new(f.lat_e7, f.lon_e7), ms: f.ms, fix: f.fix, sats: f.sats });
                    if let Some(p) = fix.and_then(|f| app.tracker.feed(f)) {
                        match reopen.fix(app.trail, p) {
                            Some(p) => record(&mut app, p, back, &mut motor, now),
                            None if view.screen != Screen::NewWalk => {
                                motor.play(TICK);
                                view.go(Screen::NewWalk);
                            }
                            None => {}
                        }
                    }
                    Action::None
                }
                PAUSE => {
                    press.cancel();
                    motor.off();
                    if app.gate.pending() {
                        app.save();
                    }
                    if !paused(api) {
                        return 0; // saved already; the loader turns the GPS off
                    }
                    app.tracker.gap(); // the GPS was off: the next fix may be far from the last
                    view.invalidate();
                    Action::None
                }
                RESUME => {
                    view.invalidate();
                    Action::None
                }
                TOUCH_DOWN => {
                    press.down(e.x.into(), e.y.into());
                    Action::None
                }
                TOUCH_MOVE => {
                    press.moved(e.x.into(), e.y.into());
                    Action::None
                }
                TOUCH_UP => match press.up(e.x.into(), e.y.into()) {
                    Some((x, y)) => view.tap(x, y, &app.frame(available, now)),
                    None => Action::None,
                },
                CROWN if available => view.crown(),
                _ => Action::None,
            };
            match action {
                Action::None => {}
                Action::Show(s) => {
                    motor.play(TICK);
                    if s == Screen::Back {
                        app.guide.restart(app.trail);
                    }
                    view.go(s);
                }
                Action::Units => {
                    motor.play(TICK);
                    app.imperial = !app.imperial;
                    app.save();
                }
                Action::Mode(m) => {
                    motor.play(TICK);
                    app.guide.set_mode(m, app.trail);
                    app.save();
                }
                Action::NewWalk(new) => {
                    motor.play(TICK);
                    if new {
                        app.trail.clear();
                        app.guide.clear();
                    }
                    if let Some(p) = reopen.answer() {
                        record(&mut app, p, false, &mut motor, now);
                    }
                    app.save();
                    view.go(Screen::Trail);
                }
                Action::Clear => {
                    motor.play(TICK);
                    app.trail.clear();
                    app.guide.clear();
                    app.save();
                    view.go(Screen::Trail);
                }
            }
        }

        motor.off();
        api.gps(false);
        if app.gate.pending() {
            app.save();
        }
        0
    }
}
