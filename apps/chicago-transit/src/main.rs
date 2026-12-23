//! chicago-transit: the next L trains and buses where the watch is, from the CTA's Train Tracker, Bus Tracker and
//! Customer Alerts APIs through FMC Companion's `http.get`. It opens on the stop the watch is at: a saved stop
//! within a short walk, else the stops the GPS finds around it, else the first saved stop; the other stops and the
//! lines' alerts are a swipe away. The phone adds the API keys (`settings.html` keeps them there). With a walk time
//! on a saved stop the watch buzzes when it's time to leave; it buzzes too when a line runs into trouble while the
//! app is open. Next to the face it shows that one stop, and the widget card the next trains' clock times.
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

// no kit glyph images: the cards draw their own shapes
cmf_look::glyph_slots!(0);

#[cfg(target_os = "none")]
mod device {
    use crate::app::{App, Which};
    use crate::ui::{self, Action, Gps, Page, Picked, Screen, Spec};
    use cmf_look::Taps;
    use cmf_wp2_app::lv::Batch;
    use cmf_wp2_app::{Api, BUTTON, GPS, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::PAGE | cmf_wp2_app::WIDGET);

    /// How often the minutes on screen count down.
    const TICK_MS: u32 = 5_000;
    /// The app picks the page to open on until the user swipes or taps, or this long after opening: a GPS fix that
    /// comes later doesn't move the page under the user's eyes.
    const PICK_MS: u32 = 30_000;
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

    /// The GPS on, and the stops around found again on its next fix.
    fn gps_on(api: &Api, app: &mut App) -> Gps {
        app.near_on(true);
        if api.gps(true) == 0 { Gps::On } else { Gps::Off }
    }

    /// The widget card: the first saved stop's next trains, written once, as the app goes (a write to NAND).
    fn widget(api: &Api, app: &App) {
        let Some(t) = api.time() else { return };
        if let Some((title, value)) = ui::widget(app, 0, api.now(), t.hour, t.minute) {
            api.widget(title.as_str(), value.as_str());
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
        if ui::theme(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 2;
        }
        // SAFETY: `main` runs once per load of the image, on one thread, and these are the only references.
        let (app, screen, spec) =
            unsafe { (&mut *core::ptr::addr_of_mut!(APP), &mut *core::ptr::addr_of_mut!(SCREEN), &mut *core::ptr::addr_of_mut!(SPEC)) };
        let single = api.on_page();
        // the Watch 3 Pro's loader draws no time over an app: the pages show it, as the stock screens do
        let clock = cmf_wp2_app::accent::Accent::open(api).and_then(|a| a.face()).is_ok_and(|f| f.model == 1);
        screen.setup(single, clock);
        let mut accent = cmf_look::accent(api);
        let mut gps = gps_on(api, app);
        let mut picked = Picked { near: Which::Station(0), alert: None };
        let mut at = 0usize;
        let mut picking = Some(api.now());
        let mut paused = false;
        let mut taps = Taps::new();
        let mut buzz = Buzz { step: BUZZ.len(), at: 0 };
        let mut msg = [0u8; MSG_MAX];
        app.refresh(api.now());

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
                let (pages, n) = ui::pages(app);
                let pages = &pages[..n];
                if picking.is_some_and(|t| now.wrapping_sub(t) > PICK_MS) {
                    picking = None;
                }
                let before = at;
                if picking.is_some() {
                    at = ui::start(app, pages, !single);
                }
                at = at.min(n - 1);
                if let Some(near) = ui::near_pick(app, picked.near) {
                    picked.near = near;
                }
                app.focus = pages[at].focus(picked.near);
                if draw(&mut b, &lv, api, app, screen, spec, pages, at, before, gps, picked, accent).is_err() {
                    buzz.stop(api);
                    api.gps(false);
                    return 3; // the SDK's handles no longer match the loader's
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
                    taps.cancel();
                    buzz.stop(api);
                    api.gps(false);
                    widget(api, app);
                    return 0;
                }
                PAUSE => {
                    paused = true;
                    taps.cancel();
                    buzz.stop(api);
                    api.gps(false);
                    widget(api, app);
                }
                RESUME => {
                    paused = false;
                    taps.cancel();
                    accent = cmf_look::accent(api);
                    gps = gps_on(api, app);
                    if single {
                        picking = Some(api.now());
                    }
                    app.resume(api.now());
                }
                GPS => {
                    if let Some(f) = api.gps_fix().filter(|f| f.fix > 0) {
                        app.position(f.lat_e7 / 100, f.lon_e7 / 100, api.now());
                    }
                }
                _ if paused => {}
                _ => {
                    if let Some(i) = screen.settled(&e) {
                        if i != at {
                            taps.cancel();
                            picking = None;
                            at = i;
                            app.refresh(api.now());
                        }
                    } else if let Some(obj) = taps.event(&e, api.now()) {
                        picking = None;
                        let (pages, n) = ui::pages(app);
                        tap(&mut b, &lv, api, app, screen, &pages[..n], &mut at, &mut picked, screen.action(obj));
                    }
                }
            }
        }
    }

    /// What a tap on a card does.
    #[allow(clippy::too_many_arguments)]
    fn tap(b: &mut Batch, lv: &cmf_wp2_app::lv::Lv, api: &Api, app: &mut App, screen: &mut Screen, pages: &[Page], at: &mut usize, picked: &mut Picked, action: Action) {
        let now = api.now();
        match action {
            Action::None => {}
            Action::Refresh => app.refresh(now),
            Action::Select(w) => {
                picked.near = w;
                // built again from the top, the stop picked under the title
                let _ = screen.reset_page(b, lv, *at);
                app.focus = Page::Near.focus(w);
                app.refresh(now);
            }
            Action::Save => app.save_near(picked.near, now),
            Action::Open(k) => {
                picked.alert = if picked.alert == Some(k) { None } else { Some(k) };
                app.refresh(now);
            }
            Action::Alert(k) => {
                picked.alert = Some(k);
                if let Some(i) = pages.iter().position(|p| *p == Page::Alerts) {
                    *at = i;
                    let _ = screen.go(b, lv, i);
                }
                app.focus = Page::Alerts.focus(picked.near);
                app.refresh(now);
            }
        }
    }

    /// The pages around `at` drawn as they are now, and the time on them.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        b: &mut Batch,
        lv: &cmf_wp2_app::lv::Lv,
        api: &Api,
        app: &App,
        screen: &mut Screen,
        spec: &mut Spec,
        pages: &[Page],
        at: usize,
        before: usize,
        gps: Gps,
        picked: Picked,
        accent: i32,
    ) -> Result<(), cmf_wp2_app::lv::LvError> {
        let now = api.now();
        if !screen.layout(b, lv, pages, at)? && at != before {
            screen.go(b, lv, at)?;
        }
        if let Some(t) = api.time() {
            screen.time(b, lv, ui::clock_text(t.hour, t.minute).as_str())?;
        }
        let shown = screen.shown(pages, at);
        screen.keep_near(b, lv, shown.1)?;
        for (i, page) in shown.0.iter().enumerate() {
            if let Some(page) = page {
                ui::spec(app, *page, gps, picked, now, spec);
                screen.show(b, lv, i, spec, accent)?;
            }
        }
        Ok(())
    }
}
