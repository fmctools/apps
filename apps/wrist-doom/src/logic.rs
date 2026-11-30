//! Wrist Doom: game logic and software renderer.
//!
//! Nothing in here touches the watch (`Api`), so `make test` runs it on your computer.
//! Everything is integer maths with no heap, because the watch has neither an FPU nor an allocator:
//!   * positions and vectors are Q12 fixed point (4096 = one map cell)
//!   * angles are 1024 units per full turn; increasing the angle turns the player to the right
//!   * the screen is drawn with `rect` only (the one drawing primitive the loader offers)

pub const Q: i32 = 12;
pub const ONE: i32 = 1 << Q;

/// Frame time. The game logic is tuned for this (20 steps a second).
pub const FRAME_MS: u32 = 50;

// ---------------------------------------------------------------- level

pub const MW: usize = 20;
pub const MH: usize = 16;

/// `#` tech wall, `%` brick, `G` green marble, `R` red wall (marks the exit alcove),
/// `P` player start, `i` imp, `h` health, `a` ammo, `E` exit, anything else is open floor.
/// Every row must be exactly MW bytes: the compiler checks it.
pub const MAP: [&[u8; MW]; MH] = [
    b"####################",
    b"#P...#........#....#",
    b"#....#..%..%..#.a..#",
    b"#................i.#",
    b"#....#..%..%..#....#",
    b"#..h.#...i....######",
    b"##.###........#....#",
    b"#..................#",
    b"#..%%%%.GGGGG.#.i..#",
    b"#..%..i.G...G.######",
    b"#..%....G.a.G......#",
    b"#..%%.%%G.i.G.####.#",
    b"#.......GG.GG.#RRR.#",
    b"#.h...i.......#R.E.#",
    b"#..............RRR.#",
    b"####################",
];

pub fn cell(x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x >= MW as i32 || y >= MH as i32 {
        b'#'
    } else {
        MAP[y as usize][x as usize]
    }
}

pub fn is_wall(c: u8) -> bool {
    matches!(c, b'#' | b'%' | b'G' | b'R')
}

// ---------------------------------------------------------------- trigonometry

/// sin(0..=90 degrees) in 256 steps, Q12.
const SIN_Q: [i16; 257] = [
    0, 25, 50, 75, 101, 126, 151, 176, 201, 226, 251, 276, 301, 326, 351, 376,
    401, 426, 451, 476, 501, 526, 551, 576, 601, 626, 651, 675, 700, 725, 750, 774,
    799, 824, 848, 873, 897, 922, 946, 971, 995, 1020, 1044, 1068, 1092, 1117, 1141, 1165,
    1189, 1213, 1237, 1261, 1285, 1309, 1332, 1356, 1380, 1404, 1427, 1451, 1474, 1498, 1521, 1544,
    1567, 1591, 1614, 1637, 1660, 1683, 1706, 1729, 1751, 1774, 1797, 1819, 1842, 1864, 1886, 1909,
    1931, 1953, 1975, 1997, 2019, 2041, 2062, 2084, 2106, 2127, 2149, 2170, 2191, 2213, 2234, 2255,
    2276, 2296, 2317, 2338, 2359, 2379, 2399, 2420, 2440, 2460, 2480, 2500, 2520, 2540, 2559, 2579,
    2598, 2618, 2637, 2656, 2675, 2694, 2713, 2732, 2751, 2769, 2788, 2806, 2824, 2843, 2861, 2878,
    2896, 2914, 2932, 2949, 2967, 2984, 3001, 3018, 3035, 3052, 3068, 3085, 3102, 3118, 3134, 3150,
    3166, 3182, 3198, 3214, 3229, 3244, 3260, 3275, 3290, 3305, 3320, 3334, 3349, 3363, 3378, 3392,
    3406, 3420, 3433, 3447, 3461, 3474, 3487, 3500, 3513, 3526, 3539, 3551, 3564, 3576, 3588, 3600,
    3612, 3624, 3636, 3647, 3659, 3670, 3681, 3692, 3703, 3713, 3724, 3734, 3745, 3755, 3765, 3775,
    3784, 3794, 3803, 3812, 3822, 3831, 3839, 3848, 3857, 3865, 3873, 3881, 3889, 3897, 3905, 3912,
    3920, 3927, 3934, 3941, 3948, 3954, 3961, 3967, 3973, 3979, 3985, 3991, 3996, 4002, 4007, 4012,
    4017, 4022, 4027, 4031, 4036, 4040, 4044, 4048, 4052, 4055, 4059, 4062, 4065, 4068, 4071, 4074,
    4076, 4079, 4081, 4083, 4085, 4087, 4088, 4090, 4091, 4092, 4093, 4094, 4095, 4095, 4096, 4096,
    4096,
];

