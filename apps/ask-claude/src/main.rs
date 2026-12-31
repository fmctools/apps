//! Ask Claude: hold the microphone (or tap it, and again to send), speak, and a short answer comes back in a few
//! seconds, written for the round screen. The phone does the work: FMC Companion turns the speech into text
//! (`audio.transcribe` on a `SpeechSession`, the phone's own recognizer) and sends the question to the Claude
//! Messages API (`http.request`, with the user's API key, which the settings page keeps on the phone). Follow up asks
//! again with the last exchange as context; the last ten questions and answers stay on the watch; the widget card
//! shows the last answer's first line.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod capture;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod claude;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod history;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod json;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod session;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod text;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod ui;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;

#[cfg(not(target_os = "none"))]
fn main() {}

// the error's alert
cmf_look::glyph_slots!(1);

#[cfg(target_os = "none")]
mod device {
    use crate::capture::Mic;
    use crate::history::{BLOB_MAX, History};
    use crate::session::{Session, Stage};
    use crate::text::{self, Buf};
    use crate::ui::{self, Action, Shown, Ui};
    use cmf_look::{Clock, Taps};
    use cmf_wp2_app::lv::{Batch, Lv, LvError, Obj};
    use cmf_wp2_app::{Api, BUTTON, LV, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET);

    /// LVGL's event codes on the microphone, besides the press and the click `Taps` reads.
    const LONG_PRESSED: i16 = 5;
    const RELEASED: i16 = 8;
    const LISTEN_FRAME_MS: u32 = 80;
    const THINK_STEP_MS: u32 = 100;
    /// The buzz that says the answer (or an error) is there: the wrist may be down by then.
    const BUZZ_MS: u32 = 60;
    const BUZZ_DUTY: u16 = 600;
    const BUZZ_HZ: u16 = 175;

