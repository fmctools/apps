//! alien-face: a watch face (`app_features!(FACE)`) that draws the bright green Omnitrix hourglass filling the
//! screen, with the black battery percentage and today's steps at a fixed line near the top, the black time below
//! them in the top lobe, one of the ten original Ben 10 aliens in dark green in the centre (picked at random
//! every time the watch wakes) and the black date in the bottom lobe, all clipped inside the figure.
//!
//! Nothing here is a bitmap: the silhouettes and the clock digits are 1-bit masks stored as horizontal spans
//! (`src/assets.gen.rs`, built by `tools/gen_assets.py`) and painted with `Api::rect`, so ten 466x466 aliens
//! cost ~26 KiB of the 128 KiB package instead of the 4.3 MiB ten RGB565 frames would.
//!
//! The SDK has no random source and no "screen on" event of its own: the seed comes from the wall clock
//! (`Time::ms`, milliseconds), the boot timer and the battery, and the wake is the `AOD` event (delta 0) the
//! loader sends on a face app when the watch's AOD setting is on. With AOD off there is no wake event at all,
//! so the alien falls back to a hash of the current minute: it changes every minute instead of every wake.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main)]
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]

#[allow(dead_code)]
mod assets;

use cmf_wp2_app::{Api, HourFormat, Time, AOD, BUTTON, RESUME};

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(main);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(cmf_wp2_app::FACE);

/// Host tests and tooling only (the watch and the simulator use the `entry!` above).
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}


const BLACK: u16 = 0x0000;
const HG_GREEN: u16 = 0x37E0; // (49, 255, 0): the Omnitrix hourglass from the reference face
const ALIEN_DARK: u16 = 0x0B62; // (8, 109, 16): alien silhouettes inside the hourglass
const AMBIENT_GREEN: u16 = 0x0A00; // ambient: dim hourglass, keeps the always-on face dark
const LIGHT_GREY: u16 = 0xC618; // (198, 195, 198): ambient time, 6.8:1 on AMBIENT_GREEN

const DATE_X_MAX: i16 = assets::FACE_W as i16;
const DATE_Y: i16 = 388;

/// Fixed top y for the battery/steps line, whatever its length. The worst case is 11 chars ("100% " + 6-digit
/// steps, 176 px wide, x 145..320): at y=34 its 16 px band (rows 34..49) keeps >= 23 px of green on both sides,
/// inside the safe circle, and ends 24 px above TIME_Y=74.
const TOP_Y: i16 = 34;

const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];

/// xorshift32, seeded from the wall clock: no RNG exists in the SDK ABI, but millisecond time when the
/// wake event lands is entropy enough to choose among ten aliens.
fn next_rand(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = if x == 0 { 0x9E37_79B9 } else { x };
    *state
}

/// SplitMix64 finaliser: turns a counter (minutes since 2000, ms) into a well spread u32.
fn mix(mut x: u64) -> u32 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x ^ (x >> 32)) as u32
}

fn seed(api: &Api) -> u32 {
    let wall = api.time().map_or(0, |t| t.ms());
    let mut s = mix(wall) ^ mix(u64::from(api.now()) << 8) ^ mix(u64::from(wall >> 20));
    if let Some(b) = api.battery() {
        s ^= mix(u64::from(b.percent) << 17 | u64::from(b.charging as u8) << 3);
    }
    if s == 0 {
        s = 0x9E37_79B9;
    }
    next_rand(&mut s)
}

/// A fresh alien, guaranteed different from the one on screen.
fn next_alien(state: &mut u32, prev: usize) -> usize {
    let n = assets::ALIEN_COUNT;
    prev.wrapping_add(1 + (next_rand(state) % (n as u32 - 1)) as usize) % n
}

fn minutes_now(api: &Api) -> u64 {
    api.time().map_or(0, |t| t.ms() / 60_000)
}

/// Milliseconds until the wall clock reaches the next minute (1 s floor so a bad clock cannot spin).
fn until_next_minute(api: &Api) -> u32 {
    match api.time() {
        Some(t) => ((60 - u32::from(t.second.min(59))) * 1000)
            .saturating_sub(u32::from(t.millis.min(999)))
            .max(200),
        None => 1000,
    }
}

fn paint(api: &Api, runs: &[u32], ox: i16, oy: i16, color: u16) {
    for &r in runs {
        let y = (r >> 18) as i16;
        let x = ((r >> 9) & 0x1FF) as i16;
        let w = (r & 0x1FF) as u16;
        api.rect(ox + x, oy + y, w, 1, color);
    }
}

/// "HH:MM" in tabular cells; with the watch set to 12-hour the tens digit of a 1..9 hour is left blank.
fn draw_time(api: &Api, hour: u8, minute: u8, twelve: bool, color: u16) {
    let hour = if twelve {
        match hour % 12 {
            0 => 12,
            h => h,
        }
    } else {
        hour.min(23)
    };
    let minute = minute.min(59);
    let mut x = assets::TIME_X;
    let cells = [hour / 10, hour % 10, minute / 10, minute % 10];
    for (i, &d) in cells.iter().enumerate() {
        if i == 2 {
            paint(api, &assets::COLON, x, assets::TIME_Y, color);
            x += assets::COLON_ADV as i16;
        }
        let blank = i == 0 && twelve && hour < 10;
        if !blank {
            paint(api, assets::DIGITS[usize::from(d.min(9))], x, assets::TIME_Y, color);
        }
        x += assets::DIGIT_ADV as i16;
    }
}

