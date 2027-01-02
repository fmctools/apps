//! phone-charge: the paired phone's battery percent and whether it is plugged in, from FMC Companion
//! (`phone.battery`). The watch itself cannot read the phone's battery.
//!
//! - From the Apps menu: the charge screen. BUTTON exits.
//! - As the page next to the watch face (`PAGE`): the same screen, one swipe from the face. BUTTON does not exit.
//! - The card left of the face (`WIDGET`): "Телефон" or "Phone" and the last percent with the charging line.
//!
//! The SDK cannot read the watch or phone language. The screen starts in Russian; a tap switches to English
//! and back. The choice is saved with the last battery reading.
//!
//! While the screen is shown the watch asks the phone every 5 s and keeps the last answer, so it opens
//! at once without the phone. The phone answers only the running app: a closed app cannot refresh.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

cmf_look::glyph_slots!(0);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{BLOB_MAX, Got, Model};
    use crate::view::View;
    use cmf_look::{self as look, Batch, Taps};
    use cmf_wp2_app::{Api, BUTTON, LV, MESSAGE, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// Hold the panel this long after open or RESUME so a charge can be watched, then let it sleep.
    const KEEP_ON_MS: u32 = 60_000;

    static mut STORE: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut MODEL: Model = Model::new();

    struct App {
        api: &'static Api,
        lv: cmf_look::Lv,
        b: Batch,
        model: &'static mut Model,
        view: View,
        shown: (Option<u8>, bool, crate::model::Status, bool, bool),
        widget: [u8; 40],
        widget_len: usize,
        keep_until: u32,
    }

    impl App {
        fn key(&self) -> (Option<u8>, bool, crate::model::Status, bool, bool) {
            (self.model.level, self.model.plugged, self.model.status, self.model.silent(), self.model.english)
        }

        fn draw(&mut self) {
            if self.key() == self.shown {
                return;
            }
            if self.view.update(&mut self.b, self.model).is_err() || self.b.submit(&self.lv).is_err() {
                self.b.clear();
            }
            self.shown = self.key();
        }

        fn save(&mut self) {
            let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
            let n = self.model.save(blob);
            if n > 0 {
                self.api.save(&blob[..n]);
            }
        }

        fn card(&mut self) {
            let mut buf = [0u8; 40];
            let value = self.model.widget_value(&mut buf);
            let bytes = value.as_bytes();
            if bytes == &self.widget[..self.widget_len] {
                return;
            }
            self.widget[..bytes.len()].copy_from_slice(bytes);
            self.widget_len = bytes.len();
            self.api.widget(self.model.widget_title(), value);
        }

        fn poll(&mut self) {
            if let Some(req) = self.model.poll(self.api.now()) {
                self.api.send(&req);
            }
        }

        fn message(&mut self, m: &[u8]) {
            match self.model.reply(m, self.api.now()) {
                Got::Nothing => {}
                Got::Changed => self.draw(),
                Got::Saved => {
                    self.save();
                    self.draw();
                    self.card();
                }
            }
        }

        fn hold_screen(&mut self) {
            self.keep_until = self.api.now().wrapping_add(KEEP_ON_MS);
            self.api.keep_screen_on(true);
        }

        fn maybe_release_screen(&mut self) {
            if (self.api.now().wrapping_sub(self.keep_until) as i32) >= 0 {
                self.api.keep_screen_on(false);
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let model = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
        let n = api.load(blob);
        if n > 0 {
            model.load(&blob[..n as usize]);
        }
        model.ask_now(api.now());
        let accent = look::accent(api);
        let Ok(view) = View::new(&mut b, model, accent) else { return 2 };
        if b.submit(&lv).is_err() {
            return 3;
        }
        let mut app = App {
            api,
            lv,
            b,
            model,
            view,
            shown: (None, false, crate::model::Status::Waiting, false, false),
            widget: [0; 40],
            widget_len: 0,
            keep_until: 0,
        };
        app.shown = app.key();
        app.card();
        app.hold_screen();
        let on_page = api.on_page();
        let mut taps = Taps::new();
        let mut paused = false;
        let mut msg = [0u8; MSG_MAX];
        loop {
            if !paused {
                app.poll();
                app.maybe_release_screen();
                if app.model.silent() {
                    app.draw();
                }
            }
            let wait = if paused {
                u32::MAX
            } else {
                app.model.wait(api.now()).min(1_000)
            };
            let Some(e) = api.event(wait) else { continue };
            match e.kind {
                BUTTON if !on_page => break,
                BUTTON => taps.cancel(),
                PAUSE => {
                    taps.cancel();
                    paused = true;
                    api.keep_screen_on(false);
                }
                RESUME => {
                    paused = false;
                    app.model.ask_now(api.now());
                    app.hold_screen();
                    app.draw();
                }
                MESSAGE => {
                    while let Some(m) = api.recv(&mut msg) {
                        app.message(m);
                    }
                }
                LV if !paused => {
                    if taps.event(&e, api.now()).is_some_and(|hit| app.view.hit(hit)) {
                        app.model.toggle_language();
                        app.save();
                        app.widget_len = 0;
                        app.draw();
                        app.card();
                    }
                }
                _ => {}
            }
        }
        api.keep_screen_on(false);
        0
    }
}
