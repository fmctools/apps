//! The trip computer's model: distance between fixes, speed, the jitter filter, trip totals and the storage blob.
//! No `Api` and no floats, so `cargo test` runs it on the host and the watch build links no soft-float code.
//!
//! The receiver gives positions only (GGA: no speed, no course), about once a second. Speed is derived here from
//! successive fixes, smoothed over a short window, and every fix goes through a filter first:
//!
//! - no fix (`fix` 0) or fewer than [`MIN_SATS`] satellites: ignored, the status turns "lost";
//! - more than [`GAP_MS`] since the last good fix (a `PAUSE`/`RESUME`, the app reopened, a long loss): the track
//!   restarts at the new fix and the jump is not counted;
//! - a step faster than [`MAX_SPEED_MM_S`] (300 km/h) from the last good fix: rejected as a glitch; after
//!   [`JUMP_RESET`] of them in a row the receiver is believed and the track restarts there;
//! - standing still: while the smoothed speed is under [`MOVING_MM_S`] the distance anchor stays put, so the
//!   receiver's drift around a fixed point adds nothing, unless the position wanders more than [`DRIFT_MM`] away from
//!   it (slow real movement).
//!
//! Positions never leave this module: only totals (distance, times, speeds, ascent) are stored.

/// Fewer satellites than this: the fix is too poor to measure with.
pub const MIN_SATS: u8 = 4;
/// A longer gap between two good fixes restarts the track: the jump across it is not counted.
pub const GAP_MS: u32 = 5_000;
/// 300 km/h in mm/s: a step faster than this is a glitch.
pub const MAX_SPEED_MM_S: u64 = 83_334;
/// After this many glitches in a row the new position is taken as the truth (the track restarts there).
pub const JUMP_RESET: u8 = 3;
/// Fixes in the speed window (at 1 Hz: the speed is the straight-line distance over the last 4 s).
pub const WINDOW: usize = 5;
/// The window must span this long before it gives a speed.
pub const MIN_SPAN_MS: u32 = 2_000;
/// ...and this long before its speed may set the maximum (fewer spikes).
pub const MAX_SPAN_MS: u32 = 3_000;
/// 2.9 km/h: slower than this counts as standing (speed shows 0, no moving time). Over the 4 s window that is
/// 3.2 m of straight-line progress, above the sample-to-sample jitter of a receiver standing still.
pub const MOVING_MM_S: u32 = 800;
/// While standing, a position this far from the anchor is real movement after all.
pub const DRIFT_MM: u64 = 25_000;
/// Ascent hysteresis on the window's mean altitude, in decimetres (GPS altitude is noisy).
pub const ASCENT_STEP_DM: i32 = 50;
/// Without a good fix for this long the status is "lost" and the speed shows "--".
pub const STALE_MS: u32 = 3_000;
/// A clock step longer than this (a stall, a debugger, the simulator's jumps) is not counted as elapsed time.
pub const CLOCK_MAX_STEP_MS: u32 = 10_000;

/// cos(φ) for φ = 0..=90° in whole degrees, Q15 (32768 = 1.0).
const COS_Q15: [u16; 91] = [
    32768, 32763, 32748, 32723, 32688, 32643, 32588, 32524, 32449, 32365, //
    32270, 32166, 32052, 31928, 31795, 31651, 31499, 31336, 31164, 30983, //
    30792, 30592, 30382, 30163, 29935, 29698, 29452, 29197, 28932, 28660, //
    28378, 28088, 27789, 27482, 27166, 26842, 26510, 26170, 25822, 25466, //
    25102, 24730, 24351, 23965, 23571, 23170, 22763, 22348, 21926, 21498, //
    21063, 20622, 20174, 19720, 19261, 18795, 18324, 17847, 17364, 16877, //
    16384, 15886, 15384, 14876, 14365, 13848, 13328, 12803, 12275, 11743, //
    11207, 10668, 10126, 9580, 9032, 8481, 7927, 7371, 6813, 6252, //
    5690, 5126, 4560, 3993, 3425, 2856, 2286, 1715, 1144, 572, //
    0,
];

