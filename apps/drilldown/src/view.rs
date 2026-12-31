//! Drawing, through cmf-wp2-ui's Surface: the watch draws with `&Api`, the tests with `Fb`.
//!
//! The field is a circle of radius 215 that touches the bottom of the panel, which leaves the top 32 px to the
//! status bar. There is one buffer, so a frame in play repaints only what changed: the ball's old spot and its new
//! one, the ends of the paddle when it moved, a brick that was hit and the core when the score changed. Each frame
//! comes out the same as drawing the whole screen again (the tests check that pixel for pixel).

use crate::game::{BALL_R, CORE_R, Game, HALF_ARC, PAD_R0, PAD_R1, Screen};
use crate::levels::{Board, CELLS, CHARTS, RINGS, band};
use crate::line::Line;
use crate::polar::{arc_angle, turn};
use cmf_wp2_ui::color::{BLACK, Rgb};
use cmf_wp2_ui::draw::{self, Run};
use cmf_wp2_ui::motion::{cos, sin};
use cmf_wp2_ui::{C, ONE, SIZE, Surface, font, text};

/// Centre of the field on the panel.
pub const CX: i32 = C;
pub const CY: i32 = C + 17;

/// The ball, the paddle and the text: the one light color on the screen.
const ICE: Rgb = Rgb(226, 240, 255);
const DIM: Rgb = Rgb(124, 144, 176);
const CORE: Rgb = Rgb(52, 74, 122);
/// A branch of a chart has one of these; rings further out are lighter, and neighbors alternate a shade.
const HUES: [Rgb; 3] = [Rgb(44, 96, 232), Rgb(18, 160, 168), Rgb(118, 102, 240)];

/// Black between two segments of a ring, in px.
const GAP: i32 = 3;
/// A two-hit segment carries a pale plate this far inside its edges.
const PLATE_INSET: i32 = 6;
/// How far the plate's color goes from the brick's towards the ball's, of 1024.
const PLATE_MIX: i32 = 800;

/// The button of the start, game over and all cleared screens.
const BUTTON_W: i32 = 220;
const BUTTON_H: i32 = 60;
/// A tap this far outside the button still counts.
const BUTTON_SLOP: i32 = 10;

fn button_y(screen: Screen) -> i32 {
    match screen {
        Screen::Title => 262,
        Screen::Cleared => 298,
        _ => 280,
    }
}

/// Whether a tap at (x, y) is on the screen's button. Screens without one have no button to hit.
pub fn on_button(x: i32, y: i32, screen: Screen) -> bool {
    let top = button_y(screen);
    matches!(screen, Screen::Title | Screen::Over | Screen::Cleared)
        && (x - C).abs() <= BUTTON_W / 2 + BUTTON_SLOP
        && (top - BUTTON_SLOP..top + BUTTON_H + BUTTON_SLOP).contains(&y)
}

fn pill(s: &mut impl Surface, y: i32, label: &str) {
    draw::rrect(s, C - BUTTON_W / 2, y, BUTTON_W, BUTTON_H, BUTTON_H / 2, ICE, BLACK);
    font::centre(s, C, y + (BUTTON_H - font::HEIGHT) / 2, label, BLACK.rgb565());
}

fn shade(hue: u8, slot: usize, i: usize) -> Rgb {
    let c = HUES[usize::from(hue) % HUES.len()].mix(ICE, slot as i32 * 90);
    if i % 2 == 1 { c.scale(840) } else { c }
}

/// Segment `i` of a slot as it stands in `hits`: gone, whole, or with the plate of a brick that takes two hits.
fn brick(s: &mut impl Surface, b: &Board, slot: usize, i: usize, hits: u8) {
    let (r0, r1) = band(slot);
    let mid = (r0 + r1) / 2;
    let (start, width) = b.span(slot, i);
    let half_gap = arc_angle(GAP, mid) / 2;
    let (from, sweep) = (start.wrapping_add(half_gap as u16), width as i32 - 2 * half_gap);
    if sweep <= 0 {
        return;
    }
    let fill = shade(b.hue[slot][i], slot, i);
    draw::arc(s, CX, CY, r0, r1, from, sweep as u32, if hits == 0 { BLACK } else { fill }, None, BLACK);
    let inset = arc_angle(PLATE_INSET, mid);
    if hits >= 2 && sweep > 2 * inset {
        let plate = fill.mix(ICE, PLATE_MIX);
        draw::arc(s, CX, CY, r0 + PLATE_INSET, r1 - PLATE_INSET, from.wrapping_add(inset as u16), (sweep - 2 * inset) as u32, plate, None, fill);
    }
}

