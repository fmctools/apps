//! The rules. A run of signal lamps grows by one lamp each round: the watch shows the whole run, then the player taps
//! it back. A wrong lamp or a long wait ends the game, and the score is the longest run tapped back in full.

/// Red, amber, green and white, clockwise from the top left.
pub const LAMPS: u8 = 4;
/// A run this long, tapped back in full, ends the game as cleared.
pub const MAX_RUN: usize = 99;

/// Wait after Start (or Go on) before the first lamp lights.
pub const LEAD_MS: u32 = 800;
/// After a run is tapped back in full, the wait before the next one starts.
pub const BETWEEN_MS: u32 = 900;
/// How long the player may wait before the next tap.
pub const TIMEOUT_MS: u32 = 5000;
/// A tapped lamp stays lit this long.
pub const TAP_LIT_MS: u32 = 240;
/// After a tap changes the screen, or a game ends, taps are ignored this long: the second tap of a double tap.
pub const GUARD_MS: u32 = 600;
/// A miss: the lamp tapped stays lit, then the lamp that was due blinks three times.
pub const MISS_HOLD_MS: u32 = 300;
pub const BLINK_ON_MS: u32 = 220;
pub const BLINK_OFF_MS: u32 = 160;
const BLINKS: u8 = 3;

/// How long each lamp is lit while the watch shows a run of `len`: shorter as runs grow.
pub fn on_ms(len: usize) -> u32 {
    480u32.saturating_sub(15 * (len.saturating_sub(1) as u32)).max(240)
}

/// The dark gap between two lamps of the run.
pub fn gap_ms(len: usize) -> u32 {
    200u32.saturating_sub(6 * (len.saturating_sub(1) as u32)).max(100)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The first screen: Start, the best run, Sound.
    Start,
    /// The board is up and the first lamp is about to light.
    Lead,
    /// The watch shows lamp `i` of the run, lit or in the gap after it.
    Show { i: usize, on: bool },
    /// The player taps; `i` lamps of the run are done.
    Input { i: usize },
    /// The run was tapped back in full; the next one starts soon.
    Between,
    /// A miss: `due` is the lamp that was next, `step` counts the hold and the blinks.
    Miss { due: u8, step: u8 },
    /// The result: the run, the best, Play again, Sound.
    Over,
    /// A popup covered the game: Go on shows the run again from its first lamp.
    Held,
}

/// What a tap landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Nothing,
    Lamp(u8),
    /// Start, Play again or Go on.
    Button,
    Sound,
}

/// What the screen needs after a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Draw {
    #[default]
    Nothing,
    /// Lamps and the middle of the board only.
    Board,
    /// The whole screen.
    Screen,
}

/// What the watch plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cue {
    #[default]
    Nothing,
    /// A lamp lit: its own buzz and tone.
    Lamp(u8),
    Miss,
    /// A button.
    Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    pub draw: Draw,
    pub cue: Cue,
    /// The record changed: write it.
    pub save: bool,
}

/// How the game ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Wrong,
    Slow,
    Cleared,
}

pub const BLOB_LEN: usize = 6;
const MAGIC: [u8; 2] = *b"SR";
const VERSION: u8 = 1;
const SOUND_BIT: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub best: u16,
    pub sound: bool,
}

impl Default for Record {
    fn default() -> Self {
        Record { best: 0, sound: true }
    }
}

impl Record {
    pub fn save(&self) -> [u8; BLOB_LEN] {
        let b = self.best.to_le_bytes();
        [MAGIC[0], MAGIC[1], VERSION, b[0], b[1], if self.sound { SOUND_BIT } else { 0 }]
    }

    /// A blob of another length, magic or version loads as a new record.
    pub fn load(blob: &[u8]) -> Record {
        match blob {
            [m0, m1, v, b0, b1, flags] if [*m0, *m1] == MAGIC && *v == VERSION => Record {
                best: u16::from_le_bytes([*b0, *b1]).min(MAX_RUN as u16),
                sound: flags & SOUND_BIT != 0,
            },
            _ => Record::default(),
        }
    }
}

pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    pub fn lamp(&mut self) -> u8 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 16) as u8 % LAMPS
    }
}