const Q15: i64 = 32_768;
const E7: i64 = 10_000_000;

/// cos(latitude) in Q15, linear between whole degrees (error under 4e-5).
pub fn cos_q15(lat_e7: i32) -> i64 {
    let a = (lat_e7.unsigned_abs() as i64).min(90 * E7);
    let deg = (a / E7) as usize;
    let frac = a % E7;
    let c0 = COS_Q15[deg] as i64;
    let c1 = COS_Q15[(deg + 1).min(90)] as i64;
    c0 - (c0 - c1) * frac / E7
}

/// Longest leg [`distance_mm`] measures; anything longer is clamped (2000 km, far past [`MAX_SPEED_MM_S`]).
const LEG_MAX_MM: i64 = 2_000_000_000;

/// Distance in mm between two positions in 1e-7°, on the WGS84 ellipsoid's local scale (equirectangular at the
/// mid latitude). Length of a degree, from the series for the ellipsoid:
/// north-south `111132.954 - 559.822·cos 2φ` m, east-west `111412.84·cos φ - 93.5·cos 3φ` m.
///
/// Error: the dropped series terms are under 1.2 m per degree (1e-5); the cosine table under 4e-5; the flat-earth
/// step is exact to 1e-6 for legs under 1 km, which is all a 1 Hz receiver produces below 300 km/h. Rounding is
/// under 1 mm per leg. So a leg is right to about 0.01 %; summed over a trip, the receiver's own noise dominates.
pub fn distance_mm(a_lat: i32, a_lon: i32, b_lat: i32, b_lon: i32) -> u64 {
    let dlat = b_lat as i64 - a_lat as i64;
    let mut dlon = b_lon as i64 - a_lon as i64;
    if dlon > 180 * E7 {
        dlon -= 360 * E7;
    } else if dlon < -180 * E7 {
        dlon += 360 * E7;
    }
    let mid = ((a_lat as i64 + b_lat as i64) / 2) as i32;
    let c = cos_q15(mid);
    let c2 = 2 * c * c / Q15 - Q15; // cos 2φ
    let c3 = 4 * (c * c / Q15) * c / Q15 - 3 * c; // cos 3φ
    let north_mm_per_deg = 111_132_954 - 559_822 * c2 / Q15;
    let east_mm_per_deg = (111_412_840 * c - 93_500 * c3) / Q15;
    // |dlat|, |dlon| <= 3.6e9 and a degree < 1.12e8 mm: the products stay under 4.1e17
    let dy = (dlat * north_mm_per_deg / E7).abs().min(LEG_MAX_MM) as u64;
    let dx = (dlon * east_mm_per_deg / E7).abs().min(LEG_MAX_MM) as u64;
    (dx * dx + dy * dy).isqrt()
}

/// One reading of the receiver (the fields of `cmf_wp2_app::GpsFix` the trip uses).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub lat_e7: i32,
    pub lon_e7: i32,
    pub alt_dm: i32,
    pub ms: u32,
    pub fix: u8,
    pub sats: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Point {
    lat_e7: i32,
    lon_e7: i32,
    alt_dm: i32,
    ms: u32,
}

impl Point {
    fn to(&self, o: &Point) -> u64 {
        distance_mm(self.lat_e7, self.lon_e7, o.lat_e7, o.lon_e7)
    }
}

/// What the trip keeps between launches. No positions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub distance_mm: u64,
    pub moving_ms: u32,
    pub elapsed_ms: u32,
    pub max_mm_s: u32,
    pub ascent_dm: u32,
    /// A good fix came since the last reset: the trip's clock runs.
    pub started: bool,
}

impl Totals {
    /// Average moving speed, mm/s; 0 before a second of movement.
    pub fn avg_mm_s(&self) -> u32 {
        if self.moving_ms < 1_000 {
            return 0;
        }
        (self.distance_mm * 1_000 / self.moving_ms as u64).min(u32::MAX as u64) as u32
    }

