//! horizon: a watch face (`app_features!(FACE)`) in ink and paper. The hour stands on the
//! horizon and the sun crosses the sky once an hour, its number the minute. On the hour it sets, the digit that changed
//! rolls and the next one rises; at 19:00 the moon does, and paper and ink change places. A tap shows the other half of
//! the day. The always-on frame is the same picture in grey, without the text.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code, unused_imports))]

mod typeface;

use cmf_wp2_app::{Api, BUTTON, Battery, Event, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP, Time};
use cmf_wp2_ui::motion::{cos, ease_in, ease_in_out, ease_out, lerp, sin};
use face_kit::{AOD, FACE, Along, Placed, Row, paint, place, roll, rolled};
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

const PAPER: Rgb = Rgb(231, 235, 239);
const INK: Rgb = Rgb(16, 20, 33);
const HORIZON: i32 = 286;
/// The middle of the greeting's first line.
const GOOD: i32 = HORIZON + 38;
const SKY: i32 = 172;
/// Minutes (of [`ONE`]) at which the sun is out of sight: before it rises, after it sets.
const LOW: i32 = -7 * ONE;
const SET: i32 = 67 * ONE;
const ALL: (i32, i32) = (0, SIZE);
const ABOVE: (i32, i32) = (70, HORIZON);

const DAYS: [&str; 7] = ["SUN ", "MON ", "TUE ", "WED ", "THU ", "FRI ", "SAT "];
const MONTHS: [&str; 12] =
    [" JAN", " FEB", " MAR", " APR", " MAY", " JUN", " JUL", " AUG", " SEP", " OCT", " NOV", " DEC"];

/// One moment of the dial.
#[derive(Clone, Copy)]
struct Scene {
    t: Time,
    bat: Option<Battery>,
    /// the hour that rolls out, and how far ([`roll`])
    old: u8,
    roll: i32,
    /// 0 day, [`ONE`] night
    night: i32,
    moon: bool,
    /// where the sun is, in minutes of [`ONE`]
    at: i32,
    /// the greeting: which, and how far in each of its two words is ([`ONE`] in place, past it on the way out)
    greet: usize,
    words: [i32; 2],
    ambient: bool,
}

fn two(n: u8) -> [u8; 2] {
    [b'0' + n / 10 % 10, b'0' + n % 10]
}

fn text(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("")
}

fn greeting(hour: u8) -> usize {
    match hour {
        5..=11 => 0,
        12..=16 => 1,
        17..=21 => 2,
        _ => 3,
    }
}

/// The angle of a minute (of [`ONE`]) in the sky: 12° over the horizon on the left at 0, on the right at 60.
fn sky(at: i32) -> u16 {
    (34953 + at * 28399 / (60 * ONE)) as u16
}

fn on(r: i32, a: u16) -> (i32, i32) {
    (16 * C + (16 * r * cos(a) >> 14), 16 * HORIZON + (16 * r * sin(a) >> 14))
}

