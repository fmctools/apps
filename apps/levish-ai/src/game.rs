pub const SIZE: i32 = 466;
const LEFT: i32 = 52;
const RIGHT: i32 = 414;
const FP: i32 = 256;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Ready,
    Playing,
    Over,
}

pub struct Game {
    pub x: i32,
    pub y: i32,
    vx: i32,
    vy: i32,
    pub camera: i32,
    pub score: u32,
    pub state: State,
    attached: i8,
    air_jump: bool,
}

impl Game {
    pub fn new() -> Self {
        Self {
            x: LEFT * FP,
            y: 340 * FP,
            vx: 0,
            vy: 0,
            camera: 0,
            score: 0,
            state: State::Ready,
            attached: 0,
            air_jump: false,
        }
    }

    pub fn restart(&mut self) {
        *self = Self::new();
    }

    fn launch(&mut self, direction: i32) {
        self.vx = direction * 6 * FP;
        self.vy = -7 * FP;
        self.attached = -1;
        self.air_jump = false;
    }

    pub fn tap(&mut self) {
        if self.state == State::Ready {
            self.state = State::Playing;
        }

        if self.state != State::Playing {
            return;
        }

        if self.attached == 0 {
            self.launch(1);
        } else if self.attached == 1 {
            self.launch(-1);
        } else if !self.air_jump {
            self.vx = -self.vx;
            self.vy = -8 * FP;
            self.air_jump = true;
        }
    }

    fn hazard_hit(&self) -> bool {
        let world_y = self.camera + self.y / FP;
        let level = world_y / 360;

        for n in (level - 1)..=(level + 1) {
            let hazard_y = n * 360 + 180;
            if (world_y - hazard_y).abs() < 27 {
                let left_hazard = n % 2 == 0;
                let x = self.x / FP;
                if left_hazard && x < 100 {
                    return true;
                }
                if !left_hazard && x > 366 {
                    return true;
                }
            }
        }
        false
    }

    pub fn step(&mut self) {
        if self.state != State::Playing {
            return;
        }

        self.vy += 46;
        if self.vy > 1500 {
            self.vy = 1500;
        }

        self.x += self.vx;
        self.y += self.vy;

        if self.hazard_hit() {
            self.state = State::Over;
            return;
        }

        let px = self.x / FP;
        if px <= LEFT && self.vx < 0 {
            self.x = LEFT * FP;
            self.vx = 0;
            self.vy = 0;
            self.attached = 0;
            self.air_jump = false;
        } else if px >= RIGHT && self.vx > 0 {
            self.x = RIGHT * FP;
            self.vx = 0;
            self.vy = 0;
            self.attached = 1;
            self.air_jump = false;
        }

        let py = self.y / FP;
        if py < 220 {
            let shift = 220 - py;
            self.camera += shift;
            self.y = 220 * FP;
            self.score = (self.camera / 20) as u32;
        }

        if self.y / FP > 475 {
            self.state = State::Over;
        }
    }
}