pub struct Game {
    pub phase: Phase,
    pub run: [u8; MAX_RUN],
    pub len: usize,
    /// The longest run tapped back in full this game.
    pub score: u16,
    pub new_best: bool,
    pub end: End,
    pub record: Record,
    /// The speaker answered: Sound is offered.
    pub audio: bool,
    /// The lamp drawn lit, if any.
    pub lit: Option<u8>,
    lit_until: u32,
    next: u32,
    guard_until: u32,
    rng: Rng,
}

fn reached(now: u32, t: u32) -> bool {
    now.wrapping_sub(t) as i32 >= 0
}

impl Game {
    pub fn new(record: Record, seed: u32, now: u32) -> Game {
        Game {
            phase: Phase::Start,
            run: [0; MAX_RUN],
            len: 0,
            score: 0,
            new_best: false,
            end: End::Wrong,
            record,
            audio: false,
            lit: None,
            lit_until: now,
            next: now,
            guard_until: now,
            rng: Rng::new(seed),
        }
    }

    /// The game is running: the screen stays on.
    pub fn playing(&self) -> bool {
        !matches!(self.phase, Phase::Start | Phase::Over | Phase::Held)
    }

    /// ms until `tick` has something to do, if anything is pending.
    pub fn wait(&self, now: u32) -> Option<u32> {
        let left = |t: u32| (t.wrapping_sub(now) as i32).max(0) as u32;
        match self.phase {
            Phase::Start | Phase::Over | Phase::Held => None,
            Phase::Input { .. } if self.lit.is_some() => Some(left(self.lit_until).min(left(self.next))),
            _ => Some(left(self.next)),
        }
    }

    fn begin(&mut self, now: u32) -> Out {
        self.len = 0;
        self.score = 0;
        self.new_best = false;
        self.grow();
        self.lead(now)
    }

    fn lead(&mut self, now: u32) -> Out {
        self.phase = Phase::Lead;
        self.lit = None;
        self.next = now.wrapping_add(LEAD_MS);
        self.guard_until = now.wrapping_add(GUARD_MS);
        Out { draw: Draw::Screen, cue: Cue::Tick, save: false }
    }

    fn grow(&mut self) {
        if self.len < MAX_RUN {
            self.run[self.len] = self.rng.lamp();
            self.len += 1;
        }
    }

    fn light(&mut self, i: usize, now: u32) -> Out {
        let lamp = self.run[i];
        self.phase = Phase::Show { i, on: true };
        self.lit = Some(lamp);
        self.next = now.wrapping_add(on_ms(self.len));
        Out { draw: Draw::Board, cue: Cue::Lamp(lamp), save: false }
    }

    fn over(&mut self, end: End, now: u32) -> Out {
        self.phase = Phase::Over;
        self.end = end;
        self.lit = None;
        self.guard_until = now.wrapping_add(GUARD_MS);
        Out { draw: Draw::Screen, ..Out::default() }
    }

    fn miss(&mut self, due: u8, end: End, now: u32) -> Out {
        self.phase = Phase::Miss { due, step: 0 };
        self.end = end;
        self.next = now.wrapping_add(MISS_HOLD_MS);
        Out { draw: Draw::Board, cue: Cue::Miss, save: false }
    }

    pub fn tap(&mut self, hit: Hit, now: u32) -> Out {
        if !reached(now, self.guard_until) {
            return Out::default();
        }
        match (self.phase, hit) {
            (Phase::Start | Phase::Over, Hit::Button) => self.begin(now),
            (Phase::Start | Phase::Over, Hit::Sound) if self.audio => {
                self.record.sound = !self.record.sound;
                Out { draw: Draw::Screen, cue: Cue::Tick, save: true }
            }
            (Phase::Held, Hit::Button) => self.lead(now),
            (Phase::Input { i }, Hit::Lamp(lamp)) => {
                self.lit = Some(lamp);
                self.lit_until = now.wrapping_add(TAP_LIT_MS);
                if lamp != self.run[i] {
                    return self.miss(self.run[i], End::Wrong, now);
                }
                let mut out = Out { draw: Draw::Board, cue: Cue::Lamp(lamp), save: false };
                if i + 1 < self.len {
                    self.phase = Phase::Input { i: i + 1 };
                    self.next = now.wrapping_add(TIMEOUT_MS);
                    return out;
                }
                self.score = self.len as u16;
                if self.score > self.record.best {
                    self.record.best = self.score;
                    self.new_best = true;
                    // written at once: the app can be ended without notice
                    out.save = true;
                }
                self.phase = Phase::Between;
                self.next = now.wrapping_add(BETWEEN_MS);
                out
            }
            _ => Out::default(),
        }
    }