impl Scene {
    fn paint(&self, api: &Api, rows: (i32, i32)) {
        let (bg, fg) = if self.ambient {
            (Rgb(0, 0, 0), Rgb(148, 154, 162))
        } else {
            (PAPER.mix(INK, self.night), INK.mix(PAPER, self.night))
        };
        let (day, month) = (two(self.t.day), MONTHS[usize::from(self.t.month.clamp(1, 12)) - 1]);
        let pct = self.bat.map_or(0, |b| b.percent.min(100));
        let hundred = if pct == 100 { "1" } else { "" };
        let (mut b0, mut b1, mut b2, mut b3, mut b4) = ([Placed::default(); 12], [Placed::default(); 4], [Placed::default(); 4],
            [Placed::default(); 9], [Placed::default(); 2]);
        let l = &LABELS;
        let date = place(l, &[DAYS[usize::from(self.t.weekday % 7)], text(&day), month], 14, 24, Along::Under(208, 24000), &mut b0);
        let bat = place(l, &[hundred, text(&two(pct)), "%"], 14, 24, Along::Under(208, 8768), &mut b1);
        let word = ["MORNING", "AFTERNOON", "EVENING", "NIGHT"][self.greet];
        let good = place(l, &["GOOD"], 15, 24, Along::Middle(C, GOOD), &mut b2);
        let word = place(l, &[word], 15, 24, Along::Middle(C, GOOD + 24), &mut b3);
        let (shown, a) = (self.at.clamp(0, 60 * ONE), sky(self.at));
        // further out at the sides: two figures are wider than high
        let (nx, ny) = on(SKY + 28 + (cos(sky(shown)).abs() >> 11), sky(shown));
        let minute = place(l, &[text(&two((shown / ONE % 60) as u8))], 16, 8, Along::Middle((nx + 8) / 16, (ny + 8) / 16), &mut b4);
        // the number fades away with the sun under the horizon
        let seen = ONE - ((shown - self.at).abs() / 2).min(ONE);
        let (sx, sy) = on(SKY, a);
        // a step of a minute is one ray: the sun is upright on every minute
        let ray = |i: u16| (self.at * 8) as u16 + i * 8192;
        let rays: [(i32, i32); 8] = core::array::from_fn(|i| (cos(ray(i as u16)), sin(ray(i as u16))));

        paint(api, rows.0, rows.1, bg, |r: &mut Row| {
            if r.y < HORIZON {
                r.arc(16 * C, 16 * HORIZON, 16 * SKY, 28, 32768, 32767, fg, if self.ambient { 0 } else { 240 });
                r.arc(16 * C, 16 * HORIZON, 16 * SKY, 40, 32768, a.clamp(32768, 65535) - 32768, fg, ONE);
                r.disc(sx, sy, 16 * 22, bg, ONE);
                if self.moon {
                    r.crescent(sx, sy, 16 * 12, 100, -80, fg, ONE);
                } else {
                    r.disc(sx, sy, 16 * 7, fg, ONE);
                    for (ux, uy) in rays {
                        let p = |d: i32| (sx + (d * ux >> 14), sy + (d * uy >> 14));
                        let (p, q) = (p(16 * 11), p(16 * 15));
                        r.stroke(p.0, p.1, q.0, q.1, 36, fg, ONE);
                    }
                }
                r.letters(l, minute, 0, ALL, fg, seen);
                rolled(r, &DIGITS, self.old, self.t.hour, self.roll, C - 106, HORIZON - 14, 106, 45, fg);
            }
            r.bar(0, HORIZON, SIZE, 2, fg, ONE);
            if !self.ambient && r.y > HORIZON + 2 {
                for (w, p, y) in [(good, self.words[0], GOOD), (word, self.words[1], GOOD + 24)] {
                    // each word in a box of its own, up into place and on up out of it
                    r.letters(l, w, (ONE - p) * 22 / ONE, (y - 10, y + 11), fg, ONE);
                }
                r.letters(l, date, 0, ALL, fg, ONE);
                if self.bat.is_some() {
                    r.letters(l, bat, 0, ALL, fg, ONE);
                }
            }
        });
        api.show();
    }
}

/// How far `ms` is into the `len` ms that start at `from`, of [`ONE`].
fn part(ms: u32, from: u32, len: u32) -> i32 {
    (ms.saturating_sub(from).min(len) * ONE as u32 / len) as i32
}

/// Plays `f` over `total` ms, `rows` of it, and leaves its end on the whole dial. Stops at any event; returns it.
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
    f(total).paint(api, ALL);
    e
}

/// Wake up: the sun runs from the edge of the sky to its minute, the greeting comes in.
fn rise(api: &Api, s: Scene) -> Option<Event> {
    play(api, 1000, ALL, |ms| Scene {
        at: lerp(LOW, s.at, ease_in_out(part(ms, 0, 1000))),
        words: [ease_out(part(ms, 350, 350)), ease_out(part(ms, 450, 350))],
        ..s
    })
}

