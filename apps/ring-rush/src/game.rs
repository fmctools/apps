// Angles wrap at one u16 turn. Velocities are angle units per 10 ms step.
pub use crate::career::{BADGES, SHIPS, Save};
pub const STEP: u32 = 10;
const IMPULSE: [i32; 3] = [130, 210, 310];
const LIMIT: i32 = 540;
const DRAG: i32 = 94;
const FIRST: u32 = 5000;
// Each row is 20 seconds of flight. Keep warning time separate from rock speed.
const INTERVAL: [u32; 6] = [4200, 3100, 2500, 2150, 1850, 1600];
const WARNING: [u32; 6] = [1050, 950, 900, 800, 750, 700];
const FIRST_FLARE: u32 = 18000;
pub const RADII: [i32; 3] = [135, 165, 195];
const HIT: [i32; 3] = [1750, 1460, 1230];
const PICKUP: [i32; 3] = [1650, 1350, 1150];
pub const WAVE: u32 = 2250;
pub const WAVES: u32 = 4;
const BATTLE: u32 = WAVES * WAVE;
pub const SHIELD: u32 = 1500;
pub const BOOST: u32 = 800;
const SHIELD_CD: u32 = 10000;
const BOOST_CD: u32 = 5000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Ready,
    Play,
    Pause,
    ConfirmEnd,
    Settings,
    Guide,
    Career,
    Hangar,
    Badges,
    Over,
}
#[derive(Clone, Copy, PartialEq, Debug, PartialOrd, Eq, Ord)]
pub enum Cue {
    Quiet,
    Star,
    Block,
    Boost,
    Core,
    Milestone,
    Hit,
    End,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Rock {
    pub lane: usize,
    pub mine: bool,
    pub angle: u16,
    pub speed: i32,
    pub live: u32,
    pub end: u32,
    close: bool,
    rewarded: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Item {
    pub lane: usize,
    pub angle: u16,
    pub end: u32,
}
#[derive(Clone, Copy, PartialEq)]
pub struct Burst {
    pub spot: Item,
    pub cue: Cue,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wave {
    pub safe_lane: usize,
    pub elapsed: u32,
    pub number: u32,
    pub strike: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flare {
    pub angle: u16,
    pub width: i32,
    pub strike: u32,
}
impl Flare {
    pub fn contains(self, a: u16) -> bool {
        distance(a, self.angle) <= self.width
    }
}

impl Wave {
    pub fn danger(self, lane: usize) -> bool {
        lane != self.safe_lane
    }
}
#[derive(Clone)]
pub struct Game {
    pub mode: Mode,
    pub save: Save,
    pub ms: u32,
    pub angle: u16,
    pub lane: usize,
    pub velocity: i32,
    pub direction: i32,
    pub lives: i32,
    pub score: u32,
    pub collected: u32,
    pub dodged: u32,
    pub record: bool,
    pub selection: usize,
    pub new_badges: u32,
    bosses: u32,
    peak_streak: u32,
    pub stars: [u16; 3],
    pub rocks: [Rock; 7],
    pub flare: Option<Flare>,
    next_flare: u32,
    volley: u32,
    boss_lanes: [usize; WAVES as usize],
    pub core: Option<Item>,
    pub repair: Option<Item>,
    pub vortex: Option<Item>,
    pub invincible: u32,
    next_repair: u32,
    pub shield: u32,
    pub boost: u32,
    pub safe: u32,
    pub ready: [u32; 2],
    pub sparkle: Option<Item>,
    pub burst: Option<Burst>,
    pub wake: [Option<Item>; 7],
    pub intro: u32,
    pub planet: u8,
    streak: u32,
    seed: u32,
    next: u32,
    previous: Mode,
}
fn distance(a: u16, b: u16) -> i32 {
    (a.wrapping_sub(b) as i16 as i32).abs()
}
impl Game {
    pub fn new(save: Save, seed: u32) -> Self {
        // Scatter evenly spaced clock readings without advancing the gameplay RNG.
        let mixed = seed.wrapping_mul(0x9e3779b9);
        let look = (mixed ^ (mixed >> 16)).wrapping_mul(0x85ebca6b);
        Self {
            mode: Mode::Ready,
            planet: (((look >> 16) * 50) >> 16) as u8,
            save,
            ms: 0,
            angle: 0,
            lane: 1,
            velocity: 0,
            direction: 1,
            lives: 3,
            score: 0,
            collected: 0,
            dodged: 0,
            record: false,
            selection: 0,
            new_badges: 0,
            bosses: 0,
            peak_streak: 0,
            stars: [31000, 7000, 55000],
            rocks: [Rock::default(); 7],
            flare: None,
            next_flare: FIRST_FLARE,
            volley: 0,
            boss_lanes: [0; WAVES as usize],
            core: None,
            repair: None,
            vortex: None,
            invincible: 0,
            next_repair: 18000,
            shield: 0,
            boost: 0,
            safe: 0,
            ready: [0; 2],
            sparkle: None,
            burst: None,
            wake: [None; 7],
            intro: 0,
            streak: 0,
            seed,
            next: FIRST,
            previous: Mode::Ready,
        }
    }
    fn random(&mut self) -> u16 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 16) as u16
    }
    fn start(&mut self) {
        self.random();
        *self = Self {
            planet: self.planet,
            ..Self::new(self.save, self.seed)
        };
        self.mode = Mode::Play;
    }
    pub fn crown(&mut self, d: i32) {
        if d == 0 {
            return;
        }
        if matches!(self.mode, Mode::Hangar | Mode::Badges) {
            let count = if self.mode == Mode::Hangar { SHIPS.len() } else { BADGES };
            self.selection = (self.selection as i32 + d.signum()).rem_euclid(count as i32) as usize;
            return;
        }
        if self.mode == Mode::Ready {
            self.start()
        }
        if self.mode != Mode::Play {
            return;
        }
        let max = if self.boost > self.ms { LIMIT * 3 / 2 } else { LIMIT };
        self.velocity = (self.velocity + d.signum() * IMPULSE[self.save.sensitivity]).clamp(-max, max);
    }
    pub fn click(&mut self) -> bool {
        if self.mode != Mode::Play {
            return false;
        }
        self.lane = (self.lane + 1) % RADII.len();
        true
    }
    pub fn pause(&mut self) {
        if self.mode == Mode::Play {
            self.mode = Mode::Pause
        }
    }
    pub fn tap(&mut self, x: i32, y: i32) -> Cue {
        use Mode::*;
        let mid = (x - 233).abs() <= 122;
        match self.mode {
            Ready | Over if mid && (374..445).contains(&y) => {
                self.previous = self.mode;
                self.mode = match x {
                    0..=183 => Guide,
                    184..=276 => Career,
                    _ => Settings,
                };
            }
            Pause if mid && (374..445).contains(&y) => {
                self.previous = self.mode;
                self.mode = if x < 222 { Guide } else { Settings };
            }
            Guide if mid && (356..=438).contains(&y) => self.mode = self.previous,
            Career if mid && (356..=438).contains(&y) => self.mode = self.previous,
            Career if (64..402).contains(&x) && (279..349).contains(&y) => {
                if x < 233 {
                    self.mode = Badges;
                    self.selection = self.featured().unwrap_or(0);
                } else {
                    self.mode = Hangar;
                    self.selection = self
                        .featured()
                        .and_then(|i| self.save.badge(i).ship)
                        .unwrap_or(self.save.ship);
                }
            }
            Badges | Hangar if mid && (356..=438).contains(&y) => self.mode = Career,
            Badges | Hangar if (90..=245).contains(&y) && (x - 233).abs() > 88 => self.crown(x - 233),
            Hangar if mid && (279..349).contains(&y) && self.save.unlocked(self.selection) => {
                self.save.ship = self.selection;
                return Cue::Star;
            }
            Ready | Over if mid && (298..374).contains(&y) => self.start(),
            Pause if mid && (185..255).contains(&y) => self.mode = Play,
            Pause if (70..227).contains(&x) && (280..352).contains(&y) => self.start(),
            Pause if (239..396).contains(&x) && (280..352).contains(&y) => self.mode = ConfirmEnd,
            ConfirmEnd if mid && (205..275).contains(&y) => {
                self.finish();
                return Cue::End;
            }
            ConfirmEnd if mid && (295..365).contains(&y) => self.mode = Pause,
            Settings if mid => match y {
                110..=177 => self.save.sensitivity = (self.save.sensitivity + 1) % 3,
                188..=255 => self.save.haptics = !self.save.haptics,
                266..=333 => self.save.effects = !self.save.effects,
                356..=438 => self.mode = self.previous,
                _ => {}
            },
            Play if (x - 233).pow(2) + (y - 233).pow(2) >= 116 * 116 => {
                let dist = (x - 233).pow(2) + (y - 233).pow(2);
                self.lane = if dist < 150 * 150 {
                    0
                } else if dist < 180 * 180 {
                    1
                } else {
                    2
                };
            }
            Play if (x - 233).abs() < 75 && (y - 223).abs() < 52 => self.pause(),
            Play if (275..=340).contains(&y) && mid => {
                if x < 228 && self.ms >= self.ready[0] {
                    self.shield = self.ms + SHIELD;
                    self.ready[0] = self.ms + SHIELD_CD;
                    return Cue::Block;
                }
                if x > 238 && self.ms >= self.ready[1] {
                    self.boost = self.ms + BOOST;
                    self.ready[1] = self.ms + BOOST_CD;
                    self.velocity = self.direction * LIMIT * 3 / 2;
                    return Cue::Boost;
                }
            }
            _ => {}
        }
        Cue::Quiet
    }
    pub fn multiplier(&self) -> &'static str {
        match self.streak {
            0..=4 => "x1",
            5..=9 => "x1.5",
            10..=14 => "x2",
            _ => "x3",
        }
    }
    // Show new ships first, then new badges, then the next goal.
    pub fn featured(&self) -> Option<usize> {
        let new = |&i: &usize| self.new_badges & (1 << i) != 0;
        if new(&crate::career::PLATINUM) {
            return Some(crate::career::PLATINUM);
        }
        (0..BADGES)
            .find(|i| new(i) && self.save.badge(*i).ship.is_some())
            .or_else(|| (0..BADGES).find(new))
            .or_else(|| (0..BADGES).find(|&i| !self.save.badge(i).earned()))
    }
    // Commit only completed flights. Pausing, restarting and visiting menus
    // never add a second copy of a run or write the watch flash mid-flight.
    fn finish(&mut self) {
        let before = self.save.earned_mask();
        self.mode = Mode::Over;
        self.record = self.score > self.save.best;
        self.save.best = self.save.best.max(self.score);
        let s = &mut self.save.stats;
        s.runs = s.runs.saturating_add(1);
        s.stars = s.stars.saturating_add(self.collected);
        s.dodges = s.dodges.saturating_add(self.dodged);
        s.bosses = s.bosses.saturating_add(self.bosses);
        s.streak = s.streak.max(self.peak_streak);
        s.seconds = s.seconds.max(self.ms / 1000);
        self.new_badges = self.save.earned_mask() & !before;
    }
    fn clear(&self, lane: usize, a: u16) -> bool {
        distance(a, self.stars[lane]) > 3700
            && self
                .rocks
                .iter()
                .all(|r| r.end == 0 || r.lane != lane || distance(a, r.angle) > 4600)
            && [self.core, self.repair, self.vortex]
                .into_iter()
                .flatten()
                .all(|p| p.lane != lane || distance(a, p.angle) > 3700)
    }
    fn place(&mut self, lane: usize, duration: u32) -> Option<Item> {
        let mut angle = self.random();
        for _ in 0..64 {
            if distance(angle, self.angle) > 6400 && self.clear(lane, angle) {
                return Some(Item {
                    angle,
                    lane,
                    end: self.ms + duration,
                });
            }
            angle = angle.wrapping_add(1024);
        }
        None
    }
    pub fn wave(&self) -> Option<Wave> {
        let minute = self.ms / 60000;
        let offset = self.ms % 60000;
        if minute == 0 || offset >= BATTLE {
            return None;
        }
        let number = offset / WAVE;
        Some(Wave {
            number,
            elapsed: offset % WAVE,
            safe_lane: self.boss_lanes[number as usize],
            strike: 1600 - 150 * (minute - 1).min(3),
        })
    }
    fn director(&mut self) {
        let t = self.ms;
        for item in [&mut self.core, &mut self.repair, &mut self.vortex] {
            if item.is_some_and(|p| p.end <= t) {
                *item = None;
            }
        }
        if self.wave().is_some() {
            if t % 60000 == 0 {
                self.rocks.fill(Rock::default());
                self.vortex = None;
                self.flare = None;
                self.next_flare = t + BATTLE + 5500;
                self.next = t + BATTLE + 800;
                // No repeated safe lane, and no fixed click sequence to memorize.
                let mut lane = self.lane;
                for i in 0..WAVES as usize {
                    lane = (lane + 1 + (self.random() as usize % 2)) % 3;
                    self.boss_lanes[i] = lane;
                }
            }
            return;
        }
        if t % 60000 == 10000 || t % 60000 == 40000 {
            self.core = self.place(0, 7000);
        }
        if self.lives < 3 && self.repair.is_none() && t >= self.next_repair {
            self.repair = self.place(2, 7000);
            self.next_repair = t + 36000;
        }
        // A solar flare locks onto the current bearing, never tracking the ship.
        // Leave a quiet lead-in to each boss and a recovery window after damage.
        if t >= self.next_flare && t % 60000 < 56500 && t >= self.safe {
            let tier = (t / 30000).min(4);
            self.flare = Some(Flare {
                angle: self.angle,
                width: 4200 + tier as i32 * 400,
                strike: t + 2100 - 180 * tier,
            });
            self.next_flare = t + 15000 - 1800 * tier;
        }
        if t % 60000 == 44000 || (t > 60000 && t % 60000 == 20000) {
            self.vortex = self.place(self.lane, 10000);
        }
        if t >= 15000 && t % 10000 == 5000 {
            if let Some(i) = self.rocks.iter().position(|r| r.end == 0) {
                let lane = self.lane;
                if let Some(p) = self.place(lane, 9000) {
                    self.rocks[i] = Rock {
                        lane,
                        angle: p.angle,
                        mine: true,
                        live: t + 1100,
                        end: p.end,
                        ..Rock::default()
                    };
                }
            }
        }
        if t >= self.next && t % 60000 < 57500 {
            self.spawn()
        }
    }
    fn gravity(&self) -> i32 {
        let Some(p) = self.vortex.filter(|p| p.lane == self.lane) else {
            return 0;
        };
        let d = p.angle.wrapping_sub(self.angle) as i16 as i32;
        // Taper at both ends. Even the lightest crown impulse (130) can
        // reverse the pull from rest, but escaping takes sustained steering.
        d.signum() * (d.abs() / 6).min(120).min((16000 - d.abs()).max(0) / 40)
    }
    fn damage(&mut self) -> Cue {
        if self.safe > self.ms || self.invincible > self.ms {
            return Cue::Quiet;
        }
        if self.shield > self.ms {
            self.shield = 0;
            return Cue::Block;
        }
        self.lives -= 1;
        self.streak = 0;
        self.safe = self.ms + 1400;
        self.next = self.next.max(self.ms + 1900);
        if self.lives == 0 {
            self.finish();
            return Cue::End;
        }
        Cue::Hit
    }
    fn spawn(&mut self) {
        self.next = self.ms + 300;
        let Some(i) = self.rocks.iter().position(|r| r.end == 0) else {
            return;
        };
        let tier = (self.ms / 20000).min(5) as usize;
        let lane = self.lane;
        let speed = ([114, 96, 84][lane] + 14 * tier as i32) * (if self.random() & 1 == 0 { 1 } else { -1 });
        // Start upstream of the ship. Reject converging pairs that would box it in.
        for _ in 0..16 {
            let a = self
                .angle
                .wrapping_sub(((13500 + self.random() as i32 % 11500) * speed.signum()) as u16);
            if !self.clear(lane, a)
                || self.rocks.iter().any(|r| {
                    r.end != 0
                        && r.lane == lane
                        && !r.mine
                        && (distance(a, r.angle) < 11000
                            || (r.speed.signum() != speed.signum() && distance(self.angle, r.angle) < 18000))
                })
            {
                continue;
            }
            self.rocks[i] = Rock {
                lane,
                angle: a,
                speed,
                live: self.ms + WARNING[tier],
                end: self.ms + WARNING[tier] + 4800,
                ..Rock::default()
            };
            // Paired rocks travel together. Keep the third lane open as they pass.
            self.volley += 1;
            if tier >= 1 && self.volley % 3 < (tier.min(2) as u32) {
                let other = (lane + 1 + self.random() as usize % 2) % 3;
                let gap = 3 - lane - other;
                let travel = distance(a, self.angle) / speed.abs();
                let arrival = self.rocks[i].live + travel as u32 * STEP;
                let open = self.rocks.iter().all(|r| {
                    r.lane != gap
                        || r.end <= arrival
                        || distance(
                            self.angle,
                            r.angle.wrapping_add(
                                (r.speed * (arrival.saturating_sub(r.live.max(self.ms)) / STEP) as i32) as u16,
                            ),
                        ) > 7500
                });
                if open && self.clear(other, a) {
                    if let Some(j) = self.rocks.iter().position(|r| r.end == 0) {
                        self.rocks[j] = Rock {
                            lane: other,
                            ..self.rocks[i]
                        };
                    }
                }
            }
            self.next = self.ms + INTERVAL[tier];
            break;
        }
    }
    pub fn step(&mut self) -> Cue {
        if self.mode != Mode::Play {
            return Cue::Quiet;
        }
        self.ms += STEP;
        let t = self.ms;
        if self.save.effects && t % 40 == 0 {
            self.wake.rotate_right(1);
            self.wake[0] = (self.velocity.abs() > 30).then_some(Item {
                angle: self.angle,
                lane: self.lane,
                end: t + 280,
            });
        }
        if self.burst.is_some_and(|b| b.spot.end <= t) {
            self.burst = None
        }
        if self.velocity != 0 {
            self.direction = self.velocity.signum()
        }
        self.director();
        self.angle = self.angle.wrapping_add((self.velocity + self.gravity()) as u16);
        let drag = if self.boost > t { 98 } else { DRAG };
        self.velocity = self.velocity * drag / 100;
        if self.sparkle.is_some_and(|p| p.end <= t) {
            self.sparkle = None
        }
        let mut cue = Cue::Quiet;
        if t % 10000 == 0 {
            self.score += 25;
            if t % 60000 == 0 {
                self.score += 100;
                cue = Cue::Milestone
            }
        }
        let lane = self.lane;
        let touching = |p: Item| p.lane == lane && distance(p.angle, self.angle) < PICKUP[lane];
        if self.core.is_some_and(touching) {
            self.core = None;
            self.score += 50;
            self.invincible = t + 2700;
            cue = Cue::Core;
        }
        if self.lives < 3 && self.repair.is_some_and(touching) {
            self.repair = None;
            self.lives += 1;
            cue = Cue::Core;
        }
        if let Some(f) = self.flare {
            if f.strike == t {
                self.flare = None;
                if f.contains(self.angle) {
                    cue = cue.max(self.damage())
                } else {
                    self.dodged += 1;
                    self.score += 15;
                    cue = cue.max(Cue::Star)
                }
            }
        }
        if let Some(w) = self.wave() {
            if w.elapsed == w.strike {
                if w.danger(lane) {
                    cue = cue.max(self.damage())
                } else {
                    self.dodged += 1;
                    self.score += 25;
                    cue = cue.max(Cue::Star)
                }
            }
        } else if t > 60000 && t % 60000 == BATTLE {
            self.bosses += 1;
            self.score += 150;
            cue = Cue::Milestone;
        }
        if self.mode == Mode::Over {
            return Cue::End;
        }
        for i in 0..self.rocks.len() {
            let r = &mut self.rocks[i];
            if r.end == 0 || t < r.live {
                continue;
            }
            // If the pilot steered onto the warning, cancel instead of
            // materializing a rock under them.
            if t == r.live && r.lane == lane && distance(r.angle, self.angle) < 3000 {
                r.end = 0;
                continue;
            }
            r.angle = r.angle.wrapping_add(r.speed as u16);
            let d = if r.lane == lane {
                distance(r.angle, self.angle)
            } else {
                i32::MAX
            };
            let near = HIT[lane] + 900;
            if d <= HIT[lane] {
                r.end = 0;
                cue = cue.max(self.damage());
                if self.mode == Mode::Over {
                    return Cue::End;
                }
            } else {
                if d <= near && self.safe <= t && self.invincible <= t {
                    r.close = true
                }
                if r.close && !r.rewarded && (d > near || t >= r.end) {
                    self.score += 15;
                    r.rewarded = true;
                }
                if t >= r.end {
                    r.end = 0;
                    self.dodged += 1
                }
            }
        }
        if distance(self.stars[lane], self.angle) < PICKUP[lane] {
            if let Some(p) = self.place(lane, 0) {
                self.collected += 1;
                self.streak += 1;
                self.peak_streak = self.peak_streak.max(self.streak);
                self.score += if lane == 0 { 5 } else { 0 };
                self.score += match self.streak {
                    1..=4 => 10,
                    5..=9 => 15,
                    10..=14 => 20,
                    _ => 30,
                };
                cue = cue.max(Cue::Star);
                self.sparkle = Some(Item {
                    angle: self.stars[lane],
                    lane,
                    end: t + 300,
                });
                self.stars[lane] = p.angle;
            }
        }
        if matches!(cue, Cue::Core | Cue::Block | Cue::Hit | Cue::Milestone) {
            self.burst = Some(Burst {
                spot: Item {
                    angle: self.angle,
                    lane: self.lane,
                    end: t + 420,
                },
                cue,
            });
        }
        cue
    }
}
