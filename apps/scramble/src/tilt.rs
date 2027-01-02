//! Screen-space gravity in 1/64 pixels. Two low-pass stages soften batched input.
use cmf_wp2_app::Api;
#[derive(Default)]
pub struct Tilt {
    first_hit: Option<u32>,
    last_hit: Option<u32>,
    pub trigger: bool,
    target: [i32; 2],
    mid: [i32; 2],
    pos: [i32; 2],
    last: u32,
    batch: Option<u32>,
    signal: Option<u32>,
    pulse: Option<u32>,
    displacement: i32,
    velocity: i32,
    impulse: i32,
    pub samples: u32,
    pub shakes: u32,
    pub peak: u32,
    pub status: i32,
    pub bounds: [i32; 4],
}
impl Tilt {
    pub fn enable(&mut self, a: &Api, on: bool) {
        self.reset_hits();
        self.status = a.accelerometer(on);
        self.last = a.now();
        self.batch = None;
        self.pulse = None;
        self.displacement = 0;
        self.velocity = 0;
        self.impulse = 0;
        self.signal = None;
        self.target = [0; 2];
        self.mid = [0; 2];
        self.pos = [0; 2];
    }
    pub fn reset_hits(&mut self) {
        self.first_hit = None;
        self.last_hit = None;
        self.trigger = false;
    }
    pub fn read(&mut self, a: &Api, xyz: [i16; 3]) {
        let now = a.now();
        if let Some(batch) = a.motion().filter(|b| !b.samples().is_empty()) {
            if self.batch == Some(batch.ms) {
                return;
            }
            self.batch = Some(batch.ms);
            for s in batch.samples() {
                self.sample(s.accel, now)
            }
        } else {
            self.sample(xyz, now)
        }
    }
    fn sample(&mut self, v: [i16; 3], now: u32) {
        let [x, y, z] = v.map(|v| i32::from(v).clamp(-8000, 8000));
        let power = (x * x + y * y + z * z) as u32;
        self.samples = self.samples.wrapping_add(1);
        self.signal = Some(now);
        self.peak = self.peak.max(power);
        // One medium peak at least every 450 ms for a full two seconds.
        // Count time, not samples, since five samples can share one timestamp.
        if power >= 1500 * 1500 {
            if self.last_hit.is_none_or(|t| now.wrapping_sub(t) > 450) {
                self.first_hit = Some(now)
            }
            self.last_hit = Some(now);
            if self.first_hit.is_some_and(|t| now.wrapping_sub(t) >= 2000) {
                self.trigger = true
            }
        }
        // Keep the strongest hit in a batch. A new shake adds velocity
        // without resetting the current position.
        if power > 1450 * 1450 {
            if self.pulse.is_none_or(|t| now.wrapping_sub(t) >= 360) {
                self.shakes = self.shakes.wrapping_add(1);
                self.pulse = Some(now);
            }
            if self.pulse == Some(now) {
                let speed = 800 + ((power - 1450 * 1450) / 4800).min(680) as i32;
                self.impulse = self.impulse.max(speed * 64);
            }
        }
        // Ignore impacts and near-freefall for the gravity estimate.
        if !(600 * 600..=1400 * 1400).contains(&power) {
            return;
        }
        for (i, mg) in [-x, y].into_iter().enumerate() {
            let value = mg.signum() * (mg.abs() - 35).clamp(0, 780) * 48 * 64 / 780;
            if (value - self.target[i]).abs() > 64 || value == 0 {
                self.target[i] = value;
            }
            self.bounds[2 * i] = self.bounds[2 * i].min(mg);
            self.bounds[2 * i + 1] = self.bounds[2 * i + 1].max(mg);
        }
    }
    pub fn frame(&mut self, now: u32) -> (i32, i32, i32) {
        let dt = now.wrapping_sub(self.last).min(100) as i32;
        self.last = now;
        if self.signal.is_some_and(|t| now.wrapping_sub(t) > 900) {
            self.target = [0; 2]
        }
        let follow = |from: i32, to: i32| from + (to - from) * dt / (64 + dt);
        for i in 0..2 {
            self.mid[i] = follow(self.mid[i], self.target[i]);
            self.pos[i] = follow(self.pos[i], self.mid[i]);
        }
        // Damped spring in 1/64 px. Short substeps stay stable on slow frames.
        if self.impulse > 0 {
            let direction = if self.velocity < 0 { -1 } else { 1 };
            self.velocity = direction * (self.velocity.abs() + self.impulse).min(1500 * 64);
            self.impulse = 0;
        }
        let mut remaining = dt;
        while remaining > 0 && (self.velocity != 0 || self.displacement != 0) {
            let h = remaining.min(8);
            self.velocity -= (256 * self.displacement + 8 * self.velocity) * h / 1000;
            self.displacement += self.velocity * h / 1000;
            if self.displacement.abs() < 32 && self.velocity.abs() < 512 {
                self.displacement = 0;
                self.velocity = 0;
            }
            remaining -= h;
        }
        (
            self.pos[0],
            self.pos[1],
            self.displacement.clamp(-72 * 64, 72 * 64),
        )
    }
    pub fn report(&self, a: &Api) {
        let mut b = [0u8; 36];
        b[..4].copy_from_slice(b"TILT");
        for (i, n) in [
            self.status,
            self.samples as i32,
            self.shakes as i32,
            self.peak as i32,
            self.bounds[0],
            self.bounds[1],
            self.bounds[2],
            self.bounds[3],
        ]
        .iter()
        .enumerate()
        {
            b[4 + i * 4..8 + i * 4].copy_from_slice(&n.to_le_bytes())
        }
        a.send(&b);
    }
}
