//! home: the iPhone's Home on the watch, from FMC Companion (`home.rooms`, `home.controls`, `home.scenes`,
//! `home.set`, `home.scene`).
//!
//! - The rooms (`screen::rooms_view`): "Scenes", then each room with how many of its lights and switches are on.
//! - A room (`screen::room_view`): its accessories, each with its state. A tap switches a light, switch, outlet,
//!   fan or blind; a press and hold opens its level (brightness, speed, position), a tap on a thermostat its
//!   target. A lock, garage door, door or window asks first (`screen::confirm_view`).
//! - A level (`screen::level_view`): the crown or the slider sets it; it is sent once the crown rests.
//! - The scenes: a tap runs one; one that locks or opens something asks first.
//!
//! The phone does every change and says how it went. A change is sent once: when the phone doesn't answer, or Home
//! doesn't, the watch says the outcome is unknown and never sends it again by itself. When iOS keeps FMC Companion
//! from changing Home in the background, the phone shows a notification that does it when tapped, and the watch
//! says so. BUTTON (the right swipe, `own_back`) goes one screen back, and from the rooms out.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::model::{self, BLOB_MAX, Got, Model, Notice, Target};
    use crate::screen::{self, ConfirmView, LevelView, RoomView, RoomsView, ScenesView};
    use cmf_wp2_app::lv::{Batch, Lv, Obj, ROOT};
    use cmf_wp2_app::{Api, BUTTON, CROWN, LV, MESSAGE, MSG_MAX, PAUSE, RESUME};
    use companion_rpc::{HomeControl, home};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const PRESSED_LONG: i16 = 5;
    const CLICKED: i16 = 7;
    const RELEASED: i16 = 8;
    const VALUE_CHANGED: i16 = 28;
    /// A press and hold opens the level; the CLICKED that ends the same press must not switch it too.
    const LONG_GRACE_MS: u32 = 900;
    /// The crown sets the level at once on screen and sends it once it has rested this long.
    const SETTLE_MS: u32 = 600;
    /// The buzz of a scene that ran: one short pulse.
    const BUZZ: (u16, u16, u32) = (650, 31, 60);

    static mut STORE: [u8; BLOB_MAX] = [0; BLOB_MAX];
    // ~5 KB of rooms, scenes and controls, kept off the 8 KiB stack
    static mut MODEL: Model = Model::new();

    #[derive(Clone, Copy)]
    enum View {
        Rooms(RoomsView),
        Room(RoomView, u16),
        Scenes(ScenesView),
        Level(LevelView),
        Confirm(ConfirmView),
    }

    struct App {
        api: &'static Api,
        lv: Lv,
        b: Batch,
        model: &'static mut Model,
        view: View,
        toast: Obj,
        shown_notice: Option<(Notice, u32)>,
        /// What the rooms or scenes screen was built from: rebuilt (and scrolled back up) only when it changes.
        shown_key: u32,
        /// The level on screen while the crown or a finger moves it, and when it last moved.
        level: Option<(i16, u32)>,
        long_at: Option<u32>,
        buzz_off: Option<u32>,
    }

    /// FNV-1a over what the rooms and scenes screens show.
    fn key(m: &Model) -> u32 {
        let mut h: u32 = 0x811C_9DC5;
        let mut eat = |b: &[u8]| {
            for &x in b {
                h = (h ^ x as u32).wrapping_mul(0x0100_0193);
            }
        };
        eat(&[m.status as u8, m.rooms_n as u8, m.scenes_n as u8, m.silent() as u8, m.head.live as u8]);
        for r in &m.rooms[..m.rooms_n] {
            eat(&r.room.to_le_bytes());
            eat(&[r.on]);
            eat(r.name.as_str().as_bytes());
        }
        for s in &m.scenes[..m.scenes_n] {
            eat(&s.id.to_le_bytes());
            eat(&[s.flags]);
            eat(s.name.as_str().as_bytes());
        }
        h
    }

    impl App {
        fn root(&self) -> Obj {
            match self.view {
                View::Rooms(v) => v.root,
                View::Room(v, _) => v.root,
                View::Scenes(v) => v.root,
                View::Level(v) => v.root,
                View::Confirm(v) => v.root,
            }
        }

        /// Leaves the screen (and its toast) and builds the next one with `build`, then the toast over it.
        fn go(&mut self, build: impl FnOnce(&mut Batch, &mut screen::Flush, &Model) -> Result<View, cmf_wp2_app::lv::LvError>) {
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let (old, toast) = (self.root(), self.toast);
            let r = screen::leave(&mut self.b, toast)
                .and_then(|_| screen::leave(&mut self.b, old))
                .and_then(|_| build(&mut self.b, &mut flush, self.model))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            self.toast = ROOT;
            if let Ok(v) = r {
                self.view = v;
            }
            self.shown_key = key(self.model);
            self.shown_notice = None;
            self.toast();
        }

        /// The toast, when the notice changed.
        fn toast(&mut self) {
            if self.shown_notice == self.model.notice {
                return;
            }
            let lv = self.lv;
            let old = self.toast;
            let r = screen::leave(&mut self.b, old).and_then(|_| screen::toast(&mut self.b, self.model));
            self.toast = ROOT;
            if let Ok(t) = r.and_then(|t| self.b.submit(&lv).map(|_| t)) {
                self.toast = t;
            }
            self.shown_notice = self.model.notice;
        }

        fn rooms(&mut self) {
            self.model.show(None, self.api.now());
            self.level = None;
            self.go(|b, f, m| screen::rooms_view(b, f, m).map(View::Rooms));
        }

        fn scenes(&mut self) {
            self.go(|b, f, m| screen::scenes_view(b, f, m).map(View::Scenes));
        }

        fn room(&mut self, room: u16) {
            self.model.show(Some(room), self.api.now());
            self.level = None;
            self.room_screen(room);
        }

        /// The room's screen, without asking the phone again (after an answer that changed its rows).
        fn room_screen(&mut self, room: u16) {
            let name = match self.model.rooms[..self.model.rooms_n].iter().position(|r| r.room == room) {
                Some(i) => model::room_name(self.model, i),
                None => model::Line::new(),
            };
            self.go(|b, f, m| screen::room_view(b, f, m, name.as_str()).map(|v| View::Room(v, room)));
        }

        fn back_to_room(&mut self) {
            match self.model.open {
                Some(r) => self.room(r),
                None => self.rooms(),
            }
        }

        fn level_screen(&mut self, id: u16) {
            let Some(i) = self.model.controls[..self.model.controls_n].iter().position(|c| c.id == id) else { return };
            let value = self.model.controls[i].level;
            self.level = None;
            self.go(|b, f, m| screen::level_view(b, f, m, i, value).map(View::Level));
        }

        fn confirm(&mut self, target: Target, i: usize) {
            self.go(|b, f, m| screen::confirm_view(b, f, m, target, i).map(View::Confirm));
        }

        /// The screen again after an answer: in place where it can, so the scroll stays.
        fn redraw(&mut self) {
            match self.view {
                View::Rooms(_) if key(self.model) != self.shown_key => self.rooms(),
                View::Scenes(_) if key(self.model) != self.shown_key => self.scenes(),
                View::Room(v, room) => {
                    let lv = self.lv;
                    let mut flush = |b: &mut Batch| b.submit(&lv);
                    match screen::room_update(&mut self.b, &mut flush, &v, self.model).and_then(|ok| self.b.submit(&lv).map(|_| ok)) {
                        Ok(true) => {}
                        _ => self.room_screen(room),
                    }
                }
                View::Level(v) => {
                    if self.model.control(v.id).is_none() {
                        return self.back_to_room();
                    }
                    if matches!(self.level, Some((_, 0))) && !self.model.busy() {
                        self.level = None; // the answer came: the control's own value from here
                    }
                    let value = self.level.map_or(self.model.control(v.id).map_or(0, |c| c.level), |(x, _)| x);
                    let _ = screen::level_update(&mut self.b, &v, self.model, value).and_then(|_| self.b.submit(&self.lv));
                }
                _ => {}
            }
            self.toast();
        }

        fn save(&mut self) {
            let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
            let n = self.model.save(blob);
            if n > 0 {
                self.api.save(&blob[..n]); // on change: the app can end without notice
            }
        }

        fn write(&mut self, t: Target) {
            if self.model.start(t, self.api.now()) {
                self.poll();
                self.redraw();
            }
        }

        fn buzz(&mut self) {
            let (duty, hz, ms) = BUZZ;
            if self.api.vibrate(duty, hz) == 0 {
                self.buzz_off = Some(self.api.now().wrapping_add(ms));
            } else {
                self.api.vibrate(0, hz); // -4: clear the lock, skip this buzz
            }
        }

        fn stop_buzz(&mut self) {
            if self.buzz_off.take().is_some() {
                self.api.vibrate(0, BUZZ.1);
            }
        }

        fn poll(&mut self) {
            loop {
                let now = self.api.now();
                let Some(req) = self.model.poll(now) else { break };
                let r = self.api.send(&req);
                if self.model.sent(r, now) == Got::Changed {
                    self.redraw();
                }
                if r < 0 {
                    break; // -11 outbox full, -107 no phone: the timers ask again
                }
            }
        }

        fn message(&mut self, m: &[u8]) {
            let ran = matches!(self.model.notice, Some((Notice::SceneRan(_), _)));
            let got = self.model.reply(m, self.api.now());
            if got == Got::Saved {
                self.save();
            }
            if got != Got::Nothing {
                if !ran && matches!(self.model.notice, Some((Notice::SceneRan(_), _))) {
                    self.buzz();
                }
                self.redraw();
            }
        }

        /// A tap on row `k` of a room.
        fn tap_control(&mut self, k: usize) {
            let c: HomeControl = self.model.controls[k];
            if !model::tappable(&c) {
                return;
            }
            if c.kind == home::THERMOSTAT {
                return self.level_screen(c.id);
            }
            if c.has(HomeControl::SECURE) {
                return self.confirm(Target::Power { id: c.id, on: !c.on(), secure: true }, k);
            }
            self.write(Target::Power { id: c.id, on: !c.on(), secure: false });
        }

        /// The crown or the slider moved the level to `value`.
        fn preview(&mut self, value: i16) {
            self.level = Some((value, self.api.now()));
            self.redraw();
        }

        /// The level rested: send it, and show it until the phone's answer (`0` as the time: not moving).
        fn settle(&mut self) {
            let (View::Level(v), Some((value, at))) = (self.view, self.level) else { return };
            if at == 0 {
                return;
            }
            if self.model.control(v.id).is_some_and(|c| c.level != value) {
                self.level = Some((value, 0));
                self.write(Target::Level { id: v.id, value });
            } else {
                self.level = None;
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than ABI 1.2
        let Some(mut b) = Batch::new() else { return -1 };
        if screen::fonts(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        if screen::theme(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 2;
        }
        let model = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
        let n = api.load(blob);
        if n > 0 {
            model.load(&blob[..n as usize]);
        }
        model.ask_now(api.now());
        let placeholder = View::Scenes(ScenesView { root: ROOT, rows: [ROOT; model::SCENES_MAX], n: 0 });
        let mut app = App {
            api,
            lv,
            b,
            model,
            view: placeholder,
            toast: ROOT,
            shown_notice: None,
            shown_key: 0,
            level: None,
            long_at: None,
            buzz_off: None,
        };
        api.own_back(true); // the right swipe goes one screen back, not out (no-op before ABI 1.3)
        app.rooms();
        let mut paused = false;
        let mut msg = [0u8; MSG_MAX];
        loop {
            if !paused {
                app.poll();
            }
            let now = api.now();
            let buzz = app.buzz_off.map_or(u32::MAX, |t| (t.wrapping_sub(now) as i32).max(0) as u32);
            let settle = app.level.filter(|&(_, at)| at != 0).map_or(u32::MAX, |(_, at)| {
                (at.wrapping_add(SETTLE_MS).wrapping_sub(now) as i32).max(0) as u32
            });
            let wait = if paused { u32::MAX } else { app.model.wait(now).min(buzz).min(settle) };
            let e = api.event(wait);
            let now = api.now();
            if let Some(t) = app.buzz_off {
                if (now.wrapping_sub(t) as i32) >= 0 {
                    app.stop_buzz();
                }
            }
            if !paused && app.model.tick(now) {
                app.redraw();
            }
            if let Some((_, at)) = app.level {
                if at != 0 && now.wrapping_sub(at) >= SETTLE_MS {
                    app.settle();
                }
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON => match app.view {
                    View::Level(_) => {
                        app.settle();
                        app.back_to_room();
                    }
                    View::Confirm(v) => match v.target {
                        Target::Scene { .. } => app.scenes(),
                        _ => app.back_to_room(),
                    },
                    View::Room(..) | View::Scenes(_) => app.rooms(),
                    View::Rooms(_) => break,
                },
                PAUSE => {
                    app.settle();
                    app.stop_buzz();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    app.model.ask_now(api.now());
                    app.redraw();
                }
                MESSAGE => {
                    while let Some(m) = api.recv(&mut msg) {
                        app.message(m);
                    }
                }
                CROWN if !paused => {
                    if let View::Level(v) = app.view {
                        if let Some(c) = app.model.control(v.id).copied() {
                            let from = app.level.map_or(c.level, |(x, _)| x);
                            app.preview(model::crown_level(app.model, &c, from, e.delta));
                        }
                    }
                }
                LV if !paused => {
                    let h = e.x as u16;
                    match (app.view, e.y) {
                        (View::Rooms(v), CLICKED) => {
                            if v.scenes != ROOT && h == v.scenes.0 {
                                app.scenes();
                            } else if let Some(k) = v.rows[..v.n].iter().position(|r| r.0 == h) {
                                let room = app.model.rooms[k].room;
                                app.room(room);
                            }
                        }
                        (View::Room(v, _), PRESSED_LONG) => {
                            if let Some(k) = v.rows[..v.n].iter().position(|r| r.0 == h) {
                                let c = app.model.controls[k];
                                if model::has_level(&c) {
                                    app.long_at = Some(now);
                                    app.level_screen(c.id);
                                }
                            }
                        }
                        (View::Room(v, _), CLICKED) => {
                            if let Some(k) = v.rows[..v.n].iter().position(|r| r.0 == h) {
                                app.tap_control(k);
                            }
                        }
                        (View::Scenes(v), CLICKED) => {
                            if let Some(k) = v.rows[..v.n].iter().position(|r| r.0 == h) {
                                let s = app.model.scenes[k];
                                if s.secure() {
                                    app.confirm(Target::Scene { id: s.id, secure: true }, k);
                                } else {
                                    app.write(Target::Scene { id: s.id, secure: false });
                                }
                            }
                        }
                        (View::Level(v), CLICKED) if h == v.power.0 => {
                            // the CLICKED that ends the press and hold that opened this screen
                            if app.long_at.take().is_some_and(|t| now.wrapping_sub(t) < LONG_GRACE_MS) {
                                continue;
                            }
                            if let Some(c) = app.model.control(v.id).copied() {
                                app.write(Target::Power { id: c.id, on: !c.on(), secure: false });
                            }
                        }
                        (View::Level(v), CLICKED) if v.minus != ROOT && (h == v.minus.0 || h == v.plus.0) => {
                            if let Some(c) = app.model.control(v.id).copied() {
                                let from = app.level.map_or(c.level, |(x, _)| x);
                                let step = if h == v.plus.0 { 1 } else { -1 };
                                app.preview(model::crown_level(app.model, &c, from, step));
                            }
                        }
                        (View::Level(v), VALUE_CHANGED) if h == v.slider.0 => app.preview(e.delta),
                        (View::Level(v), RELEASED) if h == v.slider.0 => app.settle(),
                        (View::Confirm(v), CLICKED) if h == v.yes.0 => {
                            app.write(v.target);
                            match v.target {
                                Target::Scene { .. } => app.scenes(),
                                _ => app.back_to_room(),
                            }
                        }
                        (View::Confirm(v), CLICKED) if h == v.cancel.0 => match v.target {
                            Target::Scene { .. } => app.scenes(),
                            _ => app.back_to_room(),
                        },
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        app.stop_buzz();
        0
    }
}