/// From one hour, or one half of the day, to another: the sky sets, the light changes, the digit rolls, the sky rises.
fn turn(api: &Api, was: Scene, s: Scene) -> Option<Event> {
    let greets = was.greet != s.greet;
    play(api, 1900, ALL, |ms| {
        let down = ms < 750;
        let words = match (greets, down) {
            (false, _) => [ONE; 2],
            (_, true) => [ONE + ease_in(part(ms, 450, 200)), ONE + ease_in(part(ms, 550, 200))],
            _ => [ease_out(part(ms, 1000, 350)), ease_out(part(ms, 1120, 350))],
        };
        Scene {
            old: was.t.hour,
            roll: roll(ms.saturating_sub(850)),
            night: lerp(was.night, s.night, part(ms, 600, 300)),
            moon: if down { was.moon } else { s.moon },
            at: if down { lerp(was.at, SET, ease_in(part(ms, 0, 700))) } else { lerp(LOW, s.at, ease_out(part(ms, 900, 1000))) },
            greet: if down { was.greet } else { s.greet },
            words,
            ..s
        }
    })
}

fn run(api: &'static Api) -> i32 {
    api.status_bar(false); // the face is the time
    let (mut ambient, mut paused, mut wake, mut flip) = (false, false, true, false);
    let mut shown: Option<Scene> = None;
    let mut down = (0, 0, 0);
    loop {
        let t = api.time().unwrap_or_default();
        let mut next = None;
        if !paused {
            let moon = (7..19).contains(&t.hour) == flip;
            let s = Scene {
                t,
                bat: api.battery(),
                old: t.hour,
                roll: ONE,
                night: if moon { ONE } else { 0 },
                moon,
                at: i32::from(t.minute) * ONE,
                greet: greeting(t.hour),
                words: [ONE; 2],
                ambient,
            };
            next = match shown.filter(|_| !wake && !ambient) {
                _ if ambient => {
                    s.paint(api, ALL);
                    None
                }
                None => rise(api, s),
                Some(was) if was.moon != moon || was.t.hour != t.hour => turn(api, was, s),
                Some(was) => play(api, 450, ABOVE, |ms| Scene { at: lerp(was.at, s.at, ease_in_out(part(ms, 0, 450))), ..s }),
            };
            (shown, wake) = (Some(s), false);
        }
        // until the next minute; the time again, the animation took some of it
        let now = api.time().unwrap_or_default();
        let wait = if paused { u32::MAX } else { (60 - u32::from(now.second).min(59)) * 1000 - u32::from(now.millis).min(999) };
        let wait = if now.minute != t.minute { 0 } else { wait };
        let Some(e) = next.or_else(|| api.event(wait)) else { continue };
        match e.kind {
            BUTTON => return 0, // from the Apps menu; as the face the button stays with the watch
            AOD => (ambient, wake) = (e.delta != 0, e.delta == 0),
            PAUSE => paused = true,
            RESUME => (paused, wake) = (false, true),
            TOUCH_DOWN => down = (e.x, e.y, api.now()),
            // a tap, not a swipe to the cards or a long press; TOUCH_UP's point is up to 62 px off (233 reads 202)
            TOUCH_UP if (e.x - down.0).abs() < 80 && (e.y - down.1).abs() < 80 && api.now().wrapping_sub(down.2) < 400 => {
                flip = !flip;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_crosses_the_sky_once_an_hour() {
        let y = |m: i32| on(SKY, sky(m * ONE)).1; // 1/16 px
        assert!((y(0) - y(60)).abs() < 16); // as high at both ends
        assert!((y(30) - 16 * (HORIZON - SKY)).abs() < 16); // overhead at half past
        assert!((0..30).all(|m| y(m + 1) < y(m)) && (30..60).all(|m| y(m + 1) > y(m)));
        // out of sight before it rises and after it sets
        assert!(on(SKY, sky(LOW)).1 > 16 * (HORIZON + 15) && on(SKY, sky(SET)).1 > 16 * (HORIZON + 15));
    }

    #[test]
    fn every_hour_has_a_greeting() {
        assert_eq!([0, 4, 5, 11, 12, 16, 17, 21, 22, 23].map(greeting), [3, 3, 0, 0, 1, 1, 2, 2, 3, 3]);
    }
}
