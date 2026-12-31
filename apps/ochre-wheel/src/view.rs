//! The screens. The ground is the panel's own black; the ring is at the rim, the bowl in the middle. There is one
//! buffer, so a frame of a round repaints only what changed: the wedges of the ring a turn swept, a drop's old and
//! new place, the bowl's rim when the clock moved a step, the numbers in it when they changed. Each such frame
//! comes out the same as painting the whole screen again; the tests compare them pixel for pixel.
//!
//! Buttons and labels are kept thin and all sit here (`pill`, `chip`).

use crate::game::{Hit, MAX_COLORS, MAX_DROPS, MIN_COLORS, Model, ROUND_MS, Screen, drop_angle, worth};
use crate::line::Line;
use crate::ring::{self, R0, R1};
use cmf_wp2_ui::color::{BLACK, Rgb};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, geom, text};

/// Earth pigments, in the order the ring carries them: red ochre, yellow ochre, kaolin, green earth, azurite,
/// manganese violet.
pub const PIGMENTS: [Rgb; MAX_COLORS as usize] = [Rgb(196, 84, 48), Rgb(222, 164, 58), Rgb(236, 228, 210), Rgb(104, 146, 104), Rgb(52, 118, 204), Rgb(146, 88, 172)];
const YELLOW_OCHRE: Rgb = PIGMENTS[1];
const KAOLIN: Rgb = PIGMENTS[2];
/// A drop that landed on the wrong color, and the bowl's rim while it lies there.
const ASH: Rgb = Rgb(104, 100, 94);
/// The part of the bowl's rim the clock has used up.
const STONE: Rgb = Rgb(52, 49, 44);
const CHIP: Rgb = Rgb(58, 56, 52);
const QUIET: Rgb = Rgb(160, 154, 142);

/// The bowl: dark inside to `BOWL_R`, its rim out to `RIM_R`.
const BOWL_R: i32 = 34;
const RIM_R: i32 = 40;
/// The clock on the rim moves in this many steps.
const CLOCK_STEPS: u32 = 60;
/// A drop's shape fits in a circle of this radius.
const DROP_REACH: i32 = 12;
/// A drop's center goes from here to here, in px from the middle: clear of the bowl and of the ring.
const DROP_FROM: i32 = RIM_R + DROP_REACH + 1;
const DROP_TO: i32 = R0 - DROP_REACH - 3;
/// The marks ride the middle of the band.
const MARK_R: i32 = (R0 + R1) / 2;

/// A button, centered across the screen.
#[derive(Clone, Copy)]
struct Pill {
    y: i32,
    w: i32,
    h: i32,
}

impl Pill {
    fn holds(&self, x: i32, y: i32) -> bool {
        (x - C).abs() <= self.w / 2 && (self.y..self.y + self.h).contains(&y)
    }
}

const START: Pill = Pill { y: 286, w: 180, h: 52 };
const RESUME: Pill = START;
const AGAIN: Pill = Pill { y: 214, w: 200, h: 52 };
const CHANGE: Pill = Pill { y: 280, w: 180, h: 44 };

const TITLE_Y: i32 = 64;
const BEST_Y: i32 = 94;
const CROWN_Y: i32 = 346;
const PAUSED_Y: i32 = 124;

/// The ring sizes on the start screen: three chips and the word they count.
const CHIP_Y: i32 = 126;
const CHIP_W: i32 = 52;
const CHIP_H: i32 = 44;
const CHIP_GAP: i32 = 8;
const CHIPS: i32 = (MAX_COLORS - MIN_COLORS + 1) as i32;
const CHIP_WORD: &str = "colors";

fn chips_left() -> i32 {
    C - (CHIPS * CHIP_W + (CHIPS - 1) * CHIP_GAP + 12 + font::width(CHIP_WORD)) / 2
}

fn chip_x(colors: u8) -> i32 {
    chips_left() + i32::from(colors - MIN_COLORS) * (CHIP_W + CHIP_GAP)
}

/// The result: the round's score in large digits.
const HEAD_Y: i32 = 62;
const SCORE_Y: i32 = 92;
const SCORE_SCALE: i32 = 6;
const WAS_Y: i32 = 150;
const CAUGHT_Y: i32 = 178;