    pub fn tick(&mut self, now: u32) -> Out {
        if let Phase::Input { i } = self.phase {
            if self.lit.is_some() && reached(now, self.lit_until) {
                self.lit = None;
                return Out { draw: Draw::Board, ..Out::default() };
            }
            if reached(now, self.next) {
                self.lit = None;
                return self.miss(self.run[i], End::Slow, now);
            }
            return Out::default();
        }
        if !self.playing() || !reached(now, self.next) {
            return Out::default();
        }
        match self.phase {
            Phase::Lead => self.light(0, now),
            Phase::Show { i, on: true } => {
                self.phase = Phase::Show { i, on: false };
                self.lit = None;
                self.next = now.wrapping_add(gap_ms(self.len));
                Out { draw: Draw::Board, ..Out::default() }
            }
            Phase::Show { i, on: false } if i + 1 < self.len => self.light(i + 1, now),
            Phase::Show { .. } => {
                self.phase = Phase::Input { i: 0 };
                self.next = now.wrapping_add(TIMEOUT_MS);
                Out { draw: Draw::Board, ..Out::default() }
            }
            Phase::Between if self.len >= MAX_RUN => self.over(End::Cleared, now),
            Phase::Between => {
                self.lit = None;
                self.grow();
                self.light(0, now)
            }
            Phase::Miss { due, step } if step < 2 * BLINKS => {
                let on = step % 2 == 0;
                self.phase = Phase::Miss { due, step: step + 1 };
                self.lit = on.then_some(due);
                self.next = now.wrapping_add(if on { BLINK_ON_MS } else { BLINK_OFF_MS });
                Out { draw: Draw::Board, ..Out::default() }
            }
            Phase::Miss { .. } => {
                let end = self.end;
                self.over(end, now)
            }
            _ => Out::default(),
        }
    }

    /// A popup covers the game: nothing moves until the player taps Go on, and a miss in progress ends the game.
    pub fn pause(&mut self) {
        self.lit = None;
        match self.phase {
            Phase::Miss { .. } => {
                self.phase = Phase::Over;
            }
            Phase::Between => {
                if self.len < MAX_RUN {
                    self.grow();
                    self.phase = Phase::Held;
                } else {
                    self.phase = Phase::Over;
                    self.end = End::Cleared;
                }
            }
            Phase::Lead | Phase::Show { .. } | Phase::Input { .. } => self.phase = Phase::Held,
            Phase::Start | Phase::Over | Phase::Held => {}
        }
    }

