#![cfg_attr(
    any(target_os = "none", wp2_sim),
    no_main,
    cfg_attr(target_os = "none", no_std)
)]
#![cfg_attr(
    not(any(target_os = "none", wp2_sim)),
    allow(dead_code, unused_imports)
)]
#[cfg(target_os="none")]
mod boost;
mod motion;
mod tilt;
use cmf_wp2_app::{AOD, Api, BUTTON, CROWN, MESSAGE, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};


#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(run);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(cmf_wp2_app::FACE, cmf_wp2_app::MODEL_WP2);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}
// Menu indices are contiguous. Keep Tide's persistent ID 6 across upgrades.
const FIRST: u8 = 2;
const LAST: u8 = 5;
fn saved(style: u8) -> u8 {
    if style == LAST { 6 } else { style }
}
fn load_face(a: &Api) -> (u8, u8, bool) {
    let mut data = [0u8; 803];
    let size = a.load(&mut data);
    // Bit 7 opts out of the return pop. Older preferences default to on.
    let animate = size != 1 || data[0] & 128 == 0;
    if size == 1 { data[0] &= 127; }
    if size == 1 && (40..80).contains(&data[0]) && matches!(data[0] % 8, 2 | 3 | 4 | 6) {
        return (
            if data[0] % 8 == 6 { LAST } else { data[0] % 8 },
            data[0] / 8 - 4, animate,
        );
    }
    let id = match (size, data[0]) {
        (1 | 3 | 803, 6) => LAST,
        (1 | 3 | 803, 2..=4) => data[0],
        _ => FIRST,
    };
    if size == 803 || (size == 1 && saved(id) != data[0]) {
        a.save(&[saved(id)]);
    }
    (id, 0, animate)
}

fn preference(style: u8, theme: u8, animate: bool) -> u8 {
    let color = if theme == 0 { 0 } else { 32 + theme * 8 };
    saved(style) | color | if animate { 0 } else { 128 }
}

