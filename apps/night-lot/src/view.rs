//! Drawing and where taps land. The parking deck is paint on black asphalt: worn white curbs for the ring walls,
//! yellow lines for the walls across a lane, and one orange lamp at the center. Flat paint, no glow.
//!
//! The deck is drawn once per maze. After that only the ball is redrawn: every pixel the ball leaves gets back what
//! `paint` says is there, which is the same function the deck was drawn with, and the clock when its text changes.

use crate::line::Line;
use crate::maze::{BALL, HALF, MAZES, Prep, RIM};
use crate::model::{COUNT, Game, Hit, ROWS, Screen};
use crate::tilt::Refused;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE, blend565};
use cmf_wp2_ui::draw::{self, Run};
use cmf_wp2_ui::motion::isqrt;
use cmf_wp2_ui::{C, ONE, SIZE, Surface, font, geom, text};

/// The sodium lamp: the goal, the ball's highlight, and the words that mark a win.
const LAMP: Rgb = Rgb(255, 130, 15);
/// Curb paint, worn.
const CURB: Rgb = Rgb(196, 194, 184);
/// Lane line paint.
const LINE: Rgb = Rgb(205, 190, 90);
const STEEL: Rgb = Rgb(240, 238, 230);
const DIM: Rgb = Rgb(132, 130, 132);
const CHIP: Rgb = Rgb(58, 58, 60);

/// The maze's center on screen: a little under the panel's, clear of the status bar.
pub const MX: i32 = C;
pub const MY: i32 = 232;
/// The lamp's painted radius.
const LAMP_R: i32 = 13;
/// The clock under the deck.
const CLOCK_Y: i32 = 438;
const CLOCK_W: i32 = 84;

const TITLE_Y: i32 = 50;
const ROW_TOP: i32 = 98;
const ROW_PITCH: i32 = 58;
const ROW_H: i32 = 52;
const ROW_MARGIN: i32 = 24;

const PILL_W: i32 = 200;
const PILL_H: i32 = 50;
/// Taps this far above or below a button still count as on it.
const PILL_SLOP: i32 = 6;
const ASK_MAZES_Y: i32 = 318;
const PAUSE_RECAL_Y: i32 = 236;
const PAUSE_MAZES_Y: i32 = 302;
const DONE_FIRST_Y: i32 = 190;
const DONE_PITCH: i32 = 62;

/// "0:42" while playing, "0:42.3" for a result.
pub fn clock_text(ms: u32, tenths: bool, out: &mut Line<12>) {
    let t = ms / 100;
    let (m, s) = (t / 600, t / 10 % 60);
    out.num(m).push(":").push(if s < 10 { "0" } else { "" }).num(s);
    if tenths {
        out.push(".").num(t % 10);
    }
}

fn shade(c: Rgb, level: i32) -> u16 {
    BLACK.mix(c, level * ONE / 4).rgb565()
}

/// How much of a pixel a shape covers, 0..=4, from how far inside the shape its center is (1/16 pixel).
fn cover(inside: i32) -> i32 {
    (inside + 8).clamp(0, 16) / 4
}

