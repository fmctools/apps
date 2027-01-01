#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod alerts;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod art;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod game;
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
    use crate::game::{self, Board, Game, Step};
    use crate::input::{Cooldown, Crown, Shake};
    use crate::names::{self, NAMES, Wheel};
    use crate::pet::{Action, Pet, Reply, SAVED, seconds};
    use crate::settings;
    use crate::view::{Show, Touch, Ui, action, frame, hit};
    use cmf_wp2_app::{Api, BUTTON, CROWN, FROM_SWIPE, MOTION, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{DONE, DOUBLE, Motor, Pattern, TICK};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const FRAME_MS: u32 = 130;
    /// How long a reply stays: about 3 s.
    const REPLY_FRAMES: u32 = 24;
    /// Opened by its alarm with nobody there, the cat holds still after this long.
    const IDLE_MS: u32 = 30_000;
    /// Then the screen is only brought up to date this often.
    const STILL_MS: u32 = 20_000;

    /// The save: the pet, the alerts, the name (its index + 1, 0 = none yet) and the best scores.
    const NAME_AT: usize = SAVED + alerts::SAVED;
    const ALL: usize = NAME_AT + 1 + game::BEST;

    /// One tick of a game.
    const TICK_MS: u32 = 33;
    /// After a slow frame at most this many ticks at once; beyond that the game slows down instead of jumping.
    const CATCH_UP: u32 = 3;
    /// Input right after a round was meant for it.
    const AGAIN_MS: u32 = 700;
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
    fn keep(api: &Api, pet: &Pet, alerts: &Alerts, name: Option<usize>, best: [u16; 2]) {
        let mut b = [0; ALL];
        b[..SAVED].copy_from_slice(&pet.encode());
        b[SAVED..NAME_AT].copy_from_slice(&alerts.encode());
        b[NAME_AT] = name.map_or(0, |n| n as u8 + 1);
        b[NAME_AT + 1..].copy_from_slice(&game::encode(best));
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

    /// What came of the games.
    enum Played {
        /// no round, or at least one
        Back(bool),
        Leave,
    }

    /// The menu of games and the rounds. `keep` saves; its flag: the alarm went off meanwhile.
    fn play(api: &'static Api, motor: &mut Motor, pet: &mut Pet, best: &mut [u16; 2], mut keep: impl FnMut(&Pet, [u16; 2], bool)) -> Played {
        static mut BOARD: Board = Board::new(); // too big for the stack
        let board = unsafe { &mut *core::ptr::addr_of_mut!(BOARD) };
        let mut screen = api;
        let (mut crown, mut pick, mut fresh, mut any) = (Crown::default(), 0, true, false);
        let mut game: Option<Game> = None;
        // the menu or the result is to be drawn; when the round ended, and whether it was the best
        let (mut stale, mut over_at, mut record) = (true, 0u32, false);
        let mut next = api.now();
        loop {
            motor.update();
            let now = api.now();
            let runs = game.as_ref().is_some_and(|g| !g.over);
            if let Some(g) = game.as_mut().filter(|_| runs) {
                if due(now, next) {
                    for _ in 0..CATCH_UP {
                        match g.step() {
                            Step::Scored => motor.play(TICK),
                            Step::Missed => motor.play(DOUBLE),
                            Step::Over => {
                                motor.play(DONE);
                                (over_at, stale, any, record) = (now, true, true, g.score > best[g.kind]);
                                best[g.kind] = best[g.kind].max(g.score);
                                live(api, pet);
                                pet.played(g.grade());
                                keep(pet, *best, false);
                            }
                            Step::Nothing => {}
                        }
                        next = next.wrapping_add(TICK_MS);
                        if g.over || !due(now, next) {
                            break;
                        }
                    }
                    if due(now, next) {
                        next = now.wrapping_add(TICK_MS);
                    }
                    if !g.over {
                        board.draw(&mut screen, g);
                        api.show();
                    }
                }
            }
            if stale {
                match &game {
                    Some(g) if g.over => game::draw_over(&mut screen, g, best[g.kind], record),
                    Some(_) => {}
                    None => game::draw_menu(&mut screen, pick, *best, fresh),
                }
                (stale, fresh) = (false, false);
                api.show();
            }
            let runs = game.as_ref().is_some_and(|g| !g.over);
            let left = if runs { (next.wrapping_sub(api.now()) as i32).max(0) as u32 } else { STILL_MS };
            let Some(e) = api.event(motor.wait().map_or(left, |m| m.min(left))) else { continue };
            let mut start = None;
            match e.kind {
                PAUSE => {
                    motor.off();
                    if !paused(api) {
                        return Played::Leave;
                    }
                    board.forget();
                    (stale, fresh, next) = (true, true, api.now());
                }
                ALARM => keep(pet, *best, true),
                BUTTON if game.is_some() || e.x == FROM_SWIPE => {
                    // a round given up counts for what it was
                    if let Some(g) = game.filter(|g| !g.over && g.score > 0) {
                        any = true;
                        best[g.kind] = best[g.kind].max(g.score);
                        live(api, pet);
                        pet.played(g.grade());
                        keep(pet, *best, false);
                    }
                    return Played::Back(any);
                }
                BUTTON => start = Some(pick),
                CROWN => match &mut game {
                    Some(g) => g.crown(e.delta as i32),
                    None => {
                        if crown.turn(e.delta as i32, api.now()) != 0 {
                            (pick, stale) = (1 - pick, true);
                            motor.play(TICK);
                        }
                    }
                },
                TOUCH_DOWN | TOUCH_MOVE => match &mut game {
                    Some(g) if g.over => {
                        if e.kind == TOUCH_DOWN && due(api.now(), over_at.wrapping_add(AGAIN_MS)) {
                            start = Some(g.kind);
                        }
                    }
                    Some(g) => g.touch(e.x as i32, e.kind == TOUCH_DOWN),
                    None if e.kind == TOUCH_DOWN => start = game::hit(e.x as i32, e.y as i32),
                    None => {}
                },
                _ => {}
            }
            if let Some(kind) = start {
                live(api, pet);
                if !pet.plays() {
                    return Played::Back(any); // worn out
                }
                motor.play(TICK);
                game = Some(Game::new(kind, api.now().wrapping_mul(2_654_435_761) ^ pet.at));
                // in Catch the cat follows the finger, so a swipe is no way out there: the crown press is
                api.touch_moves(kind == 0);
                api.swipe_back(kind != 0);
                board.forget();
                next = api.now();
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
        let mut alerts = Alerts::decode(blob.get(SAVED..NAME_AT).or(blob.get(SAVED..)).unwrap_or(&[]));
        // a save from before the names has none: it is asked for
        let mut name = blob.get(NAME_AT).and_then(|&n| (n as usize).checked_sub(1)).filter(|&n| n < NAMES.len());
        let mut best = game::decode(blob.get(NAME_AT + 1..).unwrap_or(&[]));
        let mut pet = saved.unwrap_or_else(|| Pet::new(clock(api).unwrap_or(0)));
        // what it grew into while the app was closed is news too
        let (mut stage, mut lost) = (pet.stage(), pet.lost);
        live(api, &mut pet);
        if pet.waits() {
            name = None; // the next cat gets its own
        }
        // the clock runs from here on: the pet ages from its first launch even if nothing else is saved
        let alarms = alarm(api, 0);
        let able = alarms == 0 || cfg!(wp2_sim);
        // a loader from before the alarms may not tell the swipe from the press: there both leave
        let press_acts = alarms != -22;
        keep(api, &pet, &alerts, name, best);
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
                if pet.waits() {
                    name = None;
                }
                if pet.stage() != stage || pet.lost > lost {
                    let reply = if pet.lost > lost { Reply::LostLife } else { Reply::Grew };
                    stage = pet.stage();
                    seen = None; // an egg has another name
                    show = Show { reply: Some(reply), note: None, frame: 0 };
                    keep(api, &pet, &alerts, name, best);
                }
                lost = pet.lost; // less again once the new egg is touched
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
                    keep(api, &pet, &alerts, name, best);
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
                    keep(api, &pet, &alerts, name, best);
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
                    keep(api, &pet, &alerts, name, best);
                    if settings.take().is_none() {
                        return 0;
                    }
                    seen = None;
                }
                ALARM => {
                    live(api, &mut pet);
                    alerts.called(&pet);
                    keep(api, &pet, &alerts, name, best);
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
                            keep(api, &pet, &alerts, name, best);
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
                            keep(api, &pet, &alerts, name, best);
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
                let reply = if action == Action::Play && pet.plays() {
                    motor.play(TICK);
                    api.accelerometer(false);
                    let done = play(api, &mut motor, &mut pet, &mut best, |pet, best, called| {
                        if called { alerts.called(pet) } else { alerts.told(pet) }
                        keep(api, pet, &alerts, name, best);
                    });
                    api.touch_moves(false);
                    api.swipe_back(true);
                    api.accelerometer(true);
                    (seen, next) = (None, api.now());
                    match done {
                        Played::Leave => return 0,
                        Played::Back(false) => continue,
                        Played::Back(true) => Reply::Playing,
                    }
                } else {
                    pet.act(action)
                };
                // a no costs nothing
                if let (Some(i), Reply::Eating | Reply::Saved | Reply::Washing | Reply::Playing) = (button, reply) {
                    cooldown.start(i, api.now());
                }
                show = Show { reply: Some(reply), note: None, frame: 0 };
                motor.play(if matches!(reply, Reply::Annoyed | Reply::Grumpy | Reply::Hungry | Reply::Full | Reply::Tired | Reply::AlreadyClean) { DOUBLE } else { TICK });
                alerts.told(&pet);
                keep(api, &pet, &alerts, name, best);
            }
        }
    }
}
