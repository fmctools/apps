//! The screen: a round vial lying flat, a tube on an edge, the angle under it. Redraws only what moved.

use crate::level::{Edge, Mode, flat_offset, label, tenths, travel};
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, Surface, draw, font, text};

const FLUID: Rgb = Rgb(24, 30, 20);
const RIM: Rgb = Rgb(96, 96, 96);
const MARK: Rgb = Rgb(150, 150, 150);
const DIM: Rgb = Rgb(132, 130, 132);
const GREEN: Rgb = Rgb(60, 220, 110);
const BUTTON: Rgb = Rgb(52, 52, 52);

/// Centre of the vial and of the tube.
const CY: i32 = 202;
const VIAL_R: i32 = 124;
const RIM_W: i32 = 4;
const BUBBLE_R: i32 = 26;
/// Half the tube's length and its height.
const TUBE_HALF: i32 = 132;
const TUBE_H: i32 = 64;
/// The tube's bubble: half its length, half its height.
const PILL_HALF: i32 = 34;
const PILL_R: i32 = 22;

const MODE_Y: i32 = 40;
const NUM_Y: i32 = 346;
const PITCH: i32 = 6;
const DOT: i32 = 5;
/// The one button: Zero, or Reset once zeroed.
const BUTTON_BOX: (i32, i32, i32, i32) = (C - 52, 404, 104, 38);

/// Where the bubble's centre may go, from the vial's centre: its rim never touches the vial's.
pub const FLAT_TRAVEL: i32 = VIAL_R - RIM_W - BUBBLE_R - 4;
pub const TUBE_TRAVEL: i32 = TUBE_HALF - RIM_W - PILL_HALF - 4;

/// One frame's worth of state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub mode: Mode,
    /// Zeroed readings, millidegrees ([`crate::level::raw`] minus the zero).
    pub angle: [i32; 2],
    /// How far off level, millidegrees.
    pub off: i32,
    pub level: bool,
    pub zeroed: bool,
    /// The Zero button was just pressed with the watch too far off for a zero.
    pub refused: bool,
}

/// What is on the screen now, so the next frame only repaints the difference.
#[derive(Default)]
pub struct View {
    last: Option<Shown>,
    bubble: (i32, i32),
    /// The angle's extent, x from and to.
    num: (i32, i32),
    message: bool,
}

pub fn button_hit(x: i32, y: i32) -> bool {
    let (rx, ry, rw, rh) = BUTTON_BOX;
    x >= rx - 10 && x < rx + rw + 10 && y >= ry - 10 && y < ry + rh + 10
}

/// The line at the top: the mode, whether it is zeroed, or why the last Zero did nothing.
pub fn mode_line(m: Mode, zeroed: bool, refused: bool) -> &'static str {
    match (m, zeroed, refused) {
        (_, _, true) => "Too far off to zero",
        (Mode::Flat, false, _) => "Flat",
        (Mode::Flat, true, _) => "Flat, zeroed",
        (Mode::Edge(_), false, _) => "Edge",
        (Mode::Edge(_), true, _) => "Edge, zeroed",
    }
}

fn tint(level: bool) -> Rgb {
    if level { GREEN } else { WHITE }
}

impl View {
    /// Forget what is on the screen: the next [`View::draw`] paints all of it.
    pub fn invalidate(&mut self) {
        self.last = None;
    }

    /// A screen with only a line of text (no sensor, an old loader).
    pub fn message(&mut self, s: &mut impl Surface, line: &str) {
        s.rect(0, 0, cmf_wp2_ui::SIZE, cmf_wp2_ui::SIZE, BLACK.rgb565());
        font::centre(s, C, C - 10, line, WHITE.rgb565());
        self.last = None;
        self.message = true;
    }