/// The deck's paint at a pixel, (x, y) from the maze's center.
pub fn paint(p: &Prep, x: i32, y: i32) -> u16 {
    let rr = x * x + y * y;
    if rr > (RIM + HALF + 1) * (RIM + HALF + 1) {
        return 0;
    }
    if rr <= (LAMP_R + 1) * (LAMP_R + 1) {
        return shade(LAMP, cover(LAMP_R * 16 - isqrt(rr * 256)));
    }
    // curb first, then a line across the lane: where they meet, the fuller paint shows
    let mut best = (0, CURB);
    for ring in p.rings() {
        let (lo, hi) = (ring.r - HALF - 1, ring.r + HALF + 1);
        if rr < lo * lo || rr > hi * hi {
            continue;
        }
        let mut inside = HALF * 16 - (isqrt(rr * 256) - ring.r * 16).abs();
        if let Some(ends) = ring.gap_at(x, y) {
            // in a gap's opening: only what lies within half a pixel of an end is still curb
            let past = |c: i64| -(c >> 10) as i32;
            inside = inside.min(past(ends[0].cross(x, y)).max(past(-ends[1].cross(x, y))));
        }
        best.0 = cover(inside);
        break;
    }
    if best.0 < 4 {
        for bar in p.bars() {
            if rr < (bar.r0 - 1) * (bar.r0 - 1) || rr > (bar.r1 + 1) * (bar.r1 + 1) {
                continue;
            }
            let along = (bar.dir.dot(x, y) >> 10) as i32;
            let off = ((bar.dir.cross(x, y) >> 10) as i32).abs();
            let k = cover((HALF * 16 - off).min(along - bar.r0 * 16 + 8).min(bar.r1 * 16 - along + 8));
            if k > best.0 {
                best = (k, LINE);
            }
        }
    }
    shade(best.1, best.0)
}

/// The ball over the deck at a pixel: steel, with the lamp's reflection up and to the left.
fn ball_over(under: u16, x: i32, y: i32, ball: (i32, i32)) -> u16 {
    let (dx, dy) = (x - ball.0, y - ball.1);
    let k = cover(BALL * 16 - isqrt((dx * dx + dy * dy) * 256));
    if k == 0 {
        return under;
    }
    let (hx, hy) = (dx + 3, dy + 3);
    let c = if hx * hx + hy * hy <= 6 { LAMP } else { STEEL };
    blend565(under, c.rgb565(), k * ONE / 4)
}

fn within(x: i32, y: i32, c: (i32, i32), r: i32) -> bool {
    (x - c.0) * (x - c.0) + (y - c.1) * (y - c.1) <= r * r
}

/// Repaints the pixels of the discs around `spots` (where the ball was and is), with the ball at `ball`.
fn repaint(s: &mut impl Surface, p: &Prep, spots: &[(i32, i32)], ball: Option<(i32, i32)>) {
    let r = BALL + 1;
    let Some(y0) = spots.iter().map(|c| c.1 - r).min() else { return };
    let y1 = spots.iter().map(|c| c.1 + r).max().unwrap_or(y0);
    let x0 = spots.iter().map(|c| c.0 - r).min().unwrap_or(0);
    let x1 = spots.iter().map(|c| c.0 + r).max().unwrap_or(0);
    for y in y0..=y1 {
        let mut run = Run::new(s, MY + y, false);
        for x in x0..=x1 {
            if !spots.iter().any(|&c| within(x, y, c, r)) {
                continue;
            }
            let under = paint(p, x, y);
            run.put(MX + x, 1, ball.map_or(under, |b| ball_over(under, x, y, b)));
        }
    }
}

/// What of the play screen is on the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    ball: Option<(i32, i32)>,
    secs: Option<u32>,
}

fn clock(s: &mut impl Surface, secs: u32) {
    let mut t = Line::new();
    clock_text(secs * 1000, false, &mut t);
    s.rect(MX - CLOCK_W / 2, CLOCK_Y, CLOCK_W, font::HEIGHT + 1, 0);
    font::centre(s, MX, CLOCK_Y, t.as_str(), DIM.rgb565());
}

/// The ball and the clock, as far as they changed since `seen`. Returns whether anything was drawn.
pub fn update(s: &mut impl Surface, g: &Game, seen: &mut Seen) -> bool {
    let mut drawn = false;
    let at = g.ball.px();
    // a ball leaning on a wall trembles by less than a pixel: it is drawn where it was until it has really moved
    let moved = seen.ball.is_none_or(|was| {
        let (dx, dy) = (g.ball.x - was.0 * 256, g.ball.y - was.1 * 256);
        dx.abs().max(dy.abs()) > 160
    });
    if moved {
        match seen.ball {
            // near enough for one pass: no pixel is painted twice
            Some(was) if (was.0 - at.0).abs().max((was.1 - at.1).abs()) <= 2 * BALL + 2 => repaint(s, &g.prep, &[was, at], Some(at)),
            Some(was) => {
                repaint(s, &g.prep, &[was], None);
                repaint(s, &g.prep, &[at], Some(at));
            }
            None => repaint(s, &g.prep, &[at], Some(at)),
        }
        seen.ball = Some(at);
        drawn = true;
    }
    let secs = g.clock() / 1000;
    if seen.secs != Some(secs) {
        clock(s, secs);
        seen.secs = Some(secs);
        drawn = true;
    }
    drawn
}

