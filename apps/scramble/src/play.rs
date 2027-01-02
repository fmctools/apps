// Physics coordinates use sixteenths of a pixel. Small steps keep impacts
// stable when the framebuffer takes longer than one display interval.
#[derive(Clone, Copy, Default)]
struct Body {
    x: i32,
    y: i32,
    vx: i32,
    vy: i32,
    r: i32,
}
pub struct Play {
    bodies: [Body; 44],
    fall: bool,
    restore: Option<u32>,
    pop: Option<u32>,
    last: u32,
    mix: i32,
    fade: i32,
    pop_ms: i32,
    start: u32,
    pub moving: bool,
    touched: (i32, i32),
}
impl Play {
    pub fn new() -> Self {
        Self {
            bodies: [Body::default(); 44],
            fall: false,
            restore: None,
            pop: None,
            last: 0,
            mix: 0,
            fade: 0,
            pop_ms: 480,
            start: 0,
            moving: false,
            touched: (466, 0),
        }
    }
    pub fn loose(&self) -> bool {
        self.fall
    }
    pub fn drop_all(&mut self, now: u32) {
        if self.fall || self.restore.is_some() {
            return;
        }
        self.bodies.fill(Body::default());
        self.fall = true;
        self.last = now;
        self.start = now;
    }
    pub fn return_home(&mut self, now: u32) {
        if self.fall {
            self.fall = false;
            self.restore = Some(now)
        }
    }
    pub fn resume(&mut self, now: u32, animate: bool) {
        self.pop = animate.then_some(now);
        self.last = now;
    }
    pub fn appear(&mut self, now: u32) {
        self.pop = Some(now);
        self.last = now
    }
    fn frame(&mut self, now: u32, gx: i32, gy: i32, shake: i32) {
        self.pop_ms = self.pop.map_or(480, |t| now.wrapping_sub(t).min(480) as i32);
        if self.pop_ms == 480 { self.pop = None; }
        self.mix = 0;
        if let Some(t) = self.restore {
            let d = now.wrapping_sub(t).min(720) as i32;
            self.mix = if d < 540 {
                1024 - 1060 * ease(d, 540) / 1024
            } else {
                -36 + 36 * ease(d - 540, 180) / 1024
            };
            if d == 720 {
                self.restore = None
            }
        }
        if self.fall {
            self.mix = 1024;
            let mut dt = now.wrapping_sub(self.last).min(96) as i32;
            let ax = (gx * 8 + shake * 3).clamp(-27000, 27000);
            let ay = (12500 + gy * 10).clamp(-24000, 32000);
            while dt > 0 {
                let h = dt.min(17);
                dt -= h;
                for p in &mut self.bodies {
                    if p.r == 0 {
                        continue;
                    }
                    p.vx = (p.vx + (ax - p.vx * 2) * h / 1000).clamp(-16000, 16000);
                    p.vy = (p.vy + (ay - p.vy * 2) * h / 1000).clamp(-16000, 16000);
                    p.x += p.vx * h / 1000;
                    p.y += p.vy * h / 1000;
                }
                for i in 0..self.bodies.len() {
                    let (before, after) = self.bodies.split_at_mut(i);
                    let p = &mut after[0];
                    if p.r == 0 {
                        continue;
                    }
                    for q in before {
                        if q.r == 0 {
                            continue;
                        }
                        let (mut x, y) = (p.x - q.x, p.y - q.y);
                        let reach = p.r + q.r;
                        if x.abs() >= reach || y.abs() >= reach {
                            continue;
                        }
                        if x == 0 && y == 0 {
                            x = 1
                        }
                        let d2 = x * x + y * y;
                        if d2 >= reach * reach {
                            continue;
                        }
                        let d = root(d2).max(1);
                        let (nx, ny) = (x * 256 / d, y * 256 / d);
                        let push = (reach - d + 1) / 2;
                        let impulse = -((p.vx - q.vx) * nx + (p.vy - q.vy) * ny).min(0) / 400;
                        p.x += nx * push / 256;
                        p.y += ny * push / 256;
                        q.x -= nx * push / 256;
                        q.y -= ny * push / 256;
                        p.vx += nx * impulse / 256;
                        p.vy += ny * impulse / 256;
                        q.vx -= nx * impulse / 256;
                        q.vy -= ny * impulse / 256;
                    }
                }
                for p in &mut self.bodies {
                    if p.r == 0 {
                        continue;
                    }
                    let limit = 231 * 16 - p.r;
                    let d2 = p.x * p.x + p.y * p.y;
                    if d2 > limit * limit {
                        let d = root(d2);
                        p.x = p.x * limit / d;
                        p.y = p.y * limit / d;
                        let outward = ((p.vx * p.x + p.vy * p.y) / limit).max(0);
                        p.vx = (p.vx - p.x * outward / limit * 13 / 10) * 96 / 100;
                        p.vy = (p.vy - p.y * outward / limit * 13 / 10) * 96 / 100;
                    }
                }
            }
        }
        self.fade = if self.fall {
            ease(now.wrapping_sub(self.start).min(310) as i32, 310)
        } else {
            self.mix
        };
        self.last = now;
        self.moving = self.mix != 0 || self.pop_ms < 480;
    }
}
impl Canvas<'_> {
    // Return hands pivot at the dial center. Falling hands still use
    // their own body centers, including during a wake from sleep.
    fn anchor_hand(&mut self) {
        let s = self.map.0;
        let shift = 233 * (1024-s);
        self.map = (s, shift, shift);
        self.lo = (((self.origin*1024-shift).div_euclid(s))-1).clamp(0,466);
        self.hi = ((self.end*1024-shift+s-1).div_euclid(s)).clamp(0,466);
    }
    fn group(&mut self, id: usize, (x, y): P, r: i32) {
        self.scaled_group(id, (x, y), r, (52000 / r.max(1)).clamp(130, 620))
    }
    fn scaled_group(&mut self, id: usize, (x, y): P, r: i32, shrink: i32) {
        let fx = &mut self.fx;
        if !fx.moving {
            return;
        }
        let mut tx = x;
        let mut ty = y;
        let mut size = 1024;
        if fx.mix != 0 {
            let p = &mut fx.bodies[id];

            if p.r == 0 {
                *p = Body {
                    x: (x - 233) * 16,
                    y: (y - 233) * 16,
                    vx: ((id as i32 * 863) % 2300) - 1150,
                    vy: -300 - (id as i32 * 491) % 1700,
                    r: (r * shrink / 64).max(86),
                };
            }
            let t = fx.mix;
            tx += (233 + p.x / 16 - x) * t / 1024;
            ty += (233 + p.y / 16 - y) * t / 1024;
            size -= (1024 - shrink) * fx.fade / 1024;
        }
        // Sweep from top to bottom. Move each center farther than its
        // local scale changes, so the pieces travel instead of zooming.
        let (k, local) = if fx.pop_ms < 480 {
            // Smooth acceleration and braking at both ends. Keep the
            // lower pieces only two or three watch frames behind the top.
            let d = (fx.pop_ms - ty.clamp(0,466)*80/466).max(0);
            let offset = if d < 288 {
                640 - (660*ease(d,288)+512)/1024
            } else {
                (20*ease(d-288,112)+512)/1024 - 20
            };
            (1024+offset, 1024+offset/7)
        } else { (1024,1024) };
        let s = size * local / 1024;
        let dy = 233 * 1024 + (ty - 233) * k - y * s;
        self.map = (s, 233 * 1024 + (tx - 233) * k - x * s, dy);
        // Work in source rows before rasterizing. Include the source row
        // immediately preceding the strip, since its pixels may stretch in.
        self.lo = (((self.origin * 1024 - dy).div_euclid(s)) - 1).clamp(0, 466);
        self.hi = ((self.end * 1024 - dy + s - 1).div_euclid(s)).clamp(0, 466);
    }
}


impl Scene {
    fn dim(&self, g: &mut Canvas, face: u8) {
        paint(g.px, 0);
        match face {
            2 => matrix(g, self.nums, c(0xe8edff), 6),
            3 => self.stacked(g, true),
            _ => {
                let o = (233, 233);
                let white = c(0xf4f3e8);
                let lime = c(0xd5ec8a);
                for i in 0..12 {
                    let a = 30 * i;
                    let major = i % 3 == 0;
                    g.capsule(
                        polar(o, a, if major { 189 } else { 200 }),
                        polar(o, a, 215),
                        if major { 7 } else { 4 },
                        if major { white } else { c(0xb8bdb0) },
                    );
                }
                let m = self.nums[2] as i32 * 10 + self.nums[3] as i32;
                let h = self.nums[0] as i32 * 10 + self.nums[1] as i32;
                g.capsule(o, polar(o, h * 30 + m / 2 - 90, 112), 11, lime);
                g.capsule(o, polar(o, m * 6 - 90, 164), 6, white);
                g.disk(o, 12, white);
                g.disk(o, 5, 0);
            }
        }
    }
}
