//! Touch gestures of the trackpad: pure, no `Api`, so `cargo test` runs it on the computer.
//!
//! Layout (panel 466×466, centre 233,233):
//! - the pad disc, centre [`PAD_CX`], [`PAD_CY`], radius [`PAD_R`]: any touch not on a button moves the pointer;
//! - [`LMB`] and [`RMB`]: click on the touch down;
//! - [`SCROLL_UP`] and [`SCROLL_DOWN`]: scroll on the touch down and repeat while held;
//! - on the pad: a quick touch without travel is a tap = left click; a still hold of [`HOLD_MS`] starts a drag
//!   (the left button is held down until the finger lifts); moving the finger moves the pointer, scaled by the
//!   pointer speed (`gain`).

use crate::phone::{Act, Item};
use cmf_wp2_ui::motion::isqrt;

/// A rectangle on the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

pub const PAD_CX: i32 = 233;
pub const PAD_CY: i32 = 190;
pub const PAD_R: i32 = 126;
/// How far the finger dot goes from the centre of the pad (keeps the erase disc off the ring).
pub const DOT_MAX: i32 = 96;

pub const LMB: Rect = Rect { x: 96, y: 346, w: 120, h: 60 };
pub const RMB: Rect = Rect { x: 250, y: 346, w: 120, h: 60 };
pub const SCROLL_UP: Rect = Rect { x: 372, y: 148, w: 58, h: 60 };
pub const SCROLL_DOWN: Rect = Rect { x: 372, y: 216, w: 58, h: 60 };

/// The longest a touch may wander from where it started and still be a tap.
pub const TAP_SLOP: i32 = 12;
/// The longest a tap may last.
pub const TAP_MS: u32 = 500;
/// A still hold this long starts a drag: the left button is held down.
pub const HOLD_MS: u32 = 550;
/// The hold must not wander farther than this from where it started.
pub const HOLD_SLOP: i32 = 10;
/// Wheel steps of one press of an arrow button, and the hold-to-repeat timing.
pub const SCROLL_STEP: i16 = 3;
/// Wheel steps of one crown detent: the crown is the fine scroll wheel.
pub const CROWN_NOTCHES: i16 = 1;
pub const SCROLL_FIRST_MS: u32 = 420;
pub const SCROLL_REPEAT_MS: u32 = 150;
/// How long a button stays lit after a press.
pub const FLASH_MS: u32 = 140;
/// The largest move one item carries; the PC server takes up to 20000.
const MOVE_MAX: i32 = 30_000;

/// A button or scroll control on the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Lmb,
    Rmb,
    ScrollUp,
    ScrollDown,
}

impl Btn {
    pub const ALL: [Btn; 4] = [Btn::Lmb, Btn::Rmb, Btn::ScrollUp, Btn::ScrollDown];

    pub const fn rect(self) -> Rect {
        match self {
            Btn::Lmb => LMB,
            Btn::Rmb => RMB,
            Btn::ScrollUp => SCROLL_UP,
            Btn::ScrollDown => SCROLL_DOWN,
        }
    }