pub fn sin(a: i32) -> i32 {
    let a = a & 1023;
    let i = (a & 255) as usize;
    match a >> 8 {
        0 => SIN_Q[i] as i32,
        1 => SIN_Q[256 - i] as i32,
        2 => -(SIN_Q[i] as i32),
        _ => -(SIN_Q[256 - i] as i32),
    }
}

pub fn cos(a: i32) -> i32 {
    sin(a + 256)
}

// ---------------------------------------------------------------- screen layout

pub const COLS: usize = 58; // ray columns
pub const COL_W: i32 = 8; // pixels per column
pub const VIEW_X: i32 = 1;
pub const VIEW_Y: i32 = 100;
pub const VIEW_W: i32 = COLS as i32 * COL_W; // 464
pub const VIEW_H: i32 = 240;
const VIEW_B: i32 = VIEW_Y + VIEW_H;

// ---------------------------------------------------------------- tuning

const K: i32 = 3072; // camera plane length 0.75 -> about 74 degrees of view
const PROJ: i32 = 330; // wall height in pixels at a distance of one cell
const R: i32 = 900; // body radius, 0.22 cell
const STEP: i32 = 480; // walking speed per frame, 0.117 cell
const TURN: i32 = 24; // angle units per crown detent (about 8 degrees)
const MELEE: i32 = ONE * 3 / 4;
const IMP_SPEED: i32 = 184; // 0.045 cell per frame
const HIT_W: i32 = 1500; // how far off the crosshair a shot still hits an imp (0.37 cell)
const MAX_ENT: usize = 16;

pub const EV_HURT: u8 = 1;
pub const EV_PICKUP: u8 = 2;
pub const EV_KILL: u8 = 4;
pub const EV_SHOT: u8 = 8;
pub const EV_WIN: u8 = 16;

// ---------------------------------------------------------------- colours (RGB565)

const fn rgb(r: i32, g: i32, b: i32) -> u16 {
    (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16
}

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GREY: u16 = 0x8410;
const RED: u16 = rgb(225, 40, 40);
const YELLOW: u16 = rgb(255, 225, 40);
const CEIL: u16 = rgb(28, 28, 40);
const FLOOR: u16 = rgb(56, 44, 38);

fn wall_rgb(c: u8) -> (i32, i32, i32) {
    match c {
        b'%' => (140, 110, 85),
        b'G' => (60, 140, 80),
        b'R' => (180, 45, 45),
        _ => (120, 130, 160),
    }
}

// ---------------------------------------------------------------- drawing target

/// What the renderer draws on. The watch implements it with `Api`; tests count the calls.
pub trait Gfx {
    fn rect(&mut self, x: i16, y: i16, w: u16, h: u16, c: u16);
    fn text(&mut self, x: i16, y: i16, s: &str, c: u16);
}

fn fill<G: Gfx>(g: &mut G, x: i32, y: i32, w: i32, h: i32, c: u16) {
    if w > 0 && h > 0 {
        g.rect(x as i16, y as i16, w as u16, h as u16, c);
    }
}

/// The built-in font is 8x8 drawn at 2x: every character is a 16 px cell, ASCII only here.
fn centre<G: Gfx>(g: &mut G, y: i32, s: &str, c: u16) {
    g.text((233 - 8 * s.len() as i32) as i16, y as i16, s, c);
}

/// A tiny fixed buffer to build text without a heap or `core::fmt`.
pub struct Buf {
    b: [u8; 40],
    n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 40], n: 0 }
    }
    fn push(&mut self, c: u8) {
        if self.n < self.b.len() {
            self.b[self.n] = c;
            self.n += 1;
        }
    }
    pub fn s(&mut self, t: &str) -> &mut Buf {
        for &c in t.as_bytes() {
            self.push(c);
        }
        self
    }
    pub fn num(&mut self, mut v: u32) -> &mut Buf {
        let mut d = [0u8; 10];
        let mut i = 0;
        loop {
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            i += 1;
            if v == 0 {
                break;
            }
        }
        while i > 0 {
            i -= 1;
            self.push(d[i]);
        }
        self
    }
    /// m:ss
    pub fn time(&mut self, ms: u32) -> &mut Buf {
        let secs = ms / 1000;
        self.num(secs / 60).s(":");
        if secs % 60 < 10 {
            self.push(b'0');
        }
        self.num(secs % 60)
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("?")
    }
}

// ---------------------------------------------------------------- sprites

