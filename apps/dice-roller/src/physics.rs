//! Физика броска и отскока кости внутри круглого экрана 466x466 + PRNG (xorshift32).

pub const SCREEN_CENTER: i32 = 233;
/// Эффективный радиус отскока с учётом размера карточки дайса (~48 px от центра дайса).
pub const BOUNCE_RADIUS: i32 = 172;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DieKind {
    D4 = 0,
    D6 = 1,
    D8 = 2,
    D10 = 3,
    D12 = 4,
    D20 = 5,
    D100 = 6,
}

impl DieKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::D4,
            1 => Self::D6,
            2 => Self::D8,
            3 => Self::D10,
            4 => Self::D12,
            5 => Self::D20,
            6 => Self::D100,
            _ => Self::D20,
        }
    }

    pub fn next(self) -> Self {
        Self::from_u8(((self as u8) + 1) % 7)
    }

    pub fn sides(self) -> u32 {
        match self {
            Self::D4 => 4,
            Self::D6 => 6,
            Self::D8 => 8,
            Self::D10 => 10,
            Self::D12 => 12,
            Self::D20 => 20,
            Self::D100 => 100,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::D4 => "D4",
            Self::D6 => "D6",
            Self::D8 => "D8",
            Self::D10 => "D10",
            Self::D12 => "D12",
            Self::D20 => "D20",
            Self::D100 => "D100",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DiceColor {
    pub name: &'static str,
    /// Цвет в формате RGB565 для LVGL `STYLE` (ABI 1.2)
    pub rgb565: i32,
}

pub const PALETTE: [DiceColor; 6] = [
    DiceColor { name: "Amber", rgb565: 0xFCE3 },
    DiceColor { name: "Crimson", rgb565: 0xF800 },
    DiceColor { name: "Cyan", rgb565: 0x07FF },
    DiceColor { name: "Emerald", rgb565: 0x07EA },
    DiceColor { name: "Violet", rgb565: 0xA1DF },
    DiceColor { name: "White", rgb565: 0xFFFF },
];

pub struct Rng {
    state: u32,
}

impl Rng {
    pub const fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0xCAFE_BABE } else { seed },
        }
    }

    pub fn mix(&mut self, entropy: u32) {
        self.state ^= entropy.wrapping_mul(0x9E37_79B9);
        if self.state == 0 {
            self.state = 0x1234_5678;
        }
        let _ = self.next_u32();
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    pub fn roll(&mut self, die: DieKind) -> u32 {
        (self.next_u32() % die.sides()) + 1
    }
}

/// Состояние летящей кости в координатах с фиксированной точкой (1/16 пикселя).
pub struct PhysicsBody {
    pub x_fp: i32,
    pub y_fp: i32,
    pub vx_fp: i32,
    pub vy_fp: i32,
    pub rolling: bool,
    pub ticks_left: u16,
    pub current_face: u32,
}

impl PhysicsBody {
    pub const fn centered() -> Self {
        Self {
            x_fp: 0,
            y_fp: 0,
            vx_fp: 0,
            vy_fp: 0,
            rolling: false,
            ticks_left: 0,
            current_face: 20,
        }
    }

    /// Запуск броска (тап или поворот короны с заданной силой `power` 1..=5).
    pub fn throw(&mut self, rng: &mut Rng, die: DieKind, power: i32) {
        let p = power.clamp(1, 5);
        let angle_idx = (rng.next_u32() % 8) as usize;
        // 8 направлений в фиксированной точке (cos, sin) * 16
        const DIRS: [(i32, i32); 8] = [
            (16, 4), (12, 11), (4, 16), (-11, 12),
            (-16, -4), (-12, -11), (-4, -16), (11, -12),
        ];
        let (dx, dy) = DIRS[angle_idx];
        let speed = 8 + p * 3;
        self.vx_fp = dx * speed;
        self.vy_fp = dy * speed;
        self.rolling = true;
        self.ticks_left = (18 + p * 8) as u16;
        self.current_face = rng.roll(die);
    }

    /// Один шаг симуляции (~25 мс). Возвращает `true`, если кость ударилась о край круга (нужен виброотклик!).
    pub fn step(&mut self, rng: &mut Rng, die: DieKind) -> bool {
        if !self.rolling {
            return false;
        }

        self.x_fp += self.vx_fp;
        self.y_fp += self.vy_fp;

        // Трение (замедление ~92% за тик)
        self.vx_fp = (self.vx_fp * 92) / 100;
        self.vy_fp = (self.vy_fp * 92) / 100;

        let x_px = self.x_fp >> 4;
        let y_px = self.y_fp >> 4;
        let dist2 = x_px * x_px + y_px * y_px;
        let max_r2 = BOUNCE_RADIUS * BOUNCE_RADIUS;

        let mut hit_wall = false;
        if dist2 >= max_r2 {
            hit_wall = true;
            // Отражение от нормали окружности с потерей 20% импульса
            let r = isqrt(dist2 as u32).max(1) as i32;
            let nx = (x_px << 8) / r;
            let ny = (y_px << 8) / r;

            // Возвращаем внутрь границы
            self.x_fp = ((nx * (BOUNCE_RADIUS - 2)) >> 8) << 4;
            self.y_fp = ((ny * (BOUNCE_RADIUS - 2)) >> 8) << 4;

            let dot = (self.vx_fp * nx + self.vy_fp * ny) >> 8;
            if dot > 0 {
                self.vx_fp = ((self.vx_fp - 2 * ((dot * nx) >> 8)) * 80) / 100;
                self.vy_fp = ((self.vy_fp - 2 * ((dot * ny) >> 8)) * 80) / 100;
            }
            self.current_face = rng.roll(die);
        } else if self.ticks_left % 2 == 0 {
            self.current_face = rng.roll(die);
        }

        if self.ticks_left > 0 {
            self.ticks_left -= 1;
        }
        if self.ticks_left == 0 {
            self.rolling = false;
            self.x_fp = 0;
            self.y_fp = 0;
            self.vx_fp = 0;
            self.vy_fp = 0;
        }
        hit_wall
    }

    pub fn offset_xy(&self) -> (i16, i16) {
        ((self.x_fp >> 4) as i16, (self.y_fp >> 4) as i16)
    }
}

fn isqrt(n: u32) -> u32 {
    let mut x = n;
    let mut y = (x + 1) >> 1;
    while y < x {
        x = y;
        y = (x + n / x) >> 1;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throw_bounces_off_round_boundary() {
        let mut rng = Rng::new(1337);
        let mut body = PhysicsBody::centered();
        body.throw(&mut rng, DieKind::D20, 5);

        let mut hits = 0;
        while body.rolling {
            if body.step(&mut rng, DieKind::D20) {
                hits += 1;
            }
            let (ox, oy) = body.offset_xy();
            let r2 = i32::from(ox) * i32::from(ox) + i32::from(oy) * i32::from(oy);
            assert!(r2 <= (BOUNCE_RADIUS + 4) * (BOUNCE_RADIUS + 4));
        }
        assert!(hits >= 1, "expected at least one wall bounce");
        assert!((1..=20).contains(&body.current_face));
    }
}
