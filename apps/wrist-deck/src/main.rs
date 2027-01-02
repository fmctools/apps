//! wrist-deck: a configurable PC macro pad on the watch (host/README.md).
//! Four big touch pads per page, pages chosen with the crown; the host daemon (`host/deck.py`) owns the
//! labels/actions and runs a command or key chord when a pad is tapped. Pure canvas drawing, no LVGL.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod model;
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::{self, AckStatus, CrownGate, Outcome, State};
    use crate::view::{self, Tone};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::haptic::{ALERT, DOUBLE, Motor, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const READY_MS: u32 = 1000;
    const HEARTBEAT_MS: u32 = 10_000;
    const PAGE_RETRY_MS: u32 = 1000;
    const FIRE_TIMEOUT_MS: u32 = 8000;
    const AWAKE_MS: u32 = 20_000;
    const FLASH_OK_MS: u32 = 500;
    const FLASH_FAIL_MS: u32 = 900;
    const STATUS_MS: u32 = 2500;
    const STALE_MS: u32 = 25_000;

    static mut STATE: State = State::new();
    static mut MSG: [u8; MSG_MAX] = [0; MSG_MAX];
    static mut STORE: [u8; 1024] = [0; 1024];

    fn due(now: u32, deadline: u32) -> bool {
        (now.wrapping_sub(deadline) as i32) >= 0
    }

    #[derive(Clone, Copy)]
    struct Text {
        len: u8,
        bytes: [u8; model::RESULT_MAX],
    }

    impl Text {
        fn empty() -> Text {
            Text { len: 0, bytes: [0; model::RESULT_MAX] }
        }

        fn from_str(s: &str) -> Text {
            let s = model::printable(s, 32);
            let b = s.as_bytes();
            let mut n = b.len().min(model::RESULT_MAX);
            while n > 0 && !s.is_char_boundary(n) {
                n -= 1;
            }
            let mut t = Text::empty();
            t.bytes[..n].copy_from_slice(&b[..n]);
            t.len = n as u8;
            t
        }

        fn as_str(&self) -> &str {
            core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
        }
    }

    #[derive(Clone, Copy)]
    struct Status {
        text: Text,
        tone: Tone,
        until: u32,
    }

    struct Pending {
        req: u8,
        page: u8,
        pad: u8,
        since: u32,
    }

    struct Ui {
        req: u8,
        crown: CrownGate,
        pending: Option<Pending>,
        flash: Option<(u8, bool, u32)>,
        status: Option<Status>,
        ready_at: u32,
        page_at: Option<(u8, u32)>,
        refresh: bool,
        last_msg: Option<u32>,
        online: bool,
        awake_until: Option<u32>,
    }

    impl Ui {
        fn set_status(&mut self, text: &str, tone: Tone, now: u32, ms: u32) {
            self.status = Some(Status { text: Text::from_str(text), tone, until: now.wrapping_add(ms) });
        }

        fn status_line(&self, state: &State, now: u32) -> (Text, Tone) {
            if let Some(st) = self.status {
                if !due(now, st.until) {
                    return (st.text, st.tone);
                }
            }
            let (text, tone) = view::default_status(state, self.online);
            (Text::from_str(text), tone)
        }
    }

    fn send(api: &Api, data: &[u8]) -> bool {
        api.send(data) == 0
    }

    fn draw(api: &Api, state: &State, ui: &Ui, now: u32) {
        let pending = ui.pending.as_ref().map(|p| p.pad);
        let flash = ui.flash.and_then(|(pad, ok, until)| (!due(now, until)).then_some((pad, ok)));
        let (text, tone) = ui.status_line(state, now);
        let mut sf = api;
        view::draw(&mut sf, state, pending, flash, text.as_str(), tone);
        api.show();
    }

    fn persist(api: &Api, state: &State) {
        let buf = unsafe { &mut *&raw mut STORE };
        let n = state.save_blob(buf);
        if n > 0 {
            let _ = api.save(&buf[..n]);
        }
    }

    fn wake(api: &Api, ui: &mut Ui, now: u32) {
        if ui.awake_until.is_none() {
            let _ = api.keep_screen_on(true);
        }
        ui.awake_until = Some(now.wrapping_add(AWAKE_MS));
    }

    /// Drain the host inbox. Returns (state changed -> save, display changed).
    fn messages(api: &Api, state: &mut State, ui: &mut Ui, motor: &mut Motor, now: u32) -> (bool, bool) {
        let mut state_changed = false;
        let mut changed = false;
        let buf = unsafe { &mut *&raw mut MSG };
        while let Some(m) = api.recv(buf) {
            let before = (state.initialized, state.generation, state.page_count, state.loaded);
            let outcome = state.apply(m);
            match outcome {
                Outcome::Ignored => {}
                Outcome::Resync => {
                    ui.last_msg = Some(now);
                    if !ui.online {
                        ui.online = true;
                    }
                    ui.ready_at = now;
                    ui.page_at = Some((state.current, now));
                    ui.refresh = false;
                    ui.pending = None;
                    ui.status = None;
                    changed = true;
                }
                Outcome::Meta => {
                    ui.last_msg = Some(now);
                    ui.online = true;
                    ui.ready_at = now.wrapping_add(HEARTBEAT_MS);
                    ui.page_at = None;
                    ui.refresh = true;
                    let after = (state.initialized, state.generation, state.page_count, state.loaded);
                    if before != after {
                        state_changed = true;
                    }
                    changed = true;
                }
                Outcome::Page(page) => {
                    ui.last_msg = Some(now);
                    ui.online = true;
                    if page == state.current && state.current_loaded() {
                        ui.page_at = None;
                        ui.refresh = false;
                    }
                    state_changed = true;
                    changed = true;
                }
                Outcome::Ack { req, page, pad, status, text } => {
                    ui.last_msg = Some(now);
                    ui.online = true;
                    let matches = ui.pending.as_ref().is_some_and(|p| p.req == req && p.page == page && p.pad == pad);
                    if matches {
                        match status {
                            AckStatus::Running => {
                                if let Some(p) = ui.pending.as_mut() {
                                    p.since = now;
                                }
                                ui.set_status("RUNNING...", Tone::Accent, now, FIRE_TIMEOUT_MS);
                            }
                            AckStatus::Ok | AckStatus::Fail => {
                                ui.pending = None;
                                if let Some((_, label, tone, good)) = view::ack_look(status, text.as_str()) {
                                    let ms = if good { FLASH_OK_MS } else { FLASH_FAIL_MS };
                                    ui.flash = Some((pad, good, now.wrapping_add(ms)));
                                    ui.set_status(label, tone, now, STATUS_MS);
                                    if good {
                                        motor.play(DOUBLE);
                                    } else {
                                        motor.play(ALERT);
                                    }
                                }
                            }
                        }
                        changed = true;
                    } else {
                        // A late result of an action from before a pause or page turn: still report it.
                        if let Some((_, label, tone, good)) = view::ack_look(status, text.as_str()) {
                            ui.set_status(label, tone, now, STATUS_MS);
                            if good {
                                motor.play(DOUBLE);
                            } else {
                                motor.play(ALERT);
                            }
                            changed = true;
                        }
                    }
                }
            }
        }
        (state_changed, changed)
    }

    fn main(api: &'static Api) -> i32 {
        let state = unsafe { &mut *&raw mut STATE };
        let store = unsafe { &mut *&raw mut STORE };
        let n = api.load(store);
        if n > 0 {
            if let Some(loaded) = State::from_blob(&store[..n as usize]) {
                *state = loaded;
            }
        }
        let now = api.now();
        let mut ui = Ui {
            req: 0,
            crown: CrownGate::new(),
            pending: None,
            flash: None,
            status: None,
            ready_at: now,
            page_at: None,
            refresh: false,
            last_msg: None,
            online: false,
            awake_until: None,
        };
        let mut motor = Motor::new(api);
        draw(api, state, &ui, now);

        loop {
            let now = api.now();
            let mut dirty = false;
            let mut state_changed = false;

            if ui.flash.is_some_and(|(_, _, until)| due(now, until)) {
                ui.flash = None;
                dirty = true;
            }
            if ui.status.is_some_and(|s| due(now, s.until)) {
                ui.status = None;
                dirty = true;
            }
            if ui.awake_until.is_some_and(|t| due(now, t)) {
                let _ = api.keep_screen_on(false);
                ui.awake_until = None;
            }
            if ui.pending.as_ref().is_some_and(|p| due(now, p.since.wrapping_add(FIRE_TIMEOUT_MS))) {
                ui.pending = None;
                ui.set_status("NO REPLY", Tone::Fail, now, STATUS_MS);
                motor.play(ALERT);
                dirty = true;
            }
            let on = ui.last_msg.is_some_and(|t| !due(now, t.wrapping_add(STALE_MS)));
            if on != ui.online {
                ui.online = on;
                dirty = true;
            }

            if due(now, ui.ready_at) {
                let _ = send(api, model::ready_msg());
                ui.ready_at = now.wrapping_add(if state.initialized { HEARTBEAT_MS } else { READY_MS });
            }
            if state.initialized && state.page_count > 0 && (!state.current_loaded() || ui.refresh) {
                let cur = state.current;
                let fire = match ui.page_at {
                    Some((page, at)) => page != cur || due(now, at),
                    None => true,
                };
                if fire {
                    let _ = send(api, &model::get_page_msg(cur));
                    ui.page_at = Some((cur, now.wrapping_add(PAGE_RETRY_MS)));
                }
            } else {
                ui.page_at = None;
            }

            // Next deadline, capped so the motor and heartbeat stay responsive.
            let mut wait: u32 = u32::MAX;
            let mut at = |deadline: u32| {
                wait = wait.min(deadline.wrapping_sub(now));
            };
            at(ui.ready_at);
            if let Some(p) = ui.pending.as_ref() {
                at(p.since.wrapping_add(FIRE_TIMEOUT_MS));
            }
            if let Some((_, _, until)) = ui.flash {
                at(until);
            }
            if let Some(st) = ui.status {
                at(st.until);
            }
            if let Some(t) = ui.awake_until {
                at(t);
            }
            if let Some((_, t)) = ui.page_at {
                at(t);
            }
            if let Some(t) = ui.last_msg {
                if ui.online {
                    at(t.wrapping_add(STALE_MS));
                }
            }
            if let Some(m) = motor.wait() {
                wait = wait.min(m);
            }
            let wait = wait.min(1000).max(1);

            let ev = api.event(wait);
            let t = api.now();
            motor.update();

            if let Some(e) = ev {
                match e.kind {
                    BUTTON => break,
                    PAUSE => {
                        motor.off();
                        let _ = api.keep_screen_on(false);
                        ui.awake_until = None;
                        ui.pending = None;
                        ui.flash = None;
                        ui.status = None;
                        ui.page_at = None;
                        ui.refresh = false;
                        let mut leave = false;
                        loop {
                            match api.event(u32::MAX).map(|e| e.kind) {
                                Some(RESUME) => break,
                                Some(BUTTON) => {
                                    leave = true;
                                    break;
                                }
                                _ => {}
                            }
                        }
                        if leave {
                            break;
                        }
                        let n = api.now();
                        ui.last_msg = None;
                        ui.online = false;
                        ui.ready_at = n;
                        ui.page_at = Some((state.current, n));
                        ui.refresh = false;
                        dirty = true;
                    }
                    RESUME => {
                        let n = api.now();
                        ui.last_msg = None;
                        ui.online = false;
                        ui.ready_at = n;
                        ui.page_at = Some((state.current, n));
                        ui.refresh = false;
                        dirty = true;
                    }
                    CROWN => {
                        if ui.pending.is_none() && ui.crown.ready(t, e.delta) && state.turn(e.delta) {
                            ui.page_at = Some((state.current, t));
                            ui.refresh = false;
                            ui.flash = None;
                            ui.status = None;
                            state_changed = true;
                            dirty = true;
                        }
                    }
                    TOUCH_DOWN => {
                        wake(api, &mut ui, t);
                        if ui.pending.is_none() && state.current_loaded() {
                            if let Some(pad) = model::pad_at(e.x, e.y) {
                                if let Some(page) = state.current_page() {
                                    if !page.pad(pad as usize).is_empty() {
                                        ui.req = ui.req.wrapping_add(1);
                                        let req = ui.req;
                                        let msg = model::fire_msg(req, state.current, pad, state.generation);
                                        if send(api, &msg) {
                                            ui.pending = Some(Pending { req, page: state.current, pad, since: t });
                                            ui.flash = None;
                                            ui.set_status("SENDING...", Tone::Accent, t, FIRE_TIMEOUT_MS);
                                            motor.play(TICK);
                                        } else {
                                            ui.flash = None;
                                            ui.set_status("NO PC", Tone::Fail, t, STATUS_MS);
                                            motor.play(ALERT);
                                        }
                                        dirty = true;
                                    }
                                }
                            }
                        } else if !state.current_loaded() {
                            ui.ready_at = t;
                        }
                    }
                    MESSAGE => {}
                    _ => {}
                }
            }

            let (sc, changed) = messages(api, state, &mut ui, &mut motor, t);
            state_changed |= sc;
            dirty |= changed;
            if state_changed {
                persist(api, state);
                dirty = true;
            }
            if dirty {
                draw(api, state, &ui, t);
            }
        }

        motor.off();
        let _ = api.keep_screen_on(false);
        0
    }
}