// Transient crown motion. A brief dwell absorbs a stream of detents.
// Release passes through 100% once, then settles exactly at rest.
#[derive(Default)]
struct Zoom {
    at: u32,
    from: i32,
    target: i32,
}
impl Zoom {
    fn value(&self, now: u32) -> i32 {
        let t = now.wrapping_sub(self.at).min(550) as i32;
        let amount = match t {
            0..75 => self.from + (self.target - self.from) * t / 75,
            75..165 => self.target,
            165..395 => {
                let u = (t - 165) * 1024 / 230;
                self.target - (self.target * 11 / 10) * ((u * u * (3072 - 2 * u)) >> 20) / 1024
            }
            _ => -self.target * (550 - t) * (550 - t) / 240250,
        };
        100 + amount
    }
    fn turn(&mut self, now: u32, delta: i16) {
        let current = self.value(now) - 100;
        let sign = (delta as i32).signum();
        let base = if now.wrapping_sub(self.at) < 165 && self.target.signum() == sign {
            self.target
        } else {
            current
        };
        self.from = current;
        self.target = (base + sign * 13).clamp(-39, 52);
        self.at = now;
    }
}
fn run(a: &'static Api) -> i32 {
    a.status_bar(false);
    a.touch_moves(true);
    let mut tilt = tilt::Tilt::default();
    tilt.enable(a, true);
    let (mut style, mut theme, mut animate) = load_face(a);
    let mut refresh: Option<u32> = None;
    let mut redraws = 0;
    let mut zoom = Zoom::default();
    let mut editing = false;
    let mut pulse = None;
    let mut menu_shown = false;
    let mut down: Option<(u32, i16, i16)> = None;
    let mut motion = motion::Motion::new(a.now());
    let (mut paused, mut ambient, mut dirty) = (false, false, true);
    let mut changed = None;
    // Compare the official loader's canvas path with direct framebuffer AOD.
    let mut direct = if cfg!(feature = "direct-display") {
        a.display().ok()
    } else {
        None
    };
    let mut deadline = a.now();
    #[cfg(target_os="none")]
    let mut boost = boost::Boost::new(deadline);
    let mut scratch = motion::Scratch::new(a, direct.is_none());
    let mut cadence = None;
    let mut submitted = 0u32;
    // Timed, non-persistent test. Each face gets the same input as the preview.
    let mut test = 0u8;
    let mut started = 0u32;
    let mut base = 0u32;
    let mut result = [0u8; 37];
    let mut play = motion::Play::new();
    let mut stats = [0u32; 5];
    let mut last_minute = 255;
    let mut last_wait = deadline;
    let mut activity = deadline;
    let mut sleep_at = 0;
    let mut idle_ms = 0u32;
    let mut dim_ms = u32::MAX;
    let mut waits = 0u32;
    loop {
        if !paused && !ambient && changed.is_some_and(|t| a.now().wrapping_sub(t) >= 650) {
            a.save(&[preference(style, theme, animate)]);
            changed = None;
        }
        if !paused
            && !ambient
            && !editing
            && !play.loose()
            && down.is_some_and(|(t, _, _)| a.now().wrapping_sub(t) >= 3000)
        {
            zoom = Zoom::default();
            editing = true;
            down = None;
            dirty = true;
            motion = motion::Motion::new(a.now());
        }
        if !editing { menu_shown = false; }
        // Repeat the dim frame across the display handoff, even with queued sensor events.
        if ambient && refresh.is_some_and(|at| (a.now().wrapping_sub(at) as i32) >= 0) {
            dirty = true;
        }
        // Pebble Carousel timing: consume every input, present at most
        // once per frame slot. Never gate menu, sleep or wake transitions.
        let now = a.now();
        let active = !paused && !ambient && !editing;
        if !active { cadence = None; }
        let due = cadence.is_none() || (now.wrapping_sub(deadline) as i32) >= 0;
        if (active && due) || (!active && (!paused || ambient) && dirty) {
            if active {
                #[cfg(target_os="none")]
                boost.tick(now, activity);
                let origin = *cadence.get_or_insert(now);
                let clock = now.wrapping_sub(origin) % 1000;
                let next = (clock * 60 / 1000 + 1) * 1000;
                deadline = now.wrapping_add(next.div_ceil(60) - clock);
            }
            if ambient {
                last_minute = a.time().map_or(255, |t| t.minute)
            }
            if test != 0 && now.wrapping_sub(started) >= 1600 {
                let i = 5 + 8 * (test - 2) as usize;
                result[i..i + 4].copy_from_slice(&now.wrapping_sub(started).to_le_bytes());
                result[i + 4..i + 8].copy_from_slice(&submitted.wrapping_sub(base).to_le_bytes());
                if test == LAST {
                    test = 0;
                    a.send(&result);
                    motion = motion::Motion::new(now);
                } else {
                    test += 1;
                    base = submitted;
                    started = now;
                }
            }
            if test != 0 && now == started {
                let (x, y) = [(320, 94), (302, 110), (321, 324), (330, 131)][(test - 2) as usize];
                motion = motion::Motion::new(now);
                motion.tap(x, y, now)
            }
            let presented = motion::show(
                a,
                direct.as_mut(),
                &mut scratch,
                if test == 0 { style } else { test },
                &motion,
                &mut tilt,
                ambient,
                theme,
                zoom.value(now),
                editing, animate,
                &mut play,
            );
            if ambient {
                if presented && dim_ms == u32::MAX {
                    dim_ms = a.now().wrapping_sub(sleep_at);
                }
                let j = if presented { 2 } else { 3 };
                stats[j] = stats[j].wrapping_add(1);
            }
            if presented && !ambient {
                submitted = submitted.wrapping_add(1);
                // One firm tick after the first accepted menu frame.
                if editing && !menu_shown {
                    menu_shown = true;
                    if a.vibrate(420, 31) == 0 {
                        pulse = Some(a.now());
                    }
                }
            }
            dirty = ambient && !presented;
            if ambient && presented && refresh.is_some_and(|at| (now.wrapping_sub(at) as i32) >= 0)
            {
                redraws -= 1;
                refresh = (redraws > 0).then(|| now.wrapping_add(if redraws == 2 { 120 } else { 600 }));
            }
        }
        let timeout = if paused && !ambient {
            u32::MAX
        } else if ambient && (dirty || refresh.is_some()) {
            if dirty { 20 } else { refresh.map_or(80, |t| (t.wrapping_sub(a.now()) as i32).clamp(1, 80) as u32) }
        } else if editing {
            250
        } else if ambient {
            1000
        } else {
            // A late frame used to poll indefinitely with timeout zero.
            // WP2 standby shares our priority. A positive wait lets the
            // loader sleep a tick when the event queue is empty. Give it
            // a turn at least every 64 ms and each idle frame near sleep.
            let now = a.now();
            let due = now.wrapping_sub(last_wait) >= 64 || now.wrapping_sub(activity) >= 8000;
            (deadline.wrapping_sub(now) as i32).clamp(due as i32, 17) as u32
        };
        let timeout = if let Some(start) = pulse {
            timeout.min(26u32.saturating_sub(a.now().wrapping_sub(start)))
        } else { timeout };
        let event = a.event(timeout);
        if pulse.is_some_and(|t| a.now().wrapping_sub(t) >= 26
            || event.as_ref().is_some_and(|e| matches!(e.kind, PAUSE | BUTTON | AOD | TOUCH_DOWN))) {
            a.vibrate(0, 31);
            pulse = None;
        }
        let Some(e) = event else {
            if timeout > 0 {
                last_wait = a.now();
                waits = waits.wrapping_add(1);
            }
            dirty |= !editing && (!ambient || a.time().is_some_and(|t| t.minute != last_minute));
            continue;
        };
        if matches!(e.kind, TOUCH_DOWN | TOUCH_UP | CROWN | RESUME)
            || (e.kind == AOD && e.delta == 0)
        {
            activity = a.now();
        }
        if !editing && e.kind == cmf_wp2_app::TOUCH_MOVE
            && down.is_some_and(|(_,x,y)| x.abs_diff(e.x)>24 || y.abs_diff(e.y)>24) {
            down = None;
        }
        if matches!(e.kind, PAUSE | AOD | CROWN | RESUME) {
            down = None;
        }
        if matches!(e.kind, PAUSE | AOD) {
            zoom = Zoom::default();
            editing = false;
        }
        if matches!(e.kind, BUTTON | PAUSE) && changed.take().is_some() {
            a.save(&[preference(style, theme, animate)]);
        }
        if test != 0 && matches!(e.kind, BUTTON | PAUSE | AOD | CROWN | TOUCH_DOWN) {
            test = 0;
            motion = motion::Motion::new(a.now());
        }

        match e.kind {
            BUTTON => {
                tilt.enable(a, false);

                return 0;
            }
            cmf_wp2_app::MOTION if !paused && !ambient => {
                tilt.read(a, [e.x, e.y, e.delta]);
                if test != 0 || editing || play.loose() {
                    tilt.reset_hits()
                } else if tilt.trigger {
                    play.drop_all(a.now());
                    tilt.reset_hits();
                    zoom = Zoom::default();
                    down = None;
                }
            }
            PAUSE => {
                stats[4] = stats[4].wrapping_add(1);
                paused = true;
                tilt.enable(a, false)
            }
            RESUME => {
                paused = false;
                if ambient {
                    redraws = 3;
                    refresh = Some(a.now().wrapping_add(25));
                } else {
                    play.resume(a.now(), animate);
                }
                tilt.enable(a, !ambient);
                dirty = true
            }
            AOD => {
                ambient = e.delta != 0;
                let j = usize::from(!ambient);
                stats[j] = stats[j].wrapping_add(1);
                redraws = 3;
                refresh = ambient.then(|| a.now().wrapping_add(25));
                if ambient {
                    sleep_at = a.now();
                    idle_ms = sleep_at.wrapping_sub(activity);
                    dim_ms = u32::MAX;
                    paused = false;
                }
                if !ambient {
                    play.appear(a.now())
                }
                tilt.enable(a, !ambient && !paused);
                dirty = true
            }
            CROWN if !paused && !ambient && !editing && !play.loose() && e.delta != 0 => {
                zoom.turn(a.now(), e.delta);
                dirty = true;
            }
            TOUCH_DOWN if !paused && !ambient => {
                down = Some((a.now(), e.x, e.y));
            }
            TOUCH_UP if !paused && !ambient => {
                if let Some((start, x, y)) = down.take() {
                    let now = a.now();
                    if play.loose() {
                        play.return_home(now);
                        tilt.reset_hits();
                        motion = motion::Motion::new(now);
                    } else if editing {
                        if (88..378).contains(&x) && (330..386).contains(&y) {
                            animate = !animate;
                            a.save(&[preference(style, theme, animate)]);
                            changed = None;
                            dirty = true;
                            continue;
                        }
                        if (72..400).contains(&x) && (60..330).contains(&y) {
                            style = FIRST + u8::from(x >= 233) + 2 * u8::from(y >= 199);
                            play = motion::Play::new();
                            tilt.reset_hits();
                            changed = Some(now);
                        } else if !((145..321).contains(&x) && (386..447).contains(&y)) {
                            continue;
                        }
                        editing = false;
                        zoom = Zoom::default();
                        motion = motion::Motion::new(now);
                    } else if now.wrapping_sub(start) >= 500 {
                        editing = now.wrapping_sub(start) >= 3000;
                    } else {
                        if style == 3 && (x - 233).abs() < 108 && (y - 233).abs() < 125 {
                            theme = (theme + 1) % 6;
                            changed = Some(now);
                        } else {
                            motion.tap(x, y, now);
                        }
                    }
                    dirty = true;
                }
            }
            // Probe counts accepted submissions. The panel is downstream of the loader.
            MESSAGE => {
                let mut buf = [0; 128];
                while let Some(msg) = a.recv(&mut buf) {
                    if msg == b"RUN5"
                        && !play.loose()
                        && !editing
                        && test == 0
                        && !paused
                        && !ambient
                    {
                        cadence = None;
                        test = FIRST;
                        started = a.now();
                        base = submitted;
                        result[..4].copy_from_slice(b"RUN5");
                        result[4] = if direct.is_some() { 1 } else { scratch.mode() };
                        motion.tap(320, 94, started);
                        dirty = true;
                    }
                    if msg == b"SLP?" {
                        let mut reply = [0u8; 32];
                        reply[..4].copy_from_slice(b"SLP1");
                        let info = [stats[0], stats[1], idle_ms, dim_ms, waits,
                            a.now().wrapping_sub(activity), submitted];
                        for (chunk, value) in reply[4..].chunks_exact_mut(4).zip(info) {
                            chunk.copy_from_slice(&value.to_le_bytes());
                        }
                        a.send(&reply);
                    }
                    if msg == b"AOD?" {
                        let mut reply = [0u8; 26];
                        reply[..4].copy_from_slice(b"AOD1");
                        for (chunk, value) in reply[4..24].chunks_exact_mut(4).zip(stats) {
                            chunk.copy_from_slice(&value.to_le_bytes());
                        }
                        reply[24] = ambient as u8;
                        reply[25] = paused as u8;
                        a.send(&reply);
                    }
                    if msg == b"TILT" {
                        tilt.report(a)
                    }
                    if msg == b"FPS?" {
                        let mut reply = [0u8; 14];
                        reply[..4].copy_from_slice(b"FPS1");
                        reply[4..8].copy_from_slice(&a.now().to_le_bytes());
                        reply[8..12].copy_from_slice(&submitted.to_le_bytes());
                        reply[12] = saved(style);
                        reply[13] = if direct.is_some() { 1 } else { scratch.mode() };
                        a.send(&reply);
                    }
                }
            }
            _ => {}
        }
    }
}
