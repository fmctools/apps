#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod alerts;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod art;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod input;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod names;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod pet;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod settings;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::alerts::{self, Alerts};
    use crate::input::{Cooldown, Crown, Shake};
    use crate::names::{self, NAMES, Wheel};
    use crate::pet::{Action, Pet, Reply, SAVED, seconds};
    use crate::settings;
    use crate::view::{Show, Touch, Ui, action, frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, FROM_SWIPE, MOTION, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{DOUBLE, Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const FRAME_MS: u32 = 130;
    /// How long a reply stays: about 3 s.
    const REPLY_FRAMES: u32 = 24;
    /// Opened by its alarm with nobody there, the cat holds still after this long.
    const IDLE_MS: u32 = 30_000;
    /// Then the screen is only brought up to date this often.
    const STILL_MS: u32 = 20_000;

    /// The save: the pet, the alerts and the name, its index + 1 (0 = none yet).
    const ALL: usize = SAVED + alerts::SAVED + 1;
    const CALL: Pattern = Pattern::new(&[(700, 180), (0, 120), (700, 180), (0, 0)]);

    /// The event of `alarm` (SDK `docs/abi-1.4.md`, "Alarms").
    const ALARM: u8 = 15;

    // The pinned SDK has no `Api::alarm` yet: this is its record. Replace both once the pin has moved.
    /// The app's one alarm, `ms` from now, 0 = none. 0, or negative where apps have no alarms.
    fn alarm(api: &Api, ms: u32) -> i32 {
        static mut RECORD: [u8; 8] = [0x23, 4, 0, 0, 0, 0, 0, 0]; // the loader takes it from the app's memory only
        if api.abi_minor < 2 {
            return -22;
        }
        let r = unsafe { &mut *core::ptr::addr_of_mut!(RECORD) };
        r[4..].copy_from_slice(&ms.to_le_bytes());
        (api.lv_submit)(r.as_ptr(), r.len())
    }

    /// Saves, and sets the alarm to match: the app can be ended without notice, so on every change.
    fn keep(api: &Api, pet: &Pet, alerts: &Alerts, name: Option<usize>) {
        let mut b = [0; ALL];
        b[..SAVED].copy_from_slice(&pet.encode());
        b[SAVED..ALL - 1].copy_from_slice(&alerts.encode());
        b[ALL - 1] = name.map_or(0, |n| n as u8 + 1);
        api.save(&b);
        let next = clock(api).and_then(|now| Some(alerts.next(pet)?.saturating_sub(now).max(1) * 1000));
        alarm(api, next.unwrap_or(0));
    }

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    /// Local time in seconds; without a clock the pet's own time stands still.
    fn clock(api: &Api) -> Option<u32> {
        let t = api.time()?;
        Some(seconds(t.year as u32, t.month as u32, t.day as u32, t.hour as u32, t.minute as u32, t.second as u32))
    }

    fn live(api: &Api, pet: &mut Pet) {
        if let Some(now) = clock(api) {
            pet.live(now);
        }
    }

    // true on RESUME, false on BUTTON
    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut screen = api;
        // The crown press is the highlighted button, the swipe right leaves. In the settings both lead back to the pet.
        api.own_back(true);
        let mut motor = Motor::new(api); // dropped on return: the motor goes off
        let mut blob = [0u8; ALL];
        let n = api.load(&mut blob);
        let blob = usize::try_from(n).ok().and_then(|n| blob.get(..n)).unwrap_or(&[]);
        let saved = blob.get(..SAVED).and_then(Pet::decode);
        let mut alerts = Alerts::decode(blob.get(SAVED..ALL - 1).or(blob.get(SAVED..)).unwrap_or(&[]));
        // a save from before the names has none: it is asked for
        let mut name = blob.get(ALL - 1).and_then(|&n| (n as usize).checked_sub(1)).filter(|&n| n < NAMES.len());
        let mut pet = saved.unwrap_or_else(|| Pet::new(clock(api).unwrap_or(0)));
        // what it grew into while the app was closed is news too
        let mut stage = pet.stage();
        live(api, &mut pet);
        // the clock runs from here on: the pet ages from its first launch even if nothing else is saved
        let alarms = alarm(api, 0);
        let able = alarms == 0 || cfg!(wp2_sim);
        // a loader from before the alarms may not tell the swipe from the press: there both leave
        let press_acts = alarms != -22;
        keep(api, &pet, &alerts, name);
        // the open settings: the row the crown turns
        let mut settings: Option<Option<usize>> = None;
        // of the settings: up to date, and to be drawn from nothing
        let (mut redrawn, mut blank) = (false, true);
        // the open list of names, and the one it was last drawn with
        let (mut wheel, mut drawn): (Option<Wheel>, Option<usize>) = (None, None);
        let mut show = Show { reply: None, note: None, frame: 0 };
        let mut pick = 1;
        let mut seen = None;
        let (mut crown, mut cooldown, mut shake) = (Crown::default(), Cooldown::default(), Shake::default());
        // where it is refused nothing ever shakes
        api.accelerometer(true);
        // The screen stays on while the app is open, but not for a call nobody answers.
        let (mut lit, mut used) = (true, false);
        api.keep_screen_on(true);
        let mut input_at = api.now();
        let mut next = input_at;
        loop {
            motor.update();
            let now = api.now();
            if due(now, next) {
                let still = !lit && due(now, input_at.wrapping_add(IDLE_MS));
                live(api, &mut pet);
                if pet.stage() != stage {
                    stage = pet.stage();
                    seen = None; // an egg has another name
                    show = Show { reply: Some(Reply::Grew), note: None, frame: 0 };
                    keep(api, &pet, &alerts, name);
                }
                if (show.reply.is_some() || show.note.is_some()) && show.frame >= REPLY_FRAMES {
                    show = Show { reply: None, note: None, frame: 0 };
                }
                if name.is_none() && !pet.is_egg() && show.reply.is_none() && settings.is_none() && wheel.is_none() {
                    (wheel, drawn) = (Some(Wheel::new(0)), None);
                    api.touch_moves(true);
                }
                if let Some(w) = &wheel {
                    if drawn != Some(w.at) {
                        names::draw(&mut screen, w.at, drawn.is_none());
                        api.show();
                        drawn = Some(w.at);
                    }
                    next = now.wrapping_add(STILL_MS);
                    continue;
                }
                let called = name.map_or(if pet.is_egg() { "Egg" } else { "Cat" }, |n| NAMES[n]);
                if let Some(focus) = settings {
                    if !redrawn || blank {
                        settings::draw(&mut screen, &alerts, &pet, called, focus, able, blank);
                        api.show();
                        (redrawn, blank) = (true, false);
                    }
                    next = now.wrapping_add(STILL_MS);
                    continue;
                }
                seen = Some(frame(&mut screen, &Ui { pet: &pet, name: called, show, pick, cool: cooldown.left(now) }, seen));
                api.show();
                show.frame = show.frame.wrapping_add(1);
                next = now.wrapping_add(if still { STILL_MS } else { FRAME_MS });
            }
            let left = (next.wrapping_sub(api.now()) as i32).max(0) as u32;
            let Some(e) = api.event(motor.wait().map_or(left, |m| m.min(left))) else { continue };
            if e.kind == MOTION {
                let shaken = api.motion().is_some_and(|m| m.samples().iter().fold(false, |s, a| shake.sample(a.accel) || s));
                if shaken && wheel.is_none() && settings.is_none() && show.reply != Some(Reply::Dizzy) {
                    live(api, &mut pet);
                    show = Show { reply: Some(pet.shake()), note: None, frame: 0 };
                    motor.play(DOUBLE);
                    keep(api, &pet, &alerts, name);
                    (input_at, next) = (api.now(), api.now());
                }
                continue;
            }
            if matches!(e.kind, BUTTON | CROWN | TOUCH_DOWN) {
                used = true;
                if !lit {
                    lit = true;
                    api.keep_screen_on(true);
                }
            }
            let mut act = None;
            if let Some(w) = &mut wheel {
                let (x, y, before) = (e.x as i32, e.y as i32, w.at);
                let mut picked = false;
                match e.kind {
                    CROWN => w.turn(crown.turn(e.delta as i32, api.now())),
                    TOUCH_DOWN => w.down(x, y),
                    TOUCH_MOVE => w.drag(x, y),
                    TOUCH_UP => picked = w.up(x, y),
                    BUTTON => picked = press_acts && e.x != FROM_SWIPE,
                    _ => {}
                }
                if w.at != before || picked {
                    motor.play(TICK);
                }
                if picked {
                    name = Some(w.at);
                    live(api, &mut pet);
                    keep(api, &pet, &alerts, name);
                }
                // the swipe out of renaming keeps the name; without one it leaves the app, below
                if picked || (e.kind == BUTTON && name.is_some()) {
                    api.touch_moves(false);
                    (wheel, settings, seen) = (None, None, None);
                }
                if !matches!(e.kind, BUTTON | ALARM | PAUSE) || (e.kind == BUTTON && name.is_some()) {
                    (input_at, next) = (api.now(), api.now());
                    continue;
                }
            }
            match e.kind {
                BUTTON if settings.is_none() && wheel.is_none() && press_acts && e.x != FROM_SWIPE => act = Some(action(pick)),
                BUTTON => {
                    live(api, &mut pet);
                    alerts.told(&pet);
                    keep(api, &pet, &alerts, name);
                    if settings.take().is_none() {
                        return 0;
                    }
                    seen = None;
                }
                ALARM => {
                    live(api, &mut pet);
                    alerts.called(&pet);
                    keep(api, &pet, &alerts, name);
                    motor.play(CALL);
                    if !used {
                        lit = false;
                        api.keep_screen_on(false);
                    }
                }
                PAUSE => {
                    motor.off();
                    if !paused(api) {
                        return 0;
                    }
                    (seen, blank, drawn) = (None, true, None);
                }
                CROWN => {
                    let step = crown.turn(e.delta as i32, api.now());
                    if step == 0 {
                        continue;
                    }
                    if let Some(focus) = settings {
                        if focus.is_some() {
                            settings::turn(&mut alerts, focus, step);
                            motor.play(TICK);
                            keep(api, &pet, &alerts, name);
                        }
                        (redrawn, input_at, next) = (false, api.now(), api.now());
                        continue;
                    }
                    pick = (pick as i32 + step).rem_euclid(4) as usize;
                    motor.play(TICK);
                }
                TOUCH_DOWN => {
                    if settings.is_some() && !pet.is_egg() && settings::name_hit(e.x as i32, e.y as i32) {
                        motor.play(TICK);
                        (wheel, drawn) = (Some(Wheel::new(name.unwrap_or(0))), None);
                        api.touch_moves(true);
                        (input_at, next) = (api.now(), api.now());
                        continue;
                    }
                    if let Some(focus) = settings {
                        if let Some(row) = settings::hit(e.x as i32, e.y as i32) {
                            settings = Some(settings::tap(&mut alerts, row, focus));
                            motor.play(TICK);
                            keep(api, &pet, &alerts, name);
                        }
                        (redrawn, input_at, next) = (false, api.now(), api.now());
                        continue;
                    }
                    act = match hit(e.x as i32, e.y as i32, pick) {
                        Some(Touch::Act(a)) => Some(a),
                        Some(Touch::Button(i, a)) => {
                            pick = i;
                            Some(a)
                        }
                        Some(Touch::Settings) => {
                            motor.play(TICK);
                            (settings, blank) = (Some(None), true);
                            (input_at, next) = (api.now(), api.now());
                            continue;
                        }
                        Some(Touch::Note(n)) => {
                            show = Show { reply: None, note: Some(n), frame: 0 };
                            (input_at, next) = (api.now(), api.now());
                            continue;
                        }
                        None => continue,
                    };
                }
                _ => continue,
            }
            input_at = api.now();
            next = input_at;
            if let Some(action) = act {
                let button = match action {
                    Action::Play => Some(0),
                    Action::Feed => Some(1),
                    Action::Care => Some(2),
                    Action::Rest | Action::Pet => None,
                };
                if button.is_some_and(|i| cooldown.left(api.now())[i] > 0) {
                    continue;
                }
                live(api, &mut pet);
                let reply = pet.act(action);
                // a no costs nothing
                if let (Some(i), Reply::Eating | Reply::Saved | Reply::Washing | Reply::Playing) = (button, reply) {
                    cooldown.start(i, api.now());
                }
                show = Show { reply: Some(reply), note: None, frame: 0 };
                motor.play(if matches!(reply, Reply::Annoyed | Reply::Grumpy | Reply::Hungry | Reply::Full | Reply::Tired | Reply::AlreadyClean) { DOUBLE } else { TICK });
                alerts.told(&pet);
                keep(api, &pet, &alerts, name);
            }
        }
    }
}
