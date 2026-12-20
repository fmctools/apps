//! An 18-hole scorecard: strokes and par for each hole, which hole is shown, and the totals.

use crate::line::Line;

/// The saved blob: the magic, the strokes of each hole, the par of each hole, the hole shown.
const MAGIC: &[u8; 2] = b"G1";
pub const HOLES: usize = 18;
pub const BLOB_LEN: usize = 2 + 2 * HOLES + 1;
/// The most strokes a hole can take.
pub const MAX_STROKES: u8 = 15;

/// What a tap asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// The par: 4, 5, 3, then 4 again.
    Par,
    /// The left button: the hole before; on the summary, Back, or Clear once New was tapped.
    Back,
    /// The right button: the next hole; on the summary, New, or Keep once New was tapped.
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    /// 0 for a hole not played yet.
    pub strokes: [u8; HOLES],
    pub pars: [u8; HOLES],
    /// 0 to 17, or `HOLES` for the summary after the last hole.
    pub hole: usize,
    /// New was tapped on the summary and waits for Clear or Keep. Not saved.
    pub asking: bool,
}

impl Card {
    pub fn new() -> Card {
        Card { strokes: [0; HOLES], pars: [4; HOLES], hole: 0, asking: false }
    }

    /// Drops a pending New. `true` if one was pending.
    pub fn keep(&mut self) -> bool {
        core::mem::replace(&mut self.asking, false)
    }

    pub fn summary(&self) -> bool {
        self.hole == HOLES
    }

    pub fn total(&self) -> u32 {
        self.strokes.iter().map(|&s| u32::from(s)).sum()
    }

    /// Strokes against par over the holes that have a score.
    pub fn versus(&self) -> i32 {
        (0..HOLES).filter(|&h| self.strokes[h] > 0).map(|h| i32::from(self.strokes[h]) - i32::from(self.pars[h])).sum()
    }

    /// "even", "+3", "-2".
    pub fn versus_text(&self, out: &mut Line<8>) {
        match self.versus() {
            0 => out.push("even"),
            v if v > 0 => out.push("+").num(v as u32),
            v => out.push("-").num(v.unsigned_abs()),
        };
    }

    /// The crown: the first turn on an empty hole starts at par (back leaves it empty), then one stroke a step.
    /// `true` if the strokes changed.
    pub fn turn(&mut self, steps: i32) -> bool {
        if self.summary() {
            return false;
        }
        let h = self.hole;
        let old = self.strokes[h];
        self.strokes[h] = if old == 0 {
            if steps > 0 { self.pars[h] } else { 0 }
        } else {
            (i32::from(old) + steps).clamp(0, i32::from(MAX_STROKES)) as u8
        };
        self.strokes[h] != old
    }

