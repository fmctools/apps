// Drawing. Every pixel of a changed area is composed from the whole scene and written once, so nothing is ever
// erased and drawn again. Only the changed areas are painted: the watch has one framebuffer and little time.

use crate::game::*;
use cmf_wp2_ui::motion::{angle, cos, isqrt, sin};
use cmf_wp2_ui::text::{big, int};
use cmf_wp2_ui::{Rgb, Surface};

const BG: Rgb = Rgb(0, 0, 0);
const TRACK: Rgb = Rgb(38, 38, 46);
const ORANGE: Rgb = Rgb(255, 92, 0);
const GREEN: Rgb = Rgb(70, 220, 110);
const WHITE: Rgb = Rgb(255, 255, 255);
const GREY: Rgb = Rgb(140, 140, 140);
const STEEL_C: Rgb = Rgb(90, 96, 112);
const RING_COLOURS: [Rgb; 4] = [Rgb(255, 92, 0), Rgb(255, 190, 40), Rgb(60, 200, 220), Rgb(170, 110, 255)];
const SPRITES: usize = MAX_BALLS + MAX_CAPS + LIVES as usize;
/// The score box in the middle.
const HUD_W: i32 = 80;
const HUD_H: i32 = 16;
const HUD_X: i32 = C - HUD_W / 2;
const HUD_Y: i32 = C - 16;

#[derive(Clone, Copy, PartialEq)]
struct Sprite {
    x: i32,
    y: i32,
    r: i32,
    c: Rgb,
    icon: Option<Bonus>,
}

/// Everything visible. Two equal scenes look the same.
#[derive(Clone, Copy, PartialEq)]
pub struct Scene {
    state: State,
    level: u32,
    score: u32,
    paddle: u16,
    span: i32,
    paddle_c: Rgb,
    shield: bool,
    bricks: [[u8; SECTORS]; 4],
    sprites: [Option<Sprite>; SPRITES],
}

pub fn scene(g: &Game) -> Scene {
    let mut sprites = [None; SPRITES];
    let mut n = 0;
    let mut add = |x, y, r, c, icon| {
        sprites[n] = Some(Sprite { x, y, r, c, icon });
        n += 1;
    };
    if g.state != State::Over {
        for i in 0..g.lives as i32 {
            add(C - (g.lives as i32 - 1) * 8 + i * 16, C + 14, 4, ORANGE, None);
        }
        for c in g.caps.iter().flatten() {
            let (x, y) = c.screen();
            let colour = match c.kind {
                Bonus::Shield => GREEN,
                Bonus::PaddleBalls => Rgb(255, 70, 150),
                Bonus::Split => Rgb(60, 130, 255),
            };
            add(x, y, CAP_R, colour, Some(c.kind));
        }
        for b in g.balls.iter().filter(|b| b.on) {
            let (x, y) = b.screen();
            add(x, y, BALL_R, WHITE, None);
        }
    }
    let shield = g.shield > 0;
    // the shield blinks between its two colours when it is about to run out
    let blink = g.shield < 100 && (g.shield / 10) % 2 == 0;
    Scene {
        state: g.state,
        level: g.level,
        score: g.score.min(99_999),
        paddle: g.paddle,
        span: g.span(),
        paddle_c: if shield && !blink { GREEN } else { ORANGE },
        shield,
        bricks: g.bricks,
        sprites,
    }
}

/// The score's pixels, one bit each.
struct Mask([u128; HUD_H as usize]);

impl Surface for Mask {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, _: u16) {
        for row in y.max(0)..(y + h).min(HUD_H) {
            for col in x.max(0)..(x + w).min(HUD_W) {
                self.0[row as usize] |= 1 << col;
            }
        }
    }
    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}

fn score_mask(score: u32) -> Mask {
    let mut m = Mask([0; HUD_H as usize]);
    let mut buf = [0u8; 11];
    let text = int(score as i32, &mut buf);
    big(&mut m, (HUD_W - text.len() as i32 * 16) / 2, 0, text, 2, 1);
    m
}

/// How much of the pixel is inside, 0..=8, for a signed distance in 1/8 px (positive = inside).
fn cover(d8: i32) -> i32 {
    (d8 + 4).clamp(0, 8)
}