    pub fn draw(&mut self, s: &mut impl Surface, now: Shown) {
        let full = match self.last {
            Some(l) => l.mode != now.mode || self.message,
            None => true,
        };
        if full {
            self.message = false;
            s.rect(0, 0, cmf_wp2_ui::SIZE, cmf_wp2_ui::SIZE, BLACK.rgb565());
            vial(s, now.mode);
            self.num = (C, C);
        }
        let last = if full { None } else { self.last };
        let line = mode_line(now.mode, now.zeroed, now.refused);
        if last.is_none_or(|l| mode_line(l.mode, l.zeroed, l.refused) != line) {
            s.rect(C - 130, MODE_Y - 4, 260, font::HEIGHT + 8, BLACK.rgb565());
            font::centre(s, C, MODE_Y, line, DIM.rgb565());
        }
        let bubble = position(now);
        if last.is_none_or(|l| bubble != self.bubble || l.level != now.level) {
            if last.is_some() {
                erase(s, now.mode, self.bubble);
            }
            paint_bubble(s, now.mode, bubble, tint(now.level));
            marks(s, now.mode);
            self.bubble = bubble;
        }
        if last.is_none_or(|l| tenths(l.off) != tenths(now.off) || l.level != now.level) {
            self.num = number(s, now.off, tint(now.level), self.num);
        }
        if last.is_none_or(|l| l.zeroed != now.zeroed) {
            let (x, y, w, h) = BUTTON_BOX;
            s.rect(x - 1, y - 1, w + 2, h + 2, BLACK.rgb565());
            draw::rrect(s, x, y, w, h, h / 2, BUTTON, BLACK);
            font::centre(s, C, y + 9, if now.zeroed { "Reset" } else { "Zero" }, WHITE.rgb565());
        }
        self.last = Some(now);
    }
}

/// The bubble's centre on screen.
fn position(now: Shown) -> (i32, i32) {
    match now.mode {
        Mode::Flat => {
            let (dx, dy) = flat_offset(now.angle, FLAT_TRAVEL);
            (C + dx, CY + dy)
        }
        Mode::Edge(e) if e.across() => (C + travel(now.angle[0], TUBE_TRAVEL), CY),
        Mode::Edge(_) => (C, CY + travel(now.angle[0], TUBE_TRAVEL)),
    }
}

/// The tube's box: x, y, w, h.
fn tube(e: Edge) -> (i32, i32, i32, i32) {
    if e.across() {
        (C - TUBE_HALF, CY - TUBE_H / 2, 2 * TUBE_HALF, TUBE_H)
    } else {
        (C - TUBE_H / 2, CY - TUBE_HALF, TUBE_H, 2 * TUBE_HALF)
    }
}

fn vial(s: &mut impl Surface, m: Mode) {
    match m {
        Mode::Flat => {
            draw::disc(s, C, CY, VIAL_R, RIM, BLACK);
            draw::disc(s, C, CY, VIAL_R - RIM_W, FLUID, RIM);
        }
        Mode::Edge(e) => {
            let (x, y, w, h) = tube(e);
            draw::rrect(s, x, y, w, h, TUBE_H / 2, RIM, BLACK);
            draw::rrect(s, x + RIM_W, y + RIM_W, w - 2 * RIM_W, h - 2 * RIM_W, TUBE_H / 2 - RIM_W, FLUID, RIM);
        }
    }
}

fn bubble_box(m: Mode, (x, y): (i32, i32)) -> (i32, i32, i32, i32) {
    match m {
        Mode::Flat => (x - BUBBLE_R, y - BUBBLE_R, 2 * BUBBLE_R, 2 * BUBBLE_R),
        Mode::Edge(e) if e.across() => (x - PILL_HALF, y - PILL_R, 2 * PILL_HALF, 2 * PILL_R),
        Mode::Edge(_) => (x - PILL_R, y - PILL_HALF, 2 * PILL_R, 2 * PILL_HALF),
    }
}

fn paint_bubble(s: &mut impl Surface, m: Mode, at: (i32, i32), c: Rgb) {
    let (x, y, w, h) = bubble_box(m, at);
    match m {
        Mode::Flat => draw::disc(s, at.0, at.1, BUBBLE_R, c, FLUID),
        Mode::Edge(_) => draw::rrect(s, x, y, w, h, PILL_R, c, FLUID),
    }
}