/// The whole deck, once per maze.
fn deck(s: &mut impl Surface, p: &Prep) {
    let reach = RIM + HALF + 1;
    for y in -reach..=reach {
        let half = isqrt(reach * reach - y * y);
        let mut run = Run::new(s, MY + y, false);
        for x in -half..=half {
            let c = paint(p, x, y);
            if c != 0 {
                run.put(MX + x, 1, c);
            }
        }
    }
}

fn pill(s: &mut impl Surface, y: i32, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - PILL_W / 2, y, PILL_W, PILL_H, PILL_H / 2, fill, BLACK);
    font::centre(s, C, y + (PILL_H - font::HEIGHT) / 2, label, ink.rgb565());
}

fn on_pill(x: i32, y: i32, top: i32) -> bool {
    (x - C).abs() <= PILL_W / 2 && (top - PILL_SLOP..top + PILL_H + PILL_SLOP).contains(&y)
}

fn words(s: &mut impl Surface, y: i32, t: &str, c: Rgb) {
    font::centre(s, C, y, t, c.rgb565());
}

/// A list row's box: left, top, width. All rows are as wide as the top and bottom ones have room for.
fn row_box(row: usize) -> (i32, i32, i32) {
    let (x0, x1) = geom::chord(ROW_TOP, ROW_TOP + ROWS as i32 * ROW_PITCH, ROW_MARGIN);
    (x0, ROW_TOP + row as i32 * ROW_PITCH, x1 - x0)
}

fn sign(maze: usize, out: &mut Line<24>) {
    out.num(maze as u32 + 1).push("  ").push(MAZES[maze].name);
}

fn list(s: &mut impl Surface, g: &Game) {
    words(s, TITLE_Y, "Night Lot", WHITE);
    for row in 0..ROWS.min(COUNT) {
        let maze = g.scroll + row;
        let (x, y, w) = row_box(row);
        let open = g.open(maze);
        if open {
            draw::rrect(s, x, y, w, ROW_H, 14, CHIP, BLACK);
        }
        let ty = y + (ROW_H - font::HEIGHT) / 2;
        let mut name = Line::new();
        sign(maze, &mut name);
        font::draw(s, x + 18, ty, name.as_str(), if open { WHITE } else { DIM }.rgb565());
        // a lot's own board: closed, open, or the time to beat
        let mut state: Line<12> = Line::new();
        match (open, g.bests[maze]) {
            (false, _) => _ = state.push("Closed"),
            (true, 0) => _ = state.push("Open"),
            (true, best) => clock_text(best, true, &mut state),
        }
        let ink = if open && g.bests[maze] == 0 { LAMP } else { DIM };
        font::draw(s, x + w - 18 - font::width(state.as_str()), ty, state.as_str(), ink.rgb565());
    }
    draw::scroll_bar(s, g.scroll as i32, g.max_scroll() as i32, ROWS as i32, BLACK);
}

fn ask(s: &mut impl Surface, g: &Game, why: Option<Refused>) {
    let mut name = Line::new();
    sign(g.maze, &mut name);
    words(s, 66, name.as_str(), DIM);
    let (first, second) = match why {
        None => ("Hold your wrist the way", "you want to play, then tap."),
        Some(Refused::Steep) => ("Too steep to tilt from.", "Hold the watch flatter, then tap."),
        Some(Refused::Moved) => ("The watch moved.", "Hold it still, then tap."),
    };
    words(s, 136, first, WHITE);
    words(s, 166, second, WHITE);
    words(s, 226, "During play, a tap pauses.", DIM);
    pill(s, ASK_MAZES_Y, "Mazes", CHIP, WHITE);
}

