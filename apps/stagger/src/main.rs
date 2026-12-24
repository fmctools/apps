//! stagger: a watch face (`app_features!(FACE)`): the hour and the minutes in heavy round
//! figures, one step apart, the date and the seconds in the gaps, and four rows of dots round the rim: how much of the
//! battery is left and of the day, the week and the year is gone. A digit that changes rolls as in figOS, and only
//! it. The always-on frame is the hour and the minutes in grey.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code, unused_imports))]

mod typeface;

use cmf_wp2_app::{Api, BUTTON, Battery, Event, PAUSE, RESUME, Time};
use cmf_wp2_ui::motion::{cos, ease_out, sin};
use face_kit::{AOD, FACE, Along, Placed, ROLL_MS, Row, paint, place, roll, rolled};
use cmf_wp2_ui::{C, ONE, Rgb, SIZE};
use typeface::{DIGITS, LABELS};

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(run);
// nothing to set it as on the Watch 3 Pro
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(FACE, cmf_wp2_app::MODEL_WP2);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();

/// Host tests only.
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

const BLACK: Rgb = Rgb(0, 0, 0);
const LIME: Rgb = Rgb(200, 240, 90);
const CREAM: Rgb = Rgb(242, 244, 238);
const GREY: Rgb = Rgb(150, 156, 152);
/// clockwise from 12: battery, week, day, year
const GAUGES: [(&str, Rgb); 4] =
    [("BAT ", Rgb(70, 210, 190)), ("WEEK ", Rgb(250, 196, 90)), ("DAY ", LIME), ("YEAR ", Rgb(255, 120, 90))];
const DOTS: i32 = 10;
const RIM: i32 = 216;

const ALL: (i32, i32) = (0, SIZE);
/// Base lines of the hour and the minutes, and their left edges.
const HOUR: (i32, i32) = (92, 223);
const MINUTE: (i32, i32) = (186, 353);
const STEP: i32 = 94;
const RISE: i32 = 49;
/// The middle of the seconds.
const SECOND: (i32, i32) = (122, 300);
const FIGURES: (i32, i32) = (HOUR.1 - 118, MINUTE.1 + 6);
const TICK: (i32, i32) = (SECOND.1 - 22, SECOND.1 + 23);

const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

#[derive(Clone, Copy)]
struct Scene {
    t: Time,
    bat: Option<Battery>,
    /// the time that rolls out: hour, minute, second
    old: [u8; 3],
    roll: [i32; 3],
    /// how much of the gauges is there
    fill: i32,
    ambient: bool,
}

fn two(n: u8) -> [u8; 2] {
    [b'0' + n / 10 % 10, b'0' + n % 10]
}

fn text(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("")
}

/// Permille of the battery left and of the week, the day and the year gone, in the order of [`GAUGES`].
fn gone(t: &Time, bat: Option<Battery>) -> [Option<i32>; 4] {
    const BEFORE: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let minutes = i32::from(t.hour) * 60 + i32::from(t.minute);
    let leap = i32::from((t.year % 4 == 0 && t.year % 100 != 0) || t.year % 400 == 0);
    let days = BEFORE[usize::from(t.month.clamp(1, 12)) - 1] + i32::from(t.day.max(1)) - 1 + if t.month > 2 { leap } else { 0 };
    let since_monday = i32::from((t.weekday + 6) % 7);
    [
        bat.map(|b| i32::from(b.percent.min(100)) * 10),
        Some((since_monday * 1440 + minutes) * 1000 / (7 * 1440)),
        Some(minutes * 1000 / 1440),
        Some((days * 1440 + minutes) / 10 * 1000 / ((365 + leap) * 144)),
    ]
}

