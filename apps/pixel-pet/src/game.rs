// The two games behind Play, a tick every 33 ms on a grid of 4 px cells. Rules here, screens at the end.

use crate::art::{BALL, BOX, FISH, POT, RUN_BODY, RUN_COLLAR, RUN_LEGS, SMALL_HEART};
use crate::view::{INK, PANEL, RED, RIM, icon};
use cmf_wp2_ui::color::BLACK;
use cmf_wp2_ui::draw::rrect;
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

pub const COLS: i32 = 112;
pub const ROWS: i32 = 66;
const CELL: i32 = 4;
const AT: (i32, i32) = (9, 120);
/// The row of the ground line.
const GROUND: i32 = 62;
const CAT_W: i32 = 24;
const CAT_H: i32 = 14;
/// Heights and speeds are in 1/16 cells.
const SUB: i32 = 16;

pub const NAMES: [&str; 2] = ["Catch", "Jump"];
const HINTS: [&str; 2] = ["Turn the crown", "Tap to jump"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Nothing,
    Scored,
    /// a treat hit the floor
    Missed,
    Over,
}

struct Rng(u32);

impl Rng {
    fn below(&mut self, n: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as i32 % n.max(1)
    }
}

#[derive(Clone, Copy)]
struct Thing {
    x: i32,
    y: i32,
    kind: u8,
}

/// The best scores in the save: the low bytes first, which is all there was before 0.2.0.
pub const BEST: usize = 4;

pub fn encode(best: [u16; 2]) -> [u8; BEST] {
    let [[a, x], [b, y]] = best.map(u16::to_le_bytes);
    [a, b, x, y]
}

pub fn decode(b: &[u8]) -> [u16; 2] {
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    [0, 1].map(|i| u16::from_le_bytes([at(i), at(i + 2)]))
}

pub struct Game {
    /// 0 Catch, 1 Jump
    pub kind: usize,
    pub score: u16,
    pub lives: u8,
    pub over: bool,
    ticks: u32,
    rng: Rng,
    things: [Option<Thing>; 5],
    /// ticks (Catch) or 1/16 cells (Jump) until the next one
    wait: i32,
    last: i32,
    // Catch: where the cat is and is going
    x: i32,
    goal: i32,
    left: bool,
    // Jump: how high and how fast up; a tap just before the landing counts
    y: i32,
    up: i32,
    asked: i32,
}

// Catch
const X: (i32, i32) = (12, COLS - 12 - CAT_W);
/// Cells per click of the crown, and the most the cat runs in a tick.
const CLICK: i32 = 4;
const RUN: i32 = 3;
pub const LIVES: u8 = 3;
// Jump
const CAT_X: i32 = 22;
const LEAP: i32 = 50;
const FALL: i32 = 4;
const EARLY: i32 = 5;

impl Game {
    pub fn new(kind: usize, seed: u32) -> Game {
        let x = (X.0 + X.1) / 2;
        Game {
            kind,
            score: 0,
            lives: LIVES,
            over: false,
            ticks: 0,
            rng: Rng(seed | 1),
            things: [None; 5],
            wait: if kind == 0 { 15 } else { 30 * SUB },
            last: C / CELL,
            x,
            goal: x,
            left: false,
            y: 0,
            up: 0,
            asked: 0,
        }
    }

    pub fn crown(&mut self, d: i32) {
        // from where it is, if it was going the other way
        if (self.goal - self.x).signum() == -d.signum() {
            self.goal = self.x;
        }
        self.goal = (self.goal + d * CLICK).clamp(X.0, X.1);
    }

    /// A finger at `x` px.
    pub fn touch(&mut self, x: i32, down: bool) {
        if self.kind == 0 {
            self.goal = ((x - AT.0) / CELL - CAT_W / 2).clamp(X.0, X.1);
        } else if down {
            self.asked = EARLY;
        }
    }

    /// How well it went, 0..=10.
    pub fn grade(&self) -> i32 {
        (self.score as i32 / 2).min(10)
    }