fn paused(s: &mut impl Surface, g: &Game) {
    text::dots_centre(s, C, 78, "Paused", 5, 4, WHITE.rgb565());
    words(s, 144, "Tap to go on", WHITE);
    let mut t = Line::new();
    clock_text(g.clock(), false, &mut t);
    words(s, 176, t.as_str(), DIM);
    pill(s, PAUSE_RECAL_Y, "Recalibrate", CHIP, WHITE);
    pill(s, PAUSE_MAZES_Y, "Mazes", CHIP, WHITE);
}

/// The buttons under a result, top to bottom: no Next after the last maze.
fn done_buttons(g: &Game) -> ([Hit; 3], usize) {
    if g.maze + 1 < COUNT { ([Hit::Next, Hit::Again, Hit::Mazes], 3) } else { ([Hit::Again, Hit::Mazes, Hit::Nothing], 2) }
}

fn done(s: &mut impl Surface, g: &Game) {
    words(s, 52, "Under the lamp", WHITE);
    let mut t = Line::new();
    clock_text(g.time, true, &mut t);
    text::dots_centre(s, C, 88, t.as_str(), 5, 4, WHITE.rgb565());
    if g.new_best {
        words(s, 148, "New best", LAMP);
    } else {
        let mut best: Line<24> = Line::new();
        best.push("Best ");
        let mut b = Line::new();
        clock_text(g.bests[g.maze], true, &mut b);
        best.push(b.as_str());
        words(s, 148, best.as_str(), DIM);
    }
    let (buttons, n) = done_buttons(g);
    for (i, b) in buttons[..n].iter().enumerate() {
        let y = DONE_FIRST_Y + i as i32 * DONE_PITCH;
        match b {
            Hit::Next => pill(s, y, "Next", LAMP, BLACK),
            Hit::Again => pill(s, y, "Again", CHIP, WHITE),
            _ => pill(s, y, "Mazes", CHIP, WHITE),
        }
    }
}

/// The whole screen. Returns what of the play screen is now on the panel.
pub fn frame(s: &mut impl Surface, g: &Game) -> Seen {
    s.rect(0, 0, SIZE, SIZE, 0);
    let mut seen = Seen::default();
    match g.screen {
        Screen::NoSensor => {
            words(s, 186, "Night Lot needs an App Loader", WHITE);
            words(s, 216, "with motion sensors.", WHITE);
        }
        Screen::List => list(s, g),
        Screen::Ask(why) => ask(s, g, why),
        Screen::Measuring => words(s, 222, "Hold still", WHITE),
        Screen::Play => {
            deck(s, &g.prep);
            update(s, g, &mut seen);
        }
        Screen::Paused => paused(s, g),
        Screen::Done => done(s, g),
    }
    seen
}

