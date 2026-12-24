//! The level's math, in integers (the watch has no FPU): angles in millidegrees from the accelerometer, flat or edge
//! mode, the zero offsets and the level check. Screen axes: x to the right, y down. Lying face up the watch measures
//! about (0, 0, 1000) mg; motion-probe's ball, checked on a Watch 3 Pro, rolls to (-ax, +ay) on screen, so the
//! bubble, which floats to the high side, goes to (+ax, -ay).

/// Millidegrees in a degree.
pub const MDEG: i32 = 1000;
/// Level within this.
pub const LEVEL: i32 = 500;
/// Back out of level only past this, so sensor noise at the edge does not buzz again and again.
pub const UNLEVEL: i32 = 700;
/// Tilt from face up at which flat mode gives way to edge mode, and back.
const TO_EDGE: i32 = 50 * MDEG;
const TO_FLAT: i32 = 40 * MDEG;

/// atan(2^-i) in 0.0001 degree.
const ATAN: [i64; 18] = [450000, 265651, 140362, 71250, 35763, 17899, 8952, 4476, 2238, 1119, 560, 280, 140, 70, 35, 17, 9, 4];

/// The angle of (x, y) from the x axis in millidegrees, -180000..=180000 (atan2(y, x)), by CORDIC.
pub fn atan2(y: i32, x: i32) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let (mut x, mut y, mut z) = (i64::from(x) << 20, i64::from(y) << 20, 0i64);
    if x < 0 {
        z = if y >= 0 { 1_800_000 } else { -1_800_000 };
        (x, y) = (-x, -y);
    }
    for (i, &a) in ATAN.iter().enumerate() {
        let (dx, dy) = (y >> i, x >> i);
        if y > 0 {
            (x, y, z) = (x + dx, y - dy, z + a);
        } else {
            (x, y, z) = (x - dx, y + dy, z - a);
        }
    }
    ((z + z.signum() * 5) / 10) as i32
}

fn hypot(a: i32, b: i32) -> i32 {
    let (a, b) = (i64::from(a), i64::from(b));
    (a * a + b * b).unsigned_abs().isqrt() as i32
}

/// A low-pass over the raw samples: one eighth of the way to each new one, in mg × 16.
#[derive(Default)]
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
            *v += (a - *v) / 8;
        }
    }

    /// Gravity in mg × 16, `None` before the first sample.
    pub fn get(&self) -> Option<[i32; 3]> {
        self.primed.then_some(self.v)
    }
}

/// Which edge of the screen is down while the watch stands on one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Bottom,
    Right,
    Top,
    Left,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Bottom, Edge::Right, Edge::Top, Edge::Left];

    /// The tube runs left to right (the watch stands on its top or bottom edge).
    pub fn across(self) -> bool {
        matches!(self, Edge::Bottom | Edge::Top)
    }

    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Flat,
    Edge(Edge),
}

/// Angle between the watch's face and up: 0 lying face up, 90000 standing on an edge.
pub fn tilt(g: [i32; 3]) -> i32 {
    atan2(hypot(g[0], g[1]), g[2])
}

/// The mode for gravity `g`, given the one before: flat up to 40 degrees from face up, an edge past 50, the old
/// mode between. On an edge, the one nearest to down.
pub fn mode(g: [i32; 3], was: Option<Mode>) -> Mode {
    let t = tilt(g);
    let flat = match was {
        Some(Mode::Flat) => t < TO_EDGE,
        _ => t < TO_FLAT,
    };
    if flat {
        return Mode::Flat;
    }
    // the ball's way on screen
    let (dx, dy) = (-g[0], g[1]);
    Mode::Edge(if dy.abs() >= dx.abs() {
        if dy > 0 { Edge::Bottom } else { Edge::Top }
    } else if dx > 0 {
        Edge::Right
    } else {
        Edge::Left
    })
}

/// Raw angles, before the zero: flat, the bubble's way on screen [x, y]; on an edge, along the tube (to the right
/// across, down the screen standing on a side) in [0].
pub fn raw(g: [i32; 3], m: Mode) -> [i32; 2] {
    let (ax, ay, az) = (g[0], g[1], g[2]);
    match m {
        Mode::Flat => [atan2(ax, az), -atan2(ay, az)],
        Mode::Edge(Edge::Bottom) => [atan2(ax, ay), 0],
        Mode::Edge(Edge::Top) => [atan2(ax, -ay), 0],
        Mode::Edge(Edge::Right | Edge::Left) => [atan2(-ay, ax.abs()), 0],
    }
}