fn mix(under: Rgb, over: Rgb, cov: i32) -> Rgb {
    under.mix(over, cov * 1024 / 8)
}

fn icon_bits(kind: Bonus) -> [u8; 8] {
    match kind {
        Bonus::Shield => [0x3C, 0x66, 0x06, 0x3C, 0x60, 0x66, 0x3C, 0x00],
        Bonus::PaddleBalls => [0x3E, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x06, 0x00],
        Bonus::Split => [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0x00],
    }
}

struct Painter<'a> {
    sc: &'a Scene,
    mask: Mask,
    /// The paddle's two end directions.
    ends: [(i32, i32); 2],
    /// Direction of every brick boundary, per ring.
    edges: [[(i16, i16); SECTORS]; 4],
}

impl<'a> Painter<'a> {
    fn new(sc: &'a Scene) -> Self {
        let a = sc.paddle.wrapping_sub((sc.span / 2) as u16);
        let b = a.wrapping_add(sc.span as u16);
        let edges = core::array::from_fn(|ring| {
            core::array::from_fn(|k| {
                let a = (k * 65536 / RINGS[ring].2) as u16;
                (cos(a) as i16, sin(a) as i16)
            })
        });
        Painter { sc, mask: score_mask(sc.score), ends: [(cos(a), sin(a)), (cos(b), sin(b))], edges }
    }

    fn scenery(&self, x: i32, y: i32) -> Rgb {
        let sc = self.sc;
        let (dx, dy) = (x - C, y - C);
        let q = dx * dx + dy * dy;
        if q >= (RAIL_R0 - 1) * (RAIL_R0 - 1) && q <= (RAIL_R1 + 1) * (RAIL_R1 + 1) {
            let d8 = isqrt(q * 64);
            let radial = cover(d8 - RAIL_R0 * 8).min(cover(RAIL_R1 * 8 - d8));
            let along = if sc.shield {
                8
            } else {
                let [u0, u1] = self.ends;
                let d0 = (u0.0 * dy - u0.1 * dx) >> 11;
                let d1 = (u1.1 * dx - u1.0 * dy) >> 11;
                cover(d0.min(d1))
            };
            return mix(BG, mix(TRACK, sc.paddle_c, along), radial);
        }
        if sc.state == State::Over {
            return BG;
        }
        if y >= HUD_Y && y < HUD_Y + HUD_H && x >= HUD_X && x < HUD_X + HUD_W {
            let on = self.mask.0[(y - HUD_Y) as usize] >> (x - HUD_X) & 1 != 0;
            return if on { WHITE } else { BG };
        }
        for (ring, &(r0, r1, n)) in RINGS.iter().enumerate() {
            if q < (r0 - 1) * (r0 - 1) || q > (r1 + 1) * (r1 + 1) {
                continue;
            }
            // signed distance from a sector boundary, 1/8 px (positive = clockwise of it)
            let past = |k: usize| {
                let (c, s) = self.edges[ring][k];
                (c as i32 * dy - s as i32 * dx) >> 11
            };
            // `angle` is coarse: settle the sector with the boundaries themselves
            let mut i = (angle(dx, dy) as usize * n) >> 16;
            if past(i) < 0 {
                i = (i + n - 1) % n;
            } else if past((i + 1) % n) > 0 {
                i = (i + 1) % n;
            }
            let hp = sc.bricks[ring][i];
            let d8 = isqrt(q * 64);
            if hp == 0 {
                return BG;
            }
            let radial = cover(d8 - r0 * 8).min(cover(r1 * 8 - d8));
            // a 4 px gap between neighbours
            let side = cover(past(i).min(-past((i + 1) % n)) - 16);
            let base = RING_COLOURS[ring];
            let colour = match hp {
                STEEL => STEEL_C,
                1 => base,
                // tougher bricks are paler
                2 => base.mix(WHITE, 420),
                _ => base.mix(WHITE, 720),
            };
            return mix(BG, colour, radial.min(side));
        }
        BG
    }