    fn pace(&self, from: i32, to: i32, by: i32) -> i32 {
        from + (to - from) * (self.score as i32).min(by) / by
    }

    fn add(&mut self, t: Thing) {
        if let Some(free) = self.things.iter_mut().find(|t| t.is_none()) {
            *free = Some(t);
        }
    }

    pub fn step(&mut self) -> Step {
        if self.over {
            return Step::Nothing;
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.wait -= 1;
        if self.kind == 0 { self.step_catch() } else { self.step_jump() }
    }

    fn step_catch(&mut self) -> Step {
        let d = (self.goal - self.x).clamp(-RUN, RUN);
        self.x += d;
        if d != 0 {
            self.left = d < 0;
        }
        if self.wait <= 0 {
            self.wait = self.pace(46, 20, 40);
            // never further from the one before than the cat can run meanwhile
            let reach = 16 + self.wait;
            let x = (self.last + self.rng.below(2 * reach + 1) - reach).clamp(X.0 + 2, X.1 + CAT_W - 13);
            self.last = x;
            let kind = (self.lives < LIVES && self.rng.below(6) == 0) as u8;
            self.add(Thing { x, y: -6 * SUB, kind });
        }
        let speed = self.pace(11, 24, 40);
        let (cat, mut step) = (self.x, Step::Nothing);
        for slot in &mut self.things {
            let Some(t) = slot else { continue };
            t.y += speed;
            let y = t.y / SUB + 5;
            if y >= GROUND - CAT_H + 3 && y < GROUND - 3 && t.x + 9 > cat && t.x + 2 < cat + CAT_W {
                if t.kind == 1 {
                    self.lives = (self.lives + 1).min(LIVES);
                }
                self.score = self.score.saturating_add(1);
                (*slot, step) = (None, Step::Scored);
            } else if y >= GROUND {
                if t.kind == 0 {
                    self.lives -= 1;
                    step = Step::Missed;
                }
                *slot = None;
                if self.lives == 0 {
                    self.over = true;
                    return Step::Over;
                }
            }
        }
        step
    }

    fn step_jump(&mut self) -> Step {
        self.asked -= 1;
        if self.y == 0 && self.asked >= 0 {
            (self.up, self.asked) = (LEAP, 0);
        }
        if self.up != 0 || self.y > 0 {
            self.y = (self.y + self.up).max(0);
            self.up = if self.y == 0 { 0 } else { self.up - FALL };
        }
        let speed = self.pace(24, 40, 40);
        self.wait -= speed - 1;
        if self.wait <= 0 {
            // time to land and jump again, and a bit
            self.wait = speed * 38 + self.rng.below(50 * SUB);
            let kind = self.rng.below(3) as u8;
            self.add(Thing { x: COLS * SUB, y: 0, kind });
        }
        let (high, mut step) = (self.y / SUB, Step::Nothing);
        for slot in &mut self.things {
            let Some(t) = slot else { continue };
            let before = t.x / SUB;
            t.x -= speed;
            let x = t.x / SUB;
            // its paws and the middle of the thing: a brush is no crash
            if x + 7 > CAT_X + 6 && x + 1 < CAT_X + 18 && high < 6 {
                self.over = true;
                return Step::Over;
            }
            if x + 8 < CAT_X && before + 8 >= CAT_X {
                self.score = self.score.saturating_add(1);
                step = Step::Scored;
            }
            if x < -12 {
                *slot = None;
            }
        }
        step
    }

    /// Row `y` of the grid as two planes: ink, red; both = dim.
    fn row(&self, y: i32) -> (u128, u128) {
        let (mut ink, mut red) = (0u128, 0u128);
        let line = |art: &[u64], top: i32| if y >= top { art.get((y - top) as usize).copied().unwrap_or(0) } else { 0 };
        let flip = |r: u64| if self.left { r.reverse_bits() >> (64 - CAT_W) } else { r };
        let (cx, top) = if self.kind == 0 { (self.x, GROUND - CAT_H) } else { (CAT_X, GROUND - CAT_H - self.y / SUB) };
        let runs = if self.kind == 0 { self.x != self.goal } else { true };
        let legs = if self.y > 0 { 2 } else if runs { (self.ticks / 4 % 2) as usize } else { 0 };
        ink |= put(flip(line(&RUN_BODY, top) | line(&RUN_LEGS[legs], top + 12)), cx);
        let collar = put(flip(line(&RUN_COLLAR, top)), cx);
        (ink, red) = (ink & !collar, red | collar);
        for t in self.things.iter().flatten() {
            let (art, x, top, is_red): (&[u64], _, _, _) = match (self.kind, t.kind) {
                (0, 0) => (&FISH, t.x, t.y / SUB, true),
                (0, _) => (&SMALL_HEART, t.x, t.y / SUB, false),
                (_, 0) => (&BALL, t.x / SUB, GROUND - 8, true),
                (_, 1) => (&POT, t.x / SUB, GROUND - 9, false),
                _ => (&BOX, t.x / SUB, GROUND - 7, false),
            };
            let bits = put(line(art, top), x);
            if is_red { (ink, red) = (ink & !bits, red | bits) } else { (ink, red) = (ink | bits, red & !bits) }
        }
        let mut dim = 0u128;
        if y == GROUND {
            dim = !0;
        } else if y == GROUND + 2 {
            // pebbles that run by
            let by = if self.kind == 0 { 0 } else { self.ticks.wrapping_mul(self.pace(24, 40, 40) as u32) / SUB as u32 };
            for x in 0..COLS {
                let p = (x as u32).wrapping_add(by) % 28;
                dim |= ((p < 3 || p == 15) as u128) << x;
            }
        } else if let Some(&(x, _)) = [(20, 9), (88, 5), (63, 17), (34, 26), (96, 30)].iter().find(|s| s.1 == y) {
            dim = 1 << x;
        }
        dim &= !(ink | red) & ((1 << COLS) - 1);
        (ink | dim, red | dim)
    }
}

fn put(bits: u64, x: i32) -> u128 {
    match x {
        0..COLS => ((bits as u128) << x) & ((1 << COLS) - 1),
        -63..0 => (bits >> -x) as u128,
        _ => 0,
    }
}

/// What the screen shows of a game, so only what changed is painted.
pub struct Board {
    rows: [(u128, u128); ROWS as usize],
    head: Option<(u16, u8)>,
}

impl Board {
    pub const fn new() -> Board {
        Board { rows: [(0, 0); ROWS as usize], head: None }
    }