    /// The fields that only change while moving: a periodic save waits for one of them.
    fn motion(&self) -> (u64, u32, u32, u32) {
        (self.distance_mm, self.moving_ms, self.max_mm_s, self.ascent_dm)
    }
}

/// What [`Trip::feed`] did with a sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feed {
    /// No fix, or too few satellites.
    NoFix,
    /// A good fix, measured against the last one.
    Accepted,
    /// A glitch (too fast a jump), not used.
    Rejected,
    /// The track (re)starts here: first fix, after a gap or after a run of glitches. Nothing counted.
    Restarted,
}

/// GPS state as the screen shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// No fix yet since the GPS was turned on; satellites in use.
    Searching(u8),
    /// A good fix within [`STALE_MS`].
    Fix(u8),
    /// Had a fix this session, none for [`STALE_MS`].
    Lost(u8),
}

pub struct Trip {
    pub totals: Totals,
    pub imperial: bool,
    window: [Point; WINDOW],
    len: usize,
    anchor: Option<Point>,
    rejects: u8,
    alt_ref: Option<i32>,
    speed_mm_s: u32,
    last_good: Option<u32>,
    sats: u8,
    good_sats: u8,
    session_fix: bool,
    clock: Option<u32>,
    /// Altitude of the last good fix, decimetres. Not stored.
    pub alt_dm: Option<i32>,
}

impl Trip {
    pub fn new(totals: Totals, imperial: bool) -> Self {
        Trip {
            totals,
            imperial,
            window: [Point::default(); WINDOW],
            len: 0,
            anchor: None,
            rejects: 0,
            alt_ref: None,
            speed_mm_s: 0,
            last_good: None,
            sats: 0,
            good_sats: 0,
            session_fix: false,
            clock: None,
            alt_dm: None,
        }
    }

    fn last(&self) -> Option<Point> {
        (self.len > 0).then(|| self.window[self.len - 1])
    }

    fn restart(&mut self, p: Point) {
        self.window[0] = p;
        self.len = 1;
        self.anchor = Some(p);
        self.rejects = 0;
        self.alt_ref = None;
        self.speed_mm_s = 0;
        self.totals.started = true;
    }

    fn push(&mut self, p: Point) {
        if self.len == WINDOW {
            self.window.copy_within(1.., 0);
            self.len -= 1;
        }
        self.window[self.len] = p;
        self.len += 1;
    }

    fn span_ms(&self) -> u32 {
        if self.len < 2 {
            return 0;
        }
        self.window[self.len - 1].ms.wrapping_sub(self.window[0].ms)
    }

    fn mean_alt_dm(&self) -> i32 {
        let sum: i64 = self.window[..self.len].iter().map(|p| p.alt_dm as i64).sum();
        (sum / self.len.max(1) as i64) as i32
    }

    /// Takes one receiver reading.
    pub fn feed(&mut self, s: Sample) -> Feed {
        self.sats = s.sats;
        if s.fix == 0 || s.sats < MIN_SATS {
            return Feed::NoFix;
        }
        let p = Point { lat_e7: s.lat_e7, lon_e7: s.lon_e7, alt_dm: s.alt_dm, ms: s.ms };
        self.last_good = Some(s.ms);
        self.good_sats = s.sats;
        self.session_fix = true;
        self.alt_dm = Some(s.alt_dm);
        let Some(prev) = self.last() else {
            self.restart(p);
            return Feed::Restarted;
        };
        let dt = p.ms.wrapping_sub(prev.ms);
        if dt == 0 || dt as i32 <= 0 {
            return Feed::Rejected; // the same reading again, or out of order
        }
        if dt > GAP_MS {
            self.restart(p);
            return Feed::Restarted;
        }
        if prev.to(&p) * 1_000 / dt as u64 > MAX_SPEED_MM_S {
            self.rejects += 1;
            if self.rejects >= JUMP_RESET {
                self.restart(p);
                return Feed::Restarted;
            }
            return Feed::Rejected;
        }
        self.rejects = 0;
        self.push(p);

        let span = self.span_ms();
        self.speed_mm_s = if span >= MIN_SPAN_MS {
            (self.window[0].to(&p) * 1_000 / span as u64).min(u32::MAX as u64) as u32
        } else {
            0
        };
        let moving = self.speed_mm_s >= MOVING_MM_S;
        let t = &mut self.totals;
        if moving {
            t.moving_ms = t.moving_ms.saturating_add(dt);
        }
        if moving && span >= MAX_SPAN_MS && self.speed_mm_s > t.max_mm_s {
            t.max_mm_s = self.speed_mm_s;
        }
        let anchor = self.anchor.unwrap_or(p);
        let d = anchor.to(&p);
        if moving || d >= DRIFT_MM {
            t.distance_mm += d;
            self.anchor = Some(p);
        }
        if moving {
            let mean = self.mean_alt_dm();
            match self.alt_ref {
                None => self.alt_ref = Some(mean),
                Some(r) if mean - r >= ASCENT_STEP_DM => {
                    self.totals.ascent_dm = self.totals.ascent_dm.saturating_add((mean - r) as u32);
                    self.alt_ref = Some(mean);
                }
                Some(r) if r - mean >= ASCENT_STEP_DM => self.alt_ref = Some(mean),
                Some(_) => {}
            }
        }
        Feed::Accepted
    }

