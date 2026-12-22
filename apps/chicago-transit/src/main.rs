//! chicago-transit: the next L trains and buses at the user's saved stops, the stops near the watch by GPS, and the
//! routes' service alerts, from the CTA's Train Tracker, Bus Tracker and Customer Alerts APIs through FMC Companion's
//! `http.get`. The phone adds the API keys (`settings.html` keeps them there). With a walk time on a saved stop the
//! watch buzzes when it's time to leave; it buzzes too when a route runs into trouble while the app is open.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[macro_use]
mod text;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod app;
#[cfg(test)]
mod app_tests;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod config;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod cta;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod json;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod places;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod ui;
#[cfg(test)]
mod ui_tests;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::app::{App, Saving, Which};
    use crate::ui::{self, Action, Gps, Screen, Spec, View};
    use cmf_wp2_app::lv::Batch;
    use cmf_wp2_app::{Api, BUTTON, GPS, LV, MSG_MAX, PAUSE, RESUME, accent};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::PAGE);

    /// How often the minutes on screen count down.
    const TICK_MS: u32 = 5_000;
    const HZ: u16 = 31;
    /// The buzz: three pulses, the last one long. (duty per mille, ms)
    const BUZZ: [(u16, u32); 6] = [(800, 200), (0, 150), (800, 200), (0, 150), (800, 450), (0, 0)];

    struct Buzz {
        step: usize,
        at: u32,
    }

    impl Buzz {
        fn start(&mut self, api: &Api) {
            self.step = 0;
            self.at = api.now();
            api.vibrate(BUZZ[0].0, HZ);
        }

        /// Next step when due; ms until the next one.
        fn run(&mut self, api: &Api) -> u32 {
            if self.step >= BUZZ.len() - 1 {
                return u32::MAX;
            }
            let now = api.now();
            let end = self.at.wrapping_add(BUZZ[self.step].1);
            if (now.wrapping_sub(end) as i32) < 0 {
                return end.wrapping_sub(now);
            }
            self.step += 1;
            self.at = now;
            api.vibrate(BUZZ[self.step].0, HZ);
            if self.step >= BUZZ.len() - 1 { u32::MAX } else { BUZZ[self.step].1 }
        }

        fn stop(&mut self, api: &Api) {
            self.step = BUZZ.len();
            api.vibrate(0, HZ);
        }
    }

    // 4 KiB of body and the screens' text: not on the 8 KiB stack
    static mut APP: App = App::new();
    static mut SCREEN: Screen = Screen::new();
    static mut SPEC: Spec = Spec::new();

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than ABI 1.2
        let Some(mut b) = Batch::new() else { return -1 };
        if ui::fonts(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        // SAFETY: `main` runs once per load of the image, on one thread, and these are the only references.
        let (app, screen, spec) =
            unsafe { (&mut *core::ptr::addr_of_mut!(APP), &mut *core::ptr::addr_of_mut!(SCREEN), &mut *core::ptr::addr_of_mut!(SPEC)) };
        let mut view = View::Home;
        let mut gps = Gps::On;
        let mut accent = accent::accent_or_stock(api);
        let mut paused = false;
        let mut buzz = Buzz { step: BUZZ.len(), at: 0 };
        let mut msg = [0u8; MSG_MAX];
        app.refresh(api.now());

        let go = |app: &mut App, view: &mut View, gps: &mut Gps, to: View| {
            if to.near() && !view.near() {
                *gps = if api.gps(true) == 0 { Gps::On } else { Gps::Off };
                app.near_on(true);
            } else if !to.near() && view.near() {
                api.gps(false);
                app.near_on(false);
            }
            if matches!(to, View::NearStation(_) | View::NearStop(_)) {
                app.saving = Saving::No;
            }
            *view = to;
            app.focus = to.focus();
            app.refresh(api.now());
        };

        loop {
            let now = api.now();
            if !paused {
                while let Some(m) = app.poll(now) {
                    // -11: the outbox is full, the rest next turn; -107 (no phone): the retry timer asks again
                    if api.send(m) == -11 {
                        break;
                    }
                    app.sent();
                }
                app.tick(now);
                if app.buzz {
                    app.buzz = false;
                    buzz.start(api);
                }
                ui::spec(app, view, gps, now, spec);
                if screen.show(&mut b, &lv, spec, accent).is_err() {
                    api.vibrate(0, HZ);
                    return 2; // the SDK's handles no longer match the loader's
                }
            }
            let wait = if paused { u32::MAX } else { app.wait(now).min(TICK_MS).min(buzz.run(api)) };
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages
            while let Some(r) = api.recv(&mut msg) {
                app.reply(r, api.now());
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON => {
                    buzz.stop(api);
                    api.gps(false);
                    return 0;
                }
                PAUSE => {
                    paused = true;
                    buzz.stop(api);
                }
                RESUME => {
                    paused = false;
                    accent = accent::accent_or_stock(api);
                    app.resume(api.now());
                }
                GPS if view.near() => {
                    if let Some(f) = api.gps_fix().filter(|f| f.fix > 0) {
                        app.position(f.lat_e7 / 100, f.lon_e7 / 100, api.now());
                    }
                }
                LV if !paused => match screen.action(&e) {
                    Action::Go(to) => {
                        let _ = screen.clear(&mut b, &lv);
                        go(app, &mut view, &mut gps, to);
                    }
                    Action::Back => {
                        let _ = screen.clear(&mut b, &lv);
                        let to = view.back();
                        go(app, &mut view, &mut gps, to);
                    }
                    Action::Refresh => app.refresh(api.now()),
                    Action::Save => match view {
                        View::NearStation(i) => app.save_near(Which::Station(i), api.now()),
                        View::NearStop(k) => app.save_near(Which::Stop(k), api.now()),
                        _ => {}
                    },
                    Action::None => {}
                },
                _ => {}
            }
        }
    }
}