/// Fluid over the old bubble: it never reaches the rim, so a box of fluid one pixel larger clears it.
fn erase(s: &mut impl Surface, m: Mode, at: (i32, i32)) {
    let (x, y, w, h) = bubble_box(m, at);
    s.rect(x - 1, y - 1, w + 2, h + 2, FLUID.rgb565());
}

/// Where the bubble sits when level: a ring flat, two lines on an edge. Drawn over the bubble, as lines on a vial's
/// glass; both clear the bubble when it is level.
fn marks(s: &mut impl Surface, m: Mode) {
    let gap = travel(crate::level::LEVEL, if m == Mode::Flat { FLAT_TRAVEL } else { TUBE_TRAVEL });
    match m {
        Mode::Flat => {
            let r = BUBBLE_R + gap + 2;
            ring(s, C, CY, r, r + 2);
            s.rect(C - VIAL_R + RIM_W + 6, CY, VIAL_R - RIM_W - 6 - r - 6, 1, MARK.rgb565());
            s.rect(C + r + 7, CY, VIAL_R - RIM_W - 6 - r - 6, 1, MARK.rgb565());
            s.rect(C, CY - VIAL_R + RIM_W + 6, 1, VIAL_R - RIM_W - 6 - r - 6, MARK.rgb565());
            s.rect(C, CY + r + 7, 1, VIAL_R - RIM_W - 6 - r - 6, MARK.rgb565());
        }
        Mode::Edge(e) => {
            let d = PILL_HALF + gap + 3;
            let len = TUBE_H - 2 * RIM_W - 12;
            for side in [-1, 1] {
                if e.across() {
                    s.rect(C + side * d - 1, CY - len / 2, 2, len, MARK.rgb565());
                } else {
                    s.rect(C - len / 2, CY + side * d - 1, len, 2, MARK.rgb565());
                }
            }
        }
    }
}

/// A thin ring with its hole untouched.
fn ring(s: &mut impl Surface, cx: i32, cy: i32, r0: i32, r1: i32) {
    for dy in -r1..=r1 {
        let outer = ((r1 * r1 - dy * dy) as u32).isqrt() as i32;
        let inner = if dy.abs() < r0 { ((r0 * r0 - dy * dy) as u32).isqrt() as i32 } else { -1 };
        if inner < 0 {
            s.rect(cx - outer, cy + dy, 2 * outer + 1, 1, MARK.rgb565());
        } else {
            s.rect(cx - outer, cy + dy, outer - inner, 1, MARK.rgb565());
            s.rect(cx + inner + 1, cy + dy, outer - inner, 1, MARK.rgb565());
        }
    }
}

