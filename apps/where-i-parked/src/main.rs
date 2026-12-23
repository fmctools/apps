#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod clock;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod nav;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::clock::Date;
    use crate::model::{BLOB_LEN, Model, Tap};
    use crate::nav::{LastFix, Pos, Track};
    use crate::press::Press;
    use crate::view::{Gps, Screen, frame, on_button, screen};
    use cmf_wp2_app::{Api, BUTTON, CROWN, GPS, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use companion_rpc::clock::Fetch;
    use cmf_wp2_ui::haptic::{DONE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// The "ago" line moves on once a minute.
    const TICK_MS: u32 = 60_000;
    /// The level is saved once the crown has been still this long.
    const SETTLE_MS: u32 = 1000;
    /// "Replace?" goes away by itself after this long.
    const ASK_MS: u32 = 4000;

    fn now_local(api: &Api) -> (Date, u16) {
        api.time().map_or((Date::NONE, 0), |t| {
            (Date { year: t.year, month: t.month, day: t.day }, u16::from(t.hour) * 60 + u16::from(t.minute))
        })
    }

    struct App {
        api: &'static Api,
        m: Model,
        gps_ok: bool,
        /// Where the watch is now: forgotten when the fix is lost or the readings stop.
        last_fix: LastFix,
        track: Track,
        shown: Option<Screen>,
        motor: Motor,
        /// When the level was last turned, while it is not saved yet.
        turned: Option<u32>,
        asked: Option<u32>,
        /// 12 or 24 hours, from the app's settings on the phone.
        clock: Fetch,
        ids: u8,
    }

    impl App {
        fn gps(&self) -> Gps {
            match (self.gps_ok, self.last_fix.current(self.api.now())) {
                (false, _) => Gps::Off,
                (true, None) => Gps::Searching,
                (true, Some(p)) => Gps::Fix(p),
            }
        }

        fn screen(&self) -> Screen {
            let (date, minute) = now_local(self.api);
            screen(&self.m, date, minute, self.gps(), self.track.course(self.api.now()))
        }

        /// Draws only when something on the screen changed, unless `force`.
        fn draw(&mut self, force: bool) {
            let s = self.screen();
            if force || self.shown != Some(s) {
                let mut surface = self.api;
                frame(&mut surface, &s);
                self.api.show();
                self.shown = Some(s);
            }
        }

        fn save(&mut self) {
            let mut blob = [0u8; BLOB_LEN];
            let n = self.m.save(&mut blob);
            self.api.save(&blob[..n]);
            self.turned = None;
        }

        fn read_fix(&mut self) {
            let Some(f) = self.api.gps_fix() else {
                self.last_fix.clear();
                return;
            };
            // a reading without a fix forgets the position: the last good one may be outside the garage
            let Some(at) = self.last_fix.reading(f.fix, Pos { lat_e7: f.lat_e7, lon_e7: f.lon_e7 }, f.ms) else { return };
            self.track.update(at, self.api.now());
            if self.m.fix(at) {
                self.save();
                self.motor.play(DONE);
            }
        }

        fn wait(&self) -> u32 {
            let now = self.api.now();
            let left = |at: Option<u32>, ms: u32| at.map_or(u32::MAX, |t| ms.saturating_sub(now.wrapping_sub(t)));
            // wakes when the position gets too old, so the screen stops showing the way from it
            TICK_MS
                .min(left(self.turned, SETTLE_MS))
                .min(left(self.asked, ASK_MS))
                .min(self.last_fix.expires_in(now).unwrap_or(u32::MAX))
                .min(self.motor.wait().unwrap_or(u32::MAX))
                .min(self.clock.wait(now))
        }

        /// Asks the phone for the clock when due.
        fn poll(&mut self) {
            if let Some(req) = self.clock.due(self.api.now(), &mut self.ids) {
                self.api.send(req.as_bytes());
            }
        }

        /// Messages from the phone: the clock's answer. Without a spot there is no time to show and nothing to save.
        fn messages(&mut self) {
            let mut buf = [0u8; MSG_MAX];
            let mut changed = false;
            while let Some(msg) = self.api.recv(&mut buf) {
                if let Some(choice) = self.clock.take(msg) {
                    changed |= core::mem::replace(&mut self.m.clock, choice) != choice;
                }
            }
            if changed && self.m.spot.is_some() {
                self.save();
                self.draw(false);
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut m = Model::new();
        let mut blob = [0u8; BLOB_LEN];
        let n = api.load(&mut blob);
        if n > 0 {
            m.load(&blob[..n as usize]);
        }
        let gps_ok = api.gps(true) == 0;
        let mut app = App {
            api,
            m,
            gps_ok,
            last_fix: LastFix::default(),
            track: Track::default(),
            shown: None,
            motor: Motor::new(api),
            turned: None,
            asked: None,
            clock: Fetch::new(),
            ids: 0,
        };
        app.clock.start(api.now());
        // a tap acts when the finger lifts without moving, so the first touch of a back swipe parks nothing
        api.touch_moves(true);
        let mut press = Press::default();
        let mut paused = false;
        app.draw(true);
        loop {
            app.motor.update();
            if !paused {
                app.poll();
            }
            let wait = if paused { u32::MAX } else { app.wait() };
            let Some(e) = api.event(wait) else {
                let now = api.now();
                if app.turned.is_some_and(|t| now.wrapping_sub(t) >= SETTLE_MS) {
                    app.save();
                }
                if app.asked.is_some_and(|t| now.wrapping_sub(t) >= ASK_MS) {
                    app.asked = None;
                    app.m.asking = false;
                }
                if !paused {
                    app.draw(false);
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    if app.turned.is_some() {
                        app.save();
                    }
                    api.gps(false);
                    return 0;
                }
                PAUSE => {
                    press.cancel();
                    app.motor.off();
                    if app.turned.is_some() {
                        app.save();
                    }
                    app.m.asking = false;
                    app.asked = None;
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    // the loader turned the GPS off while paused: the old fix and the way you walked are stale
                    app.last_fix.clear();
                    app.track.clear();
                    app.clock.start(api.now());
                    app.draw(true);
                }
                MESSAGE => app.messages(),
                GPS if !paused => {
                    app.read_fix();
                    app.draw(false);
                }
                TOUCH_DOWN if !paused => press.down(e.x.into(), e.y.into()),
                TOUCH_MOVE => press.moved(e.x.into(), e.y.into()),
                TOUCH_UP if !paused => {
                    let Some((x, y)) = press.up(e.x.into(), e.y.into()) else { continue };
                    let shown = app.screen();
                    let (date, minute) = now_local(api);
                    let hit = on_button(&shown, x, y);
                    match app.m.tap(hit, date, minute, app.last_fix.current(api.now()), app.gps_ok) {
                        Tap::Parked => {
                            app.asked = None;
                            app.save();
                            app.motor.play(if app.m.waiting { TICK } else { DONE });
                        }
                        Tap::Asked => app.asked = Some(api.now()),
                        Tap::Cancelled => app.asked = None,
                        Tap::Nothing => continue,
                    }
                    app.draw(false);
                }
                CROWN if !paused => {
                    app.asked = None;
                    if app.m.turn(i32::from(e.delta)) {
                        app.turned = Some(api.now());
                    }
                    app.draw(false);
                }
                _ => {}
            }
        }
    }
}
