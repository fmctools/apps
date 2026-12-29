//! focus-timer: an adjustable focus session on the watch. The crown sets the length (±1 minute), the white pill
//! starts, pauses and restarts it, and three motor pulses tell the user it is over. The chosen length survives a
//! restart in the app's 4 KiB blob.
//!
//! The screen is the stock LVGL kit in black and white (`src/screen.rs`); the state machine and the pulse pattern
//! are pure code with host tests (`src/timer.rs`).
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod timer;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::screen::{self, Screen};
    use crate::timer::{Buzz, Focus, Phase, BLOB, BUZZ_HZ};
    use cmf_wp2_app::lv::{Batch, Lv, StockFont};
    use cmf_wp2_app::{stock, Api, Ongoing, ALARM, BUTTON, CROWN, LV, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// LVGL 8.3 `LV_EVENT_CLICKED`.
    const CLICKED: i16 = 7;

    /// The session's clock: the watch's own. `api.now()` may stand still in deep sleep and starts over with the watch.
    // ponytail: a session that runs while the clock is set or changes its zone shows a wrong time left; the watch's alarm
    // still ends it on time, unless the clock went past the end
    fn clock(api: &Api) -> u32 {
        api.time().map_or_else(|| api.now(), |t| t.ms() as u32)
    }

    fn load(api: &Api) -> Focus {
        let mut buf = [0u8; BLOB];
        let n = api.load(&mut buf).clamp(0, BLOB as i32) as usize;
        Focus::load(&buf[..n], clock(api))
    }

    fn save(api: &Api, f: &Focus) {
        api.save(&f.save());
    }

    /// The session began, stopped or ended. It goes on with the app closed: the watch's alarm opens the app at the end,
    /// and the watch face shows a chip until then. An older firmware has neither.
    fn hand_over(api: &Api, f: &Focus) {
        let run = f.run_ms(clock(api));
        api.alarm(run.map_or(0, |(_, left)| left));
        api.ongoing(run.map(|(total_ms, left_ms)| Ongoing::Countdown { total_ms, left_ms }));
        save(api, f);
    }

    /// One batch: countdown, ring, hint and button word. `drawn` keeps the last countdown that reached the panel.
    fn redraw(b: &mut Batch, lv: &Lv, s: &Screen, f: &Focus, now: u32, drawn: &mut u32) {
        let mut buf = [0u8; 5];
        let text = f.label(now, &mut buf);
        let arc = f.arc(now);
        if screen::draw(b, s, text, arc, f.hint(), f.action()).and_then(|_| b.submit(lv)).is_ok() {
            *drawn = f.remaining_s(now);
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 }; // loader older than ABI 1.2
        let Some(mut b) = Batch::new() else { return -1 };

        // Each font in a batch of its own: a missing file stops the batch it is in.
        for (slot, font) in [
            (screen::FONT_UI, stock::SYSTEM_FONT),
            (screen::FONT_TIME, StockFont::F48M),
            (screen::FONT_SMALL, StockFont::F18M),
        ] {
            if screen::open_font(&mut b, slot, font).and_then(|_| b.submit(&lv)).is_err() {
                return 1;
            }
        }
        let Ok(s) = screen::build(&mut b) else { return 2 };
        if b.submit(&lv).is_err() {
            return 3;
        }

        let mut focus = load(api);
        let mut buzz = Buzz::default();
        let mut drawn = u32::MAX; // force the first paint
        let mut now = clock(api);
        redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
        if focus.phase == Phase::Running {
            hand_over(api, &focus); // the chip does not outlive a restart of the watch
        }

        loop {
            let _ = buzz.poll(api.now()).map(|duty| api.vibrate(duty, BUZZ_HZ));

            if focus.phase == Phase::Running {
                let left = focus.remaining_s(now);
                if left == 0 {
                    focus.phase = Phase::Done;
                    buzz.start(api.now());
                    hand_over(api, &focus);
                    redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                } else if left != drawn {
                    redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                }
            }

            let timeout = if focus.phase == Phase::Running { 200 } else { buzz.wait(api.now()).unwrap_or(u32::MAX) };
            let Some(e) = api.event(timeout) else {
                now = clock(api);
                continue;
            };
            now = clock(api);

            match e.kind {
                BUTTON => break,
                CROWN => {
                    if focus.adjust(e.delta as i32) {
                        save(api, &focus);
                        redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                    }
                }
                LV => {
                    if e.y == CLICKED && e.x >= 0 && e.x as u16 == s.button.0 {
                        match focus.phase {
                            Phase::Idle => focus.start(now),
                            // stop the ringing and keep what is left, so the next tap resumes
                            Phase::Running => {
                                buzz.stop();
                                api.vibrate(0, 0);
                                focus.pause(now);
                            }
                            Phase::Done => focus.reset(),
                        }
                        hand_over(api, &focus);
                        redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                    }
                }
                // opened for it, or the watch's clock was ahead of the app's; `Done` has rung already
                ALARM if focus.phase != Phase::Done => {
                    focus.phase = Phase::Done;
                    if e.x != 1 {
                        buzz.start(api.now()); // 1: it rang over another app already
                    }
                    hand_over(api, &focus);
                    redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                }
                PAUSE => {
                    // a stock popup covers the app: motor off, then wait. The deadline keeps counting.
                    buzz.stop();
                    api.vibrate(0, 0);
                    loop {
                        match api.event(u32::MAX) {
                            Some(e) if e.kind == RESUME => break,
                            Some(e) if e.kind == BUTTON => {
                                save(api, &focus);
                                return 0;
                            }
                            _ => {}
                        }
                    }
                    now = clock(api);
                    drawn = u32::MAX;
                    redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                }
                RESUME => {
                    now = clock(api);
                    drawn = u32::MAX;
                    redraw(&mut b, &lv, &s, &focus, now, &mut drawn);
                }
                _ => {}
            }
        }

        api.vibrate(0, 0); // the loader cuts it too, but the app's own pattern has to stop
        save(api, &focus);
        0
    }
}
