//! Mood Ring: a watch face that is honest about what it measures. The body gives how wound up or settled you are (heart
//! rate against your own resting rate, read only while the wrist is still); one tap from you gives which of the eight
//! Moods it is. The ring glows deep blue when settled, through green and amber, to red when keyed up.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod body;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// no button glyphs: the picker is rows and a Back row
cmf_look::glyph_slots!(0);

#[cfg(target_os = "none")]
mod device {
    use crate::body::Body;
    use crate::model::{self, Saved, SAVED_LEN};
    use crate::view::{self, Face, Picker};
    use cmf_look::{self as look, Batch, Lv, LvError, Taps};
    use cmf_wp2_app::{Api, HourFormat, AOD, BUTTON, CROWN, HEART, MOTION, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::FACE | cmf_wp2_app::PAGE);

    /// The resting rate is saved at most this often, in ms: a save writes NAND.
    const SAVE_EVERY_MS: u32 = 10 * 60_000;

    struct App {
        api: &'static Api,
        saved: Saved,
        body: Body,
        saved_at: u32,
        /// The resting rate (bpm) and learned seconds in storage now.
        stored: (u32, u32),
        accel: bool,
        hr: bool,
        last_motion: Option<u32>,
    }

    impl App {
        fn minutes(&self) -> u32 {
            self.api.time().map_or(0, |t| (t.ms() / 60_000) as u32)
        }

        fn save(&mut self) {
            let now = self.api.now();
            self.saved.resting = self.body.resting;
            self.saved.learned_s = self.body.learned_s;
            if let Some((l, age)) = self.body.last_level(now) {
                self.saved.level = Some(l);
                self.saved.level_at = self.minutes().saturating_sub(age / 60_000);
            }
            self.api.save(&self.saved.to_bytes());
            self.stored = (self.body.resting >> 16, self.body.learned_s);
            self.saved_at = now;
        }

        /// Saves the reading when it changed: the resting rate, a minute more of learning, or a level 5 or more away
        /// from the saved one. `force`: now (a spell ended, the app was covered); else not within [`SAVE_EVERY_MS`].
        fn save_reading(&mut self, force: bool) {
            let level = self.body.last_level(self.api.now()).map(|l| l.0);
            let level_moved = match (level, self.saved.level) {
                (Some(a), Some(b)) => a.abs_diff(b) >= 5,
                (a, _) => a.is_some(),
            };
            let moved = level_moved
                || self.stored.0 != self.body.resting >> 16
                || self.body.learned_s >= self.stored.1 + 60;
            if moved && (force || self.api.now().wrapping_sub(self.saved_at) >= SAVE_EVERY_MS) {
                self.save();
            }
        }

        /// Turns the sensors to what the cycle wants (both off while paused).
        fn sensors(&mut self, want: (bool, bool)) {
            let api = self.api;
            if want.0 != self.accel {
                self.accel = want.0;
                api.accelerometer(want.0);
                if !want.0 {
                    self.body.motion_off();
                }
            }
            if want.1 != self.hr {
                self.hr = want.1;
                api.heart_rate(want.1);
                if want.1 {
                    self.body.heart_on();
                } else {
                    self.body.heart_off();
                    self.save_reading(true);
                }
            }
        }

        fn motion(&mut self) {
            let Some(m) = self.api.motion() else { return };
            if self.last_motion == Some(m.ms) {
                return;
            }
            self.last_motion = Some(m.ms);
            let now = self.api.now();
            for s in m.samples() {
                self.body.motion(s.accel, now);
            }
        }
    }

    fn draw_clock(api: &Api, b: &mut Batch, face: &Face, ambient: bool) -> Result<(), LvError> {
        let Some(t) = api.time() else { return Ok(()) };
        // Older loaders have no preference query: 12-hour, as the watch ships in the US
        let twelve = api.hour_format() != Some(HourFormat::TwentyFour);
        let (mut tb, mut db) = ([0u8; 8], [0u8; 12]);
        face.clock(b, model::clock(t.hour, t.minute, twelve, &mut tb), model::date(t.weekday, t.month, t.day, &mut db), ambient)
    }

    fn draw_body(app: &App, b: &mut Batch, face: &mut Face) -> Result<bool, LvError> {
        let now = app.api.now();
        let state = app.body.state(now);
        let last = app.body.last_level(now);
        face.mood(b, app.saved.fresh_mood(app.minutes()), view::word(state, last))?;
        face.ring(b, view::ring(state, last))
    }

    fn submit(lv: &Lv, b: &mut Batch) {
        // a refused batch leaves the screen as it was; the next change draws it again
        if b.submit(lv).is_err() {
            b.clear();
        }
    }