/// The furthest a zero may be from the sensor's own: past this the watch is not resting on a surface to match.
pub const ZERO_MAX: i32 = 45 * MDEG;
/// Movement past this since the panel was last kept lit keeps it lit: small enough for fine adjustment, above the
/// filtered sensor's noise.
pub const NUDGE: i32 = 300;

/// The zero: the Zero button stores the current raw angle, and readings are measured from it from then on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zero {
    flat: Option<[i32; 2]>,
    edge: [Option<i32>; 4],
}

const MAGIC: &[u8; 2] = b"L1";
pub const BLOB: usize = 2 + 1 + 6 * 4;

impl Zero {
    /// Stores `raw` as the zero of this mode. `false`, and nothing stored, past [`ZERO_MAX`]: a zero that far off
    /// would not load again.
    pub fn set(&mut self, m: Mode, raw: [i32; 2]) -> bool {
        let fits = |v: i32| v.abs() <= ZERO_MAX;
        match m {
            Mode::Flat if fits(raw[0]) && fits(raw[1]) => self.flat = Some(raw),
            Mode::Edge(e) if fits(raw[0]) => self.edge[e.index()] = Some(raw[0]),
            _ => return false,
        }
        true
    }

    /// Forgets the zero of this mode (every edge for an edge).
    pub fn clear(&mut self, m: Mode) {
        match m {
            Mode::Flat => self.flat = None,
            Mode::Edge(_) => self.edge = [None; 4],
        }
    }

    pub fn is_set(&self, m: Mode) -> bool {
        match m {
            Mode::Flat => self.flat.is_some(),
            Mode::Edge(e) => self.edge[e.index()].is_some(),
        }
    }

    /// `raw` measured from the zero.
    pub fn apply(&self, m: Mode, raw: [i32; 2]) -> [i32; 2] {
        let z = match m {
            Mode::Flat => self.flat.unwrap_or([0, 0]),
            Mode::Edge(e) => [self.edge[e.index()].unwrap_or(0), 0],
        };
        [raw[0] - z[0], raw[1] - z[1]]
    }

