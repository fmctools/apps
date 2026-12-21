//! handwash: a 20-second hand-washing timer. Open it and start scrubbing: the accelerometer notices the fast
//! back-and-forth of the hands (`src/scrub.rs`), the ring counts down while they scrub and holds when they stop, and
//! the motor buzzes at the end. A tap starts or pauses it by hand. The day's washes are counted in the app's blob.
//!
//! The screen is the stock LVGL kit (`src/screen.rs`); the detector and the countdown are pure code with host tests.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod scrub;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod wash;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::scrub::Scrub;
    use crate::screen::{self, Screen};
    use crate::wash::{seconds_label, today_label, Cue, Day, Tally, Wash, BLOB_LEN};
    use cmf_wp2_app::lv::{Batch, Lv};
    use cmf_wp2_app::{Api, BUTTON, LV, MOTION, PAUSE, RESUME};
    use cmf_wp2_ui::haptic::{self, Motor, Pattern};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// LVGL 8.3 `LV_EVENT_CLICKED`.
    const CLICKED: i16 = 7;
    /// Three firm pulses: wet hands at a sink need more than a tick.
    const BUZZ: Pattern = Pattern::new(&[(800, 250), (0, 150), (800, 250), (0, 150), (800, 250), (0, 0)]);
    /// The panel stays lit this long after the last change.
    const LIT_MS: u32 = 30_000;

    fn today(api: &Api) -> Option<Day> {
        api.time().map(|t| Day { year: t.year, month: t.month, day: t.day })
    }

    fn load(api: &Api) -> Tally {
        let mut buf = [0u8; BLOB_LEN];
        match api.load(&mut buf) {
            n if n == BLOB_LEN as i32 => Tally::decode(&buf),
            _ => Tally::default(),
        }
    }

    struct App {
        api: &'static Api,
        b: Batch,
        lv: Lv,
        s: Screen,
        wash: Wash,
        tally: Tally,
        /// (seconds, phase, count) on the panel now, to skip batches that change nothing.
        drawn: Option<(u32, &'static str, u16)>,
        lit_until: Option<u32>,
        /// The accelerometer is on: scrubbing starts the timer. Without it only a tap does, and the screen says so.
        sensor: bool,
    }

    impl App {
        fn redraw(&mut self, now: u32) {
            let shown = (self.wash.seconds(now), self.wash.label(self.sensor), self.tally.today(today(self.api)));
            if self.drawn == Some(shown) {
                return;
            }
            let (mut t, mut c) = ([0u8; 2], [0u8; 9]);
            let (time, count) = (seconds_label(shown.0, &mut t), today_label(shown.2, &mut c));
            if screen::draw(&mut self.b, &self.s, time, self.wash.ring(now), shown.1, count)
                .and_then(|_| self.b.submit(&self.lv))
                .is_ok()
            {
                self.drawn = Some(shown);
            }
        }

        fn light(&mut self, now: u32) {
            if self.lit_until.is_none() {
                self.api.keep_screen_on(true);
            }
            self.lit_until = Some(now.wrapping_add(LIT_MS));
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than ABI 1.2
        let Some(mut b) = Batch::new() else { return -1 };
        // each font in a batch of its own: a missing file stops the batch it is in
        for (slot, font) in screen::FONTS {
            if b.font(slot, font).and_then(|_| b.submit(&lv)).is_err() {
                return 1;
            }
        }
        let Ok(s) = screen::build(&mut b) else { return 2 };
        if b.submit(&lv).is_err() {
            return 3;
        }

        // non-zero on a loader without motion (-22 on older ones): the timer still works by tap
        let sensor = api.accelerometer(true) == 0;
        let mut app = App { api, b, lv, s, wash: Wash::default(), tally: load(api), drawn: None, lit_until: None, sensor };
        let mut scrub = Scrub::new();
        let mut motor = Motor::new(api);
        let mut last_batch = None;
        let mut now = api.now();
        app.light(now);
        app.redraw(now);

        loop {
            motor.update();
            let mut wait = u32::MAX;
            for w in [app.wash.wake_in(now), motor.wait(), app.lit_until.map(|t| t.wrapping_sub(now).min(LIT_MS))] {
                wait = wait.min(w.unwrap_or(u32::MAX));
            }
            let e = api.event(wait);
            now = api.now();
            let mut cue = Cue::None;
            match e {
                Some(e) if e.kind == BUTTON => break,
                Some(e) if e.kind == MOTION => {
                    if let Some(m) = api.motion() {
                        if last_batch != Some(m.ms) {
                            last_batch = Some(m.ms);
                            for sample in m.samples() {
                                scrub.feed(sample.accel);
                            }
                        }
                    }
                }
                Some(e) if e.kind == LV && e.y == CLICKED && e.x >= 0 && e.x as u16 == app.s.page.0 => {
                    cue = app.wash.tap(now);
                    app.light(now);
                }
                Some(e) if e.kind == PAUSE => {
                    motor.off();
                    app.wash.interrupt(now);
                    loop {
                        match api.event(u32::MAX) {
                            Some(e) if e.kind == RESUME => break,
                            Some(e) if e.kind == BUTTON => return 0,
                            _ => {}
                        }
                    }
                    now = api.now();
                    scrub.reset(); // the samples from before the popup are stale
                    last_batch = None;
                    app.drawn = None;
                }
                Some(e) if e.kind == RESUME => app.drawn = None,
                _ => {}
            }
            let before = app.wash.phase;
            if cue == Cue::None {
                cue = app.wash.step(now, scrub.on());
            }
            match cue {
                Cue::Started => motor.play(haptic::TICK),
                Cue::Finished => {
                    motor.play(BUZZ);
                    app.tally.add(today(api));
                    api.save(&app.tally.encode());
                }
                Cue::None => {}
            }
            if cue != Cue::None || app.wash.phase != before {
                app.light(now);
            }
            if let Some(t) = app.lit_until {
                if (now.wrapping_sub(t) as i32) >= 0 {
                    api.keep_screen_on(false);
                    app.lit_until = None;
                }
            }
            app.redraw(now);
        }
        motor.off();
        api.accelerometer(false);
        api.keep_screen_on(false);
        0
    }
}