// 8 wide, 12 tall. '.' is transparent. The digit picks a colour in `pal`.
static IMP: [[u8; 8]; 12] = [
    *b"..1111..",
    *b".113311.",
    *b".111111.",
    *b"..1441..",
    *b"..1111..",
    *b".111111.",
    *b"11111111",
    *b"11.11.11",
    *b".111111.",
    *b".11..11.",
    *b".22..22.",
    *b".22..22.",
];
static HEALTH: [[u8; 8]; 12] = [
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"..1111..",
    *b".111111.",
    *b".112211.",
    *b".112211.",
    *b".111111.",
    *b"..1111..",
];
static AMMO: [[u8; 8]; 12] = [
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"........",
    *b"11111111",
    *b"12121212",
    *b"12121212",
    *b"11111111",
];
static EXIT: [[u8; 8]; 12] = [
    *b"..1111..",
    *b".122221.",
    *b".123321.",
    *b".123321.",
    *b".123321.",
    *b".123321.",
    *b".123321.",
    *b".123321.",
    *b".123321.",
    *b".123321.",
    *b".122221.",
    *b".111111.",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Imp,
    Health,
    Ammo,
    Exit,
}

/// Texture and height (256 = as tall as a wall) of a sprite kind.
fn sprite(k: Kind) -> (&'static [[u8; 8]; 12], i32) {
    match k {
        Kind::Imp => (&IMP, 200),
        Kind::Health => (&HEALTH, 100),
        Kind::Ammo => (&AMMO, 90),
        Kind::Exit => (&EXIT, 240),
    }
}

fn pal(k: Kind, c: u8) -> u16 {
    match (k, c) {
        (Kind::Imp, b'1') => rgb(205, 75, 45),
        (Kind::Imp, b'2') => rgb(120, 40, 30),
        (Kind::Imp, b'3') => rgb(255, 225, 40),
        (Kind::Imp, _) => rgb(30, 0, 0),
        (Kind::Health, b'1') => rgb(235, 235, 240),
        (Kind::Health, _) => rgb(210, 30, 30),
        (Kind::Ammo, b'1') => rgb(200, 170, 60),
        (Kind::Ammo, _) => rgb(120, 90, 20),
        (Kind::Exit, b'1') => rgb(20, 80, 40),
        (Kind::Exit, b'2') => rgb(40, 170, 80),
        (Kind::Exit, _) => rgb(170, 255, 180),
    }
}

// ---------------------------------------------------------------- ray casting

struct Hit {
    perp: i32,  // distance along the view direction, Q12 (no fisheye)
    side: u8,   // 0 = hit a wall facing x, 1 = facing y
    cell: u8,   // which wall type
    wallx: i32, // where along the wall, 0..4095
}

/// 1/|v| in Q12 for a Q12 ray component.
fn inv(v: i32) -> i32 {
    let a = v.abs();
    if a < 4 {
        1 << 26
    } else {
        (1 << 24) / a
    }
}

fn mul(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) >> Q) as i32
}

/// Digital differential analyser: walk the ray from cell border to cell border until it enters a wall.
fn cast(px: i32, py: i32, rx: i32, ry: i32) -> Hit {
    let (mut mx, mut my) = (px >> Q, py >> Q);
    let (ddx, ddy) = (inv(rx), inv(ry));
    let (stx, mut sdx) = if rx < 0 {
        (-1, mul(px - (mx << Q), ddx))
    } else {
        (1, mul(((mx + 1) << Q) - px, ddx))
    };
    let (sty, mut sdy) = if ry < 0 {
        (-1, mul(py - (my << Q), ddy))
    } else {
        (1, mul(((my + 1) << Q) - py, ddy))
    };
    let mut side = 0u8;
    let mut c = b'#';
    for _ in 0..40 {
        if sdx < sdy {
            sdx = sdx.saturating_add(ddx);
            mx += stx;
            side = 0;
        } else {
            sdy = sdy.saturating_add(ddy);
            my += sty;
            side = 1;
        }
        let k = cell(mx, my);
        if is_wall(k) {
            c = k;
            break;
        }
    }
    let perp = (if side == 0 { sdx - ddx } else { sdy - ddy }).max(96);
    let wallx = if side == 0 {
        py as i64 + ((perp as i64 * ry as i64) >> Q)
    } else {
        px as i64 + ((perp as i64 * rx as i64) >> Q)
    };
    Hit { perp, side, cell: c, wallx: (wallx as i32) & (ONE - 1) }
}

// ---------------------------------------------------------------- the game

#[derive(Clone, Copy)]
pub struct Ent {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    pub hp: i16,
    pub alive: bool, // for items: not picked up yet
    pub awake: bool,
    pub cool: u8, // frames until the imp can claw again
}

const NO_ENT: Ent = Ent { kind: Kind::Ammo, x: 0, y: 0, hp: 0, alive: false, awake: false, cool: 0 };

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Playing,
    Dead,
    Won,
}

pub struct Game {
    pub px: i32,
    pub py: i32,
    pub ang: i32,
    pub hp: i32,
    pub ammo: i32,
    pub kills: i32,
    pub total: i32,
    pub ents: [Ent; MAX_ENT],
    pub n: usize,
    pub state: State,
    pub frames: u32,
    pub walk: i32,   // frames of forward (+) or backward (-) walking still queued
    pub strafe: i32, // same for sideways, + is right
    pub fire_cool: u8,
    pub flash: u8,
    pub hurt: u8,
    pub msg: &'static str,
    pub msg_t: u8,
    rng: u32,
}