    // the session's buffers (speech queue, request, answer) and the history: not on the 8 KiB stack
    static mut SESSION: Session = Session::new();
    static mut HISTORY: History = History::new();
    static mut UI: Ui = Ui::new();
    static mut MIC: Mic = Mic::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];

    struct App {
        api: &'static Api,
        s: &'static mut Session,
        h: &'static mut History,
        ui: &'static mut Ui,
        mic: &'static mut Mic,
        blob: &'static mut [u8; BLOB_MAX],
        accent: i32,
        /// The microphone is held: letting go sends.
        hold: bool,
        /// When the motor stops, while it runs.
        buzz: Option<u32>,
        taps: Taps,
    }

    impl App {
        fn send_cancel(&self, m: Option<companion_rpc::Msg>) {
            if let Some(m) = m {
                let _ = self.api.send(m.as_bytes());
            }
        }

        #[inline(never)]
        fn listen(&mut self, follow_up: bool) {
            let now = self.api.now();
            let rc = self.mic.start(self.api);
            if rc == 0 {
                self.s.listen(now, follow_up);
            } else {
                self.s.mic_failed(rc == cmf_wp2_app::E_UNSUPPORTED || rc == -22);
            }
        }

        /// The person let go or tapped Send.
        #[inline(never)]
        fn release(&mut self) {
            if self.s.stage != Stage::Listening {
                return;
            }
            let s = &mut *self.s;
            self.mic.service(self.api, |b| s.block(b));
            self.mic.flush(|b| s.block(b));
            self.mic.close(self.api);
            self.s.release();
        }

        #[inline(never)]
        fn back(&mut self) {
            self.mic.close(self.api);
            self.hold = false;
            let c = self.s.abandon();
            self.send_cancel(c);
        }

        #[inline(never)]
        fn tap(&mut self, a: Action) {
            let now = self.api.now();
            match a {
                Action::None => {}
                Action::Ask if self.s.stage == Stage::Idle => self.listen(false),
                Action::Ask => {}
                Action::Open(i) => {
                    if let Some(e) = self.h.get(i) {
                        self.s.show(e.q.as_str(), e.a.as_str());
                    }
                }
                Action::Send => self.release(),
                Action::Done | Action::Back => self.back(),
                Action::FollowUp => self.listen(true),
                Action::Retry => {
                    if !self.s.retry(now) {
                        self.mic.close(self.api);
                        let again = self.mic.start(self.api);
                        if again == 0 {
                            self.s.listen_again(now);
                        } else {
                            self.s.mic_failed(again == cmf_wp2_app::E_UNSUPPORTED || again == -22);
                        }
                    }
                }
            }
        }

        /// Stops the motor in time; how long until then.
        fn quiet(&mut self, now: u32) -> u32 {
            let left = self.buzz.map_or(i32::MAX, |end| end.wrapping_sub(now) as i32);
            if left <= 0 {
                self.api.vibrate(0, BUZZ_HZ);
                self.buzz = None;
                return u32::MAX;
            }
            if self.buzz.is_some() { left as u32 } else { u32::MAX }
        }

        /// A new answer: into the history (saved) and the widget card.
        #[inline(never)]
        fn keep(&mut self) {
            if !self.s.fresh {
                return;
            }
            self.s.fresh = false;
            self.h.add(self.s.question.as_str(), self.s.answer.as_str());
            let n = self.h.save(self.blob);
            let _ = self.api.save(&self.blob[..n]);
            let mut line = Buf::<39>::new();
            text::two_lines(text::first_sentence(self.s.answer.as_str()), 19, 39, &mut line);
            let _ = self.api.widget("Ask Claude", line.as_str());
        }

        #[inline(never)]
        fn draw(&mut self, b: &mut Batch, lv: &Lv, clock: &mut Clock, step: u32) -> Result<(), LvError> {
            let want = ui::shown(self.s);
            if want != self.ui.on {
                let now = self.api.now();
                self.taps.screen_changed(now);
                // nobody touches the screen while they speak and wait
                self.api.keep_screen_on(matches!(want, Shown::Listening | Shown::Thinking));
                if self.ui.on == Shown::Thinking && want != Shown::Home && self.api.vibrate(BUZZ_DUTY, BUZZ_HZ) == 0 {
                    self.buzz = Some(now.wrapping_add(BUZZ_MS));
                }
                // a clock of its own for each screen (one holds four labels)
                *clock = Clock::new(self.api);
                match want {
                    Shown::Home => self.ui.home(b, lv, clock, self.h, self.accent)?,
                    Shown::Listening => self.ui.listening(b, lv, clock, self.hold, self.accent)?,
                    Shown::Thinking => self.ui.thinking(b, lv, clock, self.accent)?,
                    Shown::Answer => self.ui.answer(b, lv, clock, self.s, self.accent)?,
                    Shown::Error => self.ui.error(b, lv, clock, (self.s.fault, self.s.code, self.s.said.as_str()), self.accent)?,
                }
            }
            match want {
                Shown::Listening => {
                    let ms = self.api.now().wrapping_sub(self.s.started_at);
                    let level = self.mic.take_level();
                    self.ui.listening_update(b, self.mic.live(), level, ms, self.accent)?;
                }
                Shown::Thinking => {
                    let mut q = Buf::<120>::new();
                    text::short(self.s.question.as_str(), 120, &mut q);
                    self.ui.thinking_update(b, q.as_str(), step)?;
                }
                _ => {}
            }
            clock.tick(b, self.api)?;
            b.submit(lv)
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if cmf_look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        if cmf_look::theme(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 2;
        }
        api.own_back(true);
        // SAFETY: `main` runs once per load of the image, on one thread, and these are the only references.
        let mut app = unsafe {
            App {
                api,
                s: &mut *core::ptr::addr_of_mut!(SESSION),
                h: &mut *core::ptr::addr_of_mut!(HISTORY),
                ui: &mut *core::ptr::addr_of_mut!(UI),
                mic: &mut *core::ptr::addr_of_mut!(MIC),
                blob: &mut *core::ptr::addr_of_mut!(BLOB),
                accent: cmf_look::accent(api),
                hold: false,
                buzz: None,
                taps: Taps::new(),
            }
        };
        let n = api.load(app.blob);
        if n > 0 {
            app.h.load(&app.blob[..n as usize]);
        }
        let mut clock = Clock::new(api);
        if app.ui.home(&mut b, &lv, &mut clock, app.h, app.accent).is_err() {
            return 3;
        }
        let mut paused = false;
        let mut msg = [0u8; MSG_MAX];
        let mut step = 0u32;
        let mut stepped = api.now();

        loop {
            let now = api.now();
            if !paused {
                if app.s.stage == Stage::Listening && app.mic.running() {
                    let s = &mut *app.s;
                    if !app.mic.service(api, |blk| s.block(blk)) {
                        app.mic.close(api);
                        app.s.mic_failed(false);
                    } else if app.s.full() {
                        app.release();
                    }
                } else if app.mic.running() && app.s.stage != Stage::Listening {
                    app.mic.close(api);
                }
                while let Some(m) = app.s.poll(now) {
                    let rc = api.send(m.as_bytes());
                    app.s.sent(rc);
                    if rc == -11 {
                        break;
                    }
                }
                app.s.tick(now);
                app.keep();
                if now.wrapping_sub(stepped) >= THINK_STEP_MS {
                    stepped = now;
                    step = step.wrapping_add(1);
                }
                if app.draw(&mut b, &lv, &mut clock, step).is_err() {
                    app.back();
                    return 4; // the SDK's handles no longer match the loader's
                }
            }
            let frame = match app.ui.on {
                Shown::Listening => LISTEN_FRAME_MS,
                Shown::Thinking => THINK_STEP_MS,
                _ => clock.wait(api).unwrap_or(u32::MAX),
            };
            let quiet = app.quiet(now);
            let wait = if paused { quiet } else { app.s.wait(now).min(frame).min(quiet) };
            let e = api.event(wait);
            while let Some(r) = api.recv(&mut msg) {
                app.s.reply(r, api.now());
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON => {
                    app.taps.cancel();
                    if app.ui.on == Shown::Home {
                        app.back();
                        return 0;
                    }
                    app.back();
                }
                PAUSE => {
                    paused = true;
                    app.taps.cancel();
                    if matches!(app.s.stage, Stage::Listening | Stage::Transcribing) {
                        app.back();
                    }
                    app.mic.close(api);
                    app.hold = false;
                }
                RESUME => {
                    paused = false;
                    app.taps.cancel();
                    let accent = cmf_look::accent(api);
                    if accent != app.accent {
                        cmf_look::glyph::release_color(app.accent as u16);
                        app.accent = accent;
                    }
                    // built again, in the accent of now
                    app.ui.on = Shown::Home;
                    clock = Clock::new(api);
                    if app.ui.home(&mut b, &lv, &mut clock, app.h, app.accent).is_err() {
                        return 3;
                    }
                }
                _ if paused => {}
                LV if Obj(e.x as u16) == app.ui.ask && e.y == LONG_PRESSED => {
                    if app.s.stage == Stage::Idle && app.ui.on == Shown::Home {
                        app.hold = true;
                        app.listen(false);
                    }
                }
                LV if Obj(e.x as u16) == app.ui.ask && e.y == RELEASED => {
                    if app.hold {
                        app.hold = false;
                        app.release();
                    }
                }
                _ => {
                    if let Some(o) = app.taps.event(&e, api.now()) {
                        let a = app.ui.action(o);
                        // the click that ends a hold on the microphone is not a tap
                        if !(a == Action::Ask && app.s.stage != Stage::Idle) {
                            app.tap(a);
                        }
                    }
                }
            }
        }
    }
}