impl Scene {
    fn paint(&self, api: &Api, rows: (i32, i32)) {
        let l = &LABELS;
        let (hour, minute) = if self.ambient { (GREY, GREY) } else { (LIME, CREAM) };
        let mut names = [[Placed::default(); 8]; 4];
        let mut dots = [(0, 0, BLACK); 4 * DOTS as usize];
        for (i, (value, (name, color))) in gone(&self.t, self.bat).into_iter().zip(GAUGES).enumerate() {
            // a quarter each: the name at its start, the dots after it
            let from = 49152u16.wrapping_add(i as u16 * 16384);
            let Some(v) = value else { continue };
            let (tens, v100) = (two((v / 10) as u8), v >= 1000);
            let (r, mid) = (RIM, from.wrapping_add(3900));
            let way = if i == 0 || i == 3 { Along::Over(r, mid) } else { Along::Under(r, mid) };
            place(l, &[name, if v100 { "1" } else { "" }, text(&tens)], 13, 20, way, &mut names[i]);
            for d in 0..DOTS {
                let a = from.wrapping_add((7500 + d * 850) as u16);
                let on = (v * self.fill / ONE - d * 100).clamp(0, 100) * ONE / 100;
                dots[i * DOTS as usize + d as usize] =
                    (16 * C + (16 * RIM * cos(a) >> 14), 16 * C + (16 * RIM * sin(a) >> 14), color.scale(ONE / 4).mix(color, on));
            }
        }
        let (mut b0, mut b1) = ([Placed::default(); 3], [Placed::default(); 2]);
        let weekday = place(l, &[DAYS[usize::from(self.t.weekday % 7)]], 21, 16, Along::Middle(343, 157), &mut b0);
        let day = place(l, &[text(&two(self.t.day))], 36, 0, Along::Middle(343, 197), &mut b1);
        // the seconds, a letter each: only the one that changed rolls
        let (now, old) = (two(self.t.second), two(self.old[2]));
        let mut sec = [[[Placed::default(); 1]; 2]; 2];
        for (i, s) in sec.iter_mut().enumerate() {
            let at = Along::Middle(SECOND.0 - 14 + 28 * i as i32, SECOND.1);
            place(l, &[text(&old[i..=i])], 36, 0, at, &mut s[0]);
            place(l, &[text(&now[i..=i])], 36, 0, at, &mut s[1]);
        }
        let p = self.roll[2];

        paint(api, rows.0, rows.1, BLACK, |r: &mut Row| {
            rolled(r, &DIGITS, self.old[0], self.t.hour, self.roll[0], HOUR.0, HOUR.1, STEP, RISE, hour);
            rolled(r, &DIGITS, self.old[1], self.t.minute, self.roll[1], MINUTE.0, MINUTE.1, STEP, RISE, minute);
            if self.ambient {
                return;
            }
            for (x, y, c) in dots {
                r.disc(x, y, 16 * 4 + 8, c, ONE);
            }
            for (name, (_, c)) in names.iter().zip(GAUGES) {
                r.letters(l, name, 0, ALL, c, ONE);
            }
            r.letters(l, weekday, 0, ALL, GAUGES[3].1, ONE);
            r.letters(l, day, 0, ALL, CREAM, ONE);
            for (i, s) in sec.iter().enumerate() {
                if now[i] == old[i] || p >= ONE {
                    r.letters(l, &s[1], 0, TICK, GAUGES[0].1, ONE);
                } else {
                    r.letters(l, &s[0], -p * 16 / ONE, TICK, GAUGES[0].1, (ONE - p * 8 / 5).max(0));
                    r.letters(l, &s[1], (ONE - p) * 16 / ONE, TICK, GAUGES[0].1, (p * 7 / 5 - ONE / 5).clamp(0, ONE));
                }
            }
        });
        api.show();
    }
}

/// Plays `f` over `total` ms, `rows` of it, its end included. Stops at any event; returns it.
fn play(api: &Api, total: u32, rows: (i32, i32), f: impl Fn(u32) -> Scene) -> Option<Event> {
    let start = api.now();
    let mut e = None;
    while e.is_none() {
        let ms = api.now().wrapping_sub(start);
        if ms >= total {
            break;
        }
        f(ms).paint(api, rows);
        e = api.event(5);
    }
    f(total).paint(api, rows);
    e
}

fn run(api: &'static Api) -> i32 {
    api.status_bar(false); // the face is the time
    let (mut ambient, mut paused, mut wake) = (false, false, true);
    let mut shown = Time::default();
    loop {
        let t = api.time().unwrap_or_default();
        let mut next = None;
        if !paused {
            let s = Scene { t, bat: api.battery(), old: [shown.hour, shown.minute, shown.second], roll: [ONE; 3], fill: ONE, ambient };
            if ambient {
                s.paint(api, ALL);
            } else if wake {
                // every digit rolls in from the one before it
                let before = |n: u8| (n / 10 + 9) % 10 * 10 + (n % 10 + 9) % 10;
                let s = Scene { old: [t.hour, t.minute, t.second].map(before), ..s };
                next = play(api, 800, ALL, |ms| Scene {
                    roll: [roll(ms), roll(ms.saturating_sub(120)), roll(ms.saturating_sub(240))],
                    fill: ease_out((ms * ONE as u32 / 800) as i32),
                    ..s
                });
            } else {
                let minute = (shown.hour, shown.minute) != (t.hour, t.minute);
                next = play(api, ROLL_MS, if minute { FIGURES } else { TICK }, |ms| Scene { roll: [roll(ms); 3], ..s });
                if minute {
                    s.paint(api, ALL); // the gauges and the date
                }
            }
            (shown, wake) = (t, false);
        }
        // until the next second, the next minute in the always-on frame; the time again, a roll took some of it
        let now = api.time().unwrap_or_default();
        let rest = 1000 - u32::from(now.millis).min(999);
        let (wait, late) = match (paused, ambient) {
            (true, _) => (u32::MAX, false),
            (_, true) => ((59 - u32::from(now.second).min(59)) * 1000 + rest, now.minute != t.minute),
            _ => (rest, now.second != t.second),
        };
        let Some(e) = next.or_else(|| api.event(if late { 0 } else { wait })) else { continue };
        match e.kind {
            BUTTON => return 0, // from the Apps menu; as the face the button stays with the watch
            AOD => (ambient, wake) = (e.delta != 0, e.delta == 0),
            PAUSE => paused = true,
            RESUME => (paused, wake) = (false, true),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: u16, month: u8, day: u8, weekday: u8, hour: u8, minute: u8) -> [Option<i32>; 4] {
        gone(&Time { year, month, day, weekday, hour, minute, ..Time::default() }, None)
    }

    #[test]
    fn gauges_run_from_empty_to_full() {
        // Monday, 1 January 2029, and Sunday, 31 December of the leap year 2028
        assert_eq!(at(2029, 1, 1, 1, 0, 0), [None, Some(0), Some(0), Some(0)]);
        assert_eq!(at(2028, 12, 31, 0, 23, 59), [None, Some(999), Some(999), Some(999)]);
        // noon of the middle of an ordinary year
        assert_eq!(at(2026, 7, 2, 4, 12, 0), [None, Some(500), Some(500), Some(500)]);
        let full = Battery { percent: 100, charging: false, full: true, charger: false };
        assert_eq!(gone(&Time::default(), Some(full))[0], Some(1000));
    }
}
