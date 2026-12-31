// The pet itself: no Api and no drawing, so `make test` covers it. Time is the watch's local clock in seconds.
//
// The idea of the four stats, petting that turns into annoyance and care that shapes the pet comes from MLubocki's
// ESP32 virtual pet (MIT); the rates are new, for a pet looked at a few times a day.

/// A full stat.
pub const FULL: i32 = 1_000_000;
/// Below this the pet complains.
pub const LOW: i32 = FULL / 4;
/// Time away counts up to this long: food, fun and cleanliness are gone well before.
const MAX_AWAY: u32 = 7 * 86_400;

/// Lost per second awake: food lasts 10 h, fun 14 h, a wash 24 h, energy 16 h.
const HUNGER: i32 = FULL / (10 * 3600);
const JOY: i32 = FULL / (14 * 3600);
const CLEAN: i32 = FULL / (24 * 3600);
const ENERGY: i32 = FULL / (16 * 3600);
/// Gained per second asleep: a full night is 8 h.
const SLEEP: i32 = FULL / (8 * 3600);
/// A worn out cat (below `LOW`) picks up faster: that quarter in half an hour, so a short nap is worth some rounds.
const NAP: i32 = LOW / 1800;

/// Pets within `PET_WINDOW` seconds before it has had enough.
const PETS: u8 = 5;
const PET_WINDOW: u32 = 60;
/// A second tap within this many seconds wakes a cat the first one stirred.
const STIR: u32 = 10;
/// This long without any food and it is skin and bones, until the first bite.
const STARVED: u32 = 86_400;
/// Twice as long costs a life. It comes back with its bowl half full, so a life takes some two and a half days.
const FATAL: u32 = 2 * STARVED;
pub const LIVES: u8 = 9;

/// Ages, in seconds lived: it hatches, is a teen a day later and grown up after three more.
pub const EGG: u32 = 600;
const TEEN: u32 = EGG + 86_400;
pub const GROWN: u32 = EGG + 4 * 86_400;
/// What a tap on the egg is worth.
const WARMTH: u32 = 30;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Play,
    Feed,
    Care,
    Rest,
    Pet,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Egg,
    Baby,
    Teen,
    Adult(Kind),
}

/// The adult it became, by how much of its youth went by without a low stat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Happy,
    Normal,
    Grumpy,
}