    /// Repaint the box `[x0, x1) × [y0, y1)`.
    fn paint(&self, s: &mut impl Surface, [x0, y0, x1, y1]: [i32; 4]) {
        let (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(SIZE), y1.min(SIZE));
        let mut near = [None; SPRITES];
        let mut n = 0;
        for sp in self.sc.sprites.iter().flatten() {
            if sp.x + sp.r + 1 >= x0 && sp.x - sp.r - 1 < x1 && sp.y + sp.r + 1 >= y0 && sp.y - sp.r - 1 < y1 {
                near[n] = Some(*sp);
                n += 1;
            }
        }
        let pixel = |x: i32, y: i32| {
            let mut c = self.scenery(x, y);
            for sp in near[..n].iter().flatten() {
                let (dx, dy) = (x - sp.x, y - sp.y);
                if dx.abs() > sp.r + 1 || dy.abs() > sp.r + 1 {
                    continue;
                }
                let cov = cover(sp.r * 8 - isqrt((dx * dx + dy * dy) * 64));
                if cov > 0 {
                    c = mix(c, sp.c, cov);
                    if let Some(kind) = sp.icon {
                        let (ix, iy) = (dx + 8, dy + 8);
                        if (0..16).contains(&ix) && (0..16).contains(&iy) && icon_bits(kind)[iy as usize / 2] >> (ix / 2) & 1 != 0 {
                            c = BG;
                        }
                    }
                }
            }
            c.rgb565()
        };
        for y in y0..y1 {
            let (mut from, mut c) = (x0, pixel(x0, y));
            for x in x0 + 1..x1 {
                let p = pixel(x, y);
                if p != c {
                    s.rect(from, y, x - from, 1, c);
                    (from, c) = (x, p);
                }
            }
            s.rect(from, y, x1 - from, 1, c);
        }
    }
}

/// Centred text, 16 px a letter at scale 2.
fn label(s: &mut impl Surface, y: i32, text: &str, scale: i32, c: Rgb) {
    big(s, C - text.len() as i32 * 4 * scale, y, text, scale, c.rgb565());
}

/// "WORD N" without a heap.
fn numbered(s: &mut impl Surface, y: i32, word: &str, n: u32, c: Rgb) {
    let mut digits = [0u8; 11];
    let d = int(n.min(9_999_999) as i32, &mut digits);
    let x = C - (word.len() + 1 + d.len()) as i32 * 8;
    big(s, x, y, word, 2, c.rgb565());
    big(s, x + (word.len() as i32 + 1) * 16, y, d, 2, c.rgb565());
}

fn words(s: &mut impl Surface, sc: &Scene, best: u32) {
    match sc.state {
        State::Ready => {
            if sc.level == 1 && sc.score == 0 {
                label(s, 68, "RING BREAKER", 2, WHITE);
            } else {
                numbered(s, 68, "LEVEL", sc.level, WHITE);
            }
            label(s, 370, "TAP TO START", 2, GREY);
        }
        State::Over => {
            label(s, 110, "GAME OVER", 2, GREY);
            let mut buf = [0u8; 11];
            label(s, C - 32, int(sc.score as i32, &mut buf), 6, WHITE);
            numbered(s, 290, "BEST", best, GREY);
            label(s, 330, "TAP TO RETRY", 2, WHITE);
        }
        State::Playing => {}
    }
}

fn around(x: i32, y: i32, r: i32) -> [i32; 4] {
    [x - r - 1, y - r - 1, x + r + 2, y + r + 2]
}

type Area = [i32; 4];

/// Boxes around a stretch of the rail, one per 8 degrees or so, so little more than the stretch gets painted.
fn arc_boxes(start: u16, sweep: i32, out: &mut Boxes) {
    let parts = sweep / 1500 + 1;
    for part in 0..parts {
        let mut b = [SIZE, SIZE, 0, 0];
        for k in 0..=1 {
            let a = start.wrapping_add((sweep * (part + k) / parts) as u16);
            for r in [RAIL_R0 - 1, RAIL_R1 + 1] {
                let (x, y) = (C + ((r * cos(a)) >> 14), C + ((r * sin(a)) >> 14));
                b = [b[0].min(x - 2), b[1].min(y - 2), b[2].max(x + 3), b[3].max(y + 3)];
            }
        }
        out.add(b);
    }
}

struct Boxes {
    list: [Area; 96],
    n: usize,
}

impl Boxes {
    fn add(&mut self, b: Area) {
        if self.n < self.list.len() {
            self.list[self.n] = b;
            self.n += 1;
        }
    }
}