/// What a tap at (x, y) lands on.
pub fn hit(x: i32, y: i32, m: &Model) -> Hit {
    match m.screen {
        Screen::Start if START.holds(x, y) => Hit::Start,
        Screen::Start if (CHIP_Y..CHIP_Y + CHIP_H).contains(&y) => {
            (MIN_COLORS..=MAX_COLORS).find(|&n| (chip_x(n)..chip_x(n) + CHIP_W).contains(&x)).map_or(Hit::Nothing, Hit::Colors)
        }
        Screen::Over if AGAIN.holds(x, y) => Hit::Again,
        Screen::Over if CHANGE.holds(x, y) => Hit::Change,
        Screen::Paused if RESUME.holds(x, y) => Hit::Resume,
        _ => Hit::Nothing,
    }
}

fn pill(s: &mut impl Surface, p: Pill, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - p.w / 2, p.y, p.w, p.h, p.h / 2, fill, BLACK);
    font::centre(s, C, p.y + (p.h - font::HEIGHT) / 2, label, ink.rgb565());
}

fn chip(s: &mut impl Surface, colors: u8, chosen: bool) {
    let (fill, ink) = if chosen { (KAOLIN, BLACK) } else { (CHIP, KAOLIN) };
    let x = chip_x(colors);
    draw::rrect(s, x, CHIP_Y, CHIP_W, CHIP_H, 10, fill, BLACK);
    let mut label = Line::<4>::new();
    label.num(u32::from(colors));
    font::centre(s, x + CHIP_W / 2, CHIP_Y + (CHIP_H - font::HEIGHT) / 2, label.as_str(), ink.rgb565());
}

/// A color's own shape, so the game does not hang on telling hues apart: disc, square, triangle, diamond, cross,
/// hollow ring. Drawn upright around (x, y) in `c`; soft edges blend into `bg`. Drawing it again in the ground's
/// color takes it away exactly.
pub fn shape(s: &mut impl Surface, color: u8, x: i32, y: i32, c: Rgb, bg: Rgb) {
    let ink = c.rgb565();
    match color {
        0 => draw::disc(s, x, y, 9, c, bg),
        1 => s.rect(x - 8, y - 8, 17, 17, ink),
        2 => {
            for row in 0..17 {
                let half = row / 2;
                s.rect(x - half, y - 8 + row, 2 * half + 1, 1, ink);
            }
        }
        3 => {
            for row in -10i32..=10 {
                let half = 10 - row.abs();
                s.rect(x - half, y + row, 2 * half + 1, 1, ink);
            }
        }
        4 => {
            s.rect(x - 3, y - 9, 7, 19, ink);
            s.rect(x - 9, y - 3, 6, 7, ink);
            s.rect(x + 4, y - 3, 6, 7, ink);
        }
        _ => draw::ring(s, x, y, 5, 9, c, bg),
    }
}

/// A drop on screen: its color, where, and whether it is the gray one of a wrong landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sprite {
    color: u8,
    at: (i32, i32),
    ash: bool,
}

/// What was on screen after the last frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    screen: Screen,
    colors: u8,
    angle: u16,
    sprites: [Option<Sprite>; MAX_DROPS],
    score: u32,
    worth: u32,
    clock: u32,
    stumbling: bool,
    best: u32,
    best_before: u32,
    landed: (u32, u32),
}

fn clock_step(m: &Model) -> u32 {
    if m.screen == Screen::Start { CLOCK_STEPS } else { ((ROUND_MS - m.elapsed.min(ROUND_MS)) * CLOCK_STEPS).div_ceil(ROUND_MS) }
}

fn seen(m: &Model) -> Seen {
    let n = m.colors;
    let sprite = |d: &crate::game::Drop| Sprite { color: d.color, at: geom::polar(DROP_FROM + (DROP_TO - DROP_FROM) * d.way() / 1024, drop_angle(n, d.dir)), ash: d.missed };
    Seen {
        screen: m.screen,
        colors: n,
        angle: m.ring_angle(),
        sprites: m.drops.map(|d| d.as_ref().map(sprite)),
        score: m.score,
        worth: worth(m.streak + 1),
        clock: clock_step(m),
        stumbling: m.stumbling(),
        best: m.best_now(),
        best_before: m.best_before,
        landed: (m.caught, m.missed),
    }
}

