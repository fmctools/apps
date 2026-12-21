//! The trail and the way back: which fixes become points, the course from successive fixes, the target the arrow
//! points at, the arrival at the start and the storage blob. No `Api` and no floats: `cargo test` runs it on the host.
//!
//! - A fix counts only with a fix quality above 0 and at least [`MIN_SATS`] satellites. A step faster than
//!   [`MAX_MM_S`] from the last good fix is a glitch; after [`JUMP_RESET`] in a row the receiver is believed.
//! - While recording, a fix becomes a point once it is [`Trail::spacing_m`] from the last point. When the trail is
//!   full ([`MAX_POINTS`]) every other point is dropped and the spacing doubles, so the whole walk always fits.
//! - The watch has no compass: the course is the bearing from a fix at least [`COURSE_MIN_MM`] back, no older than
//!   [`COURSE_WINDOW_MS`]. Standing still it is kept [`COURSE_HOLD_MS`], then the arrow cannot be aimed.
//! - The start buzzes once you are within [`ARRIVE_M`] of it after having been more than [`ARM_M`] away.

use crate::geo::{bearing, distance_m, distance_mm, Pos};

/// Fewer satellites than this: the fix is too poor to walk by.
pub const MIN_SATS: u8 = 4;
/// 216 km/h: a faster step between two fixes is a glitch.
pub const MAX_MM_S: u64 = 60_000;
/// After this many glitches in a row the new position is the truth.
pub const JUMP_RESET: u8 = 3;
/// Points the trail holds: 8 bytes each, so the blob stays under the 4096-byte `save` limit.
pub const MAX_POINTS: usize = 500;
/// The first spacing between points, metres.
pub const SPACING_M: u16 = 15;
/// The course needs this much straight-line movement (8 m: above the jitter of a receiver standing still)...
pub const COURSE_MIN_MM: u64 = 8_000;
/// ...within this long.
pub const COURSE_WINDOW_MS: u32 = 12_000;
/// A course this old is no longer used to aim the arrow.
pub const COURSE_HOLD_MS: u32 = 8_000;
/// Moving = at least this far from a fix of the last [`MOVE_SPAN_MS`] (1.4 m/s walking makes 4 m in 3 s). Standing
/// still the course is not updated, so it runs out [`COURSE_HOLD_MS`] after you stop.
pub const MOVE_MIN_MM: u64 = 2_500;
pub const MOVE_SPAN_MS: u32 = 4_000;
/// Without a good fix for this long the status is "lost".
pub const STALE_MS: u32 = 5_000;
/// Within this of the start: arrived.
pub const ARRIVE_M: u32 = 20;
/// The arrival is armed once you were this far from the start (no buzz while still standing at it).
pub const ARM_M: u32 = 50;
/// Retrace: a point counts as reached within this distance, and the arrow moves on to the one before it.
pub const REACH_M: u32 = 15;

/// One reading of the receiver (the fields of `cmf_wp2_app::GpsFix` used here).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fix {
    pub pos: Pos,
    pub ms: u32,
    pub fix: u8,
    pub sats: u8,
}

/// What the arrow points at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Straight to the first point.
    #[default]
    Start,
    /// Back along the trail, one point after another.
    Retrace,
}

/// The receiver as the screen shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gps {
    /// No good fix yet since the app opened; the satellites in use.
    Searching(u8),
    /// Had a fix, none for [`STALE_MS`].
    Lost,
    Good(u8),
}

/// Something the user should feel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    None,
    /// Retrace: a point was reached, the arrow moved on.
    Step,
    /// Back at the start.
    Home,
}

/// The points, oldest first. Index 0 is the start.
pub struct Trail {
    pts: [Pos; MAX_POINTS],
    len: usize,
    pub spacing_m: u16,
    /// Sum of the legs, metres (kept up to date by `push` and `thin`).
    walked_m: u32,
}