/// What came of an action: which animation and words to show.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reply {
    Playing,
    Eating,
    Washing,
    Asleep,
    Awake,
    Purring,
    Annoyed,
    Full,
    Tired,
    AlreadyClean,
    Hungry,
    /// petted in its sleep
    Dreaming,
    /// half woken: the next tap does it
    Stirred,
    /// woken early
    Grumpy,
    /// fed when it was skin and bones
    Saved,
    /// the egg moved
    Warmed,
    /// not something an egg does
    NotYet,
    /// a new stage began
    Grew,
    /// shaken
    Dizzy,
    /// starved, and back with one life less or as a new egg
    LostLife,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Need {
    Food,
    Sleep,
    Wash,
    Fun,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pet {
    pub hunger: i32,
    pub joy: i32,
    pub clean: i32,
    pub energy: i32,
    pub asleep: bool,
    /// when the stats were last right
    pub at: u32,
    pub born: u32,
    pub pets: u8,
    pub pets_from: u32,
    pub stirred: Option<u32>,
    /// seconds with nothing in its bowl
    pub starving: u32,
    /// seconds lived
    pub age: u32,
    /// seconds of its youth with no stat low
    pub good: u32,
    /// lives used up; all of them: the egg of the next cat, which waits for a touch
    pub lost: u8,
}

const MAGIC: [u8; 4] = *b"PXP3";
pub const SAVED: usize = 41;

impl Pet {
    pub fn new(now: u32) -> Pet {
        let (hunger, joy, clean, energy) = (FULL / 10 * 7, FULL / 10 * 8, FULL / 10 * 9, FULL / 10 * 6);
        Pet { hunger, joy, clean, energy, asleep: false, at: now, born: now, pets: 0, pets_from: now, stirred: None, starving: 0, age: 0, good: 0, lost: 0 }
    }

    /// Lives through the time since `at`. A clock set back (a time zone, a new phone) costs nothing.
    pub fn live(&mut self, now: u32) {
        let mut left = now.saturating_sub(self.at).min(MAX_AWAY) as i32;
        self.at = now;
        while left > 0 && !self.waits() {
            let next = [EGG, TEEN, GROWN].into_iter().find(|&a| a > self.age).map_or(i32::MAX, |a| (a - self.age) as i32);
            if self.age < EGG {
                let secs = left.min(next);
                self.age += secs as u32;
                left -= secs;
                continue;
            }
            // up to the next time it grows, wakes or drops off
            let (to, rate, slower) = match self.asleep {
                true if self.energy < LOW => (LOW - self.energy, NAP, 2),
                true => (FULL - self.energy, SLEEP, 2),
                false => (self.energy, ENERGY, 1),
            };
            let secs = left.min(next).min((to + rate - 1) / rate).min(self.survives(slower));
            if self.age < GROWN {
                self.good += self.content(slower).min(secs) as u32;
            }
            self.age = self.age.saturating_add(secs as u32);
            self.energy = add(self.energy, if self.asleep { secs * rate } else { -secs * rate });
            self.wear(secs, slower);
            left -= secs;
            if self.starving >= FATAL {
                self.lost += 1;
                if self.lost >= LIVES {
                    *self = Pet { lost: LIVES, ..Pet::new(now) };
                    return;
                }
                (self.hunger, self.starving) = (FULL / 2, 0);
            }
            if self.asleep && self.energy == FULL {
                self.asleep = false;
            } else if !self.asleep && self.energy == 0 {
                self.asleep = true;
            }
        }
    }

    /// Seconds until the first stat is low; a tired cat that sleeps is looked after.
    fn content(&self, slower: i32) -> i32 {
        let until = |v: i32, rate: i32| (v - LOW).max(0) * slower / rate;
        let t = until(self.hunger, HUNGER).min(until(self.joy, JOY)).min(until(self.clean, CLEAN));
        if self.asleep { t } else { t.min(until(self.energy, ENERGY)) }
    }

    /// Seconds until it has starved for `FATAL`.
    fn survives(&self, slower: i32) -> i32 {
        self.bowl(slower) + FATAL.saturating_sub(self.starving) as i32
    }

    /// Seconds until its bowl is empty.
    fn bowl(&self, slower: i32) -> i32 {
        (self.hunger * slower + HUNGER - 1) / HUNGER
    }

    /// The last cat is gone and nobody has touched the new egg yet: until then it stays as it is.
    pub fn waits(&self) -> bool {
        self.lost >= LIVES
    }

    pub fn lives(&self) -> u8 {
        LIVES.saturating_sub(self.lost)
    }

    pub fn is_egg(&self) -> bool {
        self.age < EGG
    }

    pub fn stage(&self) -> Stage {
        match self.age {
            0..EGG => Stage::Egg,
            EGG..TEEN => Stage::Baby,
            TEEN..GROWN => Stage::Teen,
            _ => Stage::Adult(match self.good / ((GROWN - EGG) / 100) {
                // every 6 h is 98 %, twice a day 36 %, once a day 13 %
                70.. => Kind::Happy,
                30.. => Kind::Normal,
                _ => Kind::Grumpy,
            }),
        }
    }

    fn wear(&mut self, secs: i32, slower: i32) {
        let lasts = self.bowl(slower);
        if secs >= lasts {
            self.starving = self.starving.saturating_add((secs - lasts) as u32);
        }
        self.hunger = add(self.hunger, -secs * HUNGER / slower);
        self.joy = add(self.joy, -secs * JOY / slower);
        self.clean = add(self.clean, -secs * CLEAN / slower);
    }

    pub fn skinny(&self) -> bool {
        self.starving >= STARVED
    }

    /// Why it won't, if it won't: that takes no waking up.
    fn refuse(&self, a: Action) -> Option<Reply> {
        const PLENTY: i32 = FULL / 20 * 19;
        const LITTLE: i32 = FULL / 10;
        match a {
            Action::Play if self.hunger < LITTLE => Some(Reply::Hungry),
            Action::Play if self.energy < FULL / 20 => Some(Reply::Tired),
            Action::Feed if self.hunger > PLENTY => Some(Reply::Full),
            Action::Care if self.clean > PLENTY => Some(Reply::AlreadyClean),
            // it would wake up at once
            Action::Rest if self.energy > PLENTY && !self.asleep => Some(Reply::Awake),
            _ => None,
        }
    }

    fn feed(&mut self) {
        self.hunger = add(self.hunger, FULL / 4);
        self.starving = 0;
    }

    /// Call `live` first.
    pub fn act(&mut self, a: Action) -> Reply {
        if self.age < EGG {
            if !matches!(a, Action::Pet | Action::Care) {
                return Reply::NotYet;
            }
            if self.waits() {
                self.lost = 0;
            }
            self.age = (self.age + WARMTH).min(EGG);
            return if self.age < EGG { Reply::Warmed } else { Reply::Grew };
        }
        if a == Action::Feed && self.skinny() {
            self.feed();
            (self.asleep, self.stirred) = (false, None);
            return Reply::Saved;
        }
        if let Some(no) = self.refuse(a) {
            return no;
        }
        if a == Action::Pet {
            return self.pet();
        }
        if self.asleep {
            if self.stirred.is_some_and(|t| self.at.wrapping_sub(t) <= STIR) {
                return self.wake_up(Reply::Grumpy);
            }
            self.stirred = Some(self.at);
            return Reply::Stirred;
        }
        match a {
            Action::Play => {
                self.played(4);
                Reply::Playing
            }
            Action::Feed => {
                self.feed();
                self.clean = add(self.clean, -FULL / 50);
                Reply::Eating
            }
            Action::Care => {
                self.clean = add(self.clean, FULL / 3);
                Reply::Washing
            }
            Action::Rest | Action::Pet => {
                (self.asleep, self.stirred) = (true, None);
                Reply::Asleep
            }
        }
    }

    /// Whether it is up to a game: `act` answers for it if not.
    pub fn plays(&self) -> bool {
        !self.is_egg() && !self.asleep && !self.skinny() && self.refuse(Action::Play).is_none()
    }

    /// A round of a game, graded 0..=10. A wide awake cat has dozens in it.
    pub fn played(&mut self, grade: i32) {
        self.joy = add(self.joy, FULL / 10 + FULL / 40 * grade);
        self.energy = add(self.energy, -FULL / 40);
        self.hunger = add(self.hunger, -FULL / 60);
    }

    /// The watch was shaken: it does no harm, but nobody sleeps through it.
    pub fn shake(&mut self) -> Reply {
        if self.is_egg() {
            Reply::Warmed
        } else if self.asleep {
            self.wake_up(Reply::Dizzy)
        } else {
            Reply::Dizzy
        }
    }

    /// Cross about it.
    fn wake_up(&mut self, r: Reply) -> Reply {
        (self.asleep, self.stirred) = (false, None);
        self.joy = add(self.joy, -FULL / 20);
        r
    }

    fn pet(&mut self) -> Reply {
        if self.at.wrapping_sub(self.pets_from) > PET_WINDOW {
            (self.pets, self.pets_from) = (0, self.at);
        }
        self.pets = self.pets.saturating_add(1);
        if self.pets > PETS {
            return self.wake_up(Reply::Annoyed);
        }
        self.joy = add(self.joy, FULL / 33);
        if self.asleep { Reply::Dreaming } else { Reply::Purring }
    }

    /// The most pressing need, if any stat is low.
    pub fn need(&self) -> Option<Need> {
        if self.age < EGG {
            return None;
        }
        let all = [(self.hunger, Need::Food), (self.energy, Need::Sleep), (self.clean, Need::Wash), (self.joy, Need::Fun)];
        let (v, n) = all.into_iter().min_by_key(|s| s.0)?;
        (v < LOW).then_some(n)
    }

    pub fn encode(&self) -> [u8; SAVED] {
        let mut b = [0; SAVED];
        b[..4].copy_from_slice(&MAGIC);
        let words = [self.hunger as u32, self.joy as u32, self.clean as u32, self.energy as u32, self.at, self.born];
        for (i, w) in words.into_iter().enumerate() {
            b[4 + 4 * i..8 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        // a save from before the nine lives has none lost
        b[28] = self.asleep as u8 | self.lost << 1;
        for (i, w) in [self.starving, self.age, self.good].into_iter().enumerate() {
            b[29 + 4 * i..33 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        b
    }

    pub fn decode(b: &[u8]) -> Option<Pet> {
        if b.len() != SAVED || b[..4] != MAGIC {
            return None;
        }
        let long = |i: usize| u32::from_le_bytes([b[29 + 4 * i], b[30 + 4 * i], b[31 + 4 * i], b[32 + 4 * i]]);
        let w = |i: usize| u32::from_le_bytes([b[4 + 4 * i], b[5 + 4 * i], b[6 + 4 * i], b[7 + 4 * i]]);
        let stat = |i| (w(i) as i32).clamp(0, FULL);
        let (at, born) = (w(4), w(5));
        Some(Pet { hunger: stat(0), joy: stat(1), clean: stat(2), energy: stat(3), asleep: b[28] & 1 == 1, at, born, pets: 0, pets_from: at, stirred: None, starving: long(0), age: long(1), good: long(2), lost: (b[28] >> 1).min(LIVES) })
    }
}

fn add(v: i32, d: i32) -> i32 {
    (v + d).clamp(0, FULL)
}

/// Seconds since 2000-01-01 of a local date and time.
pub fn seconds(year: u32, month: u32, day: u32, h: u32, m: u32, s: u32) -> u32 {
    let (y, m0) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    // days since 0000-03-01, less those before 2000-01-01
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m0 + 2) / 5 + day - 1;
    days.saturating_sub(730_425) * 86_400 + h * 3600 + m * 60 + s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grown one.
    fn cat(now: u32) -> Pet {
        Pet { age: GROWN, ..Pet::new(now) }
    }

    #[test]
    fn rested_for_games() {
        let mut p = cat(0);
        p.energy = FULL;
        let n = (0..200).take_while(|_| p.plays().then(|| p.played(5)).is_some()).count();
        assert!((30..60).contains(&n), "{n} rounds in a row");
        // worn out, but fed: a nap of a quarter of an hour
        (p.energy, p.hunger) = (0, FULL);
        assert_eq!(p.act(Action::Play), Reply::Tired);
        assert_eq!(p.act(Action::Rest), Reply::Asleep);
        p.live(p.at + 900);
        p.asleep = false;
        let n = (0..200).take_while(|_| p.plays().then(|| p.played(5)).is_some()).count();
        assert!(n >= 3, "{n} rounds after a nap");
    }

    #[test]
    fn dates() {
        assert_eq!(seconds(2000, 1, 1, 0, 0, 0), 0);
        assert_eq!(seconds(2000, 3, 1, 0, 0, 1), 60 * 86_400 + 1);
        assert_eq!(seconds(2027, 1, 1, 0, 0, 0) - seconds(2026, 12, 31, 23, 59, 0), 60);
        assert_eq!(seconds(2026, 12, 26, 0, 0, 0), 9_856 * 86_400);
    }

    #[test]
    fn hunger_lasts_ten_hours() {
        let mut p = Pet { hunger: FULL, ..cat(0) };
        p.live(5 * 3600);
        assert!((p.hunger - FULL / 2).abs() < FULL / 50, "{}", p.hunger);
        p.live(11 * 3600);
        assert_eq!(p.hunger, 0);
        assert_eq!(p.need(), Some(Need::Food));
    }

    #[test]
    fn a_long_absence_and_a_clock_set_back() {
        let mut p = cat(1000);
        p.live(u32::MAX);
        assert_eq!((p.joy, p.clean), (0, 0));
        assert!((2..=3).contains(&p.lost), "a week at most: {}", p.lost);
        let mut p = cat(1000);
        let before = p.hunger;
        p.live(10);
        assert_eq!((p.hunger, p.at), (before, 10));
    }

    #[test]
    fn sleeps_then_wakes_and_goes_on() {
        let mut p = Pet { energy: FULL / 2, ..cat(0) };
        assert_eq!(p.act(Action::Rest), Reply::Asleep);
        p.live(3600);
        assert!(p.asleep && p.energy > FULL / 2);
        p.live(8 * 3600);
        assert!(!p.asleep && p.energy < FULL, "awake for the last four hours");
    }

    #[test]
    fn catching_up_in_one_go_or_in_steps_is_the_same() {
        for asleep in [false, true] {
            let (mut a, mut b) = (Pet { asleep, ..cat(0) }, Pet { asleep, ..cat(0) });
            a.live(6 * 3600);
            for t in 1..=6 * 60 {
                b.live(t * 60);
            }
            for (x, y) in [(a.hunger, b.hunger), (a.joy, b.joy), (a.clean, b.clean), (a.energy, b.energy)] {
                assert!((x - y).abs() < 1000, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn too_much_petting() {
        let mut p = cat(0);
        for _ in 0..PETS {
            assert_eq!(p.act(Action::Pet), Reply::Purring);
        }
        assert_eq!(p.act(Action::Pet), Reply::Annoyed);
        p.live(PET_WINDOW + 1);
        assert_eq!(p.act(Action::Pet), Reply::Purring);
    }

    #[test]
    fn a_full_cat_eats_nothing() {
        let mut p = Pet { hunger: FULL, ..cat(0) };
        assert_eq!(p.act(Action::Feed), Reply::Full);
        p.hunger = 0;
        assert_eq!(p.act(Action::Feed), Reply::Eating);
        assert_eq!(p.hunger, FULL / 4);
    }

    #[test]
    fn saves_and_refuses_garbage() {
        let mut p = cat(77);
        p.act(Action::Rest);
        assert_eq!(Pet::decode(&p.encode()), Some(p));
        assert_eq!(Pet::decode(&[0; SAVED]), None);
        assert_eq!(Pet::decode(b"PXP1"), None);
    }

    #[test]
    fn waking_it_takes_two_taps() {
        let mut p = Pet { asleep: true, ..cat(0) };
        let joy = p.joy;
        assert_eq!(p.act(Action::Play), Reply::Stirred);
        assert!(p.asleep);
        p.live(STIR + 1);
        assert_eq!(p.act(Action::Play), Reply::Stirred, "too late: it slept on");
        assert_eq!(p.act(Action::Rest), Reply::Grumpy);
        assert!(!p.asleep && p.joy < joy);
        assert_eq!(p.act(Action::Play), Reply::Playing);
    }

    #[test]
    fn a_no_never_wakes_it() {
        let full = Pet { asleep: true, hunger: FULL, clean: FULL, energy: 0, ..cat(0) };
        for (a, r) in [(Action::Feed, Reply::Full), (Action::Care, Reply::AlreadyClean), (Action::Play, Reply::Tired)] {
            let mut p = full;
            for _ in 0..3 {
                assert_eq!(p.act(a), r);
                assert_eq!(p, full);
            }
        }
    }

    #[test]
    fn petting_a_sleeper() {
        let mut p = Pet { asleep: true, ..cat(0) };
        for _ in 0..PETS {
            assert_eq!(p.act(Action::Pet), Reply::Dreaming);
            assert!(p.asleep);
        }
        assert_eq!(p.act(Action::Pet), Reply::Annoyed);
        assert!(!p.asleep);
    }

    #[test]
    fn drops_off_by_itself_and_wakes_rested() {
        let mut p = Pet { energy: ENERGY * 60, ..cat(0) };
        p.live(61);
        assert!(p.asleep);
        p.live(7 * 3600); // 6.5 h of sleep
        assert!(!p.asleep && p.energy > FULL / 10 * 9);
    }

    #[test]
    fn skin_and_bones_until_the_first_bite() {
        let mut p = Pet { hunger: HUNGER * 60, energy: FULL, ..cat(0) };
        p.live(60 + STARVED - 1);
        assert!(!p.skinny());
        p.live(60 + STARVED);
        assert!(p.skinny());
        assert_eq!(p.act(Action::Play), Reply::Hungry);
        assert!(Pet::decode(&p.encode()).unwrap().skinny());
        p.asleep = true;
        assert_eq!(p.act(Action::Feed), Reply::Saved);
        assert!(!p.skinny() && !p.asleep && p.hunger == FULL / 4);
        assert_eq!(p.act(Action::Feed), Reply::Eating);
    }

    #[test]
    fn nine_lives_then_an_egg_that_waits() {
        let start = Pet { hunger: HUNGER * 60, energy: FULL, good: 5, ..cat(0) };
        let mut p = start;
        p.live(60 + FATAL - 1);
        assert_eq!((p.lost, p.skinny()), (0, true));
        p.live(60 + FATAL);
        assert_eq!((p.lost, p.lives(), p.skinny(), p.hunger), (1, 8, false, FULL / 2));
        assert_eq!((p.stage(), p.good), (start.stage(), 5), "the same cat");
        // fed in time it keeps the rest
        let mut fed = p;
        for _ in 0..60 {
            fed.live(fed.at + 86_400);
            fed.act(Action::Feed);
        }
        assert_eq!(fed.lost, 1);
        let mut days = 0;
        while !p.waits() {
            let before = p.lost;
            p.live(p.at + 86_400);
            assert!(p.lost - before <= 1);
            assert_eq!(Pet::decode(&p.encode()).unwrap().lost, p.lost);
            days += 1;
        }
        assert!((16..28).contains(&days), "{days} days");
        assert_eq!((p.stage(), p.age, p.lives()), (Stage::Egg, 0, 0));
        p.live(p.at + 5 * 86_400);
        assert_eq!((p.age, p.waits()), (0, true));
        assert_eq!(p.act(Action::Feed), Reply::NotYet);
        assert!(p.waits());
        assert_eq!(p.act(Action::Pet), Reply::Warmed);
        assert_eq!((p.lives(), p.waits()), (LIVES, false));
        p.live(p.at + EGG);
        assert_eq!(p.stage(), Stage::Baby);
    }

    #[test]
    fn a_save_from_before_the_nine_lives() {
        // starved for days when that cost nothing: one life, not several
        let mut b = Pet { starving: 5 * 86_400, hunger: 0, ..cat(0) }.encode();
        for asleep in [0, 1] {
            b[28] = asleep;
            let mut p = Pet::decode(&b).unwrap();
            assert_eq!((p.lost, p.asleep), (0, asleep == 1));
            p.live(60);
            assert_eq!(p.lost, 1);
        }
    }

    #[test]
    fn an_egg_waits_then_hatches() {
        let mut p = Pet::new(0);
        let fresh = p.hunger;
        assert_eq!(p.act(Action::Feed), Reply::NotYet);
        p.live(EGG - 1);
        assert_eq!((p.stage(), p.hunger), (Stage::Egg, fresh));
        p.live(EGG);
        assert_eq!(p.stage(), Stage::Baby);
        let mut p = Pet::new(0);
        let taps = (1..).find(|_| p.act(Action::Pet) == Reply::Grew).unwrap();
        assert_eq!((taps, p.stage()), (EGG / WARMTH, Stage::Baby));
    }

    /// Raised by someone who looks in every `hours`.
    fn raised(hours: u32) -> Pet {
        let mut p = Pet::new(0);
        let mut t = 0;
        while p.age < GROWN {
            t += hours * 3600;
            p.live(t);
            for a in [Action::Feed, Action::Feed, Action::Feed, Action::Play, Action::Play, Action::Care, Action::Care] {
                // whoever wants to feed it wakes it
                while matches!(p.act(a), Reply::Stirred | Reply::Grumpy) {}
            }
            p.act(Action::Rest);
        }
        p
    }

    #[test]
    fn care_decides_the_adult() {
        for (hours, kind) in [(4, Kind::Happy), (6, Kind::Happy), (12, Kind::Normal), (24, Kind::Grumpy)] {
            assert_eq!(raised(hours).stage(), Stage::Adult(kind), "every {hours} h");
        }
        let mut p = Pet::new(0);
        p.live(TEEN);
        assert_eq!(p.stage(), Stage::Teen);
        p.live(GROWN);
        assert_eq!(p.stage(), Stage::Adult(Kind::Grumpy));
        let was = p.good;
        p.act(Action::Feed);
        p.live(GROWN + 86_400);
        assert_eq!(p.good, was, "grown up: settled");
    }

    #[test]
    fn growing_up_in_one_go_or_in_steps_is_the_same() {
        let (mut a, mut b) = (Pet::new(0), Pet::new(0));
        a.live(3 * 86_400);
        for t in 1..=3 * 1440 {
            b.live(t * 60);
        }
        assert_eq!(a.age, b.age);
        assert!(a.good.abs_diff(b.good) < 600, "{} {}", a.good, b.good);
    }
}