    pub fn at(x: i32, y: i32) -> Option<Btn> {
        Btn::ALL.into_iter().find(|b| b.rect().contains(x, y))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Touch {
    Pad { start: (i32, i32), last: (i32, i32), down_at: u32, slop: i32, dragging: bool },
    Btn { btn: Btn, repeat_at: Option<u32> },
}

fn reached(now: u32, at: u32) -> bool {
    (now.wrapping_sub(at) as i32) >= 0
}

fn left(now: u32, at: u32) -> u32 {
    (at.wrapping_sub(now) as i32).max(0) as u32
}

/// `(x, y)` clamped into the disc of radius `r` around (0, 0).
fn clamp_disc(x: i32, y: i32, r: i32) -> (i32, i32) {
    let d2 = x.saturating_mul(x).saturating_add(y.saturating_mul(y));
    if d2 <= r * r {
        return (x, y);
    }
    let d = (isqrt(d2 - 1) + 1).max(1); // rounded up: the scaled point is inside the disc
    ((x * r * 1024 / d) >> 10, (y * r * 1024 / d) >> 10)
}

/// Touch state of the pad and its buttons.
pub struct Gestures {
    touch: Option<Touch>,
    dot: (i32, i32),
    flash: Option<(Btn, u32)>,
}

impl Default for Gestures {
    fn default() -> Self {
        Gestures::new()
    }
}

impl Gestures {
    pub const fn new() -> Gestures {
        Gestures { touch: None, dot: (0, 0), flash: None }
    }

    /// Finger down at (x, y). On a button it clicks or starts scrolling now; anywhere else is the pad.
    pub fn down(&mut self, x: i32, y: i32, now: u32) -> Option<Item> {
        self.touch = None;
        self.flash = None;
        self.dot = (0, 0);
        let Some(btn) = Btn::at(x, y) else {
            self.touch = Some(Touch::Pad { start: (x, y), last: (x, y), down_at: now, slop: 0, dragging: false });
            return None;
        };
        let (repeat_at, item) = match btn {
            // clicks light up for a moment; a scroll button stays lit while the finger holds it
            Btn::Lmb => {
                self.flash = Some((btn, now.wrapping_add(FLASH_MS)));
                (None, Item::act(Act::Click(b'l')))
            }
            Btn::Rmb => {
                self.flash = Some((btn, now.wrapping_add(FLASH_MS)));
                (None, Item::act(Act::Click(b'r')))
            }
            Btn::ScrollUp => (Some(now.wrapping_add(SCROLL_FIRST_MS)), Item::act(Act::Scroll(SCROLL_STEP))),
            Btn::ScrollDown => (Some(now.wrapping_add(SCROLL_FIRST_MS)), Item::act(Act::Scroll(-SCROLL_STEP))),
        };
        self.touch = Some(Touch::Btn { btn, repeat_at });
        Some(item)
    }

    /// The finger moved to (x, y) on the pad: a relative move of `gain` × the finger's travel.
    pub fn moved(&mut self, x: i32, y: i32, gain: i32) -> Option<Item> {
        let Some(Touch::Pad { start, last, slop, .. }) = &mut self.touch else {
            return None;
        };
        let dx = x - last.0;
        let dy = y - last.1;
        *last = (x, y);
        let far = (x - start.0).abs().max((y - start.1).abs());
        *slop = (*slop).max(far);
        // The finger dot follows the finger, kept inside the pad.
        let (nx, ny) = clamp_disc(self.dot.0.saturating_add(dx), self.dot.1.saturating_add(dy), DOT_MAX);
        self.dot = (nx, ny);
        let sx = dx.saturating_mul(gain).clamp(-MOVE_MAX, MOVE_MAX);
        let sy = dy.saturating_mul(gain).clamp(-MOVE_MAX, MOVE_MAX);
        if sx == 0 && sy == 0 {
            return None;
        }
        Some(Item::mv(sx as i16, sy as i16))
    }

    /// Finger up: a tap is a left click, the end of a drag releases the left button.
    pub fn up(&mut self, now: u32) -> Option<Item> {
        let touch = self.touch.take();
        self.dot = (0, 0);
        match touch? {
            Touch::Pad { down_at, slop, dragging, .. } => {
                if dragging {
                    Some(Item::act(Act::Up(b'l')))
                } else if slop <= TAP_SLOP && now.wrapping_sub(down_at) <= TAP_MS {
                    Some(Item::act(Act::Click(b'l')))
                } else {
                    None
                }
            }
            Touch::Btn { .. } => None,
        }
    }

    /// Timers: a still hold starts a drag (returns its `Down`), a held scroll button repeats.
    pub fn tick(&mut self, now: u32) -> Option<Item> {
        if let Some((_, until)) = self.flash
            && reached(now, until)
        {
            self.flash = None;
        }
        match &mut self.touch {
            Some(Touch::Pad { down_at, slop, dragging, .. }) => {
                if !*dragging && *slop <= HOLD_SLOP && reached(now, down_at.wrapping_add(HOLD_MS)) {
                    *dragging = true;
                    return Some(Item::act(Act::Down(b'l')));
                }
                None
            }
            Some(Touch::Btn { btn, repeat_at }) => {
                let at = (*repeat_at)?;
                if !reached(now, at) {
                    return None;
                }
                let step = if *btn == Btn::ScrollUp { SCROLL_STEP } else { -SCROLL_STEP };
                *repeat_at = Some(now.wrapping_add(SCROLL_REPEAT_MS));
                Some(Item::act(Act::Scroll(step)))
            }
            None => None,
        }
    }

    /// Ms until the next timer (drag hold, scroll repeat, button flash), `u32::MAX` for none.
    pub fn wait(&self, now: u32) -> u32 {
        let mut w = u32::MAX;
        match &self.touch {
            Some(Touch::Pad { down_at, slop, dragging, .. }) if !*dragging && *slop <= HOLD_SLOP => {
                w = w.min(left(now, down_at.wrapping_add(HOLD_MS)));
            }
            Some(Touch::Btn { repeat_at: Some(at), .. }) => w = w.min(left(now, *at)),
            _ => {}
        }
        if let Some((_, until)) = self.flash
            && !reached(now, until)
        {
            w = w.min(left(now, until));
        }
        w
    }

    /// `PAUSE` or leaving the app: forget the touch. If a drag was held, its release is returned to send.
    pub fn interrupt(&mut self) -> Option<Item> {
        let touch = self.touch.take();
        self.dot = (0, 0);
        self.flash = None;
        match touch {
            Some(Touch::Pad { dragging: true, .. }) => Some(Item::act(Act::Up(b'l'))),
            _ => None,
        }
    }

    /// Where the finger dot is, relative to the pad's centre.
    pub fn dot(&self) -> (i32, i32) {
        self.dot
    }

    pub fn touching_pad(&self) -> bool {
        matches!(self.touch, Some(Touch::Pad { .. }))
    }

    pub fn dragging(&self) -> bool {
        matches!(self.touch, Some(Touch::Pad { dragging: true, .. }))
    }

    /// A button is down under the finger, or still lit from a press.
    pub fn pressed(&self, btn: Btn, now: u32) -> bool {
        if let Some(Touch::Btn { btn: b, .. }) = self.touch
            && b == btn
        {
            return true;
        }
        matches!(self.flash, Some((b, until)) if b == btn && !reached(now, until))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap_pad(g: &mut Gestures, at: u32) -> Option<Item> {
        assert_eq!(g.down(PAD_CX, PAD_CY, at), None);
        g.up(at + 80)
    }

    #[test]
    fn layout_stays_on_the_round_panel_and_does_not_overlap() {
        let r2 = 233 * 233;
        for b in Btn::ALL {
            let r = b.rect();
            for (x, y) in [(r.x, r.y), (r.x + r.w - 1, r.y), (r.x, r.y + r.h - 1), (r.x + r.w - 1, r.y + r.h - 1)] {
                let (dx, dy) = (x - 233, y - 233);
                assert!(dx * dx + dy * dy < r2, "{b:?} corner ({x},{y}) off the panel");
            }
        }
        for (i, a) in Btn::ALL.iter().enumerate() {
            for b in &Btn::ALL[i + 1..] {
                let (ra, rb) = (a.rect(), b.rect());
                let apart = ra.x + ra.w <= rb.x || rb.x + rb.w <= ra.x || ra.y + ra.h <= rb.y || rb.y + rb.h <= ra.y;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
        // the pad ring and the controls do not touch
        for b in Btn::ALL {
            let r = b.rect();
            let nx = PAD_CX.clamp(r.x, r.x + r.w - 1);
            let ny = PAD_CY.clamp(r.y, r.y + r.h - 1);
            let d = ((nx - PAD_CX).pow(2) + (ny - PAD_CY).pow(2)) as f64;
            assert!(d > (PAD_R as f64 + 4.0).powi(2), "{b:?} touches the pad ring");
        }
    }

    #[test]
    fn a_tap_on_the_pad_is_a_left_click() {
        let mut g = Gestures::new();
        assert_eq!(g.down(PAD_CX, PAD_CY, 1000), None);
        assert!(g.touching_pad());
        assert_eq!(g.up(1080), Some(Item::act(Act::Click(b'l'))));
        assert!(!g.touching_pad());
        assert_eq!(g.dot(), (0, 0));
    }

    #[test]
    fn a_move_within_the_slop_is_still_a_tap() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        assert_eq!(g.moved(210, 200, 2), Some(Item::mv(20, 0)));
        assert_eq!(g.up(100), Some(Item::act(Act::Click(b'l'))));
    }

    #[test]
    fn a_tap_may_wander_only_a_little() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        assert_eq!(g.moved(207, 206, 2), Some(Item::mv(14, 12)));
        assert_eq!(g.up(100), Some(Item::act(Act::Click(b'l'))), "7 px: a tap");
        g.down(200, 200, 0);
        g.moved(213, 200, 2);
        assert_eq!(g.up(100), None, "13 px: no tap");
    }

    #[test]
    fn a_long_touch_is_no_tap() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        assert_eq!(g.tick(549), None);
        assert_eq!(g.wait(500), 50);
        assert_eq!(g.up(TAP_MS + 1), None);
    }

    #[test]
    fn moves_are_scaled_by_gain() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        assert_eq!(g.moved(205, 197, 1), Some(Item::mv(5, -3)));
        assert_eq!(g.moved(205, 197, 2), None, "no travel, no item");
        assert_eq!(g.moved(210, 197, 3), Some(Item::mv(15, 0)));
    }

    #[test]
    fn the_dot_follows_the_finger_inside_the_pad() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        g.moved(220, 190, 2);
        assert_eq!(g.dot(), (20, -10));
        g.moved(420, 190, 2);
        let (x, y) = g.dot();
        assert!(x * x + y * y <= DOT_MAX * DOT_MAX, "dot {x},{y} left the pad");
        assert!(x > 80 && y < 0);
        g.up(100);
        assert_eq!(g.dot(), (0, 0));
    }