impl Default for Trail {
    fn default() -> Self {
        Self::new()
    }
}

impl Trail {
    pub const fn new() -> Self {
        Trail { pts: [Pos::new(0, 0); MAX_POINTS], len: 0, spacing_m: SPACING_M, walked_m: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn points(&self) -> &[Pos] {
        &self.pts[..self.len]
    }

    pub fn start(&self) -> Option<Pos> {
        self.points().first().copied()
    }

    pub fn last(&self) -> Option<Pos> {
        self.points().last().copied()
    }

    pub fn walked_m(&self) -> u32 {
        self.walked_m
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.spacing_m = SPACING_M;
        self.walked_m = 0;
    }

    /// Adds `p` if it is the first point or [`Self::spacing_m`] from the last one. `true` if it was added.
    pub fn offer(&mut self, p: Pos) -> bool {
        if let Some(last) = self.last()
            && distance_m(last, p) < self.spacing_m as u32
        {
            return false;
        }
        if self.len == MAX_POINTS {
            self.thin();
        }
        if let Some(last) = self.last() {
            self.walked_m = self.walked_m.saturating_add(distance_m(last, p));
        }
        self.pts[self.len] = p;
        self.len += 1;
        true
    }

    /// Keeps the start and every other point after it (point `i` moves to `i / 2`), and doubles the spacing.
    fn thin(&mut self) {
        let mut n = 0;
        for i in (0..self.len).step_by(2) {
            self.pts[n] = self.pts[i];
            n += 1;
        }
        self.len = n;
        self.spacing_m = self.spacing_m.saturating_mul(2);
        self.walked_m = self.legs();
    }

    fn legs(&self) -> u32 {
        self.points().windows(2).map(|w| distance_m(w[0], w[1])).fold(0u32, u32::saturating_add)
    }

    /// The storage blob: `"BT"`, version 1, flags (bit 0 retrace, bit 1 imperial), points u16, spacing u16, then
    /// `lat i32, lon i32` per point, all little-endian. Returns the length written into `out` (at least 8 + 8 · len).
    pub fn encode(&self, mode: Mode, imperial: bool, out: &mut [u8]) -> usize {
        out[..3].copy_from_slice(b"BT\x01");
        out[3] = (mode == Mode::Retrace) as u8 | (imperial as u8) << 1;
        out[4..6].copy_from_slice(&(self.len as u16).to_le_bytes());
        out[6..8].copy_from_slice(&self.spacing_m.to_le_bytes());
        for (i, p) in self.points().iter().enumerate() {
            let o = 8 + i * 8;
            out[o..o + 4].copy_from_slice(&p.lat.to_le_bytes());
            out[o + 4..o + 8].copy_from_slice(&p.lon.to_le_bytes());
        }
        8 + self.len * 8
    }

    /// Reads a blob from [`Self::encode`]; anything it cannot parse leaves an empty trail and `None`.
    pub fn decode(&mut self, b: &[u8]) -> Option<(Mode, bool)> {
        self.clear();
        if b.len() < 8 || &b[..3] != b"BT\x01" {
            return None;
        }
        let n = u16::from_le_bytes([b[4], b[5]]) as usize;
        let spacing = u16::from_le_bytes([b[6], b[7]]);
        if n > MAX_POINTS || b.len() != 8 + n * 8 || spacing == 0 {
            return None;
        }
        for i in 0..n {
            let o = 8 + i * 8;
            let lat = i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            let lon = i32::from_le_bytes([b[o + 4], b[o + 5], b[o + 6], b[o + 7]]);
            if !(-900_000_000..=900_000_000).contains(&lat) || !(-1_800_000_000..=1_800_000_000).contains(&lon) {
                self.clear();
                return None;
            }
            self.pts[i] = Pos::new(lat, lon);
        }
        self.len = n;
        self.spacing_m = spacing;
        self.walked_m = self.legs();
        let mode = if b[3] & 1 != 0 { Mode::Retrace } else { Mode::Start };
        Some((mode, b[3] & 2 != 0))
    }
}

/// The last good fixes, for the course.
const RECENT: usize = 16;

/// Filters fixes, keeps the current position and derives the course.
#[derive(Default)]
pub struct Tracker {
    here: Option<Fix>,
    glitches: u8,
    sats: u8,
    recent: [Option<(Pos, u32)>; RECENT],
    next: usize,
    course: Option<(u16, u32)>,
}

impl Tracker {
    /// Takes one reading; `Some` position when it is good enough to use.
    pub fn feed(&mut self, f: Fix) -> Option<Pos> {
        self.sats = f.sats;
        if f.fix == 0 || f.sats < MIN_SATS {
            return None;
        }
        if let Some(h) = self.here {
            let dt = f.ms.wrapping_sub(h.ms);
            let d = distance_mm(h.pos, f.pos);
            // a gap (paused, reopened) restarts; a jump inside a short gap is a glitch
            if dt <= STALE_MS && d * 1000 > MAX_MM_S * dt.max(1) as u64 && self.glitches + 1 < JUMP_RESET {
                self.glitches += 1;
                return None;
            }
            if dt > STALE_MS || d * 1000 > MAX_MM_S * dt.max(1) as u64 {
                self.recent = [None; RECENT];
            }
        }
        self.glitches = 0;
        self.here = Some(f);
        self.course_from(f.pos, f.ms);
        self.recent[self.next] = Some((f.pos, f.ms));
        self.next = (self.next + 1) % RECENT;
        Some(f.pos)
    }

    fn course_from(&mut self, p: Pos, ms: u32) {
        let moving = self.recent.iter().flatten().any(|&(q, t)| {
            let age = ms.wrapping_sub(t);
            age > 0 && age <= MOVE_SPAN_MS && distance_mm(q, p) >= MOVE_MIN_MM
        });
        if !moving {
            return;
        }
        // the newest earlier fix that is far enough back gives the freshest course
        let mut best: Option<(Pos, u32)> = None;
        for (q, t) in self.recent.iter().flatten().copied() {
            let age = ms.wrapping_sub(t);
            if age == 0 || age > COURSE_WINDOW_MS || distance_mm(q, p) < COURSE_MIN_MM {
                continue;
            }
            if best.is_none_or(|(_, bt)| (t.wrapping_sub(bt) as i32) > 0) {
                best = Some((q, t));
            }
        }
        if let Some((q, _)) = best {
            self.course = Some((bearing(q, p), ms));
        }
    }

    /// The current position, if there was a good fix within [`STALE_MS`] of `now`.
    pub fn here(&self, now: u32) -> Option<Pos> {
        self.here.filter(|h| now.wrapping_sub(h.ms) <= STALE_MS).map(|h| h.pos)
    }

    /// The direction of travel, if it is fresh enough to aim by.
    pub fn course(&self, now: u32) -> Option<u16> {
        self.course.filter(|&(_, t)| now.wrapping_sub(t) <= COURSE_HOLD_MS).map(|(c, _)| c)
    }

    pub fn gps(&self, now: u32) -> Gps {
        match self.here {
            None => Gps::Searching(self.sats),
            Some(h) if now.wrapping_sub(h.ms) > STALE_MS => Gps::Lost,
            Some(_) => Gps::Good(self.sats),
        }
    }

    /// Forgets the course and position (a pause: the GPS was off, the next fix may be far away).
    pub fn gap(&mut self) {
        self.recent = [None; RECENT];
        self.course = None;
        self.glitches = 0;
    }
}

/// The way back: the target point, retrace progress and the arrival at the start.
#[derive(Default)]
pub struct Guide {
    pub mode: Mode,
    /// Retrace: the index of the point the arrow points at.
    idx: usize,
    armed: bool,
    pub home: bool,
}

impl Guide {
    /// Retrace starts again from the newest point (opening the back screen, switching mode).
    pub fn restart(&mut self, trail: &Trail) {
        self.idx = trail.len().saturating_sub(1);
    }

    /// The trail dropped every other point: the target keeps its place (an odd index moves one point on).
    pub fn thinned(&mut self) {
        self.idx /= 2;
    }

    pub fn set_mode(&mut self, mode: Mode, trail: &Trail) {
        self.mode = mode;
        self.restart(trail);
    }

    /// The point the arrow points at and its index.
    pub fn target(&self, trail: &Trail) -> Option<(usize, Pos)> {
        let i = match self.mode {
            Mode::Start => 0,
            Mode::Retrace => self.idx.min(trail.len().saturating_sub(1)),
        };
        trail.points().get(i).map(|&p| (i, p))
    }

    /// Moves the retrace target on and checks the arrival, for the position `here`. `retracing` = the back screen
    /// shows the retrace target (only then does it move on).
    pub fn update(&mut self, trail: &Trail, here: Pos, retracing: bool) -> Cue {
        if trail.is_empty() {
            return Cue::None;
        }
        let start = trail.points()[0];
        let mut cue = Cue::None;
        if retracing && self.mode == Mode::Retrace && self.idx > 0 {
            // the earliest point within reach, so a shortcut across a loop skips what it cut off
            let upto = self.idx.min(trail.len() - 1);
            if let Some(j) = (0..=upto).find(|&j| distance_m(trail.points()[j], here) <= REACH_M) {
                if j > 0 {
                    self.idx = j - 1;
                    cue = Cue::Step;
                } else {
                    self.idx = 0;
                }
            }
        }
        let d = distance_m(start, here);
        if d > ARM_M {
            self.armed = true;
            self.home = false;
        } else if self.armed && d <= ARRIVE_M {
            self.armed = false;
            self.home = true;
            cue = Cue::Home;
        }
        cue
    }

    pub fn clear(&mut self) {
        self.idx = 0;
        self.armed = false;
        self.home = false;
    }
}

/// When to write the blob: every [`SAVE_POINTS`] new points, or [`SAVE_MS`] after the first unsaved one, or now.
/// A first fix this far from the end of a kept trail is a new walk somewhere else, not the same one going on.
pub const FAR_M: u32 = 200;

/// The first fix after the app opens, against the trail kept from before: far from it, the app asks whether this is
/// a new walk before adding anything, so a walk elsewhere is not joined to the old one by a straight line.
#[derive(Default)]
pub struct Reopen {
    checked: bool,
    held: Option<Pos>,
}

impl Reopen {
    /// A recordable fix: `Some(p)` to add to the trail now, `None` while the question is open (the latest fix is
    /// held for the answer).
    pub fn fix(&mut self, trail: &Trail, p: Pos) -> Option<Pos> {
        if self.held.is_some() {
            self.held = Some(p);
            return None;
        }
        if !core::mem::replace(&mut self.checked, true) && trail.last().is_some_and(|l| distance_m(l, p) > FAR_M) {
            self.held = Some(p);
            return None;
        }
        Some(p)
    }

    pub fn asking(&self) -> bool {
        self.held.is_some()
    }

    /// The question is answered: the fix it held, to add (to a cleared trail for a new walk).
    pub fn answer(&mut self) -> Option<Pos> {
        self.held.take()
    }
}

pub const SAVE_POINTS: u16 = 4;
pub const SAVE_MS: u32 = 30_000;
/// After a failed write the next try waits this long, twice as long after each further failure...
pub const RETRY_MS: u32 = 5_000;
/// ...up to this.
pub const RETRY_MAX_MS: u32 = 60_000;

#[derive(Default)]
pub struct SaveGate {
    unsaved: u16,
    since: u32,
    /// Writes that failed in a row, and when the last one did.
    failures: u8,
    failed_at: u32,
}

impl SaveGate {
    pub fn changed(&mut self, now: u32) {
        if self.unsaved == 0 {
            self.since = now;
        }
        self.unsaved = self.unsaved.saturating_add(1);
    }

    /// Whether to write now. After a failed write the unsaved points stay pending, and this holds off until
    /// [`Self::retry_ms`] has passed since the failure.
    pub fn due(&self, now: u32) -> bool {
        if self.failures > 0 && now.wrapping_sub(self.failed_at) < self.retry_ms() {
            return false;
        }
        self.unsaved >= SAVE_POINTS || (self.unsaved > 0 && now.wrapping_sub(self.since) >= SAVE_MS)
    }

    pub fn pending(&self) -> bool {
        self.unsaved > 0
    }

    pub fn saved(&mut self) {
        self.unsaved = 0;
        self.failures = 0;
    }

    /// The write failed: what is unsaved stays so, and the next try waits.
    pub fn failed(&mut self, now: u32) {
        self.failures = self.failures.saturating_add(1);
        self.failed_at = now;
    }

    /// The wait after the last failure: [`RETRY_MS`], doubled per failure in a row, at most [`RETRY_MAX_MS`].
    pub fn retry_ms(&self) -> u32 {
        let doublings = self.failures.saturating_sub(1).min(16) as u32;
        (RETRY_MS << doublings).min(RETRY_MAX_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAT: i32 = 300_000_000;
    const LON: i32 = -970_000_000;
    /// 1e-7° per metre north, and east at 30°N.
    const N_PER_M: i32 = 90;
    const E_PER_M: i32 = 104;

    fn at(north_m: i32, east_m: i32) -> Pos {
        Pos::new(LAT + north_m * N_PER_M, LON + east_m * E_PER_M)
    }

    fn fix(p: Pos, s: u32) -> Fix {
        Fix { pos: p, ms: s * 1000, fix: 1, sats: 8 }
    }

    #[test]
    fn points_need_the_spacing() {
        let mut t = Trail::new();
        assert!(t.offer(at(0, 0)));
        assert!(!t.offer(at(10, 0)));
        assert!(t.offer(at(16, 0)));
        assert!(!t.offer(at(20, 5)));
        assert_eq!(t.len(), 2);
        assert!((15..=17).contains(&t.walked_m()), "{}", t.walked_m());
    }

    #[test]
    fn a_full_trail_thins_and_keeps_the_start() {
        let mut t = Trail::new();
        for i in 0..(MAX_POINTS as i32 + 1) {
            t.offer(at(i * 16, 0));
        }
        assert!(t.len() <= MAX_POINTS / 2 + 2, "{}", t.len());
        assert_eq!(t.start(), Some(at(0, 0)));
        assert_eq!(t.last(), Some(at(MAX_POINTS as i32 * 16, 0)));
        assert_eq!(t.spacing_m, 30);
        // the walked distance survives thinning on a straight line
        let want = MAX_POINTS as u32 * 16;
        assert!(t.walked_m().abs_diff(want) < want / 100, "{} vs {want}", t.walked_m());
        // a long walk keeps fitting
        for i in 0..5_000 {
            t.offer(at((MAX_POINTS as i32 + 1 + i) * 16, 0));
        }
        assert!(t.len() <= MAX_POINTS);
        assert_eq!(t.start(), Some(at(0, 0)));
    }

    #[test]
    fn blob_round_trip_and_bad_blobs() {
        let mut t = Trail::new();
        for i in 0..40 {
            t.offer(at(i * 20, i * 3));
        }
        let mut buf = [0u8; 4096];
        let n = t.encode(Mode::Retrace, true, &mut buf);
        assert_eq!(n, 8 + 40 * 8);
        let mut u = Trail::new();
        assert_eq!(u.decode(&buf[..n]), Some((Mode::Retrace, true)));
        assert_eq!(u.points(), t.points());
        assert_eq!(u.walked_m(), t.walked_m());
        assert_eq!(u.spacing_m, t.spacing_m);
        // a full trail fits the 4096-byte limit
        const { assert!(8 + MAX_POINTS * 8 <= 4096) };
        for bad in [&buf[..7], &buf[..n - 1], b"XX\x01\x00\x00\x00\x0f\x00".as_slice()] {
            assert_eq!(u.decode(bad), None);
            assert!(u.is_empty());
        }
        let mut wrong = buf;
        wrong[8..12].copy_from_slice(&i32::MAX.to_le_bytes());
        assert_eq!(u.decode(&wrong[..n]), None);
        assert!(u.is_empty());
    }

    #[test]
    fn poor_fixes_and_glitches_are_ignored() {
        let mut k = Tracker::default();
        assert_eq!(k.feed(Fix { fix: 0, ..fix(at(0, 0), 1) }), None);
        assert_eq!(k.feed(Fix { sats: 3, ..fix(at(0, 0), 2) }), None);
        assert_eq!(k.gps(2_000), Gps::Searching(3));
        assert_eq!(k.feed(fix(at(0, 0), 3)), Some(at(0, 0)));
        // a 2 km jump in a second, twice: glitches
        assert_eq!(k.feed(fix(at(2000, 0), 4)), None);
        assert_eq!(k.feed(fix(at(2000, 0), 5)), None);
        // the third in a row is believed
        assert_eq!(k.feed(fix(at(2000, 0), 6)), Some(at(2000, 0)));
        assert_eq!(k.gps(6_000), Gps::Good(8));
        assert_eq!(k.gps(12_000), Gps::Lost);
    }

    #[test]
    fn course_comes_from_walking() {
        let mut k = Tracker::default();
        // standing: no course
        for s in 0..5 {
            k.feed(fix(at(0, 0), s));
        }
        assert_eq!(k.course(4_000), None);
        // walking east at 1.4 m/s
        for s in 5..15 {
            k.feed(fix(at(0, ((s - 4) as f64 * 1.4) as i32), s));
        }
        let c = k.course(14_000).expect("a course");
        assert_eq!(crate::geo::degrees(c), 90);
        // then north-west
        for s in 15..30 {
            let d = 14 + ((s - 14) as f64 * 1.0) as i32;
            k.feed(fix(at(d - 14, 14 - (d - 14)), s));
        }
        assert_eq!(crate::geo::cardinal(k.course(29_000).unwrap()), "NW");
        // stopped, the receiver still reporting: held a while, then gone
        let stop = at(15, -1);
        for s in 30..60 {
            k.feed(fix(stop, s));
            let t = s * 1000;
            if t <= 29_000 + COURSE_HOLD_MS {
                assert!(k.course(t).is_some(), "at {s} s");
            } else if t > 29_000 + MOVE_SPAN_MS + COURSE_HOLD_MS {
                assert_eq!(k.course(t), None, "at {s} s");
            }
        }
        // jitter of a metre around the spot does not count as moving
        for s in 60..80 {
            k.feed(fix(at(15 + (s % 2) as i32, -1), s));
        }
        assert_eq!(k.course(80_000), None);
    }

    fn walked_out(n: i32) -> Trail {
        let mut t = Trail::new();
        for i in 0..=n {
            t.offer(at(i * 20, 0));
        }
        t
    }

    #[test]
    fn home_buzzes_once_after_leaving() {
        let t = walked_out(10);
        let mut g = Guide::default();
        // still at the start: not armed
        assert_eq!(g.update(&t, at(5, 0), false), Cue::None);
        assert_eq!(g.update(&t, at(100, 0), false), Cue::None);
        assert_eq!(g.update(&t, at(30, 0), false), Cue::None);
        assert_eq!(g.update(&t, at(15, 0), false), Cue::Home);
        assert!(g.home);
        assert_eq!(g.update(&t, at(10, 0), false), Cue::None);
        assert_eq!(g.update(&t, at(0, 0), false), Cue::None);
        // away again and back: buzzes again
        assert_eq!(g.update(&t, at(60, 0), false), Cue::None);
        assert!(!g.home);
        assert_eq!(g.update(&t, at(0, 3), false), Cue::Home);
    }

    #[test]
    fn retrace_walks_the_points_backwards() {
        let t = walked_out(10); // points every 20 m north
        let mut g = Guide::default();
        g.set_mode(Mode::Retrace, &t);
        assert_eq!(g.target(&t), Some((10, at(200, 0))));
        // standing at the newest point: on to the one before
        assert_eq!(g.update(&t, at(200, 0), true), Cue::Step);
        assert_eq!(g.target(&t).unwrap().0, 9);
        assert_eq!(g.update(&t, at(196, 0), true), Cue::None);
        assert_eq!(g.update(&t, at(182, 0), true), Cue::Step);
        assert_eq!(g.target(&t).unwrap().0, 8);
        // a shortcut to point 3 skips 7..3
        assert_eq!(g.update(&t, at(62, 2), true), Cue::Step);
        assert_eq!(g.target(&t).unwrap().0, 2);
        // not on the back screen: the target stays
        assert_eq!(g.update(&t, at(40, 0), false), Cue::None);
        assert_eq!(g.target(&t).unwrap().0, 2);
        assert_eq!(g.update(&t, at(40, 0), true), Cue::Step);
        assert_eq!(g.target(&t).unwrap().0, 1);
        // reaching point 1 is also within ARRIVE_M of the start: home wins over the step
        assert_eq!(g.update(&t, at(20, 0), true), Cue::Home);
        assert_eq!(g.target(&t).unwrap().0, 0);
        assert_eq!(g.update(&t, at(2, 0), true), Cue::None);
    }

    #[test]
    fn retrace_survives_thinning() {
        let mut t = Trail::new();
        for i in 0..MAX_POINTS as i32 {
            t.offer(at(i * 16, 0));
        }
        let mut g = Guide::default();
        g.set_mode(Mode::Retrace, &t);
        // retracing: point 300 is the target
        g.idx = 300;
        let want = t.points()[300];
        // walking on adds a point, the trail thins
        let spacing = t.spacing_m;
        assert!(t.offer(at(MAX_POINTS as i32 * 16, 0)));
        assert_ne!(t.spacing_m, spacing);
        g.thinned();
        assert_eq!(g.target(&t).map(|(_, p)| p), Some(want));
    }

    #[test]
    fn start_mode_points_at_the_first_point() {
        let t = walked_out(5);
        let g = Guide::default();
        assert_eq!(g.target(&t), Some((0, at(0, 0))));
        assert_eq!(g.target(&Trail::new()), None);
        let p = at(100, 0);
        assert_eq!(crate::geo::cardinal(bearing(p, g.target(&t).unwrap().1)), "S");
    }

    #[test]
    fn save_gate() {
        let mut s = SaveGate::default();
        assert!(!s.due(0));
        s.changed(1_000);
        assert!(!s.due(2_000));
        assert!(s.due(1_000 + SAVE_MS));
        for _ in 0..3 {
            s.changed(3_000);
        }
        assert!(s.due(3_000));
        s.saved();
        assert!(!s.pending());
    }

    /// One second of the app's loop: writes when the gate says so. `Some(ok)` if a write was tried.
    fn tick(gate: &mut SaveGate, now: u32, storage_ok: bool) -> Option<bool> {
        if !gate.due(now) {
            return None;
        }
        if storage_ok {
            gate.saved();
        } else {
            gate.failed(now);
        }
        Some(storage_ok)
    }

    #[test]
    fn a_failed_save_backs_off_and_stays_pending() {
        let mut s = SaveGate::default();
        for _ in 0..SAVE_POINTS {
            s.changed(0);
        }
        // storage down for a minute of one-second ticks: tries at 0, 5, 15, 35 s, not on every tick
        let tries: Vec<u32> = (0..60).filter(|&sec| tick(&mut s, sec * 1000, false).is_some()).collect();
        assert_eq!(tries, [0, 5, 15, 35]);
        assert!(s.pending());
        // new points in between do not cut the wait short
        s.changed(36_000);
        assert!(!s.due(36_000));
        // the wait stops growing at the cap
        let mut now = 35_000;
        for _ in 0..40 {
            assert!(s.retry_ms() <= RETRY_MAX_MS);
            assert!(!s.due(now + s.retry_ms() - 1));
            now += s.retry_ms();
            assert_eq!(tick(&mut s, now, false), Some(false));
        }
        assert_eq!(s.retry_ms(), RETRY_MAX_MS);
        assert!(s.pending());
    }

    #[test]
    fn points_are_saved_once_storage_recovers() {
        let mut trail = Trail::new();
        let mut gate = SaveGate::default();
        let mut stored = [0u8; 4096];
        let mut stored_len = 0;
        let (mut tries, mut failed) = (0, 0);
        // walking north at 2 m/s, a fix a second; the first three writes fail, then storage works again
        for sec in 0..120u32 {
            let now = sec * 1000;
            if trail.offer(at(sec as i32 * 2, 0)) {
                gate.changed(now);
            }
            if gate.due(now) {
                tries += 1;
                if failed < 3 {
                    failed += 1;
                    gate.failed(now);
                } else {
                    stored_len = trail.encode(Mode::Start, false, &mut stored);
                    gate.saved();
                }
            }
            if failed < 3 || tries == 3 {
                // nothing written yet, and every point so far is still held
                assert_eq!(stored_len, 0, "at {sec} s");
                assert!(gate.pending() || trail.len() < 2, "at {sec} s");
            }
        }
        assert_eq!(failed, 3);
        assert!(tries > 3 && tries < 30, "{tries} tries");
        // the points from before and during the outage are in the blob
        let mut back = Trail::new();
        assert_eq!(back.decode(&stored[..stored_len]), Some((Mode::Start, false)));
        assert!(back.len() >= trail.len() - SAVE_POINTS as usize, "{} of {}", back.len(), trail.len());
        assert_eq!(back.points(), &trail.points()[..back.len()]);
        assert_eq!(back.start(), Some(at(0, 0)));
        // and after the recovery the gate is back to its normal pace: no wait left over
        assert_eq!(gate.retry_ms(), RETRY_MS);
        for _ in 0..SAVE_POINTS {
            gate.changed(200_000);
        }
        assert!(gate.due(200_000));
    }

    #[test]
    fn a_first_fix_far_from_the_kept_trail_asks_first() {
        let mut t = Trail::default();
        let a = Pos::new(100_000_000, 200_000_000);
        t.offer(a);
        // 1 km north: a walk somewhere else
        let far = Pos::new(100_090_000, 200_000_000);
        let mut r = Reopen::default();
        assert_eq!(r.fix(&t, far), None);
        assert!(r.asking());
        let farther = Pos::new(100_091_000, 200_000_000);
        assert_eq!(r.fix(&t, farther), None, "held while the question is open");
        assert_eq!(t.len(), 1, "nothing added meanwhile");
        assert_eq!(r.answer(), Some(farther));
        assert!(!r.asking());
        assert_eq!(r.fix(&t, far), Some(far), "asked once per opening");
        // near the end of the trail: the same walk goes on, no question
        let mut r = Reopen::default();
        let near = Pos::new(100_001_000, 200_000_000);
        assert_eq!(r.fix(&t, near), Some(near));
        // no trail kept: nothing to ask
        let mut r = Reopen::default();
        assert_eq!(r.fix(&Trail::default(), far), Some(far));
    }
}