/// Cheap distance (error under 12 %): the longer leg plus half the shorter.
fn dist(dx: i32, dy: i32) -> i32 {
    let (a, b) = (dx.abs(), dy.abs());
    a.max(b) + a.min(b) / 2
}

const CORNERS: [(i32, i32); 4] = [(-R, -R), (R, -R), (-R, R), (R, R)];

fn blocked(x: i32, y: i32) -> bool {
    for &(ox, oy) in CORNERS.iter() {
        if is_wall(cell((x + ox) >> Q, (y + oy) >> Q)) {
            return true;
        }
    }
    false
}

impl Game {
    pub fn new(seed: u32) -> Game {
        let mut game = Game {
            px: ONE * 3 / 2,
            py: ONE * 3 / 2,
            ang: 128,
            hp: 100,
            ammo: 24,
            kills: 0,
            total: 0,
            ents: [NO_ENT; MAX_ENT],
            n: 0,
            state: State::Playing,
            frames: 0,
            walk: 0,
            strafe: 0,
            fire_cool: 0,
            flash: 0,
            hurt: 0,
            msg: "FIND THE GREEN EXIT",
            msg_t: 60,
            rng: seed | 1,
        };
        for y in 0..MH {
            for x in 0..MW {
                let (cx, cy) = (x as i32 * ONE + ONE / 2, y as i32 * ONE + ONE / 2);
                match MAP[y][x] {
                    b'P' => {
                        game.px = cx;
                        game.py = cy;
                    }
                    b'i' => {
                        game.add(Kind::Imp, cx, cy);
                        game.total += 1;
                    }
                    b'h' => game.add(Kind::Health, cx, cy),
                    b'a' => game.add(Kind::Ammo, cx, cy),
                    b'E' => game.add(Kind::Exit, cx, cy),
                    _ => {}
                }
            }
        }
        game
    }

    fn add(&mut self, kind: Kind, x: i32, y: i32) {
        if self.n < MAX_ENT {
            self.ents[self.n] = Ent { kind, x, y, hp: 30, alive: true, awake: false, cool: 0 };
            self.n += 1;
        }
    }

    pub fn time_ms(&self) -> u32 {
        self.frames * FRAME_MS
    }

    fn say(&mut self, m: &'static str, t: u8) {
        self.msg = m;
        self.msg_t = t;
    }