    pub fn encode(&self) -> [u8; BLOB] {
        let mut b = [0u8; BLOB];
        b[..2].copy_from_slice(MAGIC);
        let mut flags = u8::from(self.flat.is_some());
        let f = self.flat.unwrap_or([0, 0]);
        let mut vals = [f[0], f[1], 0, 0, 0, 0];
        for (i, e) in self.edge.iter().enumerate() {
            if let Some(v) = e {
                flags |= 2 << i;
                vals[2 + i] = *v;
            }
        }
        b[2] = flags;
        for (i, v) in vals.iter().enumerate() {
            b[3 + 4 * i..7 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    /// A blob this app saved; anything else is no zero at all.
    pub fn decode(b: &[u8]) -> Zero {
        if b.len() != BLOB || &b[..2] != MAGIC {
            return Zero::default();
        }
        let v = |i: usize| i32::from_le_bytes([b[3 + 4 * i], b[4 + 4 * i], b[5 + 4 * i], b[6 + 4 * i]]);
        let ok = |v: i32| v.abs() <= ZERO_MAX;
        let flags = b[2];
        let mut z = Zero::default();
        if flags & 1 != 0 && ok(v(0)) && ok(v(1)) {
            z.flat = Some([v(0), v(1)]);
        }
        for i in 0..4 {
            if flags & (2 << i) != 0 && ok(v(2 + i)) {
                z.edge[i] = Some(v(2 + i));
            }
        }
        z
    }
}

/// How far off level, in millidegrees: flat, the tilt in any direction; on an edge, along the tube.
pub fn off(m: Mode, a: [i32; 2]) -> i32 {
    match m {
        Mode::Flat => hypot(a[0], a[1]),
        Mode::Edge(_) => a[0].abs(),
    }
}

/// Batches (about five a second) the reading must stay level and still before the buzz: swinging the watch through
/// level, or settling on an angle just off it, passes the level window for an instant.
pub const HOLD: u8 = 3;
/// Still: the reading moved less than this since the batch before.
pub const STILL: i32 = 150;

/// Level or not, with a gap between the two thresholds, and one buzz once it has stayed level and still.
#[derive(Default)]
pub struct Level {
    pub on: bool,
    held: u8,
    buzzed: bool,
}

impl Level {
    /// Feeds one batch: how far off level and how far the reading moved since the last batch, both in millidegrees.
    /// `true` when it is time for the buzz.
    pub fn update(&mut self, off: i32, moved: i32) -> bool {
        self.on = if self.on { off <= UNLEVEL } else { off <= LEVEL };
        if !self.on {
            self.held = 0;
            self.buzzed = false;
            return false;
        }
        self.held = if moved < STILL { self.held.saturating_add(1) } else { 0 };
        if self.held >= HOLD && !self.buzzed {
            self.buzzed = true;
            return true;
        }
        false
    }
}

/// Tenths of a degree, rounded, for the display; 0.04 degree shows as 0.0.
pub fn tenths(mdeg: i32) -> i32 {
    (mdeg.abs() + 50) / 100
}

/// "12.3" from tenths, without a heap.
pub fn label(tenths: i32, buf: &mut [u8; 6]) -> &str {
    let t = tenths.clamp(0, 1800);
    let (whole, frac) = (t / 10, t % 10);
    let mut n = 0;
    for d in [100, 10] {
        if whole >= d {
            buf[n] = b'0' + (whole / d % 10) as u8;
            n += 1;
        }
    }
    buf[n] = b'0' + (whole % 10) as u8;
    buf[n + 1] = b'.';
    buf[n + 2] = b'0' + frac as u8;
    core::str::from_utf8(&buf[..n + 3]).unwrap_or("?")
}

/// The bubble's offset in px for an angle: quick near level, slowing towards `travel`, which it never reaches, so a
/// tenth of a degree still moves it and 30 degrees still fits.
pub fn travel(mdeg: i32, travel: i32) -> i32 {
    const KNEE: i64 = 4 * MDEG as i64;
    let a = i64::from(mdeg.abs());
    (i64::from(travel) * a / (a + KNEE)) as i32 * mdeg.signum()
}

/// The flat bubble's offset in px: its distance by [`travel`] of the whole tilt, its way that of the tilt.
pub fn flat_offset(a: [i32; 2], max: i32) -> (i32, i32) {
    let t = hypot(a[0], a[1]);
    if t == 0 {
        return (0, 0);
    }
    let r = i64::from(travel(t, max));
    ((i64::from(a[0]) * r / i64::from(t)) as i32, (i64::from(a[1]) * r / i64::from(t)) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(v: f64) -> i32 {
        (v * 1000.0).round() as i32
    }

    /// Gravity in mg × 16 for the watch tipped `x` degrees about its y axis and `y` about x, face up.
    fn flat(x: f64, y: f64) -> [i32; 3] {
        let (x, y) = (x.to_radians(), y.to_radians());
        let g = [x.sin(), -y.sin() * x.cos(), x.cos() * y.cos()];
        g.map(|v| (v * 16000.0).round() as i32)
    }

    #[test]
    fn atan2_matches_floats() {
        for y in (-3000..=3000).step_by(37) {
            for x in (-3000..=3000).step_by(41) {
                let want = deg((y as f64).atan2(x as f64).to_degrees());
                let got = atan2(y, x);
                let err = (got - want).abs();
                let err = err.min(360_000 - err);
                assert!(err <= 2, "atan2({y}, {x}) = {got}, want {want}");
            }
        }
        assert_eq!(atan2(0, 0), 0);
        assert_eq!(atan2(0, 1000), 0);
        assert_eq!(atan2(1000, 0), 90_000);
        assert_eq!(atan2(-1000, 0), -90_000);
    }

    #[test]
    fn half_a_degree_is_resolved() {
        // 0.5 degree at 1 g is 8.7 mg: the reading must land within 0.02 degree of it
        let g = flat(0.5, 0.0);
        assert!((raw(g, Mode::Flat)[0] - 500).abs() <= 20);
        // tipped the other way about x: ay < 0, the ball goes up, the bubble down (+y)
        let g = flat(0.0, 0.3);
        assert!((raw(g, Mode::Flat)[1] - 300).abs() <= 20, "{:?}", raw(g, Mode::Flat));
    }

    #[test]
    fn flat_bubble_goes_to_the_high_side() {
        // ball to the left (ax > 0: -ax on screen), so the bubble goes right
        let a = raw([1600, 0, 16000], Mode::Flat);
        assert!(a[0] > 0 && a[1] == 0);
        let (x, y) = flat_offset(a, 90);
        assert!(x > 0 && y == 0);
        // ball down (ay > 0), bubble up
        let a = raw([0, 1600, 16000], Mode::Flat);
        let (x, y) = flat_offset(a, 90);
        assert!(x == 0 && y < 0);
    }

    #[test]
    fn modes_switch_with_a_gap() {
        let at = |t: f64| flat(t, 0.0);
        assert_eq!(mode(at(0.0), None), Mode::Flat);
        assert_eq!(mode(at(45.0), Some(Mode::Flat)), Mode::Flat);
        assert!(matches!(mode(at(45.0), Some(Mode::Edge(Edge::Left))), Mode::Edge(_)));
        assert!(matches!(mode(at(55.0), Some(Mode::Flat)), Mode::Edge(_)));
        assert_eq!(mode(at(35.0), Some(Mode::Edge(Edge::Left))), Mode::Flat);
        // face down is never flat
        assert!(matches!(mode([0, 160, -16000], None), Mode::Edge(_)));
    }

    #[test]
    fn edges_follow_gravity() {
        // standing on the bottom edge the ball's way is down the screen: ay > 0
        assert_eq!(mode([0, 16000, 0], None), Mode::Edge(Edge::Bottom));
        assert_eq!(mode([0, -16000, 0], None), Mode::Edge(Edge::Top));
        assert_eq!(mode([-16000, 0, 0], None), Mode::Edge(Edge::Right));
        assert_eq!(mode([16000, 0, 0], None), Mode::Edge(Edge::Left));
    }

    #[test]
    fn edge_angle_is_one_axis() {
        // on the bottom edge, 2 degrees with the right side low: the bubble goes left
        let r = 2f64.to_radians();
        let g = [(-r.sin() * 16000.0) as i32, (r.cos() * 16000.0) as i32, 500];
        let a = raw(g, Mode::Edge(Edge::Bottom));
        assert!((a[0] + 2000).abs() <= 20, "{a:?}");
        // leaning the face back does not count
        let lean = [0, 15000, 5000];
        assert_eq!(raw(lean, Mode::Edge(Edge::Bottom))[0], 0);
        // on a side, 1 degree with the bottom low: the bubble goes up (negative y)
        let r = 1f64.to_radians();
        let g = [(-r.cos() * 16000.0) as i32, (r.sin() * 16000.0) as i32, 0];
        assert_eq!(mode(g, None), Mode::Edge(Edge::Right));
        let a = raw(g, Mode::Edge(Edge::Right));
        assert!((a[0] + 1000).abs() <= 20, "{a:?}");
    }

    #[test]
    fn zero_is_measured_from() {
        let mut z = Zero::default();
        let g = flat(1.2, -0.7);
        let r = raw(g, Mode::Flat);
        assert!(off(Mode::Flat, z.apply(Mode::Flat, r)) > LEVEL);
        z.set(Mode::Flat, r);
        assert!(z.is_set(Mode::Flat) && !z.is_set(Mode::Edge(Edge::Bottom)));
        assert_eq!(z.apply(Mode::Flat, r), [0, 0]);
        let r2 = raw(flat(2.2, -0.7), Mode::Flat);
        assert!((off(Mode::Flat, z.apply(Mode::Flat, r2)) - 1000).abs() <= 30);
        z.clear(Mode::Flat);
        assert_eq!(z.apply(Mode::Flat, r), r);
    }

    #[test]
    fn zero_survives_a_save() {
        let mut z = Zero::default();
        z.set(Mode::Flat, [1234, -567]);
        z.set(Mode::Edge(Edge::Left), [-890, 0]);
        assert_eq!(Zero::decode(&z.encode()), z);
        assert_eq!(Zero::decode(b""), Zero::default());
        assert_eq!(Zero::decode(b"junk that is not a zero blob"), Zero::default());
        let mut bad = z.encode();
        bad[3..7].copy_from_slice(&(90 * MDEG).to_le_bytes());
        assert!(!Zero::decode(&bad).is_set(Mode::Flat));
        assert!(Zero::decode(&bad).is_set(Mode::Edge(Edge::Left)));
    }

    #[test]
    fn level_buzzes_once_when_it_holds() {
        let mut l = Level::default();
        assert!(!l.update(900, 0));
        assert!(!l.update(500, 0) && l.on, "green at once");
        assert!(!l.update(450, 0));
        assert!(l.update(650, 0), "the third still level batch buzzes; noise near the line stays level");
        assert!(!l.update(300, 0), "once");
        assert!(!l.update(750, 0));
        assert!(!l.on);
        assert!(!l.update(300, 0) && !l.update(300, 0));
        assert!(l.update(300, 0), "level again after leaving it");
        // through level and out again: no buzz
        let mut l = Level::default();
        assert!(![900, 400, 900].iter().any(|&o| l.update(o, 0)));
        // level but still moving: no buzz until it holds still
        let mut l = Level::default();
        assert!(![100, 200, 300, 400].iter().any(|&o| l.update(o, 400)));
        assert!(!l.update(400, 0) && !l.update(400, 0));
        assert!(l.update(400, 0));
    }

    /// The app's loop on the host: samples in, a reading per batch of five (the first batch `phase` samples long, as
    /// the watch's batches fall anywhere against an input change), buzzes counted per step.
    fn buzzes(steps: &[([i16; 3], usize)], zero: &Zero, phase: usize) -> Vec<usize> {
        let (mut f, mut l, mut m, mut out, mut n) = (Filter::default(), Level::default(), None, Vec::new(), 0);
        let mut last = [0, 0];
        for (step, &(a, count)) in steps.iter().enumerate() {
            for _ in 0..count {
                f.push(a);
                n += 1;
                if n % 5 != phase {
                    continue;
                }
                let g = f.get().unwrap();
                let now = mode(g, m);
                if m != Some(now) {
                    m = Some(now);
                    l = Level::default();
                }
                let angle = zero.apply(now, raw(g, now));
                let moved = (angle[0] - last[0]).abs().max((angle[1] - last[1]).abs());
                last = angle;
                if l.update(off(now, angle), moved) {
                    out.push(step);
                }
            }
        }
        out
    }

    #[test]
    fn swings_do_not_buzz() {
        // the emulator run's inputs: flat 2 degrees off a zero, the bottom edge 2 degrees off, the right edge 1 off
        // (it settles from -45 degrees through the level window), the bottom edge level, flat again
        let mut zero = Zero::default();
        zero.set(Mode::Flat, [2000, 0]);
        let steps = [([0, 0, 1000], 75), ([-35, 999, 40], 75), ([-1000, -17, 30], 75), ([0, 1000, 0], 75), ([0, 0, 1000], 75)];
        for phase in 0..5 {
            assert_eq!(buzzes(&steps, &zero, phase), vec![3], "phase {phase}: only on the level bottom edge");
            assert_eq!(buzzes(&[([0, 0, 1000], 75)], &Zero::default(), phase), vec![0]);
        }
        // settling just off level from every side never buzzes
        for (a, b) in [([-1000, 0, 0], [-1000, -15, 0]), ([0, 1000, 0], [12, 1000, 0]), ([0, 0, 1000], [10, -6, 1000])] {
            for phase in 0..5 {
                assert!(buzzes(&[(a, 75), (b, 75)], &Zero::default(), phase).iter().all(|&s| s == 0), "{b:?}");
            }
        }
    }

    #[test]
    fn labels() {
        let mut b = [0; 6];
        assert_eq!(label(tenths(0), &mut b), "0.0");
        assert_eq!(label(tenths(449), &mut b), "0.4");
        assert_eq!(label(tenths(-450), &mut b), "0.5");
        assert_eq!(label(tenths(12_345), &mut b), "12.3");
        assert_eq!(label(tenths(90_000), &mut b), "90.0");
        assert_eq!(label(tenths(179_990), &mut b), "180.0");
    }

    #[test]
    fn travel_is_quick_near_level_and_bounded() {
        assert_eq!(travel(0, 100), 0);
        assert!(travel(100, 100) >= 2, "a tenth of a degree shows");
        assert!(travel(500, 100) >= 10);
        assert!(travel(90_000, 100) < 100);
        assert_eq!(travel(-2000, 100), -travel(2000, 100));
        let (x, y) = flat_offset([3000, 4000], 100);
        assert!((x * 4 - y * 3).abs() <= 4 && x > 0);
    }

    #[test]
    fn filter_settles() {
        let mut f = Filter::default();
        assert!(f.get().is_none());
        f.push([0, 0, 1000]);
        assert_eq!(f.get(), Some([0, 0, 16000]));
        for _ in 0..60 {
            f.push([100, -100, 990]);
        }
        let g = f.get().unwrap();
        assert!((g[0] - 1600).abs() < 20 && (g[1] + 1600).abs() < 20 && (g[2] - 15840).abs() < 20, "{g:?}");
    }

    #[test]
    fn a_zero_too_far_off_is_refused() {
        let mut z = Zero::default();
        assert!(!z.set(Mode::Flat, [50 * MDEG, 0]));
        assert!(!z.is_set(Mode::Flat));
        assert!(!z.set(Mode::Edge(Edge::Bottom), [-46 * MDEG, 0]));
        assert!(!z.is_set(Mode::Edge(Edge::Bottom)));
        assert!(z.set(Mode::Flat, [ZERO_MAX, -ZERO_MAX]));
        // whatever set accepts, decode keeps
        assert_eq!(Zero::decode(&z.encode()), z);
    }

    #[test]
    fn a_nudge_is_bigger_than_the_still_noise() {
        assert!(NUDGE > STILL && NUDGE < LEVEL);
    }
}