/// The whole rail in one colour (the shield, or the bare track), row by row. Only its soft edges are worked out
/// pixel by pixel. `skip`: boxes that get painted afterwards anyway.
fn whole_rail(s: &mut impl Surface, p: &Painter, colour: Rgb, skip: &Boxes) {
    let solid = colour.rgb565();
    let (inner, outer) = ((RAIL_R0 + 1) * (RAIL_R0 + 1), (RAIL_R1 - 1) * (RAIL_R1 - 1));
    let (far, near) = (RAIL_R1 + 2, RAIL_R0 - 2);
    for y in C - far..=C + far {
        let dy = y - C;
        let xo = isqrt((far * far - dy * dy).max(0));
        let xi = isqrt((near * near - dy * dy).max(0));
        let spans = if xi > 0 { [(C - xo, C - xi), (C + xi, C + xo)] } else { [(C - xo, C + xo), (0, -1)] };
        for (x0, x1) in spans {
            let (mut from, mut c) = (x0, None);
            for x in x0..=x1 + 1 {
                let pixel = (x <= x1 && !skip.list[..skip.n].iter().any(|b| x >= b[0] && x < b[2] && y >= b[1] && y < b[3])).then(|| {
                    let q = (x - C) * (x - C) + dy * dy;
                    if q >= inner && q <= outer { solid } else { p.scenery(x, y).rgb565() }
                });
                if pixel != c {
                    if let Some(old) = c {
                        s.rect(from, y, x - from, 1, old);
                    }
                    (from, c) = (x, pixel);
                }
            }
        }
    }
}

const MIDDLE: Area = [C - 138, C - 138, C + 138, C + 138];

