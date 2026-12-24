// Dino Runner: the Chrome T-Rex game, physics ported from Chromium's dino_game (BSD-3-Clause, see NOTICE-CHROMIUM) to
// integers. World units are Chromium's sprite pixels, drawn at 2x. Physics steps at 60 Hz (two per 33 ms tick), with
// Q16 fixed point for speed, position and jump height. Speed starts lower than Chromium's because the round screen
// shows 224 world px of track instead of 600.

use crate::gfx::*;
use crate::sprites::*;
use cmf_wp2_ui::Surface;

const K: i32 = 2;
const FLOOR_Y: i32 = 330; // screen y of world y 140 (the dino's feet)
const X0: i32 = 12; // screen x of world x 0
const VIEW_W: i32 = 224;
const DINO_X: i32 = 30;
const DINO_TOP: i32 = 93;
const Q: i32 = 65536;
const START_SPD: i32 = 229_376; // 3.5 world px per 60 Hz step
const MAX_SPD: i32 = 524_288; // 8.0
const ACC: i32 = 70; // per step: max speed after about 70 s
const PTERO_SPD: i32 = 327_680; // pterodactyls from 5.0 (Chromium: 8.5 of 13)
const GRAV: i32 = 39_322; // 0.6
const JUMP_V: i32 = 655_360; // 10
const CLEAR_STEPS: i32 = 90;

type B = (i32, i32, i32, i32);
const RUN_BOXES: [B; 6] = [(22, 0, 17, 16), (1, 18, 30, 9), (10, 35, 14, 8), (1, 24, 29, 5), (5, 30, 21, 4), (9, 34, 15, 4)];
const DUCK_BOXES: [B; 1] = [(1, 18, 55, 25)];
const SMALL_BOXES: [B; 3] = [(0, 7, 5, 27), (4, 0, 6, 34), (10, 4, 7, 14)];
const LARGE_BOXES: [B; 3] = [(0, 12, 7, 38), (8, 0, 7, 49), (13, 10, 10, 38)];
const PTERO_BOXES: [B; 5] = [(15, 15, 16, 5), (18, 21, 24, 6), (2, 14, 4, 3), (6, 10, 4, 7), (10, 8, 6, 9)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Ready,
    Playing,
    Over,
}

#[derive(Clone, Copy)]
struct Obs {
    on: bool,
    kind: u8, // 0 small cactus, 1 large cactus, 2 pterodactyl
    size: u8,
    x: i32, // Q16 world x
    y: i32, // world y of the top
    w: i32,
    gap: i32,
    off: i32, // Q16 speed offset (pterodactyl)
    frame: u8,
}

const NO_OBS: Obs = Obs { on: false, kind: 0, size: 1, x: 0, y: 0, w: 0, gap: 0, off: 0, frame: 0 };

pub struct Dino {
    pub state: State,
    rng: Rng,
    best: u32,
    jh: i32,
    vy: i32,
    jumping: bool,
    drop: bool,
    duck_t: u8,
    spd: i32,
    dist: i32,
    anim: u32,
    clear: i32,
    lock: u8,
    obs: [Obs; 4],
    clouds: [(i32, i32); 2],
    last_kind: u8,
    dups: u8,
    milestone: u32,
    redraw: bool,
    prev: [B; 7],
    shown: u32,
    shown_hi: u32,
}

fn boxes(o: &Obs) -> ([B; 5], usize) {
    let (src, n): (&[B], usize) = match o.kind {
        0 => (&SMALL_BOXES, 3),
        1 => (&LARGE_BOXES, 3),
        _ => (&PTERO_BOXES, 5),
    };
    let mut b = [(0, 0, 0, 0); 5];
    b[..n].copy_from_slice(&src[..n]);
    if o.kind < 2 && o.size > 1 {
        b[1].2 = o.w - b[0].2 - b[2].2;
        b[2].0 = o.w - b[2].2;
    }
    (b, n)
}

fn overlap(a: B, b: B) -> bool {
    a.0 < b.0 + b.2 && a.0 + a.2 > b.0 && a.1 < b.1 + b.3 && a.1 + a.3 > b.1
}

impl Dino {
    fn reset(&mut self) {
        self.jh = 0;
        self.vy = 0;
        self.jumping = false;
        self.drop = false;
        self.duck_t = 0;
        self.spd = START_SPD;
        self.dist = 0;
        self.anim = 0;
        self.clear = CLEAR_STEPS;
        self.obs = [NO_OBS; 4];
        self.last_kind = 9;
        self.dups = 0;
        self.milestone = 0;
        self.clouds = [(60 * Q, 30), (170 * Q, 55)];
    }

