//! A tap counts when the finger lifts, at the point it went down, and only if it stayed put. A back swipe starts with
//! a touch too: the app gets TOUCH_DOWN on first contact, then TOUCH_MOVE points (with `Api::touch_moves(true)`), then
//! TOUCH_UP when the swipe takes the finger or at the lift, and the swipe's BUTTON last. Acting on TOUCH_DOWN would
//! act on the screen under every swipe.
//!
//! Feed it every touch event and cancel it on BUTTON and PAUSE. The point of a tap is the TOUCH_DOWN one: the
//! loader's TOUCH_UP point is where the finger left, which on a swipe is far from where it landed.

/// How far the finger may move, in pixels either way, and still be a tap. Below the 16 px at which the Watch Pro 2
/// loader's back swipe takes the finger, so every swipe it takes has moved too far to count.
pub const SLOP: i32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Press {
    at: Option<(i32, i32)>,
}

impl Press {
    pub fn down(&mut self, x: i32, y: i32) {
        self.at = Some((x, y));
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        if self.at.is_some_and(|(x0, y0)| (x - x0).abs() > SLOP || (y - y0).abs() > SLOP) {
            self.at = None;
        }
    }

    /// The finger lifted at (x, y): the tap's point, if it went down here and stayed put. The lift point is checked
    /// too, for a loader that sends no TOUCH_MOVE.
    pub fn up(&mut self, x: i32, y: i32) -> Option<(i32, i32)> {
        self.moved(x, y);
        self.at.take()
    }

    pub fn cancel(&mut self) {
        self.at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_counts_at_its_down_point() {
        let mut p = Press::default();
        assert_eq!(p.up(100, 200), None, "no down, no tap");
        p.down(100, 200);
        p.moved(108, 193);
        assert_eq!(p.up(104, 196), Some((100, 200)));
        assert_eq!(p.up(100, 200), None, "one tap per down");
        // 12 px is a drag, not a tap
        p.down(100, 200);
        p.moved(112, 200);
        assert_eq!(p.up(100, 200), None);
    }

    #[test]
    fn a_back_swipe_is_no_tap() {
        // the Watch Pro 2 loader takes the finger after 16 px right: TOUCH_UP comes at the take point
        let mut p = Press::default();
        p.down(80, 120);
        assert_eq!(p.up(96, 120), None);
        // the Watch 3 Pro's stock swipe: moves first, then the lift far right
        p.down(110, 190);
        p.moved(200, 190);
        p.moved(300, 190);
        assert_eq!(p.up(400, 190), None);
        // moved away and back: still no tap
        p.down(110, 190);
        p.moved(140, 190);
        assert_eq!(p.up(110, 190), None);
    }

    #[test]
    fn a_swipe_button_or_popup_cancels() {
        let mut p = Press::default();
        p.down(233, 233);
        p.cancel();
        assert_eq!(p.up(233, 233), None);
    }

    #[test]
    fn scrolling_is_no_tap() {
        let mut p = Press::default();
        p.down(233, 300);
        p.moved(233, 280);
        assert_eq!(p.up(233, 300), None);
    }
}