/// What a tap at (x, y) lands on.
pub fn hit(x: i32, y: i32, g: &Game) -> Hit {
    match g.screen {
        Screen::List => (0..ROWS.min(COUNT))
            .find(|&row| {
                let (x0, top, w) = row_box(row);
                (x0..x0 + w).contains(&x) && (top..top + ROW_H).contains(&y)
            })
            .map_or(Hit::Nothing, |row| Hit::Row(g.scroll + row)),
        Screen::Ask(_) if on_pill(x, y, ASK_MAZES_Y) => Hit::Mazes,
        Screen::Paused if on_pill(x, y, PAUSE_RECAL_Y) => Hit::Recalibrate,
        Screen::Paused if on_pill(x, y, PAUSE_MAZES_Y) => Hit::Mazes,
        Screen::Done => {
            let (buttons, n) = done_buttons(g);
            (0..n).find(|&i| on_pill(x, y, DONE_FIRST_Y + i as i32 * DONE_PITCH)).map_or(Hit::Nothing, |i| buttons[i])
        }
        _ => Hit::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maze::REACH;
    use crate::model::tests::{FLAT, finish, playing, run};
    use crate::physics::Ball;
    use cmf_wp2_ui::{Count, Fb};

    fn drawn(g: &Game) -> Vec<u16> {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        frame(&mut Fb::new(&mut px), g);
        px
    }

    fn stays_on_screen(g: &Game, what: &str) {
        let px = drawn(g);
        let mut lit = 0;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let on = px[(y * SIZE + x) as usize] != 0;
                lit += on as u32;
                assert!(!on || geom::inside(x, y), "{what}: outside at {x},{y}");
                assert!(!on || y > 32, "{what}: under the status bar at {x},{y}");
            }
        }
        assert!(lit > 200, "{what}: nothing drawn");
    }

    fn states() -> Vec<(Game, String)> {
        let mut out = Vec::new();
        out.push((Game::new(false), "no sensor".to_string()));
        out.push((Game::new(true), "list, new".to_string()));
        let mut g = Game::new(true);
        g.bests = [5_999_900; COUNT];
        out.push((g, "list, all done".to_string()));
        let mut g = Game::new(true);
        g.bests = [5_999_900, 61_200, 0, 0, 0, 0];
        g.scroll = g.max_scroll();
        out.push((g, "list, scrolled".to_string()));
        for maze in 0..COUNT {
            let mut g = playing(maze, 0);
            out.push((playing(maze, 0), format!("play {maze}")));
            g.ticks = 30 * 60 * 99;
            g.tap(Hit::Nothing, 10_000);
            out.push((g, format!("paused {maze}")));
            let mut g = playing(maze, 0);
            finish(&mut g, 30 * 60 * 99, 10_000);
            out.push((g, format!("done {maze}, new best")));
            let mut g = playing(maze, 0);
            g.bests[maze] = 1_000;
            finish(&mut g, 30 * 60 * 99, 10_000);
            out.push((g, format!("done {maze}")));
            for why in [None, Some(Refused::Steep), Some(Refused::Moved)] {
                let mut g = playing(maze, 0);
                g.screen = Screen::Ask(why);
                out.push((g, format!("ask {maze} {why:?}")));
            }
            let mut g = playing(maze, 0);
            g.screen = Screen::Measuring;
            out.push((g, format!("measuring {maze}")));
        }
        out
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        for (g, what) in states() {
            stays_on_screen(&g, &what);
        }
    }

    #[test]
    fn clock_texts() {
        let t = |ms, tenths| {
            let mut l = Line::new();
            clock_text(ms, tenths, &mut l);
            l.as_str().to_string()
        };
        assert_eq!(t(0, false), "0:00");
        assert_eq!(t(9_999, false), "0:09");
        assert_eq!(t(61_250, true), "1:01.2");
        assert_eq!(t(5_999_900, true), "99:59.9");
    }

    #[test]
    fn buttons_are_hit_where_they_are_drawn() {
        let mut g = playing(0, 0);
        assert_eq!(hit(C, 200, &g), Hit::Nothing);
        g.tap(Hit::Nothing, 5_000);
        assert_eq!(hit(C, PAUSE_RECAL_Y + PILL_H / 2, &g), Hit::Recalibrate);
        assert_eq!(hit(C, PAUSE_MAZES_Y + PILL_H / 2, &g), Hit::Mazes);
        assert_eq!(hit(C, 120, &g), Hit::Nothing);
        assert_eq!(hit(C - PILL_W / 2 - 4, PAUSE_MAZES_Y + 10, &g), Hit::Nothing);
        // the two buttons do not share a tap
        assert!(PAUSE_RECAL_Y + PILL_H + PILL_SLOP <= PAUSE_MAZES_Y - PILL_SLOP);
        assert!(DONE_FIRST_Y + PILL_H + PILL_SLOP <= DONE_FIRST_Y + DONE_PITCH - PILL_SLOP);
        let mut g = playing(0, 0);
        finish(&mut g, 100, 9_000);
        assert_eq!(hit(C, DONE_FIRST_Y + 10, &g), Hit::Next);
        assert_eq!(hit(C, DONE_FIRST_Y + DONE_PITCH + 10, &g), Hit::Again);
        assert_eq!(hit(C, DONE_FIRST_Y + 2 * DONE_PITCH + 10, &g), Hit::Mazes);
        assert_eq!(hit(C, 100, &g), Hit::Nothing);
        let mut g = playing(COUNT - 1, 0);
        finish(&mut g, 100, 9_000);
        assert_eq!(hit(C, DONE_FIRST_Y + 10, &g), Hit::Again);
        assert_eq!(hit(C, DONE_FIRST_Y + DONE_PITCH + 10, &g), Hit::Mazes);
        assert_eq!(hit(C, DONE_FIRST_Y + 2 * DONE_PITCH + 10, &g), Hit::Nothing);
        g.screen = Screen::Ask(None);
        assert_eq!(hit(C, ASK_MAZES_Y + 10, &g), Hit::Mazes);
        assert_eq!(hit(C, 150, &g), Hit::Nothing);
    }

    #[test]
    fn list_rows_are_hit_where_they_are_drawn() {
        let mut g = Game::new(true);
        for row in 0..ROWS {
            let (x, y, w) = row_box(row);
            assert_eq!(hit(x + 1, y + 1, &g), Hit::Row(row));
            assert_eq!(hit(x + w - 1, y + ROW_H - 1, &g), Hit::Row(row));
            assert_eq!(hit(x + w / 2, y + ROW_H + 2, &g), Hit::Nothing, "between rows");
            assert!(geom::inside(x, y) && geom::inside(x + w - 1, y + ROW_H - 1));
        }
        assert_eq!(hit(C, TITLE_Y, &g), Hit::Nothing);
        g.scroll = 1;
        let (x, y, _) = row_box(0);
        assert_eq!(hit(x + 30, y + 20, &g), Hit::Row(1));
        assert_eq!(ROWS + g.max_scroll(), COUNT);
    }

    #[test]
    fn the_deck_is_paint_where_the_walls_are_and_asphalt_in_the_lanes() {
        for m in &MAZES {
            let p = Prep::new(m);
            let ls = crate::physics::tests::lines(m);
            for y in -RIM - 4..=RIM + 4 {
                for x in -RIM - 4..=RIM + 4 {
                    let d = ls.iter().map(|l| crate::physics::tests::distance(l, x as f64, y as f64)).fold(f64::MAX, f64::min);
                    let c = paint(&p, x, y);
                    let lamp = x * x + y * y <= (LAMP_R + 1) * (LAMP_R + 1);
                    // a wall is cut square at a gap, so right at its end the paint stops short of the round reach
                    let end = ls.iter().flat_map(crate::physics::tests::ends).map(|e| (x as f64 - e.0).hypot(y as f64 - e.1)).fold(f64::MAX, f64::min);
                    if d <= HALF as f64 - 0.75 && end > 3.0 {
                        assert!(c != 0, "{}: no paint on a wall at {x},{y}", m.name);
                    }
                    // where the ball's center can be, less its radius, is bare asphalt up to the paint's soft edge
                    if d >= HALF as f64 + 1.3 && !lamp {
                        assert_eq!(c, 0, "{}: paint in a lane at {x},{y}, {d:.2} from a wall", m.name);
                    }
                }
            }
            // the ball does not touch the lamp's paint before it is home
            assert!(p.inner() - REACH - BALL >= LAMP_R);
        }
    }

    #[test]
    fn moving_the_ball_restores_what_it_covered() {
        // roll around every maze; after each frame the panel is exactly the deck plus the ball
        for (i, m) in MAZES.iter().enumerate() {
            let mut g = playing(i, 0);
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut seen = frame(&mut Fb::new(&mut px), &g);
            let mut rng = crate::physics::tests::Rng(77 + i as u32);
            let mut now = 2_000;
            for step in 0..400 {
                let a = [(rng.next() % 600) as i16 - 300, (rng.next() % 600) as i16 - 300, 900];
                for _ in 0..6 {
                    g.samples(&[a; 5], now);
                    now += 33;
                    if g.tick(now).redraw {
                        break;
                    }
                    update(&mut Fb::new(&mut px), &g, &mut seen);
                }
                if g.screen != Screen::Play {
                    break;
                }
                if step % 40 == 0 {
                    // a fresh full frame of the same state, with the ball where the panel has it
                    let mut fresh = vec![0u16; (SIZE * SIZE) as usize];
                    let mut held = Game::new(true);
                    held.screen = Screen::Play;
                    held.prep = g.prep;
                    held.ticks = g.ticks;
                    held.ball = Ball::at(seen.ball.unwrap());
                    frame(&mut Fb::new(&mut fresh), &held);
                    assert!(px == fresh, "{}: the panel differs from a fresh frame at step {step}", m.name);
                }
            }
        }
    }

    #[test]
    fn a_frame_of_play_costs_few_rects() {
        // `cargo test -p night-lot rects -- --nocapture` prints the numbers
        for (i, m) in MAZES.iter().enumerate() {
            let mut g = playing(i, 0);
            let mut whole = Count::default();
            let mut seen = frame(&mut whole, &g);
            let (mut worst, mut worst_px, mut frames, mut total) = (0, 0, 0u32, 0u32);
            let mut rng = crate::physics::tests::Rng(5 + i as u32);
            let mut now = 2_000;
            for _ in 0..300 {
                let a = [(rng.next() % 700) as i16 - 350, (rng.next() % 700) as i16 - 350, 900];
                for _ in 0..6 {
                    g.samples(&[a; 5], now);
                    now += 33;
                    if g.tick(now).redraw {
                        break;
                    }
                    let mut c = Count::default();
                    let before = seen;
                    update(&mut c, &g, &mut seen);
                    // the clock's own second is counted apart: it changes once a second
                    if before.secs == seen.secs {
                        worst = worst.max(c.rects);
                        worst_px = worst_px.max(c.px);
                        frames += 1;
                        total += c.rects;
                    } else {
                        assert!(c.rects <= 260, "{}: {} rects with the clock", m.name, c.rects);
                    }
                }
                if g.screen != Screen::Play {
                    break;
                }
            }
            println!("{}: deck {} rects {} px; ball frame worst {worst} rects {worst_px} px, mean {}", m.name, whole.rects, whole.px, total / frames.max(1));
            assert!(whole.rects < 12_000, "{}: {}", m.name, whole.rects);
            assert!(worst <= 150 && worst_px <= 900, "{}: {worst} rects, {worst_px} px", m.name);
        }
        // a ball at rest draws nothing
        let mut g = playing(0, 0);
        let mut seen = frame(&mut Count::default(), &g);
        run(&mut g, FLAT, 5, 2_000);
        let mut c = Count::default();
        assert!(!update(&mut c, &g, &mut seen));
        assert_eq!(c.rects, 0);
    }

    #[test]
    #[ignore]
    fn pictures() {
        // `cargo test -p night-lot pictures -- --ignored`: every screen as a PPM in the temp dir, to look at
        let dir = std::env::temp_dir().join("night-lot");
        std::fs::create_dir_all(&dir).unwrap();
        for (g, what) in states() {
            let px = drawn(&g);
            let mut out = format!("P6 {SIZE} {SIZE} 255\n").into_bytes();
            for p in px {
                let c = Rgb::from565(p);
                out.extend([c.0, c.1, c.2]);
            }
            std::fs::write(dir.join(format!("{}.ppm", what.replace([' ', ','], "-"))), out).unwrap();
        }
        println!("{}", dir.display());
    }
}