    /// Advances the trip's clock to `now` (call it every loop turn): elapsed time runs once the trip has started.
    pub fn clock(&mut self, now: u32) {
        if let Some(t) = self.clock {
            let dt = now.wrapping_sub(t);
            if self.totals.started && dt <= CLOCK_MAX_STEP_MS {
                self.totals.elapsed_ms = self.totals.elapsed_ms.saturating_add(dt);
            }
        }
        self.clock = Some(now);
    }

    /// The app stops recording (`PAUSE`, exit): the time and the track until the next fix are not counted.
    pub fn gap(&mut self) {
        self.len = 0;
        self.anchor = None;
        self.rejects = 0;
        self.alt_ref = None;
        self.speed_mm_s = 0;
        self.last_good = None;
        self.session_fix = false;
        self.clock = None;
        self.sats = 0;
    }

    /// Starts a new trip; the units stay. The track goes on from the last good fix.
    pub fn reset(&mut self) {
        self.totals = Totals::default();
        self.alt_ref = None;
        self.anchor = self.last();
        self.totals.started = self.last().is_some();
    }

    pub fn status(&self, now: u32) -> Status {
        match self.last_good {
            Some(t) if now.wrapping_sub(t) <= STALE_MS => Status::Fix(self.good_sats),
            _ if self.session_fix => Status::Lost(self.sats),
            _ => Status::Searching(self.sats),
        }
    }

    /// The speed to show: `None` without a current fix, 0 while standing.
    pub fn speed(&self, now: u32) -> Option<u32> {
        match self.status(now) {
            Status::Fix(_) => Some(if self.speed_mm_s >= MOVING_MM_S { self.speed_mm_s } else { 0 }),
            _ => None,
        }
    }
}

// ---- storage ----

/// Blob: `"TC"`, version, flags (bit 0 imperial, bit 1 started), distance mm (u64), moving ms, elapsed ms,
/// max mm/s, ascent dm (u32 each), little-endian. Totals and settings only, never a position.
pub const MAGIC: [u8; 2] = *b"TC";
pub const VERSION: u8 = 1;
pub const STORE_LEN: usize = 28;