    /// `true` if anything changed.
    pub fn tap(&mut self, t: Tap) -> bool {
        match t {
            Tap::Par if !self.summary() => {
                let p = &mut self.pars[self.hole];
                *p = match *p {
                    4 => 5,
                    5 => 3,
                    _ => 4,
                };
                true
            }
            Tap::Par => false,
            Tap::Back if self.asking => {
                // the pars stay, for the next round on the same course
                self.strokes = [0; HOLES];
                self.hole = 0;
                self.asking = false;
                true
            }
            Tap::Back if self.hole > 0 => {
                self.hole -= 1;
                true
            }
            Tap::Back => false,
            Tap::Next if !self.summary() => {
                self.hole += 1;
                true
            }
            // New sits where Next was, so it only asks; Clear is on the other side
            Tap::Next => {
                self.asking = !self.asking;
                true
            }
        }
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2..2 + HOLES].copy_from_slice(&self.strokes);
        out[2 + HOLES..2 + 2 * HOLES].copy_from_slice(&self.pars);
        out[BLOB_LEN - 1] = self.hole as u8;
        BLOB_LEN
    }

    /// A blob that is not a sane card is ignored.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() != BLOB_LEN || &b[..2] != MAGIC {
            return;
        }
        let strokes = &b[2..2 + HOLES];
        let pars = &b[2 + HOLES..2 + 2 * HOLES];
        let hole = usize::from(b[BLOB_LEN - 1]);
        if strokes.iter().all(|&s| s <= MAX_STROKES) && pars.iter().all(|p| (3..=5).contains(p)) && hole <= HOLES {
            self.strokes.copy_from_slice(strokes);
            self.pars.copy_from_slice(pars);
            self.hole = hole;
            self.asking = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versus(c: &Card) -> String {
        let mut l = Line::new();
        c.versus_text(&mut l);
        l.as_str().to_string()
    }

    #[test]
    fn crown_starts_at_par() {
        let mut c = Card::new();
        assert!(!c.turn(-1));
        assert_eq!(c.strokes[0], 0);
        assert!(c.turn(1));
        assert_eq!(c.strokes[0], 4);
        c.turn(2);
        assert_eq!(c.strokes[0], 6);
        c.turn(-6);
        assert_eq!(c.strokes[0], 0);
        c.turn(1);
        c.turn(40);
        assert_eq!(c.strokes[0], MAX_STROKES);
        assert!(!c.turn(1));
    }

    #[test]
    fn par_cycles_and_counts() {
        let mut c = Card::new();
        c.tap(Tap::Par);
        assert_eq!(c.pars[0], 5);
        c.tap(Tap::Par);
        assert_eq!(c.pars[0], 3);
        c.turn(1);
        assert_eq!(c.strokes[0], 3);
        c.turn(1);
        assert_eq!(versus(&c), "+1");
        c.tap(Tap::Next);
        c.turn(1);
        c.turn(-2);
        assert_eq!((c.total(), versus(&c)), (6, "-1".into()));
        c.turn(1);
        assert_eq!(versus(&c), "even");
        c.tap(Tap::Par);
        c.tap(Tap::Par);
        c.tap(Tap::Par);
        assert_eq!(c.pars[1], 4);
    }

    #[test]
    fn walks_the_round_and_starts_a_new_one() {
        let mut c = Card::new();
        assert!(!c.tap(Tap::Back));
        c.tap(Tap::Par);
        for _ in 0..HOLES {
            c.turn(1);
            c.tap(Tap::Next);
        }
        assert!(c.summary());
        assert_eq!(c.total(), 4 * 17 + 5);
        assert_eq!(versus(&c), "even");
        assert!(!c.turn(1));
        assert!(!c.tap(Tap::Par));
        c.tap(Tap::Back);
        assert_eq!(c.hole, HOLES - 1);
        c.tap(Tap::Next);
        // New asks first; Clear, on the other side, starts the next round with the same pars
        c.tap(Tap::Next);
        assert!(c.asking);
        assert_eq!(c.total(), 4 * 17 + 5);
        c.tap(Tap::Back);
        assert_eq!((c.hole, c.total(), c.pars[0], c.asking), (0, 0, 5, false));
    }

    #[test]
    fn taps_on_next_never_clear_the_round() {
        let mut c = Card::new();
        for _ in 0..HOLES - 1 {
            c.turn(1);
            c.tap(Tap::Next);
        }
        c.turn(1);
        // Next on hole 18, then the same spot again and again: New asks, Keep takes it back, New asks again
        for _ in 0..6 {
            c.tap(Tap::Next);
            assert!(c.summary());
            assert_eq!(c.total(), 4 * 18);
        }
        assert!(c.asking);
        assert!(c.keep());
        assert!(!c.keep());
        // with nothing pending the left button is Back again
        c.tap(Tap::Back);
        assert_eq!((c.hole, c.total()), (HOLES - 1, 4 * 18));
    }

    #[test]
    fn saves_and_loads() {
        let mut c = Card::new();
        c.tap(Tap::Par);
        c.turn(1);
        c.tap(Tap::Next);
        c.turn(1);
        c.turn(3);
        let mut out = [0u8; BLOB_LEN];
        let n = c.save(&mut out);
        let mut back = Card::new();
        back.load(&out[..n]);
        assert_eq!(back, c);
        let mut bad = out;
        bad[2 + HOLES] = 7;
        let mut none = Card::new();
        none.load(&bad);
        assert_eq!(none, Card::new());
        none.load(&out[..n - 1]);
        assert_eq!(none, Card::new());
    }
}