fn palette(colors: u8) -> &'static [Rgb] {
    &PIGMENTS[..usize::from(colors.clamp(MIN_COLORS, MAX_COLORS))]
}

/// Each segment's mark, in the ground's black on its pigment.
fn marks(s: &mut impl Surface, v: &Seen) {
    let colors = palette(v.colors);
    for (i, pigment) in colors.iter().enumerate() {
        let (x, y) = geom::polar(MARK_R, ring::middle(v.angle, i, colors.len()));
        shape(s, i as u8, x, y, BLACK, *pigment);
    }
}

fn sprite(s: &mut impl Surface, d: &Sprite) {
    let c = if d.ash { ASH } else { PIGMENTS[usize::from(d.color)] };
    shape(s, d.color, d.at.0, d.at.1, c, BLACK);
}

/// The bowl's rim: what is left of the round, clockwise from the top.
fn rim(s: &mut impl Surface, v: &Seen) {
    let on = if v.stumbling { ASH } else { KAOLIN };
    draw::arc(s, C, C, BOWL_R, RIM_R, 49152, v.clock * 65536 / CLOCK_STEPS, on, Some(STONE), BLACK);
}

/// The score and what the next catch is worth, in the bowl.
fn numbers(s: &mut impl Surface, v: &Seen) {
    s.rect(C - 20, C - 25, 40, 49, 0);
    let mut line = Line::<8>::new();
    line.num(v.score.min(999));
    font::centre(s, C, C - 23, line.as_str(), KAOLIN.rgb565());
    let mut line = Line::<8>::new();
    line.push("x").num(v.worth);
    font::centre(s, C, C + 2, line.as_str(), YELLOW_OCHRE.rgb565());
}

fn words<const N: usize>(s: &mut impl Surface, y: i32, c: Rgb, build: impl FnOnce(&mut Line<N>)) {
    let mut line = Line::<N>::new();
    build(&mut line);
    font::centre(s, C, y, line.as_str(), c.rgb565());
}

/// The whole screen.
fn full(s: &mut impl Surface, m: &Model, v: &Seen) {
    s.rect(0, 0, SIZE, SIZE, 0);
    ring::draw(s, v.angle, palette(v.colors), None);
    marks(s, v);
    match v.screen {
        Screen::Start => {
            font::centre(s, C, TITLE_Y, "Ochre Wheel", YELLOW_OCHRE.rgb565());
            words::<16>(s, BEST_Y, KAOLIN, |l| {
                l.push("Best ").num(v.best);
            });
            for n in MIN_COLORS..=MAX_COLORS {
                chip(s, n, n == v.colors);
            }
            font::draw(s, chip_x(MAX_COLORS) + CHIP_W + 12, CHIP_Y + (CHIP_H - font::HEIGHT) / 2, CHIP_WORD, QUIET.rgb565());
            rim(s, v);
            pill(s, START, "Start", YELLOW_OCHRE, BLACK);
            font::centre(s, C, CROWN_Y, "The crown spins the ring", QUIET.rgb565());
        }
        Screen::Playing | Screen::Paused => {
            rim(s, v);
            numbers(s, v);
            for d in v.sprites.iter().flatten() {
                sprite(s, d);
            }
            if v.screen == Screen::Paused {
                let w = font::width("Paused") + 24;
                s.rect(C - w / 2, PAUSED_Y - 6, w, font::HEIGHT + 12, 0);
                font::centre(s, C, PAUSED_Y, "Paused", KAOLIN.rgb565());
                s.rect(C - RESUME.w / 2 - 6, RESUME.y - 6, RESUME.w + 12, RESUME.h + 12, 0);
                pill(s, RESUME, "Resume", YELLOW_OCHRE, BLACK);
            }
        }
        Screen::Over => {
            let new_best = m.new_best();
            let (head, ink) = if new_best { ("New best", YELLOW_OCHRE) } else { ("Round over", QUIET) };
            font::centre(s, C, HEAD_Y, head, ink.rgb565());
            let mut digits = [0u8; 11];
            let score = text::int(v.score.min(9999) as i32, &mut digits);
            let ink = if new_best { YELLOW_OCHRE } else { KAOLIN };
            text::big(s, C - text::big_width(score, SCORE_SCALE) / 2, SCORE_Y, score, SCORE_SCALE, ink.rgb565());
            words::<24>(s, WAS_Y, QUIET, |l| {
                l.push(if new_best { "Best was " } else { "Best " }).num(v.best_before);
            });
            words::<24>(s, CAUGHT_Y, KAOLIN, |l| {
                l.push("Caught ").num(v.landed.0).push(" of ").num(v.landed.0 + v.landed.1);
            });
            pill(s, AGAIN, "Play again", YELLOW_OCHRE, BLACK);
            pill(s, CHANGE, "Change ring", CHIP, KAOLIN);
        }
    }
}