/// Draw `now` over a screen that holds `last` (None: nothing known).
pub fn draw(s: &mut impl Surface, now: &Scene, best: u32, last: Option<&Scene>) {
    let p = Painter::new(now);
    let Some(last) = last.filter(|l| (l.state == State::Over) == (now.state == State::Over)) else {
        p.paint(s, [0, 0, SIZE, SIZE]);
        words(s, now, best);
        return;
    };
    let mut todo = Boxes { list: [[0; 4]; 96], n: 0 };

    // the title and the hint come and go with the serve
    let retitle = (last.state, last.level) != (now.state, now.level);
    if retitle {
        todo.add([C - 100, 68, C + 100, 84]);
        todo.add([C - 98, 370, C + 98, 386]);
    }

    let changed = (0..4).flat_map(|r| (0..SECTORS).map(move |i| (r, i))).filter(|&(r, i)| last.bricks[r][i] != now.bricks[r][i]);
    if changed.clone().count() > 3 {
        todo.add(MIDDLE);
    } else {
        for (ring, i) in changed {
            let (r0, r1, n) = RINGS[ring];
            let mut b = [SIZE, SIZE, 0, 0];
            for k in 0..=4 {
                let a = ((i * 4 + k) * 65536 / (n * 4)) as u16;
                for r in [r0 - 1, r1 + 1] {
                    let (x, y) = (C + ((r * cos(a)) >> 14), C + ((r * sin(a)) >> 14));
                    b = [b[0].min(x - 2), b[1].min(y - 2), b[2].max(x + 3), b[3].max(y + 3)];
                }
            }
            todo.add(b);
        }
    }

    // the rail
    let start = |sc: &Scene| sc.paddle.wrapping_sub((sc.span / 2) as u16);
    let end = |sc: &Scene| start(sc).wrapping_add(sc.span as u16);
    let mut recolour = None;
    if now.shield {
        if !last.shield || last.paddle_c != now.paddle_c {
            recolour = Some(now.paddle_c);
        }
    } else if last.shield {
        recolour = Some(TRACK);
        arc_boxes(start(now), now.span, &mut todo);
    } else if (last.paddle, last.span) != (now.paddle, now.span) {
        // only what the two ends swept over has changed
        for (a, b) in [(start(last), start(now)), (end(last), end(now))] {
            let d = diff(b, a);
            if d.abs() < now.span / 2 {
                let from = if d < 0 { b } else { a };
                arc_boxes(from.wrapping_sub(400), d.abs() + 800, &mut todo);
            } else {
                arc_boxes(a.wrapping_sub(400), 800, &mut todo);
                arc_boxes(start(last), last.span, &mut todo);
                arc_boxes(start(now), now.span, &mut todo);
            }
        }
    }

    if last.score != now.score {
        todo.add([HUD_X, HUD_Y, HUD_X + HUD_W, HUD_Y + HUD_H]);
    }

    // balls, capsules, lives: where each was and is now, as one box when they overlap
    for k in 0..SPRITES {
        let (old, new) = (last.sprites[k], now.sprites[k]);
        if old == new && recolour.is_none() {
            continue;
        }
        match (old.map(|o| around(o.x, o.y, o.r)), new.map(|o| around(o.x, o.y, o.r))) {
            (Some(a), Some(b)) if a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] => {
                todo.add([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
            }
            (a, b) => {
                for one in [a, b].into_iter().flatten() {
                    todo.add(one);
                }
            }
        }
    }

    if let Some(colour) = recolour {
        whole_rail(s, &p, colour, &todo);
    }
    for k in 0..todo.n {
        p.paint(s, todo.list[k]);
    }
    if retitle {
        words(s, now, best);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    const N: usize = (SIZE * SIZE) as usize;

    fn fresh(g: &Game) -> Vec<u16> {
        let mut px = vec![0x1234u16; N];
        draw(&mut Fb::new(&mut px), &scene(g), 500, None);
        px
    }

    fn shot(name: &str, px: &[u16]) {
        let Ok(dir) = std::env::var("SHOTS") else { return };
        let mut out = format!("P6 {SIZE} {SIZE} 255\n").into_bytes();
        for (i, &p) in px.iter().enumerate() {
            let (dx, dy) = (i as i32 % SIZE - C, i as i32 / SIZE - C);
            let p = if dx * dx + dy * dy > C * C { 0 } else { p };
            out.extend([((p >> 11) << 3) as u8, (((p >> 5) & 63) << 2) as u8, ((p & 31) << 3) as u8]);
        }
        std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
    }

    /// Painting only the changes over an older frame must match a full redraw.
    #[test]
    fn double_buffered_frames_match_full_redraws() {
        let mut g = Game::new(42);
        let mut bufs = [vec![0x1234u16; N], vec![0x4321u16; N]];
        let mut held: [Option<Scene>; 2] = [None, None];
        for t in 0usize..2400 {
            if t > 10 {
                g.launch();
            }
            if t < 1800 {
                if let Some(b) = g.balls.iter().find(|b| b.on && b.dist() > 150) {
                    g.aim_at = b.angle().wrapping_add((t % 3000) as u16);
                    g.paddle = g.aim_at;
                }
            }
            if t % 97 == 13 {
                g.crown(2);
            }
            if t == 300 {
                g.apply(Bonus::PaddleBalls);
                g.apply(Bonus::Split);
            }
            if t == 500 {
                g.apply(Bonus::Shield);
            }
            g.step();
            let k = t % 2;
            let sc = scene(&g);
            draw(&mut Fb::new(&mut bufs[k]), &sc, 500, held[k].as_ref());
            held[k] = Some(sc);
            if t % 11 == 0 || (295..320).contains(&t) {
                let want = fresh(&g);
                let bad = bufs[k].iter().zip(&want).position(|(a, b)| a != b).map(|i| (i as i32 % SIZE, i as i32 / SIZE));
                assert_eq!(bad, None, "tick {t}");
            }
        }
    }

    #[test]
    fn screenshots() {
        let mut g = Game::new(9);
        shot("ready", &fresh(&g));
        g.launch();
        g.score = 340;
        g.apply(Bonus::PaddleBalls);
        for _ in 0..45 {
            g.step();
        }
        g.apply(Bonus::Split);
        for _ in 0..12 {
            g.step();
        }
        for (k, (at, kind)) in [(3000u16, Bonus::Shield), (30000, Bonus::Split), (44000, Bonus::PaddleBalls)].into_iter().enumerate() {
            g.caps[k] = Some(Capsule { at, r: 165 * Q, kind });
        }
        shot("playing", &fresh(&g));
        g.shield = 300;
        shot("shield", &fresh(&g));
        for level in 1..=LEVELS {
            let mut l = Game::new(1);
            l.level = level;
            l.build();
            shot(&format!("level{level}"), &fresh(&l));
        }
        (g.state, g.shield) = (State::Over, 0);
        shot("over", &fresh(&g));
    }
}