/// The ball's centre on the panel.
fn ball_at(g: &Game) -> (i32, i32) {
    (CX + ((g.x + 128) >> 8), CY + ((g.y + 128) >> 8))
}

fn ball(s: &mut impl Surface, (x, y): (i32, i32), c: Rgb) {
    draw::disc(s, x, y, BALL_R, c, BLACK);
}

/// The ball's edge, or the spot it was wiped from, reaches into the paddle's band.
fn in_band((x, y): (i32, i32)) -> bool {
    let (dx, dy) = (x - CX, y - CY);
    let reach = PAD_R0 - BALL_R - 3;
    dx * dx + dy * dy >= reach * reach
}

/// Paints the paddle with its middle at `at`, but only inside the box around the arc from `from` over `sweep`, and
/// there only on the paddle's band: where the paddle is not, the band turns black. So a call with the arc it just
/// left wipes the old paddle, and one with its own arc draws it.
fn paddle_patch(s: &mut impl Surface, at: u16, from: u16, sweep: i32) {
    const STEPS: i32 = 8;
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    let n = sweep / 1024 + 2;
    for k in 0..=n {
        let a = from.wrapping_add((sweep * k / n) as u16);
        for r in [PAD_R0 - 2, PAD_R1 + 2] {
            let (x, y) = ((r * cos(a)) >> 14, (r * sin(a)) >> 14);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    let (u0, u1) = (at.wrapping_sub(HALF_ARC as u16), at.wrapping_add(HALF_ARC as u16));
    let ((c0, s0), (c1, s1)) = ((cos(u0), sin(u0)), (cos(u1), sin(u1)));
    let (lo_i, hi_i) = ((2 * PAD_R0 - 1).pow(2), (2 * PAD_R0 + 1).pow(2));
    let (lo_o, hi_o) = ((2 * PAD_R1 - 1).pow(2), (2 * PAD_R1 + 1).pow(2));
    let level = |v: i32, lo: i32, hi: i32| (((v - lo) * STEPS + (hi - lo) / 2) / (hi - lo)).clamp(0, STEPS);
    let side = |d: i32| ((d + (1 << 13)) * STEPS / (1 << 14)).clamp(0, STEPS);
    for dy in y0 - 2..=y1 + 2 {
        let mut run = Run::new(s, CY + dy, false);
        for dx in x0 - 2..=x1 + 2 {
            let q = 4 * (dx * dx + dy * dy);
            if q <= (2 * PAD_R0 - 3).pow(2) || q >= (2 * PAD_R1 + 3).pow(2) {
                continue;
            }
            let radial = (STEPS - level(q, lo_o, hi_o)).min(level(q, lo_i, hi_i));
            let along = side(c0 * dy - s0 * dx).min(side(s1 * dx - c1 * dy));
            run.put(CX + dx, 1, BLACK.mix(ICE, radial.min(along) * ONE / STEPS).rgb565());
        }
    }
}

/// The paddle at `now`; `old`: where it was drawn before, to wipe what it left.
fn paddle(s: &mut impl Surface, old: Option<u16>, now: u16) {
    let whole = |at: u16| (at.wrapping_sub(HALF_ARC as u16), 2 * HALF_ARC);
    match old.map(|o| (o, turn(now, o))) {
        // a short move: one box around both
        Some((o, d)) if d.abs() < 8192 => {
            let (from, sweep) = whole(if d >= 0 { o } else { now });
            paddle_patch(s, now, from, sweep + d.abs());
        }
        Some((o, _)) => {
            let ((f0, w0), (f1, w1)) = (whole(o), whole(now));
            paddle_patch(s, now, f0, w0);
            paddle_patch(s, now, f1, w1);
        }
        None => {
            let (from, sweep) = whole(now);
            paddle_patch(s, now, from, sweep);
        }
    }
}

/// What the core says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Core {
    Launch,
    Continue,
    Score(u32),
}

fn core_of(g: &Game) -> Core {
    match g.screen {
        Screen::Ready => Core::Launch,
        Screen::Held => Core::Continue,
        _ => Core::Score(g.score),
    }
}

/// The inside of the core: the score or what a tap does, and a dot for every ball left.
fn core(s: &mut impl Surface, what: Core, lives: u8) {
    draw::disc(s, CX, CY, CORE_R - 4, BLACK, BLACK);
    let ice = ICE.rgb565();
    match what {
        Core::Launch | Core::Continue => {
            font::centre(s, CX, CY - 33, "Tap to", ice);
            font::centre(s, CX, CY - 11, if what == Core::Launch { "launch" } else { "continue" }, ice);
        }
        Core::Score(n) => {
            let mut l = Line::<8>::new();
            l.num(n.min(99_999));
            font::centre(s, CX, CY - 22, l.as_str(), ice);
        }
    }
    for i in 0..crate::game::LIVES {
        let c = if i < lives { ICE } else { CORE };
        draw::disc(s, CX - 14 + 14 * i32::from(i), CY + 27, 4, c, BLACK);
    }
}

fn field(s: &mut impl Surface, g: &Game) {
    for slot in 0..RINGS {
        for i in 0..usize::from(g.board.count[slot]) {
            if g.board.hits[slot][i] > 0 {
                brick(s, &g.board, slot, i, g.board.hits[slot][i]);
            }
        }
    }
    draw::ring(s, CX, CY, CORE_R - 3, CORE_R, CORE, BLACK);
    core(s, core_of(g), g.lives);
    paddle(s, None, g.paddle);
    ball(s, ball_at(g), ICE);
}

/// A small chart over the title: `(r0, r1, start, sweep, hue, slot)` in 1/256 turns.
const EMBLEM: [(i32, i32, u8, u8, u8, usize); 9] = [
    (12, 22, 192, 100, 0, 0),
    (12, 22, 38, 84, 1, 0),
    (12, 22, 124, 66, 2, 0),
    (25, 35, 192, 56, 0, 2),
    (25, 35, 250, 42, 0, 3),
    (25, 35, 38, 46, 1, 2),
    (25, 35, 124, 30, 2, 2),
    (38, 46, 192, 30, 0, 4),
    (38, 46, 224, 24, 0, 5),
];
const EMBLEM_Y: i32 = 96;

fn emblem(s: &mut impl Surface) {
    for (r0, r1, start, sweep, hue, slot) in EMBLEM {
        let c = shade(hue, slot / 2 * 2, slot);
        draw::arc(s, C, EMBLEM_Y, r0, r1, u16::from(start) << 8, (u32::from(sweep) << 8) - 600, c, None, BLACK);
    }
    draw::disc(s, C - 34, EMBLEM_Y + 30, 4, ICE, BLACK);
}

/// "Best 1240", or nothing before the first game.
fn best_text(best: u32, out: &mut Line<24>) {
    if best > 0 {
        out.push("Best ").num(best);
    }
}

/// "Chart 3 of 5", with the lap in front from the second lap on.
pub fn chart_text(chart: usize, lap: u32, out: &mut Line<32>) {
    if lap > 0 {
        out.push("Lap ").num(lap + 1).push(", chart ");
    } else {
        out.push("Chart ");
    }
    out.num(chart as u32 + 1).push(" of ").num(CHARTS as u32);
}

fn number(s: &mut impl Surface, y: i32, n: u32, pitch: i32) {
    let mut l = Line::<12>::new();
    l.num(n);
    text::dots_centre(s, C, y, l.as_str(), pitch, pitch - 1, ICE.rgb565());
}

/// The whole screen.
pub fn full(s: &mut impl Surface, g: &Game) {
    s.rect(0, 0, SIZE, SIZE, 0);
    let (ice, dim) = (ICE.rgb565(), DIM.rgb565());
    let mut best = Line::new();
    best_text(g.best, &mut best);
    match g.screen {
        Screen::Title => {
            emblem(s);
            text::dots_centre(s, C, 160, "Drilldown", 5, 4, ice);
            font::centre(s, C, 220, best.as_str(), dim);
            pill(s, button_y(g.screen), "Start");
            font::centre(s, C, 346, "Crown moves the paddle", dim);
        }
        Screen::Over => {
            text::dots_centre(s, C, 72, "Game over", 4, 3, dim);
            number(s, 126, g.score, 6);
            font::centre(s, C, 196, if g.record { "New best" } else { best.as_str() }, if g.record { ice } else { dim });
            let mut chart = Line::new();
            chart_text(g.chart, g.lap, &mut chart);
            font::centre(s, C, 224, chart.as_str(), dim);
            pill(s, button_y(g.screen), "Play again");
        }
        Screen::Cleared => {
            text::dots_centre(s, C, 84, "All charts", 4, 3, ice);
            text::dots_centre(s, C, 122, "cleared", 4, 3, ice);
            number(s, 176, g.score, 5);
            font::centre(s, C, 230, if g.record { "New best" } else { best.as_str() }, dim);
            font::centre(s, C, 258, "The next lap is faster", dim);
            pill(s, button_y(g.screen), "Keep going");
        }
        Screen::Ready | Screen::Live | Screen::Held => field(s, g),
    }
}

/// What was on screen after the last frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seen {
    screen: Screen,
    /// Which chart of which lap.
    chart: (u32, usize),
    hits: [[u8; CELLS]; RINGS],
    ball: (i32, i32),
    paddle: u16,
    core: Core,
    lives: u8,
}