/// Draws the frame for `m` over what `last` says is on screen (`None`: nothing known, all of it is drawn) and
/// returns what is on screen now. The caller shows it.
pub fn frame(s: &mut impl Surface, m: &Model, last: Option<Seen>) -> Seen {
    let now = seen(m);
    let same_screen = |l: &Seen| {
        (l.screen, l.colors) == (now.screen, now.colors) && (now.screen == Screen::Playing || Seen { angle: now.angle, ..*l } == now)
    };
    let Some(last) = last.filter(same_screen) else {
        full(s, m, &now);
        return now;
    };
    if last.angle != now.angle {
        ring::draw(s, now.angle, palette(now.colors), Some(last.angle));
        marks(s, &now);
    }
    if now.screen != Screen::Playing {
        return now;
    }
    for (old, new) in last.sprites.iter().zip(&now.sprites) {
        if let (Some(old), true) = (old, old != new) {
            shape(s, old.color, old.at.0, old.at.1, BLACK, BLACK);
        }
    }
    for (old, new) in last.sprites.iter().zip(&now.sprites) {
        if let (Some(new), true) = (new, old != new) {
            sprite(s, new);
        }
    }
    if (last.clock, last.stumbling) != (now.clock, now.stumbling) {
        rim(s, &now);
    }
    if (last.score, last.worth) != (now.score, now.worth) {
        numbers(s, &now);
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Drop, detents_to_catch};
    use cmf_wp2_ui::{Count, Fb};

    const N: usize = (SIZE * SIZE) as usize;

    fn fresh(m: &Model) -> Vec<u16> {
        let mut px = vec![0x1234u16; N];
        frame(&mut Fb::new(&mut px), m, None);
        px
    }

    fn first_diff(a: &[u16], b: &[u16]) -> Option<(i32, i32)> {
        a.iter().zip(b).position(|(x, y)| x != y).map(|i| (i as i32 % SIZE, i as i32 / SIZE))
    }

    fn started(colors: u8, seed: u32) -> Model {
        let mut m = Model::new();
        m.seed(seed);
        m.tap(Hit::Colors(colors), 0);
        assert!(m.tap(Hit::Start, 0));
        m
    }

    /// Every screen there is, by name.
    fn screens() -> Vec<(String, Model)> {
        let mut out = Vec::new();
        for colors in MIN_COLORS..=MAX_COLORS {
            let mut m = Model::new();
            m.tap(Hit::Colors(colors), 0);
            m.best = [999_999; 3];
            out.push((format!("start {colors}"), m));
            let mut m = started(colors, 7);
            let mut now = 0;
            while m.elapsed < 14_000 {
                now += 33;
                m.advance(now);
            }
            // a drop on every line there is, some of them gray
            for (i, slot) in m.drops.iter_mut().enumerate() {
                *slot = Some(Drop { color: (i as u8) % colors, dir: 5 * i as u8 + 2, age: 600 * i as u32, travel: 2000, missed: i == 4 });
            }
            m.score = 888;
            out.push((format!("playing {colors}"), m));
            m.pause();
            out.push((format!("paused {colors}"), m));
            let mut m = started(colors, 7);
            m.score = 8888;
            m.caught = 88;
            m.missed = 88;
            while m.screen == Screen::Playing {
                now += 100;
                m.advance(now);
            }
            out.push((format!("new best {colors}"), m));
            m.best_before = 99_999;
            out.push((format!("round over {colors}"), m));
        }
        out
    }

    #[test]
    fn every_screen_stays_on_the_round_panel_and_only_the_ring_is_at_the_top() {
        for (name, m) in screens() {
            let mut px = vec![0u16; N];
            frame(&mut Fb::new(&mut px), &m, None);
            // the ring alone, to tell it from the rest
            let mut rim_only = vec![0u16; N];
            let v = seen(&m);
            let mut fb = Fb::new(&mut rim_only);
            ring::draw(&mut fb, v.angle, palette(v.colors), None);
            marks(&mut fb, &v);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let i = (y * SIZE + x) as usize;
                    assert!(px[i] == 0 || geom::inside(x, y), "{name}: outside at {x},{y}");
                    if px[i] != rim_only[i] {
                        // text, buttons, the bowl and the drops: inside the ring, so well under the status bar
                        let (dx, dy) = (2 * (x - C) + 1, 2 * (y - C) + 1);
                        assert!(dx * dx + dy * dy < (2 * (R0 - 1)).pow(2), "{name}: {x},{y} touches the ring");
                        assert!(y > 32, "{name}: {x},{y} under the status bar");
                    }
                }
            }
        }
    }

    #[test]
    fn buttons_are_hit_where_they_are_drawn() {
        let on = |m: &Model, p: Pill, want: Hit| {
            for (x, y) in [(C, p.y + p.h / 2), (C - p.w / 2, p.y), (C + p.w / 2, p.y + p.h - 1)] {
                assert_eq!(hit(x, y, m), want);
            }
            for (x, y) in [(C, p.y - 1), (C, p.y + p.h), (C - p.w / 2 - 1, p.y + 5), (C + p.w / 2 + 1, p.y + 5)] {
                assert_ne!(hit(x, y, m), want, "{x},{y}");
            }
            // every pixel the button paints is the button
            let mut px = vec![0u16; N];
            pill(&mut Fb::new(&mut px), p, "", YELLOW_OCHRE, BLACK);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    assert!(px[(y * SIZE + x) as usize] == 0 || hit(x, y, m) == want, "{x},{y}");
                }
            }
            assert!(p.h >= 44);
        };
        let mut m = Model::new();
        on(&m, START, Hit::Start);
        for n in MIN_COLORS..=MAX_COLORS {
            let mut px = vec![0u16; N];
            chip(&mut Fb::new(&mut px), n, true);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    assert_eq!(px[(y * SIZE + x) as usize] != 0 && hit(x, y, &m) != Hit::Colors(n), false, "{n}: {x},{y}");
                }
            }
            assert_eq!(hit(chip_x(n), CHIP_Y, &m), Hit::Colors(n));
            assert_eq!(hit(chip_x(n) + CHIP_W - 1, CHIP_Y + CHIP_H - 1, &m), Hit::Colors(n));
            assert_eq!(hit(chip_x(n) + CHIP_W, CHIP_Y + 5, &m), Hit::Nothing);
            assert_eq!(hit(chip_x(n) + 5, CHIP_Y - 1, &m), Hit::Nothing);
        }
        assert!(CHIP_W >= 44 && CHIP_H >= 44);
        // nothing else on the start screen acts: the title, the bowl, the ring, the line about the crown
        for (x, y) in [(C, TITLE_Y + 8), (C, C), (C, 20), (20, 150), (C, CROWN_Y + 8), (chip_x(MAX_COLORS) + CHIP_W + 30, CHIP_Y + 20)] {
            assert_eq!(hit(x, y, &m), Hit::Nothing, "{x},{y}");
        }
        m.screen = Screen::Over;
        on(&m, AGAIN, Hit::Again);
        on(&m, CHANGE, Hit::Change);
        assert!(AGAIN.y + AGAIN.h < CHANGE.y);
        assert_eq!(hit(C, START.y + START.h - 2, &m), Hit::Nothing);
        m.screen = Screen::Paused;
        on(&m, RESUME, Hit::Resume);
        assert_eq!(hit(C, AGAIN.y + 4, &m), Hit::Nothing);
        // a round has nothing to tap
        m.screen = Screen::Playing;
        for y in (0..SIZE).step_by(6) {
            for x in (0..SIZE).step_by(6) {
                assert_eq!(hit(x, y, &m), Hit::Nothing);
            }
        }
    }

    #[test]
    fn shapes_differ_and_wipe_clean() {
        let mut drawn: Vec<Vec<u16>> = Vec::new();
        for color in 0..MAX_COLORS {
            let mut px = vec![0u16; N];
            let mut fb = Fb::new(&mut px);
            shape(&mut fb, color, 100, 100, PIGMENTS[usize::from(color)], BLACK);
            let mut lit = 0;
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if fb.at(x, y) != 0 {
                        lit += 1;
                        assert!((x - 100).pow(2) + (y - 100).pow(2) <= DROP_REACH * DROP_REACH, "{color}: {x},{y}");
                    }
                }
            }
            assert!(lit >= 100, "{color}: {lit} px");
            // as a mask: the shapes tell the colors apart with no color at all
            let mask: Vec<u16> = px.iter().map(|&p| u16::from(p != 0)).collect();
            for (other, seen) in drawn.iter().enumerate() {
                let differ = mask.iter().zip(seen).filter(|(a, b)| a != b).count();
                assert!(differ >= 40, "{color} and {other} differ in {differ} px");
            }
            drawn.push(mask);
            shape(&mut Fb::new(&mut px), color, 100, 100, BLACK, BLACK);
            assert!(px.iter().all(|&p| p == 0), "{color} leaves pixels behind");
        }
    }

    #[test]
    fn each_segment_carries_the_mark_of_its_drops() {
        for colors in MIN_COLORS..=MAX_COLORS {
            let mut m = Model::new();
            m.tap(Hit::Colors(colors), 0);
            let v = seen(&m);
            let px = fresh(&m);
            for i in 0..colors {
                let (x, y) = geom::polar(MARK_R, ring::middle(v.angle, usize::from(i), usize::from(colors)));
                let mut want = vec![0u16; N];
                let mut fb = Fb::new(&mut want);
                fb.rect(x - 14, y - 14, 29, 29, PIGMENTS[usize::from(i)].rgb565());
                shape(&mut fb, i, x, y, BLACK, PIGMENTS[usize::from(i)]);
                for yy in y - DROP_REACH..=y + DROP_REACH {
                    for xx in (x - DROP_REACH..=x + DROP_REACH).filter(|xx| (xx - x).pow(2) + (yy - y).pow(2) <= DROP_REACH * DROP_REACH) {
                        assert_eq!(px[(yy * SIZE + xx) as usize], want[(yy * SIZE + xx) as usize], "{colors} colors, mark {i} at {xx},{yy}");
                    }
                }
            }
        }
    }

    /// Plays a round frame by frame, drawing each over the last, and checks every frame against a full redraw.
    /// `skill`: of 8 drops, how many the hand goes for.
    fn check_round(colors: u8, seed: u32, skill: u32) -> (Model, u32) {
        let mut m = started(colors, seed);
        let mut px = vec![0u16; N];
        let mut last = Some(frame(&mut Fb::new(&mut px), &m, None));
        let (mut now, mut most, mut turn_at) = (0, 0, 0);
        while m.screen == Screen::Playing {
            let next = m.drops.iter().flatten().filter(|d| !d.missed).min_by_key(|d| d.travel - d.age.min(d.travel)).copied();
            if let Some(d) = next.filter(|d| u32::from(d.dir) % 8 < skill) {
                let need = detents_to_catch(colors, m.rot, d.color, d.dir);
                if need != 0 && now >= turn_at {
                    m.crown(need.signum());
                    turn_at = now + 125;
                }
            }
            now += 33;
            m.advance(now);
            let mut fb = Fb::new(&mut px);
            last = Some(frame(&mut fb, &m, last));
            if m.screen == Screen::Playing {
                most = most.max(fb.rects);
            }
            if now % 5 == 0 || m.screen != Screen::Playing {
                assert_eq!(first_diff(&px, &fresh(&m)), None, "{colors} colors, seed {seed}, at {now} ms");
            }
        }
        (m, most)
    }

    #[test]
    fn frames_of_a_round_match_full_redraws() {
        for (colors, seed, skill) in [(4, 3, 8), (5, 11, 5), (6, 42, 3)] {
            let (m, _) = check_round(colors, seed, skill);
            assert!(m.caught >= 5, "{colors}: caught {}", m.caught);
            assert!(skill == 8 || m.missed >= 3, "{colors}: missed {}", m.missed);
            assert_eq!(m.screen, Screen::Over);
        }
    }

    #[test]
    fn a_frame_of_a_round_costs_less_than_the_whole_screen() {
        for colors in MIN_COLORS..=MAX_COLORS {
            let mut whole = Count::default();
            frame(&mut whole, &started(colors, 1), None);
            // the costliest frame of a round played hard: the first frame of a detent, with drops and the bowl
            let (_, most) = check_round(colors, 5, 8);
            assert!(most < whole.rects && most < 3600, "{colors} colors: {most} of {}", whole.rects);
            // a frame with only drops moving
            let mut m = started(colors, 1);
            let mut now = 0;
            while m.drops.iter().flatten().count() < 2 {
                now += 33;
                m.advance(now);
            }
            let last = frame(&mut Count::default(), &m, None);
            m.advance(now + 33);
            let mut quiet = Count::default();
            frame(&mut quiet, &m, Some(last));
            assert!(quiet.rects > 0 && quiet.rects < 400, "{colors} colors: {}", quiet.rects);
        }
    }

    // `cargo test -p ochre-wheel frame_costs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn frame_costs() {
        for colors in MIN_COLORS..=MAX_COLORS {
            let mut whole = Count::default();
            frame(&mut whole, &started(colors, 1), None);
            let (_, most) = check_round(colors, 5, 8);
            println!("{colors} colors: whole screen {} rects, costliest frame of a round {most}", whole.rects);
        }
    }

    #[test]
    fn the_crown_on_a_still_screen_repaints_only_the_ring() {
        for screen in [Screen::Start, Screen::Over] {
            let mut m = Model::new();
            m.screen = screen;
            m.advance(1000);
            let mut px = vec![0u16; N];
            let mut last = frame(&mut Fb::new(&mut px), &m, None);
            let mut whole = Count::default();
            frame(&mut whole, &m, None);
            m.crown(1);
            for t in (1020..1200).step_by(20) {
                m.advance(t);
                let mut fb = Fb::new(&mut px);
                last = frame(&mut fb, &m, Some(last));
                assert!(fb.rects * 2 < whole.rects, "{screen:?}: {} of {}", fb.rects, whole.rects);
                assert_eq!(first_diff(&px, &fresh(&m)), None, "{screen:?} at {t}");
            }
            assert!(!m.gliding());
        }
    }

    #[test]
    fn a_change_of_screen_is_drawn_whole() {
        let mut m = Model::new();
        let mut px = vec![0u16; N];
        let mut last = frame(&mut Fb::new(&mut px), &m, None);
        for step in 0..6 {
            match step {
                0 => assert!(m.tap(Hit::Colors(6), 0)),
                1 => assert!(m.tap(Hit::Start, 0)),
                2 => m.pause(),
                3 => assert!(m.tap(Hit::Resume, 5000)),
                4 => {
                    let mut now = 5000;
                    while m.screen == Screen::Playing {
                        now += 100;
                        m.advance(now);
                    }
                }
                _ => assert!(m.tap(Hit::Change, 90_000)),
            }
            last = frame(&mut Fb::new(&mut px), &m, Some(last));
            assert_eq!(first_diff(&px, &fresh(&m)), None, "step {step}");
        }
    }

    #[test]
    fn the_result_says_new_best_only_when_it_is() {
        let lit = |m: &Model, ink: Rgb| fresh(m).iter().filter(|&&p| p == ink.rgb565()).count();
        let mut m = started(4, 1);
        m.score = 30;
        let mut now = 0;
        while m.screen == Screen::Playing {
            now += 100;
            m.advance(now);
        }
        assert!(m.new_best());
        let gold = lit(&m, YELLOW_OCHRE);
        m.best_before = m.score;
        assert!(!m.new_best());
        assert!(gold > lit(&m, YELLOW_OCHRE) + 1000, "the score and the headline change color");
    }

    #[test]
    fn texts_fit_their_buffers() {
        let mut l = Line::<24>::new();
        l.push("Caught ").num(999).push(" of ").num(999);
        assert_eq!(l.as_str(), "Caught 999 of 999");
        let mut l = Line::<24>::new();
        l.push("Best was ").num(u32::MAX);
        assert_eq!(l.as_str(), "Best was 4294967295");
    }
}
