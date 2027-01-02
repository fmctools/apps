//! A swipe is read while it happens: where the finger went down, the latest point, and the way it has travelled.
//!
//! The board moves on the *release*, by the way the finger actually went. A touch that stays put is a tap (start
//! over, when the board is locked). The stock back swipe also starts with a touch, so only a touch that travelled
//! `MIN` px, more one way than the other, moves the tiles.

/// How far the finger must travel before it is a swipe rather than a tap.
pub const MIN: i32 = 24;

/// Which way a swipe went, if it is long enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swipes {
    down: Option<(i32, i32)>,
    latest: (i32, i32),
}

impl Swipes {
    pub fn down(&mut self, x: i32, y: i32) {
        self.down = Some((x, y));
        self.latest = (x, y);
    }

    /// A point the finger reached; the loader sends the latest one, so a skipped point costs nothing.
    pub fn moved(&mut self, x: i32, y: i32) {
        if self.down.is_some() {
            self.latest = (x, y);
        }
    }

    /// The finger lifted at `(x, y)`: the way the swipe went if it travelled far enough.
    pub fn up(&mut self, x: i32, y: i32) -> Option<Swipe> {
        if self.down.is_some() {
            self.latest = (x, y);
        }
        let from = self.down.take()?;
        let (dx, dy) = (self.latest.0 - from.0, self.latest.1 - from.1);
        if dx.abs() >= dy.abs() {
            if dx >= MIN {
                Some(Swipe::Right)
            } else if dx <= -MIN {
                Some(Swipe::Left)
            } else {
                None
            }
        } else if dy >= MIN {
            Some(Swipe::Down)
        } else if dy <= -MIN {
            Some(Swipe::Up)
        } else {
            None
        }
    }

    pub fn cancel(&mut self) {
        self.down = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swipe(from: (i32, i32), to: (i32, i32)) -> Option<Swipe> {
        let mut s = Swipes::default();
        s.down(from.0, from.1);
        s.moved(to.0, to.1);
        s.up(to.0, to.1)
    }

    #[test]
    fn each_way_is_the_way_the_finger_went() {
        assert_eq!(swipe((233, 240), (120, 240)), Some(Swipe::Left));
        assert_eq!(swipe((120, 240), (233, 240)), Some(Swipe::Right));
        assert_eq!(swipe((233, 380), (233, 200)), Some(Swipe::Up));
        assert_eq!(swipe((233, 200), (233, 380)), Some(Swipe::Down));
    }

    #[test]
    fn a_short_touch_is_no_swipe() {
        assert_eq!(swipe((233, 240), (233, 240)), None, "a tap");
        assert_eq!(swipe((233, 240), (233, 233)), None, "7 px is no swipe");
        assert_eq!(swipe((233, 240), (233, 240 + MIN - 1)), None);
        assert_eq!(swipe((233, 240), (233, 240 + MIN)), Some(Swipe::Down));
    }

    #[test]
    fn the_longer_way_of_the_finger_wins() {
        // mostly down, a little left: it is a swipe down
        assert_eq!(swipe((233, 200), (200, 300)), Some(Swipe::Down));
        // mostly right, a little up
        assert_eq!(swipe((150, 240), (300, 210)), Some(Swipe::Right));
    }

    #[test]
    fn the_release_point_counts_when_no_move_arrived() {
        let mut s = Swipes::default();
        s.down(233, 200);
        // an older loader sends no TOUCH_MOVE: the lift still tells the way
        assert_eq!(s.up(233, 320), Some(Swipe::Down));
        assert_eq!(s.up(233, 320), None, "one swipe per touch");
    }

    #[test]
    fn a_popup_cancels_the_touch() {
        let mut s = Swipes::default();
        s.down(233, 200);
        s.cancel();
        assert_eq!(s.up(233, 320), None);
    }
}
