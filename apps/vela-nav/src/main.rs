#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

//! Vela Nav: shows the drive that the Vela maps app on the phone is navigating. Protocol: `proto.rs`.

// the host build (tests) has no device loop, so some of the protocol is unused there
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod font;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod cue;
#[rustfmt::skip]
mod fonts;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod map;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod proto;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod screen;
#[cfg(any(target_os = "none", wp2_sim))]
mod perf;
mod sign;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::cue::{Cue, Cues};
    use crate::proto::{self, ASK, Effect, Model};
    use crate::screen::{Run, Screen};
    use crate::view::{self, Cache, Ctx, Glide, Pose, ZOOM_DEFAULT, ZOOMS};
    use cmf_wp2_app::memory::{Arena, Memory};
    use cmf_wp2_app::{Api, BUTTON, CROWN, Display, DisplayError, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::Surface;
    use cmf_wp2_ui::haptic::{self, Pattern};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Ask for a snapshot again this often while none comes.
    const ASK_MS: u32 = 3000;
    /// The phone sends the drive every second; after this long without one it is out of reach.
    const STALE_MS: u32 = 6000;
    /// At most this often a redraw: 50 a second into a back buffer; with the loader's own drawing calls, where a frame
    /// shows while it is drawn and takes far longer, 30.
    const FRAME_MS: (u32, u32) = (20, 33);
    /// The map glides on once it would move by this much, in sixteenths of a pixel.
    const GLIDE_STEP: i32 = 4;

    // 4 KiB of route: too big for the 8 KiB stack
    static mut MODEL: Model = Model::new();
    static mut CACHE: Cache = Cache::new();

    /// How long a tapped button waits for the drive to start before it is a button again.
    const START_WAIT_MS: u32 = 30_000;

    /// "Turn now": two strong pulses, stronger than the "coming up" double tap.
    const TURN_NOW: Pattern = Pattern::new(&[(1000, 110), (0, 90), (1000, 110), (0, 0)]);

    /// Plays a short pattern, waiting it out (it is under 350 ms), and leaves the motor off.
    fn buzz(api: &Api, p: Pattern) {
        for &(duty, ms) in p.steps() {
            api.vibrate(duty, haptic::HZ);
            let t = api.now();
            while api.now().wrapping_sub(t) < ms as u32 {}
        }
        api.vibrate(0, haptic::HZ);
    }

    /// How often a glide looks whether the map has moved on.
    const GLIDE_WAIT_MS: u32 = 5;

    /// How frames reach the panel.
    enum Out {
        /// Into a back buffer that is shown whole.
        Direct(Display<'static>),
        /// With the loader's drawing calls: an older loader, the Watch 3 Pro, the simulator.
        Loader,
    }

    /// The direct display if the loader has one; `None` while the screen is covered and it can't say yet.
    fn open(api: &'static Api) -> Option<Out> {
        match api.display() {
            Ok(d) => Some(Out::Direct(d)),
            Err(DisplayError::Paused) => None,
            Err(_) => Some(Out::Loader),
        }
    }

    fn runs_of<'a>(arena: &'a mut Arena<'static>) -> &'a mut [Run] {
        let bytes = arena.as_mut_slice();
        // SAFETY: the arena is zeroed, 64-byte aligned and ours; a Run is plain numbers.
        unsafe { core::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast(), bytes.len() / size_of::<Run>()) }
    }

    fn main(api: &'static Api) -> i32 {
        // SAFETY: the app has one thread and this is the only reference.
        let m = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        // SAFETY: as above.
        let cache = unsafe { &mut *core::ptr::addr_of_mut!(CACHE) };
        // the time is on every screen of a drive, where the loader's own would lie over it; an older loader has none
        api.status_bar(false);
        let mut out = None;
        // without room for the tape everything is drawn anew each frame
        let bytes = view::TAPE_RUNS * size_of::<Run>();
        let mut tape = Memory::open(api).and_then(|m| m.take(bytes..=bytes)).ok();
        let mut zoom = ZOOM_DEFAULT;
        let mut want;
        let mut asked: Option<u32> = None;
        let mut heard: Option<u32> = None;
        let mut dirty = true;
        let mut drawn_at = 0u32;
        let mut live = false;
        let mut screen_on = false;
        // a popup lies over the app or the screen is dark: nothing is drawn, but the drive and its buzzes go on
        let mut covered = false;
        let mut glide = Glide::new();
        let mut shown: Option<Pose> = None;
        let mut frame_ms = FRAME_MS.0;
        // the Home / Work button tapped, and when
        let mut pending: Option<(u8, u32)> = None;
        let mut cues = Cues::new();
        let mut perf = crate::perf::Perf::new();
        loop {
            let now = api.now();
            // the car glides between the phone's updates: redraw when it has moved enough to see
            let pose = glide.at(now);
            let moving = glide.moving(now);
            if moving && shown.is_none_or(|s| s.moved(pose, ZOOMS[zoom]) >= GLIDE_STEP) {
                dirty = true;
            }
            want = !m.synced;
            if want && asked.is_none_or(|t| now.wrapping_sub(t) >= ASK_MS) {
                api.send(&ASK); // -107 while the phone is not listening: asked again in 3 s
                asked = Some(now);
            }
            let is_live = heard.is_some_and(|t| now.wrapping_sub(t) < STALE_MS);
            if is_live != live {
                live = is_live;
                dirty = true;
                if !live {
                    (m.synced, asked) = (false, None);
                    m.reset_seq();
                }
            }
            // a tapped button is lit until the drive starts, the phone answers that it could not or that it needs a
            // tap there, or a while passes
            if let Some((_, at)) = pending
                && (m.state.active()
                    || m.start == proto::START_FAILED
                    || m.start == proto::START_ON_PHONE
                    || now.wrapping_sub(at) > START_WAIT_MS)
            {
                (pending, dirty) = (None, true);
            }
            let on = live && m.state.active();
            if on != screen_on && !covered {
                screen_on = on;
                api.keep_screen_on(on);
            }
            let mut wait = 1000;
            if (dirty || moving) && !covered {
                let since = now.wrapping_sub(drawn_at);
                wait = frame_ms.saturating_sub(since).max(if dirty { 0 } else { GLIDE_WAIT_MS });
            }
            if dirty && wait == 0 {
                let clock = api.time().map(|t| (t.hour, t.minute));
                let ctx = Ctx { live, clock, zoom, pose: Some(pose), pending: pending.map(|p| p.0) };
                let runs = tape.as_mut().map_or(&mut [][..], |t| runs_of(t));
                let start = api.now();
                let mut paint = |mut screen: Screen| {
                    view::draw(&mut screen, m, &ctx, cache, runs);
                    if crate::perf::ON {
                        let end = api.now();
                        perf.frame(end, end.wrapping_sub(start));
                        screen.rect(80, 225, 306, 18, 0);
                        screen.text(90, 226, perf.text(), 0xFFE0);
                    }
                };
                if out.is_none() {
                    out = open(api);
                }
                let shown_now = match &mut out {
                    None => false,
                    Some(Out::Loader) => {
                        paint(Screen::Api(api));
                        api.show();
                        true
                    }
                    Some(Out::Direct(display)) => match display.try_acquire() {
                        Ok(Some(mut frame)) => {
                            paint(Screen::Px(frame.pixels()));
                            frame.present().is_ok()
                        }
                        // the last frame is still on its way to the panel, or the screen is covered
                        _ => false,
                    },
                };
                if shown_now {
                    let least = if matches!(out, Some(Out::Direct(_))) { FRAME_MS.0 } else { FRAME_MS.1 };
                    // the next frame waits at least as long as this one took, plus a little for the messages
                    frame_ms = (api.now().wrapping_sub(start) * 5 / 4).clamp(least, 400);
                    (dirty, drawn_at, shown) = (false, now, Some(pose));
                    wait = GLIDE_WAIT_MS;
                } else {
                    wait = if out.is_none() { 50 } else { 5 };
                }
            }
            match api.event(wait) {
                Some(e) if e.kind == BUTTON => return 0,
                Some(e) if e.kind == TOUCH_DOWN && live && m.has_state && !m.state.active() && pending.is_none() => {
                    if let Some(kind) = view::button_at(e.y as i32)
                        && m.places & kind != 0
                        && api.send(&proto::action(kind)) >= 0
                    {
                        buzz(api, haptic::TICK);
                        (pending, dirty) = (Some((kind, api.now())), true);
                    }
                }
                Some(e) if e.kind == CROWN => {
                    let z = (zoom as i32 + e.delta.signum() as i32).clamp(0, ZOOMS.len() as i32 - 1) as usize;
                    dirty |= z != zoom;
                    zoom = z;
                }
                Some(e) if e.kind == PAUSE => {
                    (covered, screen_on) = (true, false);
                }
                Some(e) if e.kind == RESUME => {
                    // messages may have been refused meanwhile
                    (covered, m.synced, asked, dirty) = (false, false, None, true);
                    m.reset_seq();
                }
                _ => {}
            }
            let mut buf = [0u8; MSG_MAX];
            while let Some(msg) = api.recv(&mut buf) {
                match m.apply(msg) {
                    Effect::Ignored => continue,
                    Effect::Changed => {
                        dirty = true;
                        match cues.next(&m.state) {
                            Cue::Soon => buzz(api, haptic::DOUBLE),
                            Cue::Now | Cue::OffRoute => buzz(api, TURN_NOW),
                            Cue::Arrived => buzz(api, haptic::DONE),
                            Cue::None => {}
                        }
                        glide.target(Pose::of(&m.state), api.now());
                    }
                    Effect::Resync => {
                        dirty = true;
                        if !want {
                            asked = None; // ask right away
                        }
                    }
                }
                heard = Some(api.now());
                want = !m.synced;
            }
        }
    }
}