pub fn encode(t: &Totals, imperial: bool) -> [u8; STORE_LEN] {
    let mut b = [0u8; STORE_LEN];
    b[..2].copy_from_slice(&MAGIC);
    b[2] = VERSION;
    b[3] = imperial as u8 | (t.started as u8) << 1;
    b[4..12].copy_from_slice(&t.distance_mm.to_le_bytes());
    for (i, v) in [t.moving_ms, t.elapsed_ms, t.max_mm_s, t.ascent_dm].iter().enumerate() {
        b[12 + 4 * i..16 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// The stored trip, or `None` for anything that is not a version-1 blob (it then loads as a new trip).
pub fn decode(b: &[u8]) -> Option<(Totals, bool)> {
    if b.len() != STORE_LEN || b[..2] != MAGIC || b[2] != VERSION || b[3] & !3 != 0 {
        return None;
    }
    let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let mut d = [0u8; 8];
    d.copy_from_slice(&b[4..12]);
    let t = Totals {
        distance_mm: u64::from_le_bytes(d),
        moving_ms: u(12),
        elapsed_ms: u(16),
        max_mm_s: u(20),
        ascent_dm: u(24),
        started: b[3] & 2 != 0,
    };
    Some((t, b[3] & 1 != 0))
}

/// Save every [`SAVE_MS`] while the trip moves, and on `PAUSE`, exit and setting changes. Never per fix.
pub const SAVE_MS: u32 = 60_000;

#[derive(Default)]
pub struct SaveGate {
    saved: Option<(Totals, bool)>,
    at: Option<u32>,
}

impl SaveGate {
    /// The blob as loaded at start: nothing to save until it changes.
    pub fn loaded(t: Totals, imperial: bool, now: u32) -> Self {
        SaveGate { saved: Some((t, imperial)), at: Some(now) }
    }

    /// Whether to write now. `force`: pause, exit, reset, unit change: any change at all is written.
    pub fn due(&self, t: &Totals, imperial: bool, now: u32, force: bool) -> bool {
        let Some((st, si)) = self.saved else { return true };
        if force {
            return st != *t || si != imperial;
        }
        let waited = self.at.is_none_or(|a| now.wrapping_sub(a) >= SAVE_MS);
        waited && (st.motion() != t.motion() || si != imperial)
    }

    pub fn saved(&mut self, t: &Totals, imperial: bool, now: u32) {
        self.saved = Some((*t, imperial));
        self.at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1e-7° steps of latitude for `m` metres (at mid latitudes, ~111.1 km per degree).
    fn north(m: i64) -> i32 {
        (m * E7 / 111_132) as i32
    }

    fn fix(lat_e7: i32, lon_e7: i32, ms: u32) -> Sample {
        Sample { lat_e7, lon_e7, alt_dm: 1000, ms, fix: 1, sats: 8 }
    }

    /// Feeds `secs` fixes one second apart going north at `mm_s`, from `lat` at `t0`; returns the last lat and time.
    fn drive(trip: &mut Trip, lat: i32, t0: u32, secs: u32, mm_s: i64) -> (i32, u32) {
        let mut lat = lat;
        let mut t = t0;
        for _ in 0..secs {
            t += 1_000;
            lat += (mm_s * E7 / 111_132_000) as i32;
            trip.feed(fix(lat, 0, t));
        }
        (lat, t)
    }

    #[test]
    fn a_thousandth_of_a_degree_of_latitude() {
        // 0.001° north is 110.57 m at the equator, 111.13 m at 45°, 111.69 m at the pole
        let at = |lat_deg: i32| distance_mm(lat_deg * 10_000_000, 0, lat_deg * 10_000_000 + 10_000, 0) as i64;
        assert!((at(0) - 110_574).abs() < 20, "{}", at(0));
        assert!((at(45) - 111_132).abs() < 20, "{}", at(45));
        assert!((at(-45) - 111_132).abs() < 20, "{}", at(-45));
        assert!((at(89) - 111_694).abs() < 30, "{}", at(89));
    }

    #[test]
    fn a_step_of_longitude_shrinks_with_latitude() {
        let east = |lat_deg: i32| distance_mm(lat_deg * 10_000_000, 0, lat_deg * 10_000_000, 10_000) as i64;
        // 0.001° east: 111.32 m at the equator, 55.80 m at 60° (about half), 0 at the pole
        assert!((east(0) - 111_319).abs() < 20, "{}", east(0));
        assert!((east(60) - 55_800).abs() < 20, "{}", east(60));
        assert!((east(60) * 2 - east(0)).abs() < 400);
        assert_eq!(distance_mm(90 * 10_000_000, 0, 90 * 10_000_000, 10_000), 0);
    }

    #[test]
    fn diagonal_and_symmetry() {
        let a = (473_000_000, 85_000_000);
        let b = (a.0 + 3_000, a.1 + 4_000);
        let d = distance_mm(a.0, a.1, b.0, b.1);
        assert_eq!(d, distance_mm(b.0, b.1, a.0, a.1));
        // 3e-4° north (33.35 m) and 4e-4° east at 47.3° (30.24 m): hypotenuse 45.02 m
        assert!((d as i64 - 45_020).abs() < 50, "{d}");
    }

    #[test]
    fn longitude_wraps_at_the_antimeridian() {
        let d = distance_mm(0, 1_799_999_000, 0, -1_799_999_000);
        assert!((d as i64 - 22_264).abs() < 10, "{d}"); // 0.002° east across 180°
    }

    #[test]
    fn far_legs_clamp_instead_of_overflowing() {
        let d = distance_mm(-900_000_000, -1_800_000_000, 900_000_000, 0);
        assert!(d >= LEG_MAX_MM as u64 && d < 3 * LEG_MAX_MM as u64);
    }

    #[test]
    fn steady_speed_is_measured() {
        let mut trip = Trip::new(Totals::default(), false);
        assert_eq!(trip.feed(fix(450_000_000, 0, 1_000)), Feed::Restarted);
        let (_, t) = drive(&mut trip, 450_000_000, 1_000, 10, 10_000); // 36 km/h
        let v = trip.speed(t).unwrap() as i64;
        assert!((v - 10_000).abs() < 100, "{v}");
        let d = trip.totals.distance_mm as i64;
        assert!((d - 100_000).abs() < 500, "{d}");
        assert_eq!(trip.totals.moving_ms, 9_000); // the first second has no speed yet
        assert!((trip.totals.max_mm_s as i64 - 10_000).abs() < 100);
        let avg = trip.totals.avg_mm_s() as i64;
        assert!(avg > 10_000, "ten seconds of distance over nine of moving time: {avg}");
    }

    #[test]
    fn speed_is_smoothed_over_the_window() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        // alternating 2 m and 8 m per second: the window shows the mean, not the steps
        let mut lat = 0;
        for i in 1..=8u32 {
            lat += north(if i % 2 == 0 { 2 } else { 8 });
            trip.feed(fix(lat, 0, i * 1_000));
        }
        let v = trip.speed(8_000).unwrap() as i64;
        assert!((v - 5_000).abs() < 100, "{v}");
    }

    #[test]
    fn no_fix_and_few_satellites_are_ignored() {
        let mut trip = Trip::new(Totals::default(), false);
        assert_eq!(trip.feed(Sample { sats: 3, ..fix(0, 0, 0) }), Feed::NoFix);
        assert_eq!(trip.feed(Sample { fix: 0, sats: 9, ..fix(0, 0, 0) }), Feed::NoFix);
        assert_eq!(trip.status(0), Status::Searching(9));
        assert!(!trip.totals.started);
        assert_eq!(trip.speed(0), None);
    }

    #[test]
    fn a_glitch_is_rejected_and_the_track_goes_on() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        let (lat, t) = drive(&mut trip, 0, 0, 5, 5_000);
        let before = trip.totals.distance_mm;
        // 1 km in one second: 3600 km/h
        assert_eq!(trip.feed(fix(lat + north(1_000), 0, t + 1_000)), Feed::Rejected);
        assert_eq!(trip.totals.distance_mm, before);
        // the next real fix, 2 s after the last good one, is measured against it
        assert_eq!(trip.feed(fix(lat + north(10), 0, t + 2_000)), Feed::Accepted);
        let added = trip.totals.distance_mm - before;
        assert!((added as i64 - 10_000).abs() < 100, "{added}");
    }

    #[test]
    fn three_jumps_in_a_row_move_the_track() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        let far = north(5_000);
        assert_eq!(trip.feed(fix(far, 0, 1_000)), Feed::Rejected);
        assert_eq!(trip.feed(fix(far, 0, 2_000)), Feed::Rejected);
        assert_eq!(trip.feed(fix(far, 0, 3_000)), Feed::Restarted);
        assert_eq!(trip.totals.distance_mm, 0);
        assert_eq!(trip.feed(fix(far + north(5), 0, 4_000)), Feed::Accepted);
    }

    #[test]
    fn a_gap_restarts_the_track_without_counting_the_jump() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        let (lat, t) = drive(&mut trip, 0, 0, 6, 10_000);
        let before = trip.totals;
        // 6 s later, 2 km on (a car ride while the app was paused): not counted, no speed yet
        assert_eq!(trip.feed(fix(lat + north(2_000), 0, t + 6_000)), Feed::Restarted);
        assert_eq!(trip.totals.distance_mm, before.distance_mm);
        assert_eq!(trip.totals.moving_ms, before.moving_ms);
        assert_eq!(trip.speed(t + 6_000), Some(0));
    }

    #[test]
    fn pause_resume_is_a_gap_even_when_quick() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        let (lat, t) = drive(&mut trip, 0, 0, 6, 10_000);
        trip.clock(t);
        let before = trip.totals;
        trip.gap();
        assert_eq!(trip.status(t), Status::Searching(0));
        trip.clock(t + 3_000);
        assert_eq!(trip.totals.elapsed_ms, before.elapsed_ms);
        assert_eq!(trip.feed(fix(lat + north(100), 0, t + 3_000)), Feed::Restarted);
        assert_eq!(trip.totals.distance_mm, before.distance_mm);
    }

    #[test]
    fn standing_drift_adds_nothing() {
        // 2 minutes on one spot with ±1 m of white jitter, then 2 minutes of a slow ±2 m wander
        let mut trip = Trip::new(Totals::default(), false);
        let jitter = [0, 1, -1, 1, -1, 0, 1, 0, -1, 1];
        for i in 0..120u32 {
            let j = jitter[i as usize % 10];
            trip.feed(fix(north(j), north(-j) / 2, i * 1_000));
        }
        for i in 0..120u32 {
            let k = (i % 40) as i64; // a triangle of 0..2 m and back, 0.2 m/s
            let w = if k < 20 { k } else { 40 - k } * 100;
            trip.feed(fix((w * E7 / 111_132_000) as i32, 0, 120_000 + i * 1_000));
        }
        assert_eq!(trip.totals.distance_mm, 0);
        assert_eq!(trip.totals.moving_ms, 0);
        assert_eq!(trip.totals.max_mm_s, 0);
        assert_eq!(trip.speed(239_000), Some(0));
    }

    #[test]
    fn slow_wandering_still_counts_once_far_enough() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        // 0.5 m/s (under the moving threshold) for 60 s: 30 m from the start, counted in one 25 m+ step
        drive(&mut trip, 0, 0, 60, 500);
        assert!(trip.totals.distance_mm >= DRIFT_MM, "{}", trip.totals.distance_mm);
        assert_eq!(trip.totals.moving_ms, 0);
    }

    #[test]
    fn moving_time_only_while_moving() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 0));
        let (lat, t) = drive(&mut trip, 0, 0, 20, 4_000);
        let moving = trip.totals.moving_ms;
        assert_eq!(moving, 19_000);
        // stop for 30 s: the window drains within 4 s, then no more moving time
        let mut t2 = t;
        for _ in 0..30 {
            t2 += 1_000;
            trip.feed(fix(lat, 0, t2));
        }
        assert!(trip.totals.moving_ms - moving <= 3_000, "{}", trip.totals.moving_ms - moving);
        assert_eq!(trip.speed(t2), Some(0));
    }

    #[test]
    fn elapsed_time_runs_once_started() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.clock(0);
        trip.clock(1_000);
        assert_eq!(trip.totals.elapsed_ms, 0, "not before the first fix");
        trip.feed(fix(0, 0, 1_000));
        trip.clock(2_000);
        trip.clock(3_000);
        assert_eq!(trip.totals.elapsed_ms, 2_000);
        trip.clock(60_000); // a stall: not counted
        assert_eq!(trip.totals.elapsed_ms, 2_000);
    }

    #[test]
    fn fix_lost_after_stale() {
        let mut trip = Trip::new(Totals::default(), false);
        trip.feed(fix(0, 0, 1_000));
        assert_eq!(trip.status(2_000), Status::Fix(8));
        trip.feed(Sample { fix: 0, sats: 2, ..fix(0, 0, 2_500) });
        assert_eq!(trip.status(2_500), Status::Fix(8), "one missed reading: the last fix still stands");
        trip.feed(Sample { fix: 0, sats: 2, ..fix(0, 0, 4_100) });
        assert_eq!(trip.status(4_100), Status::Lost(2));
        assert_eq!(trip.speed(4_100), None);
    }

    #[test]
    fn ascent_counts_climbs_not_noise() {
        let mut trip = Trip::new(Totals::default(), false);
        let mut lat = 0;
        // 60 s moving at 3 m/s with ±2 m of altitude noise on a flat road
        let noise = [0, 20, -20, 10, -10];
        for i in 0..60u32 {
            lat += north(3);
            let s = Sample { alt_dm: 1_000 + noise[i as usize % 5], ..fix(lat, 0, i * 1_000) };
            trip.feed(s);
        }
        assert_eq!(trip.totals.ascent_dm, 0);
        // then climb 30 m over 60 s
        for i in 60..120u32 {
            lat += north(3);
            trip.feed(Sample { alt_dm: 1_000 + (i as i32 - 60) * 5, ..fix(lat, 0, i * 1_000) });
        }
        let a = trip.totals.ascent_dm as i32;
        assert!((200..=300).contains(&a), "{a}");
    }

    #[test]
    fn reset_keeps_units_and_track() {
        let mut trip = Trip::new(Totals::default(), true);
        trip.feed(fix(0, 0, 0));
        let (lat, t) = drive(&mut trip, 0, 0, 10, 5_000);
        trip.reset();
        assert_eq!(trip.totals.distance_mm, 0);
        assert!(trip.imperial);
        assert_eq!(trip.feed(fix(lat + north(5), 0, t + 1_000)), Feed::Accepted);
        assert!(trip.totals.distance_mm > 4_000);
    }

    #[test]
    fn storage_round_trip() {
        let t = Totals {
            distance_mm: 123_456_789_012,
            moving_ms: 7_200_000,
            elapsed_ms: 9_000_000,
            max_mm_s: 15_000,
            ascent_dm: 4_321,
            started: true,
        };
        let b = encode(&t, true);
        assert_eq!(decode(&b), Some((t, true)));
        assert_eq!(decode(&encode(&Totals::default(), false)), Some((Totals::default(), false)));
    }

    #[test]
    fn storage_rejects_foreign_blobs() {
        let b = encode(&Totals::default(), false);
        let mut bad = b;
        bad[0] = b'X';
        assert_eq!(decode(&bad), None);
        let mut v2 = b;
        v2[2] = 2;
        assert_eq!(decode(&v2), None);
        let mut flags = b;
        flags[3] = 0x80;
        assert_eq!(decode(&flags), None);
        assert_eq!(decode(&b[..STORE_LEN - 1]), None);
        assert_eq!(decode(&[]), None);
    }

    #[test]
    fn saves_wait_for_movement_and_a_minute() {
        let mut t = Totals::default();
        let mut g = SaveGate::loaded(t, false, 0);
        assert!(!g.due(&t, false, 120_000, false), "nothing changed");
        t.elapsed_ms = 50_000;
        assert!(!g.due(&t, false, 120_000, false), "only the clock ran: wait for pause or exit");
        assert!(g.due(&t, false, 120_000, true));
        t.distance_mm = 10_000;
        assert!(g.due(&t, false, 120_000, false));
        g.saved(&t, false, 120_000);
        t.distance_mm = 20_000;
        assert!(!g.due(&t, false, 150_000, false), "within a minute of the last save");
        assert!(g.due(&t, false, 180_000, false));
        assert!(g.due(&t, false, 150_000, true), "forced");
        g.saved(&t, false, 150_000);
        assert!(g.due(&t, true, 150_001, true), "units changed");
        assert!(!g.due(&t, false, 150_001, true));
    }
}