    /// Back from a popup: the whole screen is drawn again; taps right away are the popup's.
    pub fn resume(&mut self, now: u32) {
        self.guard_until = now.wrapping_add(GUARD_MS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Game {
        let mut g = Game::new(Record::default(), 7, 0);
        g.audio = true;
        g
    }

    /// Runs `tick` until the game waits for the player (or ends), returning the time and the lamps shown.
    fn watch(g: &mut Game, mut now: u32) -> (u32, std::vec::Vec<u8>) {
        let mut shown = std::vec::Vec::new();
        while let Some(w) = g.wait(now) {
            if matches!(g.phase, Phase::Input { .. }) && g.lit.is_none() {
                break;
            }
            now = now.wrapping_add(w);
            if let Cue::Lamp(l) = g.tick(now).cue {
                shown.push(l);
            }
        }
        (now, shown)
    }

    fn repeat(g: &mut Game, mut now: u32) -> u32 {
        for i in 0..g.len {
            now = now.wrapping_add(300);
            let lamp = g.run[i];
            let out = g.tap(Hit::Lamp(lamp), now);
            assert_eq!(out.cue, Cue::Lamp(lamp));
        }
        now
    }

    #[test]
    fn a_run_is_shown_lamp_by_lamp_then_tapped_back() {
        let mut g = game();
        assert_eq!(g.tap(Hit::Button, 0).draw, Draw::Screen);
        assert_eq!(g.phase, Phase::Lead);
        assert_eq!(g.len, 1);
        let mut now = 0;
        for round in 1..=12 {
            let (t, shown) = watch(&mut g, now);
            assert_eq!(shown, g.run[..round].to_vec(), "round {round} shows the whole run");
            assert_eq!(g.phase, Phase::Input { i: 0 });
            now = repeat(&mut g, t);
            assert_eq!(g.score, round as u16);
            assert_eq!(g.phase, Phase::Between);
        }
        assert_eq!(g.record.best, 12);
        assert!(g.new_best);
    }

    #[test]
    fn each_round_keeps_the_run_and_adds_one() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        let first = g.run[0];
        let t = repeat(&mut g, t);
        watch(&mut g, t);
        assert_eq!(g.len, 2);
        assert_eq!(g.run[0], first);
    }

    #[test]
    fn a_wrong_lamp_blinks_the_due_one_and_ends_the_game() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        let t = repeat(&mut g, t);
        let (t, _) = watch(&mut g, t);
        let due = g.run[0];
        let wrong = (due + 1) % LAMPS;
        let out = g.tap(Hit::Lamp(wrong), t + 100);
        assert_eq!(out.cue, Cue::Miss);
        assert_eq!(g.lit, Some(wrong));
        let mut now = t + 100;
        let mut blinks = 0;
        while g.phase != Phase::Over {
            now += g.wait(now).unwrap();
            g.tick(now);
            if g.lit == Some(due) {
                blinks += 1;
            }
        }
        assert_eq!(blinks, 3);
        assert_eq!(g.end, End::Wrong);
        assert_eq!(g.score, 1, "the run of one was tapped back, the run of two was not");
        assert_eq!(g.lit, None);
    }

