//! game-day: one NFL team's games on the wrist, from ESPN's public data through FMC Companion's `http.get`.
//!
//! - Before a game: the opponent, the day and time of kickoff in the watch's own 12 or 24-hour clock, a countdown,
//!   the record; the ring fills over the last week before kickoff.
//! - During a game: the score, the quarter and the clock, every 20 s while the screen is on; the ring is the game
//!   time played. A score by the team buzzes (a touchdown long, a field goal twice, anything else once) and its word
//!   ("Touchdown!") stays at the top for 45 s.
//! - After: the final score, won or lost, the record and the next game's day.
//!
//! The menu app, a page next to the watch face (`PAGE`) and a widget card (`WIDGET`) show the same. The team is
//! Chicago until the settings page on the phone picks another (phone storage key `team`, ESPN's team id). Nothing
//! but the team id and public game data goes over Bluetooth.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod date;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod espn;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod json;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod teams;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// no button glyphs: the screen is text, a ring and the clock
cmf_look::glyph_slots!(0);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{Model, SAVE_LEN, Wall};
    use crate::screen::{self, Hours, Line, SCORED_MS};
    use crate::view::View;
    use cmf_look::{self as look, Batch, Clock};
    use cmf_wp2_app::{Api, BUTTON, HourFormat, MSG_MAX, PAUSE, RESUME};
    use cmf_wp2_ui::haptic::{Motor, Pattern};
    use companion_rpc::JOINED_MAX;
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    /// three long, like a horn
    const TOUCHDOWN: Pattern = Pattern::new(&[(1000, 300), (0, 120), (1000, 300), (0, 120), (1000, 600), (0, 0)]);
    const FIELD_GOAL: Pattern = Pattern::new(&[(1000, 250), (0, 120), (1000, 250), (0, 0)]);
    const POINT: Pattern = Pattern::new(&[(900, 220), (0, 0)]);

    // the model holds the 3.7 KiB body: off the 8 KiB stack
    static mut MODEL: Model = Model::new();

    fn wall(api: &Api) -> Wall {
        api.time().map_or(Wall::default(), |t| Wall {
            local_min: (t.ms() / 60_000) as i64,
            offset_min: t.utc_offset_min,
        })
    }

    fn hours(api: &Api) -> Hours {
        match api.hour_format() {
            Some(HourFormat::TwentyFour) => Hours::TwentyFour,
            _ => Hours::Twelve, // an older loader: the US default
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let m = unsafe { &mut *addr_of_mut!(MODEL) };
        let mut saved = [0u8; SAVE_LEN];
        let n = api.load(&mut saved).clamp(0, SAVE_LEN as i32) as usize;
        m.load(&saved[..n]);
        let accent = look::accent(api);
        let Ok(mut view) = View::new(&mut b, accent) else { return 2 };
        let mut clock = Clock::new(api);
        if clock.add(&mut b, view.layer).is_err() || b.submit(&lv).is_err() {
            return 3;
        }
        let mut h = hours(api);
        let mut motor = Motor::new(api);
        let mut card: Option<(Line, Line)> = None;
        let mut out = [0u8; JOINED_MAX];
        let mut msgs = [None, None];
        let mut msg = [0u8; MSG_MAX];
        let mut paused = false;
        m.look(api.now());
        loop {
            motor.update();
            let now = api.now();
            let w = wall(api);
            if !paused {
                m.poll(now, w, &mut out, &mut msgs);
                for part in msgs.iter().flatten() {
                    api.send(part); // -107 with no phone, -11 outbox full: the call's retry asks again
                }
                if let Some(points) = m.take_buzz() {
                    motor.play(match points {
                        6.. => TOUCHDOWN,
                        3 => FIELD_GOAL,
                        _ => POINT,
                    });
                }
                m.take_changed();
                let s = screen::screen(m, now, w, h);
                let mut drew = view.update(&mut b, &s).unwrap_or(false);
                drew |= clock.tick(&mut b, api).unwrap_or(false);
                if drew && b.submit(&lv).is_err() {
                    b.clear();
                    view.forget(); // refused: draw it all again next turn
                }
                let c = screen::card(&s);
                if card != Some(c) {
                    api.widget(c.0.as_str(), c.1.as_str()); // -22 on a loader without widgets
                    card = Some(c);
                }
            }
            if m.take_dirty() {
                let n = m.save(&mut saved);
                api.save(&saved[..n]);
            }
            let scored = m.scored.map_or(u32::MAX, |sc| SCORED_MS.saturating_sub(now.wrapping_sub(sc.at)) + 50);
            let wait = if paused {
                u32::MAX
            } else {
                m.wait(now, w)
                    .min(clock.wait(api).unwrap_or(60_000)) // the countdown and the clock
                    .min(scored)
                    .min(motor.wait().unwrap_or(u32::MAX))
            };
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages and an answer is up to 32
            while let Some(r) = api.recv(&mut msg) {
                m.take(r, api.now());
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON => {
                    motor.off();
                    return 0;
                }
                PAUSE => {
                    motor.off();
                    m.pause();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    h = hours(api);
                    view.forget();
                    m.resume(api.now());
                }
                _ => {}
            }
        }
    }
}
