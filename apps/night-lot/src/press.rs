//! A tap counts when the finger lifts, at the point it went down, and only if it stayed put: the stock back swipe
//! starts with a touch too, and must not act on the screen under it.

/// How far the finger may move, in pixels either way, and still be a tap. The loader takes the finger for its back
/// swipe at about 16 px, so this stays under that.
const SLOP: i32 = 10;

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

    /// The tap's point, if the finger went down here and stayed put.
    pub fn up(&mut self) -> Option<(i32, i32)> {
        self.at.take()
    }

    /// A button press, a pause or the app leaving drops a touch in progress.
    pub fn cancel(&mut self) {
        self.at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_counts_at_the_point_it_went_down() {
        let mut p = Press::default();
        assert_eq!(p.up(), None);
        p.down(100, 200);
        p.moved(108, 192);
        assert_eq!(p.up(), Some((100, 200)));
        assert_eq!(p.up(), None);
    }

    #[test]
    fn a_move_of_12_px_is_no_tap() {
        let mut p = Press::default();
        p.down(100, 200);
        p.moved(112, 200);
        assert_eq!(p.up(), None);
        p.down(100, 200);
        p.moved(100, 188);
        p.moved(100, 200);
        assert_eq!(p.up(), None);
    }

    #[test]
    fn a_swipe_from_the_rim_is_no_tap() {
        // the moves the loader sends before it takes the finger for the back swipe
        let mut p = Press::default();
        p.down(20, 150);
        p.moved(30, 150);
        p.moved(40, 150);
        assert_eq!(p.up(), None);
    }

    #[test]
    fn a_button_drops_the_touch() {
        let mut p = Press::default();
        p.down(233, 233);
        p.cancel();
        assert_eq!(p.up(), None);
    }
}