    /// The next `draw` starts from nothing.
    pub fn forget(&mut self) {
        self.head = None;
    }

    pub fn draw(&mut self, sf: &mut impl Surface, g: &Game) {
        if self.head.is_none() {
            sf.rect(0, 0, SIZE, SIZE, 0);
            self.rows = [(0, 0); ROWS as usize];
            font::centre(sf, C, 402, HINTS[g.kind], RIM.rgb565());
        }
        let head = (g.score, if g.kind == 0 { g.lives } else { 0 });
        if self.head.map(|h| h.0) != Some(head.0) {
            sf.rect(C - 60, 40, 120, 28, 0); // five digits
            number(sf, g.score, 40, 3, INK.rgb565());
        }
        if g.kind == 0 && self.head.map(|h| h.1) != Some(head.1) {
            for i in 0..LIVES {
                icon(sf, &SMALL_HEART, C - 38 + i as i32 * 28, 80, 3, if i < g.lives { RED } else { PANEL });
            }
        }
        self.head = Some(head);
        for y in 0..ROWS {
            let (new, old) = (g.row(y), &mut self.rows[y as usize]);
            let mut todo = (new.0 ^ old.0) | (new.1 ^ old.1);
            while todo != 0 {
                let x = todo.trailing_zeros();
                let kind = |i: u32| (new.0 >> i & 1, new.1 >> i & 1);
                let mut end = x + 1;
                while end < COLS as u32 && todo >> end & 1 == 1 && kind(end) == kind(x) {
                    end += 1;
                }
                let c = match kind(x) {
                    (0, 0) => BLACK,
                    (1, 0) => INK,
                    (0, _) => RED,
                    _ => RIM,
                };
                sf.rect(AT.0 + x as i32 * CELL, AT.1 + y * CELL, (end - x) as i32 * CELL, CELL, c.rgb565());
                todo &= !(((1u128 << (end - x)) - 1) << x);
            }
            *old = new;
        }
    }
}

fn number(sf: &mut impl Surface, n: u16, y: i32, scale: i32, c: u16) {
    let mut b = [0; 11];
    let s = text::int(n as i32, &mut b);
    text::big(sf, C - text::big_width(s, scale) / 2, y, s, scale, c);
}

/// After a round.
pub fn draw_over(sf: &mut impl Surface, g: &Game, best: u16, record: bool) {
    sf.rect(0, 0, SIZE, SIZE, 0);
    text::centre(sf, C, 96, if record { "New best!" } else { NAMES[g.kind] }, if record { RED } else { INK }.rgb565());
    number(sf, g.score, 150, 10, INK.rgb565());
    let mut b = [0; 11];
    let s = text::int(best as i32, &mut b);
    let x = C - (font::width("Best ") + font::width(s)) / 2;
    let x = font::draw(sf, x, 258, "Best ", RIM.rgb565());
    font::draw(sf, x, 258, s, RIM.rgb565());
    font::centre(sf, C, 326, "Tap to play again", INK.rgb565());
    font::centre(sf, C, 360, "Press the crown: back", RIM.rgb565());
}

const CARD: (i32, i32, i32, i32) = (68, 126, 330, 96);
const CARD_PITCH: i32 = 112;

/// The card a touch hits.
pub fn hit(x: i32, y: i32) -> Option<usize> {
    let i = (y - CARD.1).div_euclid(CARD_PITCH);
    ((CARD.0..CARD.0 + CARD.2).contains(&x) && (0..2).contains(&i)).then_some(i as usize)
}

/// Which game?
pub fn draw_menu(sf: &mut impl Surface, pick: usize, best: [u16; 2], all: bool) {
    if all {
        sf.rect(0, 0, SIZE, SIZE, 0);
        font::centre(sf, C, 76, "Let's play!", INK.rgb565());
        font::centre(sf, C, 366, "Tap or press to play", RIM.rgb565());
    }
    for (i, name) in NAMES.into_iter().enumerate() {
        let (x, y) = (CARD.0, CARD.1 + i as i32 * CARD_PITCH);
        rrect(sf, x, y, CARD.2, CARD.3, 28, if i == pick { RED } else { PANEL }, BLACK);
        if i == pick {
            rrect(sf, x + 2, y + 2, CARD.2 - 4, CARD.3 - 4, 26, PANEL, RED);
        }
        if i == 0 {
            icon(sf, &FISH, x + 32, y + 33, 5, RED);
        } else {
            icon(sf, &RUN_BODY, x + 24, y + 27, 3, INK);
            icon(sf, &RUN_COLLAR, x + 24, y + 27, 3, RED);
            icon(sf, &RUN_LEGS[2], x + 24, y + 63, 3, INK);
        }
        text::big(sf, x + 116, y + 24, name, 3, INK.rgb565());
        let mut b = [0; 11];
        let end = font::draw(sf, x + 116, y + 56, "Best ", RIM.rgb565());
        font::draw(sf, end, y + 56, text::int(best[i] as i32, &mut b), RIM.rgb565());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    /// Plays round `seed` as somebody quick would, up to `most` points.
    fn play(kind: usize, seed: u32, most: u16, mut each: impl FnMut(&Game)) -> Game {
        let mut g = Game::new(kind, seed.wrapping_mul(2_654_435_761));
        for _ in 0..30_000 {
            if kind == 0 {
                // under the lowest, a click of the crown a tick
                let low = g.things.iter().flatten().max_by_key(|t| t.y).copied();
                let d = low.map_or(0, |t| t.x - 6 - g.goal);
                if d.abs() > CLICK / 2 {
                    g.crown(d.signum());
                }
            } else if g.things.iter().flatten().any(|t| (0..14).contains(&(t.x / SUB - CAT_X - 17))) {
                g.touch(C, true);
            }
            g.step();
            each(&g);
            if g.over || g.score >= most {
                break;
            }
        }
        g
    }

    #[test]
    fn both_can_be_played_at_full_speed() {
        for seed in 1..40 {
            let g = play(0, seed, 80, |_| {});
            assert!(g.score >= 80, "catch {seed}: {}", g.score);
            let g = play(1, seed, 80, |_| {});
            assert!(g.score >= 80, "jump {seed}: {}", g.score);
        }
    }

    #[test]
    fn doing_nothing_loses() {
        for kind in 0..2 {
            let mut g = Game::new(kind, 7);
            let n = (0..5000).position(|_| g.step() == Step::Over).unwrap();
            assert!((30..900).contains(&n), "{kind}: {n} ticks");
            assert_eq!(g.step(), Step::Nothing);
        }
    }

    #[test]
    fn partial_is_full() {
        for kind in 0..2 {
            let (mut p, mut q) = (vec![0; (SIZE * SIZE) as usize], vec![0; (SIZE * SIZE) as usize]);
            let (mut board, mut n) = (Board::new(), 0);
            play(kind, 3, 12, |g| {
                board.draw(&mut Fb::new(&mut p), g);
                n += 1;
                if n % 7 == 0 {
                    Board::new().draw(&mut Fb::new(&mut q), g);
                    assert!(p == q, "tick {n}");
                }
            });
        }
    }

    #[test]
    fn scores_beyond_a_byte() {
        for kind in 0..2 {
            assert_eq!(play(kind, 5, 300, |_| {}).score, 300);
        }
        for best in [[0, 0], [255, 256], [300, 65_535]] {
            assert_eq!(decode(&encode(best)), best);
        }
        assert_eq!((decode(&[200, 7]), decode(&[])), ([200, 7], [0, 0]), "older saves");
    }

    /// Going from more digits to fewer, and in the round panel.
    #[test]
    fn big_scores_fit() {
        let (mut p, mut q) = (vec![0; (SIZE * SIZE) as usize], vec![0; (SIZE * SIZE) as usize]);
        let (mut g, mut board) = (Game::new(0, 1), Board::new());
        for score in [65_535, 1000, 7] {
            g.score = score;
            board.draw(&mut Fb::new(&mut p), &g);
            Board::new().draw(&mut Fb::new(&mut q), &g);
            assert!(p == q, "{score}");
        }
        g.score = 65_535;
        draw_over(&mut Fb::new(&mut p), &g, 65_535, true);
        for (i, c) in p.iter().enumerate() {
            let (x, y) = (i as i32 % SIZE - C, i as i32 / SIZE - C);
            assert!(*c == 0 || x * x + y * y < 230 * 230, "({x},{y})");
        }
    }

    #[test]
    fn menu() {
        assert_eq!((hit(233, 150), hit(233, 280), hit(233, 60), hit(10, 150)), (Some(0), Some(1), None, None));
        let (mut p, mut q) = (vec![0; (SIZE * SIZE) as usize], vec![0; (SIZE * SIZE) as usize]);
        draw_menu(&mut Fb::new(&mut p), 0, [65_535, 3], true);
        draw_menu(&mut Fb::new(&mut p), 1, [65_535, 3], false);
        draw_menu(&mut Fb::new(&mut q), 1, [65_535, 3], true);
        assert!(p == q);
    }
}