    /// xorshift32
    fn rand(&mut self, n: u32) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x % n
    }

    // ---- input

    /// One crown detent: +1 turns right.
    pub fn turn(&mut self, detents: i32) {
        self.ang = (self.ang + detents * TURN) & 1023;
    }

    /// A tap on the screen. There are no drags on the watch, so zones do the job:
    /// top = forward, bottom = back, left/right = strafe, middle = shoot.
    pub fn touch(&mut self, x: i32, y: i32) -> u8 {
        if y < 150 {
            self.walk = (self.walk + 6).min(12);
        } else if y > 316 {
            self.walk = (self.walk - 6).max(-12);
        } else if x < 150 {
            self.strafe = (self.strafe - 6).max(-12);
        } else if x > 316 {
            self.strafe = (self.strafe + 6).min(12);
        } else {
            return self.fire();
        }
        0
    }

    /// Pistol: hits the nearest imp that is in front of the crosshair and not behind a wall.
    pub fn fire(&mut self) -> u8 {
        if self.state != State::Playing || self.fire_cool > 0 {
            return 0;
        }
        if self.ammo <= 0 {
            self.say("NO AMMO", 20);
            self.fire_cool = 10;
            return 0;
        }
        self.ammo -= 1;
        self.fire_cool = 6;
        self.flash = 2;
        let (dx, dy) = (cos(self.ang), sin(self.ang));
        let wall = cast(self.px, self.py, dx, dy).perp;
        let mut best: Option<(i32, usize)> = None;
        for i in 0..self.n {
            let e = self.ents[i];
            if e.kind != Kind::Imp || !e.alive {
                continue;
            }
            let (sx, sy) = (e.x - self.px, e.y - self.py);
            let depth = (sx * dx + sy * dy) >> Q;
            let lat = (sy * dx - sx * dy) >> Q;
            if depth < ONE / 4 || depth >= wall || lat.abs() > HIT_W {
                continue;
            }
            if best.map_or(true, |(d, _)| depth < d) {
                best = Some((depth, i));
            }
        }
        let mut ev = EV_SHOT;
        if let Some((_, i)) = best {
            let dmg = 8 + self.rand(7) as i16;
            let mut killed = false;
            {
                let e = &mut self.ents[i];
                e.hp -= dmg;
                e.awake = true;
                if e.hp <= 0 {
                    e.alive = false;
                    killed = true;
                }
            }
            if killed {
                self.kills += 1;
                ev |= EV_KILL;
                self.say("IMP DOWN", 20);
            }
        }
        ev
    }

    // ---- one frame of world

    fn try_move(&mut self, mx: i32, my: i32) {
        let nx = self.px + mx;
        if !blocked(nx, self.py) {
            self.px = nx;
        }
        let ny = self.py + my;
        if !blocked(self.px, ny) {
            self.py = ny;
        }
    }

    fn los(&self, x: i32, y: i32) -> bool {
        let (dx, dy) = (self.px - x, self.py - y);
        let n = (dist(dx, dy) / (ONE / 4)).clamp(1, 40);
        for s in 1..n {
            if is_wall(cell((x + dx * s / n) >> Q, (y + dy * s / n) >> Q)) {
                return false;
            }
        }
        true
    }

    /// Advance the world by one frame. Returns EV_* flags for the haptics.
    pub fn step(&mut self) -> u8 {
        let mut ev = 0u8;
        if self.state != State::Playing {
            return ev;
        }
        self.frames += 1;
        self.fire_cool = self.fire_cool.saturating_sub(1);
        self.flash = self.flash.saturating_sub(1);
        self.hurt = self.hurt.saturating_sub(1);
        self.msg_t = self.msg_t.saturating_sub(1);

        let (dx, dy) = (cos(self.ang), sin(self.ang));
        if self.walk != 0 {
            let s = self.walk.signum();
            self.try_move((dx * STEP * s) >> Q, (dy * STEP * s) >> Q);
            self.walk -= s;
        }
        if self.strafe != 0 {
            let s = self.strafe.signum();
            // the right-hand vector is (-sin, cos)
            self.try_move((-dy * STEP * s) >> Q, (dx * STEP * s) >> Q);
            self.strafe -= s;
        }

        // imps
        for i in 0..self.n {
            let mut e = self.ents[i];
            if e.kind != Kind::Imp || !e.alive {
                continue;
            }
            let (ex, ey) = (self.px - e.x, self.py - e.y);
            let d = dist(ex, ey);
            if !e.awake && d < 6 * ONE && self.los(e.x, e.y) {
                e.awake = true;
            }
            e.cool = e.cool.saturating_sub(1);
            if e.awake {
                if d > MELEE {
                    let nx = e.x + ex * IMP_SPEED / d;
                    if !blocked(nx, e.y) {
                        e.x = nx;
                    }
                    let ny = e.y + ey * IMP_SPEED / d;
                    if !blocked(e.x, ny) {
                        e.y = ny;
                    }
                } else if e.cool == 0 {
                    e.cool = 20;
                    let dmg = 4 + self.rand(6) as i32;
                    self.hp -= dmg;
                    self.hurt = 6;
                    ev |= EV_HURT;
                }
            }
            self.ents[i] = e;
        }

        // pickups and the exit
        for i in 0..self.n {
            let e = self.ents[i];
            if !e.alive {
                continue;
            }
            let d = dist(self.px - e.x, self.py - e.y);
            match e.kind {
                Kind::Health if d < 2400 && self.hp < 100 => {
                    self.hp = (self.hp + 25).min(100);
                    self.ents[i].alive = false;
                    self.say("HEALTH +25", 25);
                    ev |= EV_PICKUP;
                }
                Kind::Ammo if d < 2400 && self.ammo < 99 => {
                    self.ammo = (self.ammo + 10).min(99);
                    self.ents[i].alive = false;
                    self.say("AMMO +10", 25);
                    ev |= EV_PICKUP;
                }
                Kind::Exit if d < 2900 => {
                    self.state = State::Won;
                    self.say("LEVEL CLEAR", 255);
                    ev |= EV_WIN;
                }
                _ => {}
            }
        }
        if self.hp <= 0 && self.state == State::Playing {
            self.state = State::Dead;
            self.say("YOU DIED", 255);
        }
        ev
    }

    // ---- drawing

    /// Draw the whole 3D view, the weapon and the status bar. Everything stays inside
    /// `VIEW_Y..VIEW_Y + VIEW_H`, so the loader only has to push about half the screen per frame.
    pub fn render<G: Gfx>(&self, g: &mut G) {
        let (dx, dy) = (cos(self.ang), sin(self.ang));
        let (plx, ply) = ((-dy * K) >> Q, (dx * K) >> Q);
        let mut zbuf = [0i32; COLS];

        // walls: one ceiling, wall and floor rectangle per column
        for i in 0..COLS {
            let camx = ((2 * i as i32 + 1) * ONE) / COLS as i32 - ONE;
            let rx = dx + ((plx * camx) >> Q);
            let ry = dy + ((ply * camx) >> Q);
            let h = cast(self.px, self.py, rx, ry);
            zbuf[i] = h.perp;
            let lh = ((PROJ << Q) / h.perp).min(VIEW_H);
            let top = VIEW_Y + (VIEW_H - lh) / 2;
            let mut k = 256 * 20480 / (20480 + h.perp); // darker with distance
            if h.side == 1 {
                k = k * 3 / 4;
            }
            if (h.wallx & 0x3FF) < 0xA0 {
                k = k * 3 / 4; // panel seam
            }
            let (r0, g0, b0) = wall_rgb(h.cell);
            let x = VIEW_X + i as i32 * COL_W;
            fill(g, x, VIEW_Y, COL_W, top - VIEW_Y, CEIL);
            fill(g, x, top, COL_W, lh, rgb((r0 * k) >> 8, (g0 * k) >> 8, (b0 * k) >> 8));
            fill(g, x, top + lh, COL_W, VIEW_B - top - lh, FLOOR);
        }

        // sprites, far to near, hidden behind walls column by column
        let mut order = [(0i32, 0i32, 0usize); MAX_ENT];
        let mut m = 0usize;
        for i in 0..self.n {
            let e = &self.ents[i];
            if !e.alive {
                continue;
            }
            let (sx, sy) = (e.x - self.px, e.y - self.py);
            let depth = (sx * dx + sy * dy) >> Q;
            if depth < 820 {
                continue; // behind us or inside us
            }
            order[m] = (depth, (sy * dx - sx * dy) >> Q, i);
            m += 1;
        }
        for a in 1..m {
            let mut b = a;
            while b > 0 && order[b - 1].0 < order[b].0 {
                order.swap(b - 1, b);
                b -= 1;
            }
        }
        for &(depth, lat, i) in order[..m].iter() {
            let kind = self.ents[i].kind;
            let (tex, scale) = sprite(kind);
            let wall_h = (PROJ << Q) / depth;
            let sh = ((PROJ * scale / 256) << Q) / depth;
            let sw = sh * 8 / 12;
            if sw < 1 {
                continue;
            }
            let den = (depth * K) >> Q;
            let left = VIEW_W / 2 + lat * (VIEW_W / 2) / den - sw / 2;
            let top = VIEW_Y + VIEW_H / 2 + wall_h / 2 - sh; // feet on the floor
            for c in 0..COLS {
                let cx = c as i32 * COL_W + COL_W / 2;
                if cx < left || cx >= left + sw || depth >= zbuf[c] {
                    continue;
                }
                let tx = ((cx - left) * 8 / sw) as usize;
                let mut r = 0usize;
                while r < 12 {
                    let p = tex[r][tx];
                    let mut r2 = r + 1;
                    while r2 < 12 && tex[r2][tx] == p {
                        r2 += 1;
                    }
                    if p != b'.' {
                        let y0 = (top + r as i32 * sh / 12).max(VIEW_Y);
                        let y1 = (top + r2 as i32 * sh / 12).min(VIEW_B);
                        fill(g, VIEW_X + c as i32 * COL_W, y0, COL_W, y1 - y0, pal(kind, p));
                    }
                    r = r2;
                }
            }
        }

        // pistol
        fill(g, 227, VIEW_B - 96, 12, 40, rgb(150, 150, 160));
        fill(g, 219, VIEW_B - 60, 28, 30, rgb(95, 95, 105));
        fill(g, 215, VIEW_B - 32, 36, 14, rgb(60, 45, 35));
        if self.flash > 0 {
            fill(g, 217, VIEW_B - 132, 32, 36, YELLOW);
            fill(g, 226, VIEW_B - 120, 14, 24, WHITE);
        }
        // crosshair
        fill(g, 232, VIEW_Y + VIEW_H / 2 - 8, 3, 16, WHITE);
        fill(g, 225, VIEW_Y + VIEW_H / 2 - 1, 16, 3, WHITE);
        // damage flash: a red frame
        if self.hurt > 0 {
            fill(g, VIEW_X, VIEW_Y, VIEW_W, 6, RED);
            fill(g, VIEW_X, VIEW_Y, 6, VIEW_H, RED);
            fill(g, VIEW_X + VIEW_W - 6, VIEW_Y, 6, VIEW_H, RED);
        }
        // message line (at most 23 characters fit at this height)
        if self.msg_t > 0 {
            fill(g, 0, VIEW_Y, 466, 20, BLACK);
            centre(g, VIEW_Y + 2, self.msg, YELLOW);
        }
        // status bar
        fill(g, 0, VIEW_B - 22, 466, 22, BLACK);
        let mut b = Buf::new();
        b.s("HP ").num(self.hp.max(0) as u32);
        g.text(74, (VIEW_B - 19) as i16, b.as_str(), if self.hp < 30 { RED } else { WHITE });
        let mut b = Buf::new();
        b.s("AMMO ").num(self.ammo.max(0) as u32);
        g.text(186, (VIEW_B - 19) as i16, b.as_str(), if self.ammo < 5 { RED } else { WHITE });
        let mut b = Buf::new();
        b.s("K ").num(self.kills as u32).s("/").num(self.total as u32);
        g.text(316, (VIEW_B - 19) as i16, b.as_str(), WHITE);
    }
}