/// "TUE 29 DEC" (+ " AM"/" PM" when the watch is on 12-hour) in the loader's 8x8 font at 2x: 16 px per char.
fn draw_date(api: &Api, t: &Time, twelve: bool, color: u16) {
    let mut buf = [0u8; 16];
    let mut n = 0;
    let mut push = |b: &[u8], n: &mut usize| {
        for &c in b {
            if *n < buf.len() {
                buf[*n] = c;
                *n += 1;
            }
        }
    };
    push(DAYS[usize::from(t.weekday) % 7].as_bytes(), &mut n);
    push(b" ", &mut n);
    if t.day >= 10 {
        push(&[b'0' + (t.day / 10) % 10], &mut n);
    }
    push(&[b'0' + t.day % 10], &mut n);
    push(b" ", &mut n);
    push(MONTHS[usize::from(t.month.clamp(1, 12) - 1)].as_bytes(), &mut n);
    if twelve {
        push(if t.hour < 12 { b" AM" } else { b" PM" }, &mut n);
    }
    let x = (DATE_X_MAX - 16 * n as i16) / 2;
    if let Ok(s) = core::str::from_utf8(&buf[..n]) {
        api.text(x, DATE_Y, s, color);
    }
}

fn push_bytes(buf: &mut [u8], n: &mut usize, b: &[u8]) {
    for &c in b {
        if *n < buf.len() {
            buf[*n] = c;
            *n += 1;
        }
    }
}

fn push_u32(buf: &mut [u8], n: &mut usize, mut v: u32) {
    let mut tmp = [0u8; 10];
    let mut len = 0;
    loop {
        tmp[len] = b'0' + (v % 10) as u8;
        len += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while len > 0 {
        len -= 1;
        push_bytes(buf, n, &tmp[len..len + 1]);
    }
}

/// Battery percentage and today's steps in the loader 8x8 font at 2x (16 px/char), centred on a fixed line near the
/// top of the figure (TOP_Y). Each value is omitted when the loader does not provide it.
fn draw_status(api: &Api, color: u16) {
    let battery = api.battery();
    let steps = api.steps();
    if battery.is_none() && steps.is_none() {
        return;
    }
    let mut buf = [0u8; 16];
    let mut n = 0usize;
    if let Some(b) = battery {
        push_u32(&mut buf, &mut n, u32::from(b.percent.min(100)));
        push_bytes(&mut buf, &mut n, b"%");
    }
    if let Some(s) = steps {
        if n > 0 {
            push_bytes(&mut buf, &mut n, b" ");
        }
        push_u32(&mut buf, &mut n, s.today.min(999_999));
    }
    let x = (assets::FACE_W as i16 - 16 * n as i16) / 2;
    if let Ok(s) = core::str::from_utf8(&buf[..n]) {
        api.text(x, TOP_Y, s, color);
    }
}

fn render(api: &Api, alien: usize, ambient: bool, twelve: bool, t: &Time) {
    api.rect(0, 0, assets::FACE_W, assets::FACE_H, BLACK);
    if ambient {
        paint(api, &assets::FIGURE, 0, 0, AMBIENT_GREEN);
        draw_time(api, t.hour, t.minute, twelve, LIGHT_GREY);
    } else {
        paint(api, &assets::FIGURE, 0, 0, HG_GREEN);
        let runs = assets::ALIENS[alien.min(assets::ALIEN_COUNT - 1)];
        paint(api, runs, 0, 0, ALIEN_DARK);
        draw_status(api, BLACK);
        draw_time(api, t.hour, t.minute, twelve, BLACK);
        draw_date(api, t, twelve, BLACK);
    }
    api.show();
}

#[cfg(any(target_os = "none", wp2_sim))]
fn main(api: &'static Api) -> i32 {
    let _ = api.status_bar(false); // the face draws its own time: no loader bar over it
    let twelve = api.hour_format() == Some(HourFormat::Twelve);
    let mut state = seed(api);
    let mut alien = (next_rand(&mut state) % assets::ALIEN_COUNT as u32) as usize;
    let mut ambient = false;
    let mut aod_seen = false; // only an AOD event proves the watch's AOD setting is on
    let mut minute = minutes_now(api);

    loop {
        if let Some(t) = api.time() {
            render(api, alien, ambient, twelve, &t);
        }
        match api.event(until_next_minute(api)) {
            Some(e) => match e.kind {
                BUTTON => return 0, // from the Apps menu; as the face the button stays with the watch
                AOD => {
                    aod_seen = true;
                    if e.delta == 0 {
                        ambient = false;
                        state ^= seed(api);
                        alien = next_alien(&mut state, alien);
                    } else {
                        ambient = true;
                    }
                }
                RESUME => {
                    if !ambient {
                        state ^= seed(api);
                        alien = next_alien(&mut state, alien);
                    }
                }
                _ => {}
            },
            None => {
                let now = minutes_now(api);
                if now != minute {
                    minute = now;
                    // AOD off: no wake event ever comes, so the minute itself is the dice
                    if !aod_seen {
                        state = mix(now);
                        alien = (next_rand(&mut state) % assets::ALIEN_COUNT as u32) as usize;
                    }
                }
            }
        }
    }
}
