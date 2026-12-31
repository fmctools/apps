//! From the accelerometer to the push on the ball. The player picks how to hold the wrist; the gravity measured
//! then is "level", and tilt is how far gravity has moved from it, seen in the screen's own two directions.
//!
//! Axes as the watch reports them: lying face up the reading is about (0, 0, 1000) mg, and a ball on the screen rolls
//! towards (-x, +y) of the reading (the SDK's motion-probe does exactly that and was checked on a Watch 3 Pro).

/// Tilt below this, in mg (1000 = the watch on its edge), is no tilt: a hand is never quite still.
pub const DEAD: i32 = 25;
/// Tilt past this pushes no harder: about 20 degrees.
pub const CAP: i32 = 340;
/// The push at the cap, in 1/256 pixel per tick, each tick.
pub const TOP_PUSH: i32 = 171;
/// Held steeper than this there is no room left to tilt further: gravity's part straight into the screen, of 1000.
/// 500 is 60 degrees from lying flat.
const STEEP: i32 = 500;
/// The samples averaged for "level": about half a second at 25 a second.
pub const LEVEL_SAMPLES: u32 = 12;
/// The wrist moved while it was measured: an axis ranged over more than this, in mg.
const STEADY: i32 = 150;
/// The watch hangs at the player's side, or faces away: gravity along the level direction has dropped under this, of 1000.
const AWAY: i32 = 500;

fn isqrt(n: i64) -> i32 {
    (n.max(0) as u64).isqrt() as i32
}

/// A low-pass over the samples: halfway to each new one, in mg x 16.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    v: [i32; 3],
    primed: bool,
}

impl Filter {
    pub fn push(&mut self, a: [i16; 3]) {
        let a = a.map(|v| i32::from(v) << 4);
        if !self.primed {
            self.v = a;
            self.primed = true;
        }
        for (v, a) in self.v.iter_mut().zip(a) {
            *v += (a - *v) / 2;
        }
    }

    /// Gravity in mg, `None` before the first sample.
    pub fn get(&self) -> Option<[i32; 3]> {
        self.primed.then_some(self.v.map(|v| v >> 4))
    }
}

/// Why a hold was not taken as level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Too close to upright (or face down): no room to tilt.
    Steep,
    /// The wrist moved while it was measured.
    Moved,
}

/// The average of the samples that make "level".
#[derive(Clone, Copy, Debug, Default)]
pub struct Measure {
    sum: [i32; 3],
    lo: [i32; 3],
    hi: [i32; 3],
    n: u32,
}

impl Measure {
    /// Takes a sample; once there are enough, the level or why not.
    pub fn push(&mut self, a: [i16; 3]) -> Option<Result<Level, Refused>> {
        let a = a.map(i32::from);
        for i in 0..3 {
            self.sum[i] += a[i];
            self.lo[i] = if self.n == 0 { a[i] } else { self.lo[i].min(a[i]) };
            self.hi[i] = if self.n == 0 { a[i] } else { self.hi[i].max(a[i]) };
        }
        self.n += 1;
        if self.n < LEVEL_SAMPLES {
            return None;
        }
        if (0..3).any(|i| self.hi[i] - self.lo[i] > STEADY) {
            return Some(Err(Refused::Moved));
        }
        Some(Level::new(self.sum.map(|s| s / self.n as i32)).ok_or(Refused::Steep))
    }
}

/// The hold the player chose as level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    /// Gravity then, as a unit vector, Q14.
    g: [i32; 3],
    /// The screen's x and y directions with their part along gravity taken out, as unit vectors, Q14: tilting the
    /// watch one way or the other by the same angle gives the same reading, however the wrist is held.
    u: [i32; 3],
    v: [i32; 3],
}

fn dot(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| a[i] as i64 * b[i] as i64).sum()
}

impl Level {
    /// `None` for a hold too steep to tilt from.
    pub fn new(gravity: [i32; 3]) -> Option<Level> {
        let len = isqrt(dot(gravity, gravity));
        if len == 0 {
            return None;
        }
        let g = gravity.map(|c| (c as i64 * 16384 / len as i64) as i32);
        if g[2] * 1000 < STEEP * 16384 {
            return None;
        }
        // an axis less its part along g, made a unit vector again
        let across = |axis: usize| {
            let mut e = [0i32; 3];
            e[axis] = 16384;
            let raw: [i32; 3] = core::array::from_fn(|i| e[i] - ((g[axis] as i64 * g[i] as i64) >> 14) as i32);
            let len = isqrt(dot(raw, raw)).max(1);
            raw.map(|c| (c as i64 * 16384 / len as i64) as i32)
        };
        Some(Level { g, u: across(0), v: across(1) })
    }

    /// The downhill direction on the screen for gravity `a` (mg): x to the right, y down, 1000 = on its edge.
    pub fn tilt(&self, a: [i32; 3]) -> (i32, i32) {
        (-(dot(a, self.u) >> 14) as i32, (dot(a, self.v) >> 14) as i32)
    }

    /// The watch is turned far from the level hold: at the player's side, or facing away.
    pub fn away(&self, a: [i32; 3]) -> bool {
        (dot(a, self.g) >> 14) < AWAY as i64
    }
}