// ---------------------------------------------------------------- screens

pub fn draw_title<G: Gfx>(g: &mut G, best: Option<u32>) {
    fill(g, 0, VIEW_Y, 466, VIEW_H, BLACK);
    centre(g, 106, "WRIST DOOM", RED);
    centre(g, 134, "Doom-style raycaster", GREY);
    centre(g, 166, "crown: turn", WHITE);
    centre(g, 188, "tap top/bottom: walk", WHITE);
    centre(g, 210, "tap sides: strafe", WHITE);
    centre(g, 232, "tap middle: shoot", WHITE);
    centre(g, 264, "find the green exit", YELLOW);
    centre(g, 294, "tap to start", WHITE);
    if let Some(t) = best {
        let mut b = Buf::new();
        b.s("best ").time(t);
        centre(g, 316, b.as_str(), GREY);
    }
}

pub fn draw_end<G: Gfx>(g: &mut G, game: &Game, best: Option<u32>) {
    let won = game.state == State::Won;
    fill(g, 0, VIEW_Y, 466, VIEW_H, if won { rgb(0, 40, 10) } else { rgb(60, 0, 0) });
    centre(g, 130, if won { "LEVEL CLEAR" } else { "YOU DIED" }, if won { YELLOW } else { RED });
    let mut b = Buf::new();
    b.s("kills ").num(game.kills as u32).s("/").num(game.total as u32);
    centre(g, 172, b.as_str(), WHITE);
    let mut b = Buf::new();
    b.s("time ").time(game.time_ms());
    centre(g, 196, b.as_str(), WHITE);
    if let Some(t) = best {
        let mut b = Buf::new();
        b.s("best ").time(t);
        centre(g, 220, b.as_str(), GREY);
    }
    centre(g, 270, if won { "tap to play again" } else { "tap to retry" }, GREY);
}

