//! A tap counts when the finger lifts, at the point it went down, and only if it stayed put: the stock back swipe
//! starts with a touch too, and must not act on the screen under it.

/// How far the finger may move, in pixels either way, and still be a tap.
const SLOP: i32 = 24;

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

    pub fn cancel(&mut self) {
        self.at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_and_swipes() {
        let mut p = Press::default();
        assert_eq!(p.up(), None);
        p.down(100, 200);
        p.moved(110, 190);
        assert_eq!(p.up(), Some((100, 200)));
        assert_eq!(p.up(), None);
        // a right swipe is no tap
        p.down(30, 233);
        p.moved(130, 233);
        p.moved(100, 233);
        assert_eq!(p.up(), None);
        p.down(30, 233);
        p.cancel();
        assert_eq!(p.up(), None);
    }
}