    fn next_minute(api: &Api) -> u32 {
        api.time().map_or(60_000, |t| (60 - u32::from(t.second)) * 1000)
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        api.status_bar(false); // the face shows the time itself
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let mut blob = [0u8; SAVED_LEN];
        let n = api.load(&mut blob).clamp(0, SAVED_LEN as i32) as usize;
        let saved = Saved::from_bytes(&blob[..n]);
        let body = Body::new(saved.resting, saved.learned_s);
        let mut app = App {
            api,
            saved,
            body,
            saved_at: api.now(),
            stored: (body.resting >> 16, body.learned_s),
            accel: false,
            hr: false,
            last_motion: None,
        };
        if let Some(l) = app.saved.level {
            // a level from before a restart, if the clock agrees it is recent
            if let Some(age) = app.minutes().checked_sub(app.saved.level_at) {
                app.body.restore_level(l, age.saturating_mul(60_000), api.now());
            }
        }
        let Ok(mut face) = Face::new(&mut b, |b| b.submit(&lv)) else { return 2 };
        if draw_clock(api, &mut b, &face, false).and_then(|_| draw_body(&app, &mut b, &mut face)).is_err() {
            return 3;
        }
        submit(&lv, &mut b);

        let mut taps = Taps::new();
        let mut picker: Option<Picker> = None;
        let mut ambient = false;
        let mut paused = false;
        let mut cycle = model::spell_now(api.now());
        let mut minute = api.time().map(|t| t.minute);
        loop {
            let now = api.now();
            app.sensors(if paused { (false, false) } else { model::sensors(now, cycle) });
            let wait = next_minute(api).min(model::sensors_change_in(now, cycle)).max(50);
            let e = api.event(wait);
            let now = api.now();
            let Some(e) = e else {
                // a new minute or a sensor change: the clock, and the ring as the reading ages
                if !paused && picker.is_none() {
                    minute = api.time().map(|t| t.minute);
                    let _ = draw_clock(api, &mut b, &face, ambient);
                    if !ambient {
                        let _ = draw_body(&app, &mut b, &mut face);
                    }
                    submit(&lv, &mut b);
                }
                continue;
            };
            if matches!(e.kind, BUTTON | PAUSE) {
                taps.cancel();
            }
            match e.kind {
                HEART => {
                    app.body.heart(e.delta, e.x == 1, now);
                    app.save_reading(false);
                }
                MOTION => app.motion(),
                BUTTON => {
                    // from the Apps menu; as the face or a page the crown press stays with the watch
                    if let Some(p) = picker.take() {
                        let _ = p.close(&mut b).and_then(|_| face.show(&mut b, true));
                        submit(&lv, &mut b);
                        taps.screen_changed(now);
                        continue;
                    }
                    app.sensors((false, false));
                    app.save_reading(true);
                    return 0;
                }
                PAUSE => {
                    paused = true;
                    app.sensors((false, false));
                    app.save_reading(true);
                    // back to the face when it shows again, not to a half-made pick
                    if let Some(p) = picker.take() {
                        let _ = p.close(&mut b).and_then(|_| face.show(&mut b, true));
                        submit(&lv, &mut b);
                    }
                    continue;
                }
                RESUME => {
                    paused = false;
                    cycle = model::spell_now(now);
                }
                AOD => {
                    ambient = e.delta != 0;
                    if !ambient {
                        cycle = model::spell_now(now);
                    }
                    let _ = face.ambient(&mut b, ambient);
                }
                CROWN => {
                    // the loader took the crown as the app opened: give it back to the list
                    if let Some(p) = &picker {
                        let _ = b.knob(p.list());
                        submit(&lv, &mut b);
                    }
                    continue;
                }
                _ => {
                    if let Some(o) = taps.event(&e, now) {
                        if let Some(p) = picker.take() {
                            match p.mood(o) {
                                Some(m) => {
                                    app.saved.mood = Some(m);
                                    app.saved.mood_at = app.minutes();
                                    app.save();
                                    let _ = p.close(&mut b).and_then(|_| face.show(&mut b, true));
                                }
                                None if o == p.back => {
                                    let _ = p.close(&mut b).and_then(|_| face.show(&mut b, true));
                                }
                                None => picker = Some(p),
                            }
                            if picker.is_none() {
                                taps.screen_changed(now);
                            }
                        } else if o == face.tap {
                            let _ = face.show(&mut b, false);
                            submit(&lv, &mut b);
                            picker = Picker::new(&mut b, |b| b.submit(&lv)).ok();
                            taps.screen_changed(now);
                            cycle = model::spell_now(now); // the wearer is looking: read the body now
                        }
                    }
                }
            }
            if !paused && picker.is_none() {
                // HEART comes every second while the sensor runs, so the minute's timeout may never run out
                let m = api.time().map(|t| t.minute);
                if m != minute || matches!(e.kind, RESUME | AOD) || e.kind == cmf_wp2_app::LV {
                    minute = m;
                    let _ = draw_clock(api, &mut b, &face, ambient);
                }
                if !ambient {
                    let _ = draw_body(&app, &mut b, &mut face);
                }
            }
            submit(&lv, &mut b);
        }
    }
}