    #[test]
    fn a_still_hold_starts_a_drag_and_the_lift_releases_it() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        assert_eq!(g.tick(549), None);
        assert_eq!(g.wait(0), HOLD_MS);
        assert_eq!(g.tick(HOLD_MS), Some(Item::act(Act::Down(b'l'))));
        assert!(g.dragging());
        assert_eq!(g.tick(HOLD_MS + 100), None, "only once");
        assert_eq!(g.wait(HOLD_MS + 100), u32::MAX);
        assert_eq!(g.moved(240, 200, 2), Some(Item::mv(80, 0)));
        assert_eq!(g.up(900), Some(Item::act(Act::Up(b'l'))));
        assert!(!g.dragging());
    }

    #[test]
    fn moving_cancels_the_hold_until_the_next_touch() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        g.moved(211, 200, 2);
        assert_eq!(g.wait(100), u32::MAX, "no hold timer after moving past the slop");
        assert_eq!(g.tick(HOLD_MS * 2), None);
        assert!(!g.dragging());
        // moving back inside the slop does not bring the hold back
        g.moved(202, 200, 2);
        assert_eq!(g.tick(HOLD_MS * 3), None);
    }

    #[test]
    fn a_pause_or_exit_releases_a_held_drag() {
        let mut g = Gestures::new();
        g.down(200, 200, 0);
        g.tick(HOLD_MS);
        assert_eq!(g.interrupt(), Some(Item::act(Act::Up(b'l'))));
        assert!(!g.dragging());
        assert_eq!(g.interrupt(), None);
        // no drag: nothing to release
        g.down(200, 200, 0);
        g.moved(230, 200, 2);
        assert_eq!(g.interrupt(), None);
    }

    #[test]
    fn buttons_click_on_the_down() {
        let mut g = Gestures::new();
        assert_eq!(g.down(150, 370, 100), Some(Item::act(Act::Click(b'l'))));
        assert!(g.pressed(Btn::Lmb, 100));
        assert!(!g.pressed(Btn::Rmb, 100));
        assert_eq!(g.up(110), None, "a button does not click again on the lift");
        assert!(g.pressed(Btn::Lmb, 110), "lit for a moment");
        assert_eq!(g.wait(110), FLASH_MS - 10);
        assert_eq!(g.tick(100 + FLASH_MS), None);
        assert!(!g.pressed(Btn::Lmb, 100 + FLASH_MS));
        assert_eq!(g.down(320, 370, 1000), Some(Item::act(Act::Click(b'r'))));
        assert!(g.pressed(Btn::Rmb, 1000));
    }

    #[test]
    fn scroll_presses_and_repeats_while_held() {
        let mut g = Gestures::new();
        assert_eq!(g.down(400, 170, 0), Some(Item::act(Act::Scroll(SCROLL_STEP))));
        assert!(g.pressed(Btn::ScrollUp, 0));
        assert_eq!(g.wait(0), SCROLL_FIRST_MS);
        assert_eq!(g.tick(SCROLL_FIRST_MS - 1), None);
        assert_eq!(g.tick(SCROLL_FIRST_MS), Some(Item::act(Act::Scroll(SCROLL_STEP))));
        assert_eq!(g.wait(SCROLL_FIRST_MS), SCROLL_REPEAT_MS);
        assert_eq!(g.tick(SCROLL_FIRST_MS + SCROLL_REPEAT_MS), Some(Item::act(Act::Scroll(SCROLL_STEP))));
        assert_eq!(g.up(SCROLL_FIRST_MS + SCROLL_REPEAT_MS + 1), None);
        assert!(!g.pressed(Btn::ScrollUp, SCROLL_FIRST_MS + SCROLL_REPEAT_MS + 1));
        // down scrolls the other way
        assert_eq!(g.down(400, 240, 5000), Some(Item::act(Act::Scroll(-SCROLL_STEP))));
        assert_eq!(g.tick(5000 + SCROLL_FIRST_MS), Some(Item::act(Act::Scroll(-SCROLL_STEP))));
        assert!(g.pressed(Btn::ScrollDown, 5000 + SCROLL_FIRST_MS));
    }

    #[test]
    fn a_touch_on_a_button_never_moves_the_pointer() {
        let mut g = Gestures::new();
        g.down(150, 370, 0);
        assert_eq!(g.moved(300, 200, 2), None);
        assert!(!g.touching_pad());
        assert_eq!(g.tick(HOLD_MS * 2), None);
    }
}
