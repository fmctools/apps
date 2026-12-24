//! Pure game state, physics, and deterministic RNG for Spin & Decide (8 modes).

pub const SIZE: i32 = 466;
pub const C: i32 = SIZE / 2;

pub const NAV_Y: i32 = 34;
pub const NAV_H: i32 = 32;
pub const PREV_X: i32 = 86;
pub const NEXT_X: i32 = 340;
pub const NAV_W: i32 = 40;

pub const ARENA_Y0: i32 = 78;
pub const ARENA_Y1: i32 = 334;

pub const OPT_X: i32 = 123;
pub const OPT_Y: i32 = 330;
pub const OPT_W: i32 = 220;
pub const OPT_H: i32 = 82;

pub const ACT_X: i32 = 138;
pub const ACT_Y: i32 = 374;
pub const ACT_W: i32 = 190;
pub const ACT_H: i32 = 44;

pub const WHEEL_TOP_ANGLE: u16 = 49_152; // 12 o'clock in 0..65536 clockwise turns
pub const WHEEL_SECTORS: usize = 6;

const COIN_MS: u32 = 1_650;
const DICE_MS: u32 = 1_550;
const BALL8_MS: u32 = 1_250;
const RNG_MS: u32 = 1_450;
const ROULETTE_MS: u32 = 1_600;

pub const BALL8_ANSWERS: [(&str, &str, bool); 8] = [
    ("100%", "YES!", true),
    ("FOR", "SURE!", true),
    ("IT IS", "CERTAIN", true),
    ("ASK", "LATER", false),
    ("MAYBE", "SO...", false),
    ("NOT", "LIKELY", false),
    ("NO", "WAY!", false),
    ("DON'T", "BET!", false),
];

pub const RNG_MAXES: [u16; 4] = [10, 20, 50, 100];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Coin = 0,
    YesNo = 1,
    TruthDare = 2,
    Dice1 = 3,
    Dice2 = 4,
    Roulette = 5,
    Ball8 = 6,
    Rng = 7,
}

pub const MODES: [Mode; 8] = [
    Mode::Coin,
    Mode::YesNo,
    Mode::TruthDare,
    Mode::Dice1,
    Mode::Dice2,
    Mode::Roulette,
    Mode::Ball8,
    Mode::Rng,
];