/// The push on the ball for a tilt: nothing inside the dead zone, growing from its edge, the same past the cap.
pub fn push(tilt: (i32, i32)) -> (i32, i32) {
    let size = isqrt(tilt.0 as i64 * tilt.0 as i64 + tilt.1 as i64 * tilt.1 as i64);
    if size <= DEAD {
        return (0, 0);
    }
    let strength = (size.min(CAP) - DEAD) as i64 * TOP_PUSH as i64;
    let part = |t: i32| (t as i64 * strength / (size as i64 * (CAP - DEAD) as i64)) as i32;
    (part(tilt.0), part(tilt.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gravity for a watch pitched `pitch` degrees (top edge up, as when looking at it) and rolled `roll` degrees
    /// (right edge down).
    pub fn held(pitch: f64, roll: f64) -> [i32; 3] {
        let (p, r) = (pitch.to_radians(), roll.to_radians());
        // top edge up: the screen's bottom is downhill, so y reads positive; right edge down: x reads negative
        [(-1000.0 * r.sin() * p.cos()) as i32, (1000.0 * p.sin()) as i32, (1000.0 * p.cos() * r.cos()) as i32]
    }

    #[test]
    fn flat_follows_the_probe() {
        let l = Level::new([0, 0, 1000]).unwrap();
        assert_eq!(l.tilt([0, 0, 1000]), (0, 0));
        // the ball goes to (-x, +y) of the reading
        assert_eq!(l.tilt([200, 0, 980]), (-200, 0));
        assert_eq!(l.tilt([0, 150, 989]), (0, 150));
        assert_eq!(l.tilt([-120, -90, 989]), (120, -90));
    }

    #[test]
    fn a_tilted_hold_is_level_and_both_ways_read_alike() {
        for base in [0.0, 20.0, 35.0, 50.0] {
            let l = Level::new(held(base, 0.0)).unwrap();
            let (x, y) = l.tilt(held(base, 0.0));
            assert!(x.abs() <= 2 && y.abs() <= 2, "{base}: level reads {x},{y}");
            // ten degrees further and ten back: the same size, opposite ways (sin 10 = 0.174)
            let (_, more) = l.tilt(held(base + 10.0, 0.0));
            let (_, less) = l.tilt(held(base - 10.0, 0.0));
            assert!((more - 174).abs() <= 4 && (less + 174).abs() <= 4, "{base}: {more} {less}");
            // rolled to the right the ball goes right
            let (right, _) = l.tilt(held(base, 10.0));
            assert!(right > 100, "{base}: {right}");
        }
    }

    #[test]
    fn steep_and_face_down_holds_are_refused() {
        assert!(Level::new(held(59.0, 0.0)).is_some());
        assert!(Level::new(held(62.0, 0.0)).is_none());
        assert!(Level::new(held(90.0, 0.0)).is_none());
        assert!(Level::new([0, 0, -1000]).is_none());
        assert!(Level::new([0, 0, 0]).is_none());
        assert!(Level::new([900, 0, 436]).is_none());
    }

    #[test]
    fn level_is_the_average_of_half_a_second() {
        let mut m = Measure::default();
        let g = held(20.0, 0.0);
        let mut out = None;
        for i in 0..LEVEL_SAMPLES {
            assert!(out.is_none());
            // sensor noise of a few mg either way
            let n = if i % 2 == 0 { 6 } else { -6 };
            out = m.push([(g[0] + n) as i16, (g[1] - n) as i16, g[2] as i16]);
        }
        let l = out.unwrap().unwrap();
        let (x, y) = l.tilt(g);
        assert!(x.abs() <= 2 && y.abs() <= 2, "{x},{y}");
    }

    #[test]
    fn a_moving_wrist_or_a_steep_one_is_refused() {
        let mut m = Measure::default();
        let mut out = None;
        for i in 0..LEVEL_SAMPLES {
            out = m.push([(i as i16) * 20, 0, 1000]);
        }
        assert_eq!(out, Some(Err(Refused::Moved)));
        let mut m = Measure::default();
        for _ in 0..LEVEL_SAMPLES {
            out = m.push([0, 990, 140]);
        }
        assert_eq!(out, Some(Err(Refused::Steep)));
    }

    #[test]
    fn the_push_has_a_dead_zone_and_a_cap() {
        assert_eq!(push((0, 0)), (0, 0));
        assert_eq!(push((DEAD, 0)), (0, 0));
        assert_eq!(push((15, -15)), (0, 0));
        assert_eq!(push((CAP, 0)), (TOP_PUSH, 0));
        assert_eq!(push((0, -900)), (0, -TOP_PUSH));
        let (x, y) = push((DEAD + 10, 0));
        assert!(x > 0 && x < 10 && y == 0, "{x}");
        // it grows with the tilt, and a slanted tilt keeps its direction
        let mut last = 0;
        for t in (DEAD..=CAP).step_by(5) {
            let (x, _) = push((t, 0));
            assert!(x >= last);
            last = x;
        }
        let (x, y) = push((-200, 200));
        assert!(x < 0 && y > 0 && (x + y).abs() <= 1);
    }

    #[test]
    fn a_lowered_wrist_is_away() {
        let l = Level::new(held(25.0, 0.0)).unwrap();
        assert!(!l.away(held(25.0, 0.0)));
        assert!(!l.away(held(55.0, 0.0)), "a hard tilt is still play");
        assert!(!l.away(held(25.0, 40.0)));
        // the arm hangs: the watch on its side
        assert!(l.away([-980, 150, 100]));
        assert!(l.away([0, 0, -1000]));
    }

    #[test]
    fn the_filter_follows_within_a_few_samples() {
        let mut f = Filter::default();
        assert_eq!(f.get(), None);
        f.push([0, 0, 1000]);
        assert_eq!(f.get(), Some([0, 0, 1000]));
        for _ in 0..5 {
            f.push([300, 0, 950]);
        }
        let g = f.get().unwrap();
        assert!(g[0] > 285 && g[0] <= 300, "{}", g[0]);
    }
}