    pub fn ducking(&self) -> bool {
        self.duck_t > 0 && !self.jumping
    }

    fn dino_y(&self) -> i32 {
        DINO_TOP - (self.jh >> 16)
    }

    /// Does the dino touch an obstacle right now?
    pub fn hit(&self) -> bool {
        let dy = self.dino_y();
        let ducking = self.ducking();
        let db: &[B] = if ducking { &DUCK_BOXES } else { &RUN_BOXES };
        for o in self.obs.iter().filter(|o| o.on) {
            let ox = o.x >> 16;
            let (ob, n) = boxes(o);
            for d in db {
                for b in &ob[..n] {
                    if overlap((DINO_X + d.0, dy + d.1, d.2, d.3), (ox + b.0, o.y + b.1, b.2, b.3)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn jump(&mut self) -> u8 {
        if self.jumping {
            return 0;
        }
        self.jumping = true;
        self.vy = JUMP_V;
        self.duck_t = 0;
        EV_TICK
    }

    fn spawn(&mut self) {
        if self.clear > 0 {
            self.clear -= 1;
            return;
        }
        let mut live = 0;
        let mut last: Option<Obs> = None;
        for o in self.obs.iter().filter(|o| o.on) {
            live += 1;
            if last.map_or(true, |l| o.x > l.x) {
                last = Some(*o);
            }
        }
        let room = last.map_or(true, |l| (l.x >> 16) + l.w + l.gap < VIEW_W);
        if !room || live >= 3 {
            return;
        }
        let nk: u32 = if self.spd >= PTERO_SPD { 3 } else { 2 };
        let mut kind = self.rng.below(nk) as u8;
        if kind == self.last_kind {
            self.dups += 1;
            if self.dups >= 2 {
                kind = (kind + 1) % nk as u8;
                self.dups = 1;
            }
        } else {
            self.dups = 1;
        }
        self.last_kind = kind;
        let (w1, min_gap, multi) = match kind {
            0 => (17, 120, 245_760),
            1 => (25, 120, 294_912),
            _ => (46, 150, i32::MAX),
        };
        let size = if self.spd >= multi { 1 + self.rng.below(3) as u8 } else { 1 };
        let w = w1 * size as i32;
        let h = [35, 50, 40][kind as usize];
        let y = if kind == 2 { [100, 75, 50][self.rng.below(3) as usize] } else { 140 - h };
        let off = if kind == 2 { if self.rng.below(2) == 0 { 32_768 } else { -32_768 } } else { 0 };
        let m = ((w as i64 * self.spd as i64 + 32_768) >> 16) as i32 + min_gap * 6 / 10;
        let gap = m + self.rng.below((m / 2 + 1) as u32) as i32;
        if let Some(slot) = self.obs.iter_mut().find(|o| !o.on) {
            *slot = Obs { on: true, kind, size, x: (VIEW_W + 8) * Q, y, w, gap, off, frame: 0 };
        }
    }

    /// One 60 Hz physics step.
    fn step(&mut self) -> u8 {
        let mut ev = 0;
        self.anim += 1;
        if self.jumping {
            self.jh += self.vy;
            self.vy -= if self.drop { GRAV * 3 } else { GRAV };
            if self.jh <= 0 {
                self.jh = 0;
                self.vy = 0;
                self.jumping = false;
                self.drop = false;
            }
        }
        self.spd = (self.spd + ACC).min(MAX_SPD);
        self.dist = self.dist.saturating_add(self.spd);
        let anim = self.anim;
        let spd = self.spd;
        for o in self.obs.iter_mut().filter(|o| o.on) {
            o.x -= spd + o.off;
            if o.kind == 2 {
                o.frame = ((anim / 10) % 2) as u8;
            }
            if (o.x >> 16) + o.w < 0 {
                o.on = false;
            }
        }
        for c in self.clouds.iter_mut() {
            c.0 -= spd / 6;
            if (c.0 >> 16) + 46 < 0 {
                c.0 = (VIEW_W + 10) * Q;
                c.1 = 20 + (self.rng.0 >> 9) as i32 % 50;
            }
        }
        self.spawn();
        let m = self.score() / 100;
        if m > self.milestone {
            self.milestone = m;
            ev |= EV_TICK;
        }
        if self.hit() {
            self.state = State::Over;
            self.lock = 22;
            self.redraw = true;
            ev |= EV_DONE;
        }
        ev
    }

    fn dino_sprite(&self) -> &'static Sprite {
        match self.state {
            State::Over => &TREX_CRASH,
            State::Ready => &TREX_STAND,
            State::Playing => {
                if self.jumping {
                    &TREX_STAND
                } else if self.ducking() {
                    if (self.anim / 8) % 2 == 0 { &TREX_DUCK1 } else { &TREX_DUCK2 }
                } else if (self.anim / 5) % 2 == 0 {
                    &TREX_RUN1
                } else {
                    &TREX_RUN2
                }
            }
        }
    }
}

fn obs_sprite(o: &Obs) -> &'static Sprite {
    match (o.kind, o.size) {
        (0, 1) => &CACTUS_S1,
        (0, 2) => &CACTUS_S2,
        (0, _) => &CACTUS_S3,
        (1, 1) => &CACTUS_L1,
        (1, 2) => &CACTUS_L2,
        (1, _) => &CACTUS_L3,
        _ => {
            if o.frame == 0 { &PTERO1 } else { &PTERO2 }
        }
    }
}

impl Game for Dino {
    fn new(seed: u32, best: u32) -> Self {
        let mut d = Dino {
            state: State::Ready,
            rng: Rng::new(seed),
            best,
            jh: 0,
            vy: 0,
            jumping: false,
            drop: false,
            duck_t: 0,
            spd: START_SPD,
            dist: 0,
            anim: 0,
            clear: 0,
            lock: 0,
            obs: [NO_OBS; 4],
            clouds: [(0, 0); 2],
            last_kind: 9,
            dups: 0,
            milestone: 0,
            redraw: true,
            prev: [(0, 0, 0, 0); 7],
            shown: u32::MAX,
            shown_hi: u32::MAX,
        };
        d.reset();
        d
    }

    fn period(&self) -> u32 {
        33
    }

    fn running(&self) -> bool {
        self.state == State::Playing || self.lock > 0
    }

    fn tick(&mut self) -> u8 {
        if self.state != State::Playing {
            self.lock = self.lock.saturating_sub(1);
            return 0;
        }
        let mut ev = 0;
        for _ in 0..2 {
            ev |= self.step();
            if self.state != State::Playing {
                break;
            }
        }
        self.duck_t = self.duck_t.saturating_sub(1);
        ev | EV_DIRTY
    }

    fn touch(&mut self, _x: i32, _y: i32, down: bool) -> u8 {
        if !down {
            return 0;
        }
        match self.state {
            State::Ready => {
                self.reset();
                self.state = State::Playing;
                self.redraw = true;
                self.jump() | EV_DIRTY
            }
            State::Over => {
                if self.lock > 0 {
                    return 0; // a tap meant for the run that just ended
                }
                self.reset();
                self.state = State::Playing;
                self.redraw = true;
                self.jump() | EV_DIRTY
            }
            State::Playing => self.jump(),
        }
    }

    fn crown(&mut self, _d: i32) -> u8 {
        if self.state == State::Playing {
            if self.jumping {
                self.drop = true;
            } else {
                self.duck_t = 14;
            }
        }
        0
    }

    fn score(&self) -> u32 {
        (self.dist >> 16) as u32 / 25
    }

    fn draw<S: Surface>(&mut self, s: &mut S, full: bool) {
        if full || self.redraw {
            clear(s);
            self.redraw = false;
            self.prev = [(0, 0, 0, 0); 7];
            self.shown = u32::MAX;
            self.shown_hi = u32::MAX;
            match self.state {
                State::Ready => {
                    txt(s, C, 150, "DINO RUN", 4, 3, WHITE);
                    txt(s, C, 196, "TAP TO JUMP", 3, 2, GREY);
                    txt(s, C, 236, "CROWN TO DUCK", 2, 2, MID);
                }
                State::Over => {
                    txt(s, C, 170, "GAME OVER", 4, 3, RED);
                    txt(s, C, 214, "TAP TO RETRY", 2, 2, GREY);
                }
                State::Playing => {}
            }
        }
        for r in self.prev.iter() {
            s.rect(r.0, r.1, r.2, r.3, BG);
        }
        let gy = FLOOR_Y + (127 - 140) * K;
        s.rect(0, gy + 7 * K, SIZE, 5 * K, BG);
        let go = ((self.dist >> 16) % 240) * K;
        bmp(s, &GROUND, X0 - go, gy, K, MID);
        bmp(s, &GROUND, X0 - go + 240 * K, gy, K, MID);
        for (i, c) in self.clouds.iter().enumerate().filter(|_| self.state == State::Playing) {
            let (x, y) = (X0 + (c.0 >> 16) * K, FLOOR_Y + (c.1 - 140) * K);
            bmp(s, &CLOUD, x, y, K, DIM);
            self.prev[5 + i] = (x, y, CLOUD.w * K, CLOUD.h * K);
        }
        for i in 0..4 {
            self.prev[1 + i] = (0, 0, 0, 0);
            let o = self.obs[i];
            if o.on {
                let sp = obs_sprite(&o);
                let (x, y) = (X0 + (o.x >> 16) * K, FLOOR_Y + (o.y - 140) * K);
                bmp(s, sp, x, y, K, if o.kind == 2 { RED } else { WHITE });
                self.prev[1 + i] = (x, y, sp.w * K, sp.h * K);
            }
        }
        let sp = self.dino_sprite();
        let (x, y) = (X0 + DINO_X * K, FLOOR_Y + (self.dino_y() - 140) * K);
        bmp(s, sp, x, y, K, WHITE);
        self.prev[0] = (x, y, sp.w * K, sp.h * K);
        let sc = self.score();
        if sc != self.shown {
            self.shown = sc;
            num_opaque(s, C, 352, "", sc, 5, 4, 3, WHITE);
        }
        let hi = self.best.max(sc);
        if hi != self.shown_hi {
            self.shown_hi = hi;
            num_opaque(s, C, 392, "HI ", hi, 5, 2, 2, GREY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_peaks_near_chromium_height() {
        let mut d = Dino::new(1, 0);
        d.state = State::Playing;
        d.clear = 1_000_000;
        d.jump();
        let mut top = 0;
        let mut steps = 0;
        while d.jumping {
            d.step();
            top = top.max(d.jh >> 16);
            steps += 1;
        }
        assert!((78..=90).contains(&top), "apex {top}");
        assert!((30..=38).contains(&steps), "air steps {steps}");
    }

    #[test]
    fn standing_still_hits_a_cactus_and_a_jump_clears_it() {
        let mut d = Dino::new(1, 0);
        d.state = State::Playing;
        d.clear = 1_000_000;
        d.obs[0] = Obs { on: true, kind: 1, size: 1, x: (DINO_X + 80) * Q, y: 90, w: 25, gap: 0, off: 0, frame: 0 };
        let mut hit = false;
        for _ in 0..200 {
            d.step();
            if d.state == State::Over {
                hit = true;
                break;
            }
        }
        assert!(hit);
        let mut d = Dino::new(1, 0);
        d.state = State::Playing;
        d.clear = 1_000_000;
        d.obs[0] = Obs { on: true, kind: 1, size: 1, x: (DINO_X + 100) * Q, y: 90, w: 25, gap: 0, off: 0, frame: 0 };
        let mut t = 0;
        while d.obs[0].on && t < 400 {
            // jump when the cactus is about 60 world px ahead
            if !d.jumping && ((d.obs[0].x >> 16) - DINO_X) < 62 {
                d.jump();
            }
            d.step();
            t += 1;
        }
        assert_eq!(d.state, State::Playing, "jump should clear a large cactus");
    }

    #[test]
    fn low_ptero_hits_ducker_mid_ptero_is_ducked_under() {
        let mk = |y| {
            let mut d = Dino::new(1, 0);
            d.state = State::Playing;
            d.clear = 1_000_000;
            d.obs[0] = Obs { on: true, kind: 2, size: 1, x: (DINO_X - 5) * Q, y, w: 46, gap: 0, off: 0, frame: 0 };
            d
        };
        let mut d = mk(75);
        assert!(d.hit(), "standing dino hits mid ptero");
        d.duck_t = 10;
        assert!(!d.hit(), "ducking passes under mid ptero");
        let mut d = mk(100);
        d.duck_t = 10;
        assert!(d.hit(), "low ptero must be jumped");
        let d = mk(50);
        assert!(!d.hit(), "high ptero passes over a running dino");
    }

    #[test]
    fn speed_ramps_and_score_counts() {
        let mut d = Dino::new(7, 0);
        d.state = State::Playing;
        d.clear = 1_000_000;
        let s0 = d.spd;
        for _ in 0..3000 {
            d.step();
        }
        assert!(d.spd > s0 && d.spd <= MAX_SPD);
        assert!(d.score() > 100);
    }

    #[test]
    fn obstacles_spawn_with_gaps() {
        let mut d = Dino::new(3, 0);
        d.state = State::Playing;
        d.clear = 0;
        let mut seen = 0;
        for _ in 0..2000 {
            d.jh = 0; // god mode: only watch spawning
            d.step();
            d.state = State::Playing;
            seen = seen.max(d.obs.iter().filter(|o| o.on).count());
        }
        assert!((1..=3).contains(&seen));
    }
}