// ---------------------------------------------------------------- saved best time

/// The saved blob is `W1` + the best time in ms (u32, little endian). Anything else loads as nothing.
pub fn decode_best(blob: &[u8]) -> Option<u32> {
    if blob.len() == 6 && blob[0] == b'W' && blob[1] == b'1' {
        Some(u32::from_le_bytes([blob[2], blob[3], blob[4], blob[5]]))
    } else {
        None
    }
}

pub fn encode_best(ms: u32) -> [u8; 6] {
    let b = ms.to_le_bytes();
    [b'W', b'1', b[0], b[1], b[2], b[3]]
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    struct Count {
        rects: usize,
        outside: bool,
    }

    impl Gfx for Count {
        fn rect(&mut self, x: i16, y: i16, w: u16, h: u16, _c: u16) {
            self.rects += 1;
            let (x, y, w, h) = (x as i32, y as i32, w as i32, h as i32);
            if x < 0 || y < VIEW_Y || x + w > 466 || y + h > VIEW_B {
                self.outside = true;
            }
        }
        fn text(&mut self, _x: i16, _y: i16, _s: &str, _c: u16) {}
    }

    #[test]
    fn border_is_solid() {
        for y in 0..MH {
            for x in 0..MW {
                if x == 0 || y == 0 || x == MW - 1 || y == MH - 1 {
                    assert!(is_wall(MAP[y][x]), "gap in the border at {},{}", x, y);
                }
            }
        }
    }

    #[test]
    fn level_contents() {
        let g = Game::new(1);
        assert_eq!(g.total, 6);
        let count = |k: Kind| g.ents[..g.n].iter().filter(|e| e.kind == k).count();
        assert_eq!(count(Kind::Imp), 6);
        assert_eq!(count(Kind::Health), 2);
        assert_eq!(count(Kind::Ammo), 2);
        assert_eq!(count(Kind::Exit), 1);
    }

    #[test]
    fn everything_is_reachable_from_the_start() {
        let g = Game::new(1);
        let mut seen = [[false; MW]; MH];
        let mut stack = [(0usize, 0usize); MW * MH];
        let (sx, sy) = ((g.px >> Q) as usize, (g.py >> Q) as usize);
        let mut sp = 1;
        stack[0] = (sx, sy);
        seen[sy][sx] = true;
        while sp > 0 {
            sp -= 1;
            let (x, y) = stack[sp];
            for &(dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)].iter() {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if is_wall(cell(nx, ny)) {
                    continue;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                if !seen[ny][nx] {
                    seen[ny][nx] = true;
                    stack[sp] = (nx, ny);
                    sp += 1;
                }
            }
        }
        for e in &g.ents[..g.n] {
            assert!(seen[(e.y >> Q) as usize][(e.x >> Q) as usize]);
        }
    }

    #[test]
    fn sine_table() {
        assert_eq!(sin(0), 0);
        assert_eq!(sin(256), 4096);
        assert_eq!(sin(512), 0);
        assert_eq!(sin(768), -4096);
        assert_eq!(cos(0), 4096);
        assert!((sin(128) - 2896).abs() <= 2);
        assert_eq!(sin(-256), -4096);
    }

    #[test]
    fn ray_hits_the_first_wall() {
        // from the middle of cell (1,1) east to the wall at x = 5: 3.5 cells
        let h = cast(ONE * 3 / 2, ONE * 3 / 2, ONE, 0);
        assert_eq!(h.cell, b'#');
        assert_eq!(h.side, 0);
        assert!((h.perp - 14336).abs() < 64);
    }

    #[test]
    fn walls_stop_the_player() {
        let mut g = Game::new(1);
        g.ang = 512; // face -x, the border is 0.5 cell away
        for _ in 0..40 {
            g.walk = 12;
            g.step();
        }
        assert!(g.px >= ONE + R, "walked into the wall: {}", g.px);
    }

    #[test]
    fn strafe_goes_right() {
        let mut g = Game::new(1);
        g.ang = 0; // facing +x, so right is +y
        g.n = 0;
        let y0 = g.py;
        g.strafe = 3;
        for _ in 0..3 {
            g.step();
        }
        assert!(g.py > y0);
    }

    fn lone_imp(g: &mut Game, dx: i32, dy: i32) {
        g.n = 1;
        g.total = 1;
        g.ang = 0;
        g.ents[0] = Ent { kind: Kind::Imp, x: g.px + dx, y: g.py + dy, hp: 30, alive: true, awake: false, cool: 0 };
    }

    #[test]
    fn pistol_kills_an_imp_in_front() {
        let mut g = Game::new(7);
        lone_imp(&mut g, 3 * ONE, 0);
        for _ in 0..6 {
            if g.ents[0].alive {
                g.fire();
                for _ in 0..8 {
                    g.step();
                }
            }
        }
        assert!(!g.ents[0].alive);
        assert_eq!(g.kills, 1);
        assert!(g.ammo < 24);
    }

    #[test]
    fn pistol_misses_to_the_side_and_through_walls() {
        let mut g = Game::new(7);
        lone_imp(&mut g, 3 * ONE, ONE); // a full cell off to the side
        assert_eq!(g.fire() & EV_KILL, 0);
        assert_eq!(g.ents[0].hp, 30);
        let mut g = Game::new(7);
        lone_imp(&mut g, 5 * ONE, 0); // in the hall, behind the wall at x = 5
        g.fire();
        assert_eq!(g.ents[0].hp, 30);
    }

    #[test]
    fn imps_claw_when_adjacent() {
        let mut g = Game::new(3);
        lone_imp(&mut g, ONE / 2, 0);
        g.ents[0].awake = true;
        let ev = g.step();
        assert!(ev & EV_HURT != 0);
        assert!(g.hp < 100);
    }

    #[test]
    fn health_pickup_works_and_is_used_up() {
        let mut g = Game::new(1);
        let i = (0..g.n).find(|&i| g.ents[i].kind == Kind::Health).unwrap();
        g.hp = 50;
        g.px = g.ents[i].x;
        g.py = g.ents[i].y;
        let ev = g.step();
        assert!(ev & EV_PICKUP != 0);
        assert_eq!(g.hp, 75);
        assert!(!g.ents[i].alive);
    }

    #[test]
    fn reaching_the_exit_wins() {
        let mut g = Game::new(1);
        let i = (0..g.n).find(|&i| g.ents[i].kind == Kind::Exit).unwrap();
        g.px = g.ents[i].x;
        g.py = g.ents[i].y;
        let ev = g.step();
        assert!(ev & EV_WIN != 0);
        assert!(g.state == State::Won);
    }

    #[test]
    fn frame_stays_in_the_view_band_and_is_cheap() {
        let mut g = Game::new(1);
        for &ang in [0, 128, 300, 512, 777].iter() {
            g.ang = ang;
            let mut c = Count { rects: 0, outside: false };
            g.render(&mut c);
            assert!(!c.outside, "drew outside the view band at angle {}", ang);
            assert!(c.rects > 100 && c.rects < 500, "{} rects", c.rects);
        }
    }

    #[test]
    fn best_time_round_trips_and_rejects_garbage() {
        assert_eq!(decode_best(&encode_best(83_450)), Some(83_450));
        assert_eq!(decode_best(&[]), None);
        assert_eq!(decode_best(b"XX\0\0\0\0"), None);
        assert_eq!(decode_best(b"W1\0"), None);
    }

    #[test]
    fn text_buffer() {
        let mut b = Buf::new();
        b.s("time ").time(83_450);
        assert_eq!(b.as_str(), "time 1:23");
        let mut b = Buf::new();
        b.num(0).s("/").num(6);
        assert_eq!(b.as_str(), "0/6");
    }
}
