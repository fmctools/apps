//! The pages' scrolling, as the stock pager's: a page a crown step, and under the finger with a snap at the lift.

use cmf_wp2_ui::SIZE;
use cmf_wp2_ui::motion::{Tween, ease_out};

/// How long a page takes to settle.
const SNAP_MS: u32 = 240;
/// A finger that moves less is a tap (LVGL's scroll limit).
const TAP: i32 = 10;
/// A drag this far turns the page, a shorter one springs back.
const TURN: i32 = SIZE / 6;

pub struct Scroll {
    /// The page shown, or on its way in.
    pub page: usize,
    /// Px from the top of the first page.
    pos: Tween,
    /// While a finger is down: its y, the position then, and whether it drags.
    finger: Option<(i32, i32, bool)>,
}

impl Scroll {
    pub const fn new() -> Scroll {
        Scroll { page: 0, pos: Tween { from: 0, to: 0, start: 0, ms: 0, ease: ease_out }, finger: None }
    }

    pub fn at(&self, now: u32) -> i32 {
        self.pos.value(now)
    }

    pub fn moving(&self, now: u32) -> bool {
        !self.pos.done(now)
    }

    /// At page `page` at once.
    pub fn jump(&mut self, page: usize) {
        self.page = page;
        self.hold(page as i32 * SIZE);
        self.finger = None;
    }

    fn hold(&mut self, pos: i32) {
        self.pos = Tween { from: pos, to: pos, start: 0, ms: 0, ease: ease_out };
    }

    /// `by` pages on, of `n`.
    pub fn turn(&mut self, by: i32, n: usize, now: u32) {
        self.page = (self.page as i32 + by).clamp(0, n as i32 - 1) as usize;
        self.finger = None;
        self.pos.go(self.page as i32 * SIZE, now, SNAP_MS);
    }

    pub fn down(&mut self, y: i32, now: u32) {
        let pos = self.at(now);
        self.finger = Some((y, pos, false));
    }

    /// The finger is at `y`: whether the pages moved with it.
    pub fn drag(&mut self, y: i32, n: usize) -> bool {
        let Some((from, pos, drags)) = &mut self.finger else { return false };
        *drags |= (*from - y).abs() > TAP;
        let to = (*pos + *from - y).clamp(0, (n as i32 - 1) * SIZE);
        let drags = *drags;
        if drags {
            self.hold(to);
        }
        drags
    }

    /// The finger left at `y`.
    pub fn up(&mut self, y: i32, n: usize, now: u32) {
        self.drag(y, n);
        let Some((from, _, drags)) = self.finger.take() else { return };
        let by = if drags && (from - y).abs() > TURN { (from - y).signum() } else { 0 };
        self.turn(by, n, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crown_turns_and_stops_at_the_ends() {
        let mut s = Scroll::new();
        s.turn(1, 3, 1000);
        assert!(s.moving(1100) && (1..SIZE).contains(&s.at(1100)));
        // a second step before the first has settled goes on from there
        s.turn(1, 3, 1100);
        assert!(!s.moving(1100 + SNAP_MS));
        assert_eq!((s.page, s.at(1100 + SNAP_MS)), (2, 2 * SIZE));
        s.turn(1, 3, 2000);
        assert_eq!((s.page, s.at(2100)), (2, 2 * SIZE));
        s.turn(-9, 3, 3000);
        assert_eq!(s.page, 0);
    }

    #[test]
    fn the_page_follows_the_finger_and_snaps() {
        let mut s = Scroll::new();
        s.down(300, 0);
        assert!(!s.drag(295, 2), "a tap");
        assert!(s.drag(200, 2));
        assert_eq!(s.at(10), 100);
        s.up(200, 2, 20);
        assert_eq!((s.page, s.at(20 + SNAP_MS)), (1, SIZE));
        // too short: back
        s.down(200, 1000);
        s.drag(240, 2);
        s.up(240, 2, 1010);
        assert_eq!((s.page, s.at(1010 + SNAP_MS)), (1, SIZE));
        // no page after the last
        s.down(300, 2000);
        s.drag(100, 2);
        assert_eq!(s.at(2000), SIZE);
        s.up(100, 2, 2010);
        assert_eq!(s.page, 1);
        // a loader without moves: only the lift
        s.down(100, 3000);
        s.up(300, 2, 3010);
        assert_eq!((s.page, s.at(3010 + SNAP_MS)), (0, 0));
        // a finger that was never down here
        s.up(300, 2, 4000);
        assert!(!s.drag(10, 2));
    }
}