    #[test]
    fn waiting_too_long_ends_the_game() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        assert_eq!(g.tick(t + TIMEOUT_MS - 1), Out::default());
        assert_eq!(g.tick(t + TIMEOUT_MS).cue, Cue::Miss);
        assert_eq!(g.end, End::Slow);
        assert_eq!(g.score, 0);
        assert!(!g.new_best);
    }

    #[test]
    fn a_tap_lights_its_lamp_briefly_and_moves_the_timeout() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        let t = repeat(&mut g, t);
        let (t, _) = watch(&mut g, t);
        g.tap(Hit::Lamp(g.run[0]), t + 4000);
        assert_eq!(g.lit, Some(g.run[0]));
        assert_eq!(g.wait(t + 4000), Some(TAP_LIT_MS));
        assert_eq!(g.tick(t + 4000 + TAP_LIT_MS).draw, Draw::Board);
        assert_eq!(g.lit, None);
        // a fresh 5 s from the last tap
        assert_eq!(g.tick(t + 8000), Out::default());
        assert_eq!(g.phase, Phase::Input { i: 1 });
    }

    #[test]
    fn taps_while_the_run_shows_do_nothing() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        g.tick(LEAD_MS);
        assert!(matches!(g.phase, Phase::Show { i: 0, on: true }));
        for hit in [Hit::Lamp(0), Hit::Lamp(1), Hit::Lamp(2), Hit::Lamp(3), Hit::Button, Hit::Sound, Hit::Nothing] {
            assert_eq!(g.tap(hit, LEAD_MS + 10), Out::default());
        }
        assert!(matches!(g.phase, Phase::Show { i: 0, on: true }));
    }

    #[test]
    fn a_double_tap_never_skips_the_result() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        g.tap(Hit::Lamp((g.run[0] + 1) % LAMPS), t);
        let mut now = t;
        while g.phase != Phase::Over {
            now += g.wait(now).unwrap();
            g.tick(now);
        }
        assert_eq!(g.tap(Hit::Button, now + GUARD_MS - 1), Out::default());
        assert_eq!(g.phase, Phase::Over);
        assert_eq!(g.tap(Hit::Button, now + GUARD_MS).draw, Draw::Screen);
        assert_eq!(g.phase, Phase::Lead);
        // and Start's second tap does not land on the board
        assert_eq!(g.tap(Hit::Button, now + GUARD_MS + 100), Out::default());
    }

    #[test]
    fn sound_switches_and_is_saved_only_with_a_speaker() {
        let mut g = game();
        let out = g.tap(Hit::Sound, 0);
        assert!(out.save);
        assert!(!g.record.sound);
        assert_eq!(Record::load(&g.record.save()), g.record);
        g.audio = false;
        assert_eq!(g.tap(Hit::Sound, 1000), Out::default());
        assert!(!g.record.sound);
    }

    #[test]
    fn a_pause_holds_the_game_until_go_on_and_shows_the_run_again() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        let t = repeat(&mut g, t);
        let (t, _) = watch(&mut g, t);
        g.tap(Hit::Lamp(g.run[0]), t + 100);
        g.pause();
        assert_eq!(g.phase, Phase::Held);
        assert_eq!(g.lit, None);
        assert_eq!(g.wait(t + 200), None, "nothing runs while held");
        assert_eq!(g.tick(t + 60_000), Out::default());
        g.resume(t + 60_000);
        assert_eq!(g.tap(Hit::Button, t + 60_100), Out::default(), "the popup's own tap");
        g.tap(Hit::Button, t + 61_000);
        assert_eq!(g.phase, Phase::Lead);
        let (_, shown) = watch(&mut g, t + 61_000);
        assert_eq!(shown, g.run[..2].to_vec(), "the same run of two, from its first lamp");
    }

    #[test]
    fn a_pause_between_rounds_keeps_the_next_round() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        repeat(&mut g, t);
        assert_eq!(g.phase, Phase::Between);
        g.pause();
        assert_eq!((g.phase, g.len, g.score), (Phase::Held, 2, 1));
    }

    #[test]
    fn a_pause_during_a_miss_ends_the_game() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let (t, _) = watch(&mut g, 0);
        g.tap(Hit::Lamp((g.run[0] + 1) % LAMPS), t);
        g.pause();
        assert_eq!(g.phase, Phase::Over);
        assert_eq!(g.lit, None);
    }

    #[test]
    fn the_longest_run_clears_the_game() {
        let mut g = game();
        g.tap(Hit::Button, 0);
        let mut now = 0;
        loop {
            let (t, _) = watch(&mut g, now);
            if g.phase == Phase::Over {
                break;
            }
            now = repeat(&mut g, t);
        }
        assert_eq!(g.end, End::Cleared);
        assert_eq!(g.score, MAX_RUN as u16);
        assert_eq!(g.record.best, MAX_RUN as u16);
    }

    #[test]
    fn pace_speeds_up_and_stops_at_a_floor() {
        assert_eq!((on_ms(1), gap_ms(1)), (480, 200));
        assert!(on_ms(8) < on_ms(2));
        assert_eq!((on_ms(40), gap_ms(40)), (240, 100));
        assert_eq!((on_ms(MAX_RUN), gap_ms(MAX_RUN)), (240, 100));
    }

    #[test]
    fn lamps_are_spread_over_all_four() {
        let mut r = Rng::new(1);
        let mut count = [0u32; 4];
        for _ in 0..4000 {
            count[r.lamp() as usize] += 1;
        }
        assert!(count.iter().all(|&c| (850..1150).contains(&c)), "{count:?}");
        assert_eq!(Rng::new(0).lamp(), Rng::new(0).lamp());
    }

    #[test]
    fn record_loads_defensively() {
        let r = Record { best: 23, sound: false };
        assert_eq!(Record::load(&r.save()), r);
        assert_eq!(Record::load(&[]), Record::default());
        assert_eq!(Record::load(&r.save()[..5]), Record::default());
        let mut long = [0u8; 7];
        long[..6].copy_from_slice(&r.save());
        assert_eq!(Record::load(&long), Record::default());
        assert_eq!(Record::load(&[0xFF; 6]), Record::default());
        let mut wrong_version = r.save();
        wrong_version[2] = 9;
        assert_eq!(Record::load(&wrong_version), Record::default());
        let mut huge = r.save();
        huge[3..5].copy_from_slice(&60000u16.to_le_bytes());
        assert_eq!(Record::load(&huge).best, MAX_RUN as u16);
    }

    #[test]
    fn time_wraps_around() {
        let start = u32::MAX - 300;
        let mut g = Game::new(Record::default(), 3, start);
        g.tap(Hit::Button, start);
        let (t, shown) = watch(&mut g, start);
        assert_eq!(shown.len(), 1);
        assert_eq!(g.phase, Phase::Input { i: 0 });
        assert!(t < start, "time wrapped");
    }
}