impl Mode {
    pub const fn title(self) -> &'static str {
        match self {
            Mode::Coin => "COIN",
            Mode::YesNo => "YES / NO",
            Mode::TruthDare => "TRUTH / DARE",
            Mode::Dice1 => "1 DICE",
            Mode::Dice2 => "2 DICE",
            Mode::Roulette => "ROULETTE",
            Mode::Ball8 => "8-BALL",
            Mode::Rng => "RANDOM #",
        }
    }

    pub const fn action_label(self) -> &'static str {
        match self {
            Mode::Coin => "FLIP!",
            Mode::YesNo | Mode::TruthDare => "SPIN!",
            Mode::Dice1 | Mode::Dice2 | Mode::Rng => "ROLL!",
            Mode::Roulette => "PULL!",
            Mode::Ball8 => "SHAKE!",
        }
    }

    pub const fn has_option(self) -> bool {
        matches!(self, Mode::Roulette | Mode::Rng)
    }

    pub fn step(self, d: i32) -> Self {
        let i = ((self as i32 + d).rem_euclid(MODES.len() as i32)) as usize;
        MODES[i]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feedback {
    None,
    Tap,
    Tick,
    Land,
    Bang,
}

pub fn in_rect(x: i32, y: i32, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

pub struct Game {
    pub mode: Mode,
    pub rolling: bool,
    pub elapsed_ms: u32,
    pub coin_heads: bool,
    pub coin_angle: u16,
    pub wheel_angle: u16,
    pub wheel_vel: i32,
    pub wheel_primary: bool,
    pub dice: [u8; 2],
    pub dice_shown: [u8; 2],
    pub bullets: u8,
    pub roulette_chamber: usize,
    pub roulette_steps: usize,
    pub roulette_target: usize,
    pub roulette_bang: bool,
    pub ball8_idx: usize,
    pub rng_max_idx: usize,
    pub rng_val: u16,
    pub rng_shown: u16,
    pub last_sector: usize,
    pub has_result: bool,
    rng: u32,
}

impl Game {
    pub fn new(seed: u32) -> Self {
        Self {
            mode: Mode::Coin,
            rolling: false,
            elapsed_ms: 0,
            coin_heads: true,
            coin_angle: 0,
            wheel_angle: 5461,
            wheel_vel: 0,
            wheel_primary: true,
            dice: [5, 3],
            dice_shown: [5, 3],
            bullets: 1,
            roulette_chamber: 0,
            roulette_steps: 0,
            roulette_target: 14,
            roulette_bang: false,
            ball8_idx: 0,
            rng_max_idx: 3, // default 1..100
            rng_val: 42,
            rng_shown: 42,
            last_sector: 0,
            has_result: false,
            rng: seed | 1,
        }
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn rand_range(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u32() % (hi - lo + 1) as u32) as i32
    }

    pub fn wheel_sector_at(angle: u16) -> usize {
        ((angle as u32 * WHEEL_SECTORS as u32) / 65_536) as usize
    }

    pub fn wheel_is_primary(angle: u16) -> bool {
        (Self::wheel_sector_at(angle) & 1) == 0
    }

    pub fn rng_max(&self) -> u16 {
        RNG_MAXES[self.rng_max_idx]
    }

    pub fn crown(&mut self, delta: i16) -> Feedback {
        if delta == 0 || self.rolling {
            return Feedback::None;
        }
        self.mode = self.mode.step(if delta > 0 { 1 } else { -1 });
        self.has_result = false;
        Feedback::Tap
    }

    pub fn cycle_option(&mut self) -> Feedback {
        if self.rolling {
            return Feedback::None;
        }
        match self.mode {
            Mode::Roulette => {
                self.bullets = (self.bullets % 5) + 1;
                self.has_result = false;
                Feedback::Tap
            }
            Mode::Rng => {
                self.rng_max_idx = (self.rng_max_idx + 1) % RNG_MAXES.len();
                self.rng_shown = self.rng_shown.clamp(1, self.rng_max());
                self.has_result = false;
                Feedback::Tap
            }
            _ => Feedback::None,
        }
    }

    pub fn launch(&mut self) -> Feedback {
        if self.rolling {
            return Feedback::None;
        }
        self.rolling = true;
        self.elapsed_ms = 0;
        self.has_result = false;
        match self.mode {
            Mode::Coin => {
                self.coin_heads = (self.next_u32() & 1) == 0;
                self.coin_angle = 0;
            }
            Mode::YesNo | Mode::TruthDare => {
                self.wheel_vel = self.rand_range(78_000, 115_000);
                self.last_sector = Self::wheel_sector_at(self.wheel_angle);
            }
            Mode::Dice1 | Mode::Dice2 => {
                self.dice[0] = self.rand_range(1, 6) as u8;
                self.dice[1] = self.rand_range(1, 6) as u8;
                self.dice_shown[0] = self.rand_range(1, 6) as u8;
                self.dice_shown[1] = self.rand_range(1, 6) as u8;
            }
            Mode::Roulette => {
                self.roulette_steps = 0;
                self.roulette_target = self.rand_range(12, 23) as usize;
                self.roulette_bang = false;
            }
            Mode::Ball8 => {
                self.ball8_idx = self.rand_range(0, (BALL8_ANSWERS.len() - 1) as i32) as usize;
            }
            Mode::Rng => {
                let max = self.rng_max() as i32;
                self.rng_val = self.rand_range(1, max) as u16;
                self.rng_shown = self.rand_range(1, max) as u16;
            }
        }
        Feedback::Tap
    }

    pub fn tap(&mut self, tx: i32, ty: i32) -> Feedback {
        if self.rolling {
            return Feedback::None;
        }
        if in_rect(tx, ty, PREV_X - 8, NAV_Y - 6, NAV_W + 16, NAV_H + 12) {
            self.mode = self.mode.step(-1);
            self.has_result = false;
            return Feedback::Tap;
        }
        if in_rect(tx, ty, NEXT_X - 8, NAV_Y - 6, NAV_W + 16, NAV_H + 12) {
            self.mode = self.mode.step(1);
            self.has_result = false;
            return Feedback::Tap;
        }
        if self.mode.has_option() && in_rect(tx, ty, OPT_X - 12, OPT_Y - 6, OPT_W + 24, OPT_H + 12) {
            return self.cycle_option();
        }
        if (!self.mode.has_option() && in_rect(tx, ty, ACT_X, ACT_Y, ACT_W, ACT_H))
            || (ty >= ARENA_Y0 && ty <= ARENA_Y1 && (tx - C).abs() <= 165)
        {
            return self.launch();
        }
        Feedback::None
    }

    pub fn tick(&mut self, raw_dt_ms: u32) -> Feedback {
        if !self.rolling {
            return Feedback::None;
        }
        let dt = raw_dt_ms.min(80);
        if dt == 0 {
            return Feedback::None;
        }
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt);

        match self.mode {
            Mode::Coin => {
                if self.elapsed_ms >= COIN_MS {
                    self.rolling = false;
                    self.has_result = true;
                    self.coin_angle = if self.coin_heads { 0 } else { 32_768 };
                    return Feedback::Land;
                }
                let t = (self.elapsed_ms as u64 * 1024) / COIN_MS as u64;
                let inv = 1024 - t;
                let eased = 1024 - ((inv * inv) >> 10);
                let total_turns = if self.coin_heads { 3 * 65_536 } else { 2 * 65_536 + 32_768 };
                self.coin_angle = ((total_turns as u64 * eased) >> 10) as u16;
                Feedback::None
            }
            Mode::YesNo | Mode::TruthDare => {
                let step = (self.wheel_vel as i64 * dt as i64 / 1000) as i32;
                self.wheel_angle = self.wheel_angle.wrapping_add(step as u16);
                let decel = (42_000 * dt as i32) / 1000;
                self.wheel_vel = (self.wheel_vel - decel.max(1)).max(0);
                let sect = Self::wheel_sector_at(self.wheel_angle);
                let ticked = sect != self.last_sector;
                self.last_sector = sect;
                if self.wheel_vel <= 2_200 {
                    self.wheel_vel = 0;
                    self.rolling = false;
                    self.has_result = true;
                    self.wheel_primary = Self::wheel_is_primary(self.wheel_angle);
                    return Feedback::Land;
                }
                if ticked {
                    Feedback::Tick
                } else {
                    Feedback::None
                }
            }
            Mode::Dice1 | Mode::Dice2 => {
                if self.elapsed_ms >= DICE_MS {
                    self.rolling = false;
                    self.has_result = true;
                    self.dice_shown = self.dice;
                    return Feedback::Land;
                }
                let interval = if self.elapsed_ms < 680 {
                    110
                } else if self.elapsed_ms < 1_150 {
                    180
                } else {
                    280
                };
                if (self.elapsed_ms / interval) != ((self.elapsed_ms - dt) / interval) {
                    self.dice_shown[0] = ((self.dice_shown[0] + (self.next_u32() % 4) as u8) % 6) + 1;
                    self.dice_shown[1] = ((self.dice_shown[1] + 1 + (self.next_u32() % 4) as u8) % 6) + 1;
                    return Feedback::Tick;
                }
                Feedback::None
            }
            Mode::Roulette => {
                let t = (self.elapsed_ms.min(ROULETTE_MS) * 1024) / ROULETTE_MS;
                let inv = 1024 - t;
                let eased = 1024 - ((inv * inv) >> 10);
                let next_step = ((self.roulette_target as u32 * eased) >> 10) as usize;
                let stepped = next_step != self.roulette_steps;
                if stepped {
                    self.roulette_steps = next_step;
                    self.roulette_chamber = (self.roulette_chamber + 1) % 6;
                }
                if self.elapsed_ms >= ROULETTE_MS {
                    self.rolling = false;
                    self.has_result = true;
                    self.roulette_bang = self.roulette_chamber < self.bullets as usize;
                    return if self.roulette_bang {
                        Feedback::Bang
                    } else {
                        Feedback::Land
                    };
                }
                if stepped {
                    Feedback::Tick
                } else {
                    Feedback::None
                }
            }
            Mode::Ball8 => {
                if self.elapsed_ms >= BALL8_MS {
                    self.rolling = false;
                    self.has_result = true;
                    return Feedback::Land;
                }
                Feedback::None
            }
            Mode::Rng => {
                if self.elapsed_ms >= RNG_MS {
                    self.rolling = false;
                    self.has_result = true;
                    self.rng_shown = self.rng_val;
                    return Feedback::Land;
                }
                let interval = if self.elapsed_ms < 650 {
                    90
                } else if self.elapsed_ms < 1_080 {
                    150
                } else {
                    240
                };
                if (self.elapsed_ms / interval) != ((self.elapsed_ms - dt) / interval) {
                    let max = self.rng_max() as i32;
                    self.rng_shown = self.rand_range(1, max) as u16;
                    return Feedback::Tick;
                }
                Feedback::None
            }
        }
    }

    pub fn coin_height_ratio_q8(&self) -> (i32, bool) {
        let c = cmf_wp2_ui::motion::cos(self.coin_angle);
        let front = c >= 0;
        let ratio = (c.abs() * 256 / 16_384).clamp(18, 256);
        (ratio, front)
    }

    pub fn bounce_offset_px(&self) -> i32 {
        if !self.rolling {
            return 0;
        }
        let dur = match self.mode {
            Mode::Coin => COIN_MS,
            Mode::Dice1 | Mode::Dice2 => DICE_MS,
            _ => return 0,
        };
        let p = ((self.elapsed_ms.min(dur) * 256) / dur) as i32;
        match self.mode {
            Mode::Coin => ((p * (256 - p)) * 34) >> 14,
            Mode::Dice1 | Mode::Dice2 => {
                if p < 120 {
                    let q = p * 256 / 120;
                    ((q * (256 - q)) * 34) >> 14
                } else if p < 200 {
                    let q = (p - 120) * 256 / 80;
                    ((q * (256 - q)) * 16) >> 14
                } else {
                    let q = (p - 200) * 256 / 56;
                    ((q * (256 - q)) * 6) >> 14
                }
            }
            _ => 0,
        }
    }

    pub fn dice_wobble_x(&self) -> i32 {
        if !self.rolling || !matches!(self.mode, Mode::Dice1 | Mode::Dice2) {
            return 0;
        }
        let a = ((self.elapsed_ms * 65_536) / 420) as u16;
        let fade = (DICE_MS.saturating_sub(self.elapsed_ms) * 14 / DICE_MS) as i32;
        (cmf_wp2_ui::motion::sin(a) * fade) >> 14
    }

    pub fn ball8_shake_x(&self) -> i32 {
        if !self.rolling || self.mode != Mode::Ball8 {
            return 0;
        }
        let a = ((self.elapsed_ms * 65_536) / 220) as u16;
        let fade = (BALL8_MS.saturating_sub(self.elapsed_ms) * 12 / BALL8_MS) as i32;
        (cmf_wp2_ui::motion::sin(a) * fade) >> 14
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_switches_through_all_eight_modes() {
        let mut g = Game::new(7);
        for expected in MODES {
            assert_eq!(g.mode, expected);
            assert_eq!(g.crown(1), Feedback::Tap);
        }
        assert_eq!(g.mode, Mode::Coin);
    }

    #[test]
    fn all_modes_complete_cleanly() {
        let mut g = Game::new(42);
        for m in MODES {
            g.mode = m;
            assert_eq!(g.launch(), Feedback::Tap);
            assert!(g.rolling, "{:?} should start rolling", m);
            for _ in 0..160 {
                g.tick(45);
                if !g.rolling {
                    break;
                }
            }
            assert!(!g.rolling && g.has_result, "{:?} should finish", m);
        }
    }

    #[test]
    fn option_cycles_bullets_and_rng_max() {
        let mut g = Game::new(3);
        g.mode = Mode::Roulette;
        assert_eq!(g.bullets, 1);
        g.tap(C, OPT_Y + 8);
        assert_eq!(g.bullets, 2);

        g.mode = Mode::Rng;
        assert_eq!(g.rng_max(), 100);
        g.tap(C, OPT_Y + 8);
        assert_eq!(g.rng_max(), 10);
    }
}