/// The angle in dot-matrix digits and a degree ring, centred; each dot overwrites the old one (no clear, no flicker)
/// and only what the old one covered beyond the new is cleared. Returns the new extent.
fn number(s: &mut impl Surface, off: i32, c: Rgb, old: (i32, i32)) -> (i32, i32) {
    let mut buf = [0u8; 6];
    let t = label(tenths(off), &mut buf);
    const DEG_W: i32 = 22;
    let w = text::chars(t) as i32 * 8 * PITCH + DEG_W;
    let x0 = C - w / 2;
    text::dots_opaque(s, x0, NUM_Y, t, PITCH, DOT, c.rgb565(), BLACK.rgb565());
    let h = 8 * PITCH;
    // the gap and the ring's box: an older, wider number may have had digits here
    s.rect(x0 + w - DEG_W, NUM_Y, DEG_W, h, BLACK.rgb565());
    draw::ring(s, x0 + w - DEG_W + 14, NUM_Y + 7, 4, 7, c, BLACK);
    if old.0 < x0 {
        s.rect(old.0, NUM_Y, x0 - old.0, h, BLACK.rgb565());
    }
    if old.1 > x0 + w {
        s.rect(x0 + w, NUM_Y, old.1 - x0 - w, h, BLACK.rgb565());
    }
    (x0, x0 + w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Fb, SIZE, geom};

    fn shown(mode: Mode, angle: [i32; 2], level: bool, zeroed: bool) -> Shown {
        let off = crate::level::off(mode, angle);
        Shown { mode, angle, off, level, zeroed, refused: false }
    }

    fn px() -> Vec<u16> {
        vec![0; (SIZE * SIZE) as usize]
    }

    #[test]
    fn everything_inside_the_circle() {
        // the vial, tubes, number and button all sit inside the round panel with margin
        assert!(VIAL_R + (CY - C).abs() + 6 <= C);
        let (x, y, w, h) = BUTTON_BOX;
        let (l, r) = geom::chord(y, y + h, 6);
        assert!(x >= l && x + w <= r);
        let (l, r) = geom::chord(NUM_Y, NUM_Y + 8 * PITCH, 6);
        let w = 5 * 8 * PITCH + 22; // "180.0" and the degree ring
        assert!(C - w / 2 >= l && C + w / 2 <= r);
        for e in Edge::ALL {
            let (x, y, w, h) = tube(e);
            let (l, r) = geom::chord(y, y + h, 6);
            assert!(x >= l && x + w <= r, "{e:?}");
            assert!(y + h < NUM_Y && y > MODE_Y + font::HEIGHT, "{e:?}");
        }
    }

    #[test]
    fn bubble_stays_in_the_fluid() {
        for a in [0, 400, 5_000, 90_000, -90_000] {
            for m in [Mode::Flat, Mode::Edge(Edge::Bottom), Mode::Edge(Edge::Left)] {
                let (x, y) = position(shown(m, [a, a / 2], false, false));
                let (bx, by, bw, bh) = bubble_box(m, (x, y));
                match m {
                    Mode::Flat => {
                        let d = (((x - C).pow(2) + (y - CY).pow(2)) as u32).isqrt() as i32;
                        assert!(d + BUBBLE_R < VIAL_R - RIM_W, "{a}");
                    }
                    Mode::Edge(e) => {
                        let (tx, ty, tw, th) = tube(e);
                        assert!(bx > tx + RIM_W && by > ty + RIM_W - 1 && bx + bw < tx + tw - RIM_W && by + bh <= ty + th - RIM_W + 1);
                    }
                }
            }
        }
    }

    #[test]
    fn level_turns_green_and_moves_back() {
        let mut p = px();
        let mut fb = Fb::new(&mut p);
        let mut v = View::default();
        v.draw(&mut fb, shown(Mode::Flat, [3000, 0], false, false));
        // tilted right: the bubble is right of centre, white
        let (bx, _) = position(shown(Mode::Flat, [3000, 0], false, false));
        assert!(bx > C + 20);
        assert_eq!(fb.at(bx + 8, CY + 12), WHITE.rgb565());
        v.draw(&mut fb, shown(Mode::Flat, [100, 0], true, true));
        let (cx, _) = position(shown(Mode::Flat, [100, 0], true, true));
        assert_eq!(fb.at(cx, CY + 10), GREEN.rgb565());
        // the old place is fluid again (off the cross lines and the ring)
        assert_eq!(fb.at(bx + 15, CY + 15), FLUID.rgb565());
        // the button is there zeroed or not (Zero, then Reset)
        assert_eq!(fb.at(BUTTON_BOX.0 + 6, BUTTON_BOX.1 + BUTTON_BOX.3 / 2), BUTTON.rgb565());
        v.draw(&mut fb, shown(Mode::Flat, [100, 0], true, false));
        assert_eq!(fb.at(BUTTON_BOX.0 + 6, BUTTON_BOX.1 + BUTTON_BOX.3 / 2), BUTTON.rgb565());
    }

    #[test]
    fn a_still_frame_draws_nothing() {
        let mut p = px();
        let mut fb = Fb::new(&mut p);
        let mut v = View::default();
        let s = shown(Mode::Edge(Edge::Bottom), [-1500, 0], false, false);
        v.draw(&mut fb, s);
        let before = fb.rects;
        v.draw(&mut fb, s);
        assert_eq!(fb.rects, before);
    }

    #[test]
    fn edge_tube_follows_the_edge() {
        let mut p = px();
        let mut fb = Fb::new(&mut p);
        let mut v = View::default();
        v.draw(&mut fb, shown(Mode::Edge(Edge::Bottom), [0, 0], false, false));
        assert_eq!(fb.at(C - TUBE_HALF + 20, CY), FLUID.rgb565());
        assert_eq!(fb.at(C, CY - TUBE_HALF + 20), BLACK.rgb565());
        v.draw(&mut fb, shown(Mode::Edge(Edge::Right), [0, 0], false, false));
        assert_eq!(fb.at(C, CY - TUBE_HALF + 20), FLUID.rgb565());
        assert_eq!(fb.at(C - TUBE_HALF + 20, CY), BLACK.rgb565());
    }

    #[test]
    fn redrawn_number_matches_a_fresh_one() {
        // swinging from flat to an edge passes 45.3 on its way back to 1.0
        let mut p = px();
        let mut fb = Fb::new(&mut p);
        let mut v = View::default();
        let m = Mode::Edge(Edge::Bottom);
        for a in [2_000, 45_300, 123_400, 1_000] {
            v.draw(&mut fb, shown(m, [a, 0], false, false));
        }
        let mut q = px();
        let mut fresh = Fb::new(&mut q);
        View::default().draw(&mut fresh, shown(m, [1_000, 0], false, false));
        for y in NUM_Y..NUM_Y + 8 * PITCH {
            for x in 0..SIZE {
                assert_eq!(fb.at(x, y), fresh.at(x, y), "{x},{y}");
            }
        }
    }

    #[test]
    fn shorter_number_leaves_nothing_behind() {
        let mut p = px();
        let mut fb = Fb::new(&mut p);
        let mut v = View::default();
        v.draw(&mut fb, shown(Mode::Flat, [45_000, 0], false, false));
        v.draw(&mut fb, shown(Mode::Flat, [1_000, 0], false, false));
        let (x0, x1) = v.num;
        for y in NUM_Y..NUM_Y + 8 * PITCH {
            for x in (C - 200)..x0 {
                assert_eq!(fb.at(x, y), 0, "{x},{y}");
            }
            for x in x1..(C + 200) {
                assert_eq!(fb.at(x, y), 0, "{x},{y}");
            }
        }
    }

    #[test]
    fn only_the_button_zeros_and_the_top_line_says_so() {
        assert!(button_hit(C, BUTTON_BOX.1 + 10));
        assert!(!button_hit(C, CY), "the vial is no button");
        assert!(!button_hit(C, NUM_Y), "nor the angle");
        assert_eq!(mode_line(Mode::Flat, false, false), "Flat");
        assert_eq!(mode_line(Mode::Flat, true, false), "Flat, zeroed");
        assert_eq!(mode_line(Mode::Edge(Edge::Left), true, false), "Edge, zeroed");
        assert_eq!(mode_line(Mode::Flat, true, true), "Too far off to zero");
        // the line follows the zero without a full redraw, and nothing of the longer text is left
        let mut p = px();
        let mut fb = Fb::new(&mut p);
        let mut v = View::default();
        v.draw(&mut fb, shown(Mode::Flat, [100, 0], true, false));
        let mut z = shown(Mode::Flat, [100, 0], true, true);
        z.refused = true;
        v.draw(&mut fb, z);
        v.draw(&mut fb, shown(Mode::Flat, [100, 0], true, true));
        let mut fresh = px();
        let mut fb2 = Fb::new(&mut fresh);
        View::default().draw(&mut fb2, shown(Mode::Flat, [100, 0], true, true));
        for y in MODE_Y - 4..MODE_Y + font::HEIGHT + 4 {
            for x in C - 130..C + 130 {
                assert_eq!(fb.at(x, y), fb2.at(x, y), "({x}, {y})");
            }
        }
    }
}