fn seen(g: &Game) -> Seen {
    Seen { screen: g.screen, chart: (g.lap, g.chart), hits: g.board.hits, ball: ball_at(g), paddle: g.paddle, core: core_of(g), lives: g.lives }
}

fn on_field(screen: Screen) -> bool {
    matches!(screen, Screen::Ready | Screen::Live | Screen::Held)
}

/// Draws the frame for `g` over what `last` says is on screen (None: nothing known, draw it all) and returns what is
/// on screen now. The caller `show`s.
pub fn frame(s: &mut impl Surface, g: &Game, last: Option<Seen>) -> Seen {
    let now = seen(g);
    let Some(last) = last.filter(|l| on_field(l.screen) && on_field(now.screen) && l.chart == now.chart) else {
        if last.map_or(true, |l| l.screen != now.screen || on_field(now.screen)) {
            full(s, g);
        }
        return now;
    };
    let moved = last.ball != now.ball;
    if moved {
        ball(s, last.ball, BLACK);
    }
    for slot in 0..RINGS {
        for i in 0..usize::from(g.board.count[slot]) {
            if last.hits[slot][i] != now.hits[slot][i] {
                brick(s, &g.board, slot, i, now.hits[slot][i]);
            }
        }
    }
    if (last.core, last.lives) != (now.core, now.lives) {
        core(s, now.core, now.lives);
    }
    let mended = if last.paddle != now.paddle {
        paddle(s, Some(last.paddle), now.paddle);
        true
    } else if moved && in_band(last.ball) {
        paddle(s, None, now.paddle); // wiping the ball took a bite out of it
        true
    } else {
        false
    };
    if moved || (mended && in_band(now.ball)) {
        ball(s, now.ball, ICE);
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::tests::on_chart;
    use crate::game::{CATCH, DETENT, LIVES, QUIET_MS, Step};
    use crate::polar::angle;
    use cmf_wp2_ui::{Count, Fb, geom};

    const N: usize = (SIZE * SIZE) as usize;

    fn fresh(g: &Game) -> Vec<u16> {
        let mut px = vec![0x1234u16; N];
        full(&mut Fb::new(&mut px), g);
        px
    }

    fn first_diff(a: &[u16], b: &[u16]) -> Option<(i32, i32)> {
        a.iter().zip(b).position(|(x, y)| x != y).map(|i| (i as i32 % SIZE, i as i32 / SIZE))
    }

    fn stays_on_screen(g: &Game) {
        let px = fresh(g);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let lit = px[(y * SIZE + x) as usize] != 0;
                assert!(!lit || geom::inside(x, y), "{:?} outside at {x},{y}", g.screen);
                assert!(!lit || y > 32, "{:?} under the status bar at {x},{y}", g.screen);
            }
        }
    }

    #[test]
    fn every_screen_stays_on_the_round_panel_and_under_the_status_bar() {
        for best in [0, 7, 1_234_567] {
            let mut g = Game::new(best);
            stays_on_screen(&g);
            for (screen, record, lap) in [(Screen::Over, false, 0), (Screen::Over, true, 12), (Screen::Cleared, false, 0), (Screen::Cleared, true, 99)] {
                (g.screen, g.record, g.lap, g.chart, g.score) = (screen, record, lap, 4, 999_999);
                stays_on_screen(&g);
            }
        }
        // the field, with the paddle and the resting ball all the way round it, on every chart
        for chart in 0..CHARTS {
            for at in (0..65536u32).step_by(2048) {
                let mut g = on_chart(chart, 0);
                (g.paddle, g.target) = (at as u16, at as u16);
                g.step(0);
                stays_on_screen(&g);
            }
            let mut g = on_chart(chart, 0);
            g.score = 99_999_999;
            g.tap(false, 9000);
            stays_on_screen(&g);
            g.pause();
            stays_on_screen(&g);
        }
    }

    #[test]
    fn the_button_is_hit_where_it_is_drawn_and_nowhere_on_the_field() {
        for screen in [Screen::Title, Screen::Over, Screen::Cleared] {
            let mut g = Game::new(40);
            g.screen = screen;
            let px = fresh(&g);
            let top = button_y(screen);
            // the pill is there, in the ball's color
            assert_eq!(px[((top + 6) * SIZE + C) as usize], ICE.rgb565());
            assert_eq!(px[((top + BUTTON_H - 6) * SIZE + C - BUTTON_W / 2 + 30) as usize], ICE.rgb565());
            assert!(on_button(C, top + BUTTON_H / 2, screen));
            assert!(on_button(C - BUTTON_W / 2, top, screen) && on_button(C + BUTTON_W / 2, top + BUTTON_H - 1, screen));
            assert!(!on_button(C, top - BUTTON_SLOP - 1, screen) && !on_button(C, top + BUTTON_H + BUTTON_SLOP, screen));
            assert!(!on_button(C - BUTTON_W / 2 - BUTTON_SLOP - 1, top + 10, screen));
            // the back swipe starts on the button's row at the left rim: outside it
            assert!(!on_button(20, top + BUTTON_H / 2, screen));
            // nothing else on the screen is under the button's box
            assert!(top - BUTTON_SLOP > 240 && top + BUTTON_H + BUTTON_SLOP <= if screen == Screen::Title { 346 } else { 400 });
        }
        for screen in [Screen::Ready, Screen::Live, Screen::Held] {
            assert!(!on_button(C, button_y(screen) + 10, screen));
        }
    }

    #[test]
    fn texts() {
        let chart = |c, lap| {
            let mut l = Line::new();
            chart_text(c, lap, &mut l);
            l.as_str().to_string()
        };
        assert_eq!(chart(0, 0), "Chart 1 of 5");
        assert_eq!(chart(4, 0), "Chart 5 of 5");
        assert_eq!(chart(2, 1), "Lap 2, chart 3 of 5");
        let mut l = Line::new();
        best_text(0, &mut l);
        assert_eq!(l.as_str(), "");
        best_text(1240, &mut l);
        assert_eq!(l.as_str(), "Best 1240");
    }

    #[test]
    fn what_the_core_says_stays_inside_the_core() {
        for (what, lives) in [(Core::Launch, 3), (Core::Continue, 1), (Core::Score(0), 3), (Core::Score(99_999), 0), (Core::Score(4_000_000), 2)] {
            let mut px = vec![0u16; N];
            core(&mut Fb::new(&mut px), what, lives);
            let mut lit = 0;
            for y in 0..SIZE {
                for x in 0..SIZE {
                    if px[(y * SIZE + x) as usize] != 0 {
                        lit += 1;
                        let (dx, dy) = (x - CX, y - CY);
                        assert!(dx * dx + dy * dy <= (CORE_R - 4) * (CORE_R - 4), "{what:?} at {x},{y}");
                    }
                }
            }
            assert!(lit > 200, "{what:?}");
        }
    }

    #[test]
    fn a_brick_is_drawn_inside_its_segment_and_a_two_hit_one_looks_different() {
        for chart in 0..CHARTS {
            let g = on_chart(chart, 0);
            for slot in 0..RINGS {
                let (r0, r1) = band(slot);
                for i in 0..usize::from(g.board.count[slot]) {
                    let hits = g.board.hits[slot][i];
                    if hits == 0 {
                        continue;
                    }
                    let mut px = vec![0u16; N];
                    brick(&mut Fb::new(&mut px), &g.board, slot, i, hits);
                    let fill = shade(g.board.hue[slot][i], slot, i).rgb565();
                    let (mut solid, mut other, mut lit) = (0, 0, 0);
                    for y in 0..SIZE {
                        for x in 0..SIZE {
                            let c = px[(y * SIZE + x) as usize];
                            if c == 0 {
                                continue;
                            }
                            lit += 1;
                            let (dx, dy) = (x - CX, y - CY);
                            let d2 = dx * dx + dy * dy;
                            assert!(d2 >= (r0 - 1) * (r0 - 1) && d2 <= (r1 + 1) * (r1 + 1), "chart {chart} slot {slot} brick {i} at {x},{y}");
                            // the same segment the physics finds there, give or take the edge pixel
                            if d2 > r0 * r0 && d2 < (r1 - 1) * (r1 - 1) {
                                let a = angle(dx * 256, dy * 256);
                                let near = [a, a.wrapping_add(200), a.wrapping_sub(200)].iter().any(|&a| g.board.cell_at(slot, a) == Some(i));
                                assert!(near, "chart {chart} slot {slot} brick {i} at {x},{y}");
                            }
                            solid += u32::from(c == fill);
                            other += u32::from(c != fill);
                        }
                    }
                    assert!(lit > 150, "chart {chart} slot {slot} brick {i}: {lit} px");
                    if hits == 2 {
                        // the plate is a good part of the brick, and light
                        assert!(other * 4 > lit && solid * 4 > lit, "chart {chart} slot {slot} brick {i}: {other} of {lit}");
                    } else {
                        assert!(other * 3 < lit, "chart {chart} slot {slot} brick {i}: {other} of {lit}");
                    }
                    // wiping it leaves nothing
                    brick(&mut Fb::new(&mut px), &g.board, slot, i, 0);
                    assert!(px.iter().all(|&c| c == 0), "chart {chart} slot {slot} brick {i} leaves a trace");
                    // one hit on a two-hit brick leaves the plain brick
                    if hits == 2 {
                        let mut two = vec![0u16; N];
                        brick(&mut Fb::new(&mut two), &g.board, slot, i, 2);
                        brick(&mut Fb::new(&mut two), &g.board, slot, i, 1);
                        let mut one = vec![0u16; N];
                        brick(&mut Fb::new(&mut one), &g.board, slot, i, 1);
                        assert_eq!(first_diff(&two, &one), None);
                    }
                }
            }
        }
    }

    #[test]
    fn colors_are_cold_and_the_plate_is_far_from_the_fill() {
        for hue in 0..3 {
            for slot in 0..RINGS {
                for i in 0..2 {
                    let c = shade(hue, slot, i);
                    assert!(c.2 > c.0 && c.2 >= c.1 / 2 + 60, "{c:?} is not cold");
                    let plate = c.mix(ICE, PLATE_MIX);
                    let luma = |c: Rgb| (i32::from(c.0) * 3 + i32::from(c.1) * 6 + i32::from(c.2)) / 10;
                    assert!(luma(plate) - luma(c) > 50, "{c:?} {plate:?}");
                }
            }
        }
    }

    /// The paddle goes after the ball one detent every four ticks, or stays put.
    fn chase(g: &mut Game, t: usize) {
        if t % 4 == 0 {
            let off = turn(angle(g.x, g.y), g.target);
            if off.abs() > i32::from(DETENT) / 2 {
                g.crown(off.signum());
            }
        }
    }

    /// Plays `ticks`, drawing each frame over the last, and checks every frame against a full redraw. Returns the
    /// game, the rects of the costliest frame in play and the rects of all frames in play.
    fn check_run(mut g: Game, ticks: usize, follow: bool) -> (Game, u32, u64) {
        let mut px = vec![0u16; N];
        let mut seen = Some(frame(&mut Fb::new(&mut px), &g, None));
        let (mut now, mut worst, mut sum) = (10_000u32, 0u32, 0u64);
        for t in 0..ticks {
            now += 33;
            if g.screen == Screen::Ready && t % 40 == 39 {
                g.tap(false, now + QUIET_MS);
                now += QUIET_MS;
            }
            if t % 501 == 500 {
                g.pause();
            }
            if g.screen == Screen::Held && t % 20 == 19 {
                g.tap(false, now + QUIET_MS);
                now += QUIET_MS;
            }
            if follow {
                chase(&mut g, t);
            }
            let (before, hits) = (g.screen, g.board.hits);
            let step = g.step(now);
            let mut fb = Fb::new(&mut px);
            seen = Some(frame(&mut fb, &g, seen));
            if before == Screen::Live && step == Step::Nothing {
                worst = worst.max(fb.rects);
                sum += u64::from(fb.rects);
            }
            // a full redraw to compare with is slow: every frame around anything that happened, else every fourth
            let eventful = step != Step::Nothing || before != g.screen || seen.map(|s| s.hits) != Some(hits) || g.falling;
            if eventful || t % 4 == 0 || t + 1 == ticks {
                assert_eq!(first_diff(&px, &fresh(&g)), None, "tick {t} ({step:?}, {:?})", g.screen);
            }
            if !on_field(g.screen) {
                break;
            }
        }
        (g, worst, sum)
    }

    #[test]
    fn partial_frames_match_full_redraws_through_a_chart() {
        let (g, worst, _) = check_run(on_chart(0, 0), 3000, true);
        assert!(g.score >= 300, "{}", g.score);
        assert!(worst < 2000, "{worst} rects in one frame");
    }

    #[test]
    fn partial_frames_match_full_redraws_on_the_fullest_chart_at_speed() {
        let (g, _, _) = check_run(on_chart(4, 3), 1500, true);
        assert!(g.score >= 300, "{}", g.score);
    }

    #[test]
    fn partial_frames_match_through_lost_balls_to_game_over() {
        let mut g = on_chart(1, 0);
        (g.paddle, g.target) = (40_000, 40_000);
        let (g, _, _) = check_run(g, 20_000, false);
        assert_eq!((g.screen, g.lives), (Screen::Over, 0));
    }

    #[test]
    fn a_frame_in_play_is_a_few_rects_not_a_screen() {
        let mut whole = Count::default();
        full(&mut whole, &on_chart(0, 0));
        // a ball in open space: its old spot and its new one
        let mut g = on_chart(0, 0);
        g.tap(false, 9000);
        g.step(9000);
        let seen = frame(&mut Count::default(), &g, None);
        assert_eq!(g.step(9033), Step::Nothing);
        let mut quiet = Count::default();
        frame(&mut quiet, &g, Some(seen));
        assert!(quiet.rects <= 80 && quiet.px < 400, "{} rects, {} px", quiet.rects, quiet.px);
        assert!(quiet.rects * 40 < whole.rects, "{} vs {}", quiet.rects, whole.rects);
        // nothing moved: nothing drawn
        let seen = frame(&mut Count::default(), &g, None);
        let mut still = Count::default();
        frame(&mut still, &g, Some(seen));
        assert_eq!(still.rects, 0);
        // one detent of the paddle with the ball in flight
        g.crown(1);
        g.step(9066);
        let mut turned = Count::default();
        frame(&mut turned, &g, Some(seen));
        assert!(turned.rects < 600, "{} rects", turned.rects);
        // over a whole chart: the costliest frame and the average
        let (_, worst, sum) = check_run(on_chart(2, 0), 2500, true);
        println!("full field {} rects; quiet frame {} rects; paddle frame {} rects; worst {} rects; mean {} rects", whole.rects, quiet.rects, turned.rects, worst, sum / 2500);
        assert!(worst * 2 < whole.rects && sum / 2500 < 250, "worst {worst}, mean {}", sum / 2500);
    }

    #[test]
    fn a_tap_or_a_resume_redraws_what_changed() {
        // launch: the core changes its words, nothing else is touched
        let mut g = on_chart(0, 0);
        let mut px = fresh(&g);
        let seen = frame(&mut Fb::new(&mut px), &g, None);
        g.tap(false, 9000);
        let mut fb = Fb::new(&mut px);
        let seen = frame(&mut fb, &g, Some(seen));
        assert!(fb.rects < 300, "{}", fb.rects);
        assert_eq!(first_diff(&px, &fresh(&g)), None);
        // the same screen again draws nothing, a still screen is not redrawn
        let mut title = Count::default();
        let t = Game::new(0);
        let seen_title = frame(&mut title, &t, None);
        let mut again = Count::default();
        frame(&mut again, &t, Some(seen_title));
        assert!(title.rects > 100 && again.rects == 0);
        // game over replaces the field whole
        g.screen = Screen::Over;
        frame(&mut Fb::new(&mut px), &g, Some(seen));
        assert_eq!(first_diff(&px, &fresh(&g)), None);
        // and a new game after it draws the field over the result
        let seen = frame(&mut Fb::new(&mut px), &g, None);
        assert!(g.tap(true, 60_000));
        frame(&mut Fb::new(&mut px), &g, Some(seen));
        assert_eq!(first_diff(&px, &fresh(&g)), None);
        assert_eq!(g.lives, LIVES);
        assert!(CATCH > HALF_ARC);
    }
}
