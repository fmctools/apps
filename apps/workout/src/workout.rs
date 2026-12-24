//! The workout model: heart-rate zones, the clock with pauses, heart-rate totals, the GPS track (distance and pace)
//! and the settings blob. No `Api` and no floats, so `cargo test` runs it on the host.
//!
//! Heart rate and positions are personal data: they stay in RAM while the workout runs. Only the settings (age and
//! unit) are stored.

/// Zones are shares of the maximum heart rate: under 50 % is no zone, then 50-59 % zone 1 up to 90 % and over zone 5.
pub const ZONE_FLOOR_PCT: u32 = 50;
pub const ZONES: usize = 5;
/// A new zone counts after this many readings in a row (about a second each): a reading at a boundary that flips
/// back and forth does not buzz every second.
pub const ZONE_HOLD: u8 = 3;
/// A heart-rate reading older than this is no longer shown.
pub const HR_STALE_MS: u32 = 5_000;
/// The longest step between two readings that is counted (a stall, the simulator's clock jumps).
pub const MAX_STEP_MS: u32 = 5_000;

pub const AGE_MIN: u8 = 10;
pub const AGE_MAX: u8 = 90;
pub const AGE_DEFAULT: u8 = 35;

/// The usual estimate of the maximum heart rate.
pub fn max_hr(age: u8) -> u32 {
    220 - age.clamp(AGE_MIN, AGE_MAX) as u32
}

/// 0 = under zone 1, else 1..=5.
pub fn zone(bpm: u32, max: u32) -> u8 {
    let pct = bpm * 100 / max.max(1);
    if pct < ZONE_FLOOR_PCT {
        0
    } else {
        ((pct - ZONE_FLOOR_PCT) / 10 + 1).min(ZONES as u32) as u8
    }
}

/// The zone on screen, with [`ZONE_HOLD`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneGate {
    shown: Option<u8>,
    next: u8,
    count: u8,
}

impl ZoneGate {
    pub fn shown(&self) -> Option<u8> {
        self.shown
    }

    /// Takes the zone of one reading; `Some((from, to))` when the zone on screen changes (not for the first one).
    pub fn feed(&mut self, z: u8) -> Option<(u8, u8)> {
        let Some(shown) = self.shown else {
            self.shown = Some(z);
            return None;
        };
        if z == shown {
            self.count = 0;
            return None;
        }
        if z != self.next {
            self.next = z;
            self.count = 0;
        }
        self.count += 1;
        if self.count < ZONE_HOLD {
            return None;
        }
        self.count = 0;
        self.shown = Some(z);
        Some((shown, z))
    }
}

/// Settings kept on the watch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub age: u8,
    pub miles: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { age: AGE_DEFAULT, miles: true }
    }
}

const MAGIC: &[u8; 3] = b"WO1";
pub const STORE_LEN: usize = 5;

impl Settings {
    pub fn encode(&self) -> [u8; STORE_LEN] {
        [MAGIC[0], MAGIC[1], MAGIC[2], self.age, self.miles as u8]
    }

    pub fn decode(b: &[u8]) -> Option<Settings> {
        if b.len() != STORE_LEN || &b[..3] != MAGIC || !(AGE_MIN..=AGE_MAX).contains(&b[3]) || b[4] > 1 {
            return None;
        }
        Some(Settings { age: b[3], miles: b[4] == 1 })
    }

    /// One crown step on the age, kept in range.
    pub fn turn_age(&mut self, delta: i32) {
        self.age = (self.age as i32 + delta).clamp(AGE_MIN as i32, AGE_MAX as i32) as u8;
    }
}

// ---- GPS ----

/// Fewer satellites than this: the fix is too poor to measure with.
pub const MIN_SATS: u8 = 4;
/// A longer gap between two good fixes restarts the track: the jump across it is not counted.
pub const GAP_MS: u32 = 5_000;
/// 12 m/s (43 km/h), faster than anyone runs: a step faster than this is a glitch.
pub const MAX_SPEED_MM_S: u64 = 12_000;
/// After this many glitches in a row the new position is taken as the truth.
pub const JUMP_RESET: u8 = 3;
/// Points in the window that tells standing from moving (at 1 Hz, the last 4 s).
pub const WINDOW: usize = 5;
/// The window must span this long before it tells moving from standing.
pub const MIN_SPAN_MS: u64 = 3_000;
/// 0.5 m/s: slower than this over the window counts as standing, and the receiver's drift adds nothing...
pub const MOVING_MM_S: u64 = 500;
/// ...unless the position wanders this far from where the standing began (slow real movement).
pub const DRIFT_MM: u64 = 20_000;
/// The current pace is taken over this many seconds of distance.
pub const PACE_WINDOW: usize = 31;
/// Less distance than this over the pace window: no pace (standing).
pub const PACE_MIN_MM: u64 = 10_000;
/// Without a good fix for this long the GPS counts as lost.
pub const FIX_STALE_MS: u32 = 4_000;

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

fn cos_q15(lat_e7: i32) -> i64 {
    let a = (lat_e7.unsigned_abs() as i64).min(90 * E7);
    let deg = (a / E7) as usize;
    let frac = a % E7;
    let c0 = COS_Q15[deg] as i64;
    let c1 = COS_Q15[(deg + 1).min(90)] as i64;
    c0 - (c0 - c1) * frac / E7
}

/// Distance in mm between two positions in 1e-7°: flat at the mid latitude, which is exact to far under a
/// millimetre for the metres between two fixes a second apart. Long legs are clamped (they are rejected anyway).
pub fn distance_mm(a_lat: i32, a_lon: i32, b_lat: i32, b_lon: i32) -> u64 {
    let dlat = b_lat as i64 - a_lat as i64;
    let mut dlon = b_lon as i64 - a_lon as i64;
    if dlon > 180 * E7 {
        dlon -= 360 * E7;
    } else if dlon < -180 * E7 {
        dlon += 360 * E7;
    }
    let c = cos_q15(((a_lat as i64 + b_lat as i64) / 2) as i32);
    // metres per degree, WGS84: north 111132.954 - 559.822 cos 2φ, east 111412.84 cos φ (higher terms dropped)
    let c2 = 2 * c * c / Q15 - Q15;
    let north = 111_132_954 - 559_822 * c2 / Q15;
    let east = 111_412_840 * c / Q15;
    let dy = (dlat * north / E7).abs().min(2_000_000_000) as u64;
    let dx = (dlon * east / E7).abs().min(2_000_000_000) as u64;
    (dx * dx + dy * dy).isqrt()
}

/// One receiver reading (the fields of `cmf_wp2_app::GpsFix` the track uses).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub lat_e7: i32,
    pub lon_e7: i32,
    pub ms: u32,
    pub fix: u8,
    pub sats: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Point {
    lat: i32,
    lon: i32,
    ms: u32,
}

impl Point {
    fn to(&self, o: &Point) -> u64 {
        distance_mm(self.lat, self.lon, o.lat, o.lon)
    }
}

/// Distance and pace from successive fixes. Feed it only while the workout runs; [`Track::gap`] on pause.
#[derive(Clone, Debug, Default)]
pub struct Track {
    pub distance_mm: u64,
    window: [Point; WINDOW],
    len: usize,
    anchor: Option<Point>,
    rejects: u8,
    last_good: Option<u32>,
    /// (ms, distance) once per accepted fix, for the current pace.
    pace: [(u32, u64); PACE_WINDOW],
    pace_len: usize,
    pace_at: usize,
}

impl Track {
    fn restart(&mut self, p: Point) {
        self.window[0] = p;
        self.len = 1;
        self.anchor = Some(p);
        self.rejects = 0;
        self.pace_len = 0;
        self.pace_at = 0;
        self.push_pace(p.ms);
    }

    fn push(&mut self, p: Point) {
        if self.len == WINDOW {
            self.window.copy_within(1.., 0);
            self.len -= 1;
        }
        self.window[self.len] = p;
        self.len += 1;
    }

    fn push_pace(&mut self, ms: u32) {
        self.pace[self.pace_at] = (ms, self.distance_mm);
        self.pace_at = (self.pace_at + 1) % PACE_WINDOW;
        self.pace_len = (self.pace_len + 1).min(PACE_WINDOW);
    }

    /// Takes one reading.
    pub fn feed(&mut self, s: Sample) {
        if s.fix == 0 || s.sats < MIN_SATS {
            return;
        }
        let p = Point { lat: s.lat_e7, lon: s.lon_e7, ms: s.ms };
        self.last_good = Some(s.ms);
        if self.len == 0 {
            self.restart(p);
            return;
        }
        let prev = self.window[self.len - 1];
        let dt = p.ms.wrapping_sub(prev.ms);
        if dt == 0 || (dt as i32) < 0 {
            return;
        }
        if dt > GAP_MS {
            self.restart(p);
            return;
        }
        if prev.to(&p) * 1_000 / dt as u64 > MAX_SPEED_MM_S {
            self.rejects += 1;
            if self.rejects >= JUMP_RESET {
                self.restart(p);
            }
            return;
        }
        self.rejects = 0;
        self.push(p);
        let first = self.window[0];
        let span = p.ms.wrapping_sub(first.ms) as u64;
        let moving = span >= MIN_SPAN_MS && first.to(&p) * 1_000 / span >= MOVING_MM_S;
        let anchor = self.anchor.unwrap_or(p);
        let d = anchor.to(&p);
        if moving || d >= DRIFT_MM {
            self.distance_mm += d;
            self.anchor = Some(p);
        }
        self.push_pace(p.ms);
    }

    /// A pause: the next fix starts a new leg, the way there is not counted.
    pub fn gap(&mut self) {
        self.len = 0;
        self.anchor = None;
        self.pace_len = 0;
        self.pace_at = 0;
    }

    /// Has had a good fix at all since the workout started.
    pub fn had_fix(&self) -> bool {
        self.last_good.is_some()
    }

    /// Has a good fix within [`FIX_STALE_MS`].
    pub fn has_fix(&self, now: u32) -> bool {
        self.last_good.is_some_and(|t| now.wrapping_sub(t) <= FIX_STALE_MS)
    }

    /// Seconds per km over the last [`PACE_WINDOW`] fixes; `None` while standing or without enough track.
    pub fn pace_s_km(&self) -> Option<u32> {
        if self.pace_len < 2 {
            return None;
        }
        let newest = self.pace[(self.pace_at + PACE_WINDOW - 1) % PACE_WINDOW];
        let oldest = self.pace[(self.pace_at + PACE_WINDOW - self.pace_len) % PACE_WINDOW];
        let dd = newest.1 - oldest.1;
        let dt = newest.0.wrapping_sub(oldest.0) as u64;
        (dd >= PACE_MIN_MM).then(|| (dt * 1_000 / dd).min(u32::MAX as u64) as u32)
    }
}

/// Seconds per km for `ms` over `mm`; `None` under 10 m.
pub fn avg_pace_s_km(ms: u32, mm: u64) -> Option<u32> {
    (mm >= PACE_MIN_MM).then(|| (ms as u64 * 1_000 / mm).min(u32::MAX as u64) as u32)
}

// ---- The workout ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Running,
    Paused,
    Done,
}

/// On the first screen the heart-rate sensor runs so a reading is there by Start, but only this long after the last
/// touch or crown input: then it goes off until the next one.
pub const SETUP_SENSOR_MS: u32 = 60_000;

/// The sensor on the first screen has had no input for [`SETUP_SENSOR_MS`].
pub fn setup_idle(last_input: u32, now: u32) -> bool {
    now.wrapping_sub(last_input) >= SETUP_SENSOR_MS
}

/// One workout from Start to End.
#[derive(Clone, Debug)]
pub struct Workout {
    pub outdoor: bool,
    pub max_hr: u32,
    pub phase: Phase,
    /// Time running, pauses left out.
    pub active_ms: u32,
    clock_at: u32,
    /// Latest reading and when it came.
    bpm: Option<(u32, u32)>,
    hr_sum: u64,
    hr_ms: u32,
    pub hr_max: u32,
    /// Time in each zone, index 0 = under zone 1.
    pub zone_ms: [u32; ZONES + 1],
    pub gate: ZoneGate,
    pub track: Track,
    /// Paused by a popup over the app, not by the user: it goes on when the popup goes.
    by_popup: bool,
}

impl Workout {
    pub fn start(outdoor: bool, max_hr: u32, now: u32) -> Workout {
        Workout {
            outdoor,
            max_hr,
            phase: Phase::Running,
            active_ms: 0,
            clock_at: now,
            bpm: None,
            hr_sum: 0,
            hr_ms: 0,
            hr_max: 0,
            zone_ms: [0; ZONES + 1],
            gate: ZoneGate::default(),
            track: Track::default(),
            by_popup: false,
        }
    }

    /// Advances the clock to `now`: time counts while running.
    pub fn clock(&mut self, now: u32) {
        let dt = now.wrapping_sub(self.clock_at);
        self.clock_at = now;
        if self.phase == Phase::Running && (dt as i32) > 0 {
            self.active_ms = self.active_ms.saturating_add(dt.min(10_000));
        }
    }

    /// One `HEART` event: `worn` 0 or `bpm` 0 is no reading. `Some((from, to))` when the zone on screen changes,
    /// which only happens while running: a paused workout shows the reading and leaves the zone alone.
    pub fn heart(&mut self, worn: bool, bpm: u32, now: u32) -> Option<(u8, u8)> {
        if !worn || bpm == 0 {
            self.bpm = None;
            return None;
        }
        if self.phase == Phase::Running {
            if let (Some((_, at)), Some(z)) = (self.bpm, self.gate.shown()) {
                let dt = now.wrapping_sub(at).min(MAX_STEP_MS);
                self.hr_sum += bpm as u64 * dt as u64;
                self.hr_ms += dt;
                self.zone_ms[z as usize] += dt;
            }
            self.hr_max = self.hr_max.max(bpm);
        }
        self.bpm = Some((bpm, now));
        if self.phase != Phase::Running {
            return None;
        }
        self.gate.feed(zone(bpm, self.max_hr))
    }

    pub fn bpm(&self, now: u32) -> Option<u32> {
        self.bpm.filter(|&(_, at)| now.wrapping_sub(at) <= HR_STALE_MS).map(|(b, _)| b)
    }

    pub fn avg_hr(&self) -> Option<u32> {
        (self.hr_ms >= 1_000).then(|| (self.hr_sum / self.hr_ms as u64) as u32)
    }

    pub fn gps(&mut self, s: Sample) {
        if self.phase == Phase::Running && self.outdoor {
            self.track.feed(s);
        }
    }

    pub fn pause(&mut self, now: u32) {
        self.by_popup = false;
        self.clock(now);
        if self.phase == Phase::Running {
            self.phase = Phase::Paused;
            self.track.gap();
        }
    }

    pub fn resume(&mut self, now: u32) {
        self.by_popup = false;
        self.clock(now);
        if self.phase == Phase::Paused {
            self.phase = Phase::Running;
            // the reading before the pause does not stretch over it
            self.bpm = None;
            // nor does the zone: the first reading sets it without a change, like the first one of the workout
            self.gate = ZoneGate::default();
        }
    }

    /// A popup covers the app. `true` when this paused a running workout.
    pub fn popup(&mut self, now: u32) -> bool {
        if self.phase != Phase::Running {
            return false;
        }
        self.pause(now);
        self.by_popup = true;
        true
    }

    /// The popup has gone. `true` when this resumed the workout the popup paused; one the user paused stays paused.
    pub fn popup_gone(&mut self, now: u32) -> bool {
        if !core::mem::take(&mut self.by_popup) || self.phase != Phase::Paused {
            return false;
        }
        self.resume(now);
        true
    }

    pub fn end(&mut self, now: u32) {
        self.clock(now);
        self.phase = Phase::Done;
    }

    pub fn avg_pace_s_km(&self) -> Option<u32> {
        avg_pace_s_km(self.active_ms, self.track.distance_mm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lowest heart rate of zone `z` (1..=5) for a maximum `max`.
    fn zone_floor(z: u8, max: u32) -> u32 {
        (max * (ZONE_FLOOR_PCT + 10 * (z as u32 - 1))).div_ceil(100)
    }

    #[test]
    fn zones_follow_the_share_of_max() {
        let max = 200;
        assert_eq!(zone(99, max), 0);
        assert_eq!(zone(100, max), 1);
        assert_eq!(zone(119, max), 1);
        assert_eq!(zone(120, max), 2);
        assert_eq!(zone(140, max), 3);
        assert_eq!(zone(160, max), 4);
        assert_eq!(zone(179, max), 4);
        assert_eq!(zone(180, max), 5);
        assert_eq!(zone(230, max), 5);
        for z in 1..=5 {
            assert_eq!(zone(zone_floor(z, 185), 185), z);
            assert_eq!(zone(zone_floor(z, 185) - 1, 185), z - 1);
        }
    }

    #[test]
    fn max_from_age() {
        assert_eq!(max_hr(35), 185);
        assert_eq!(max_hr(5), 210);
        assert_eq!(max_hr(200), 130);
    }

    #[test]
    fn a_zone_change_needs_three_readings() {
        let mut g = ZoneGate::default();
        assert_eq!(g.feed(2), None, "the first reading only sets the zone");
        assert_eq!(g.feed(3), None);
        assert_eq!(g.feed(2), None, "back again: no change");
        assert_eq!(g.feed(3), None);
        assert_eq!(g.feed(3), None);
        assert_eq!(g.feed(3), Some((2, 3)));
        assert_eq!(g.shown(), Some(3));
        assert_eq!(g.feed(3), None);
        assert_eq!(g.feed(1), None);
        assert_eq!(g.feed(1), None);
        assert_eq!(g.feed(1), Some((3, 1)));
    }

    #[test]
    fn settings_round_trip_and_reject_garbage() {
        let s = Settings { age: 42, miles: false };
        assert_eq!(Settings::decode(&s.encode()), Some(s));
        assert_eq!(Settings::decode(b"WO1"), None);
        assert_eq!(Settings::decode(&[b'W', b'O', b'1', 5, 1]), None);
        assert_eq!(Settings::decode(&[b'W', b'O', b'2', 40, 1]), None);
        assert_eq!(Settings::decode(&[b'W', b'O', b'1', 40, 2]), None);
        let mut s = Settings::default();
        s.turn_age(-100);
        assert_eq!(s.age, AGE_MIN);
        s.turn_age(1000);
        assert_eq!(s.age, AGE_MAX);
    }

    /// 1e-7° of latitude north per mm, near the equator: 111.3 km per degree.
    fn north(mm: i64) -> i32 {
        (mm * E7 / 110_574_000) as i32
    }

    fn fix(lat: i32, ms: u32) -> Sample {
        Sample { lat_e7: lat, lon_e7: 0, ms, fix: 1, sats: 8 }
    }

    /// Runs north at `mm_s` for `secs` seconds from `ms`; returns where and when it ended.
    fn run(t: &mut Track, lat: i32, ms: u32, secs: u32, mm_s: i64) -> (i32, u32) {
        let (mut lat, mut ms) = (lat, ms);
        for _ in 0..secs {
            lat += north(mm_s);
            ms += 1_000;
            t.feed(fix(lat, ms));
        }
        (lat, ms)
    }

    #[test]
    fn distance_of_a_known_step() {
        let d = distance_mm(0, 0, north(100_000), 0);
        assert!((99_900..=100_100).contains(&d), "{d}");
        // a step east at 60° is half as long as at the equator
        let e0 = distance_mm(0, 0, 0, 10_000);
        let e60 = distance_mm(600_000_000, 0, 600_000_000, 10_000);
        assert!((e60 as i64 * 2 - e0 as i64).abs() < 30, "{e0} {e60}");
    }

    #[test]
    fn steady_run_gives_distance_and_pace() {
        let mut t = Track::default();
        t.feed(fix(0, 1_000));
        // 3 m/s for 100 s: 300 m, pace 333 s/km
        run(&mut t, 0, 1_000, 100, 3_000);
        assert!((295_000..=305_000).contains(&t.distance_mm), "{}", t.distance_mm);
        let p = t.pace_s_km().unwrap();
        assert!((328..=338).contains(&p), "{p}");
        assert!(t.has_fix(101_000));
        assert!(!t.has_fix(110_000));
    }

    #[test]
    fn standing_drift_adds_nothing() {
        let mut t = Track::default();
        let mut ms = 0;
        for i in 0..60 {
            ms += 1_000;
            // jitter of a few metres around one point
            t.feed(fix(north([0, 3_000, -2_000, 1_000][i % 4]), ms));
        }
        assert_eq!(t.distance_mm, 0);
        assert_eq!(t.pace_s_km(), None);
    }

    #[test]
    fn glitches_and_poor_fixes_are_skipped() {
        let mut t = Track::default();
        t.feed(fix(0, 1_000));
        let (lat, ms) = run(&mut t, 0, 1_000, 10, 3_000);
        t.feed(fix(lat + north(500_000), ms + 1_000)); // 500 m in a second
        t.feed(Sample { sats: 2, ..fix(lat + north(400_000), ms + 1_500) });
        t.feed(Sample { fix: 0, ..fix(lat + north(400_000), ms + 1_700) });
        run(&mut t, lat, ms + 1_000, 10, 3_000);
        assert!((57_000..=61_000).contains(&t.distance_mm), "{}", t.distance_mm);
    }

    #[test]
    fn a_pause_does_not_count_the_way_in_between() {
        let mut t = Track::default();
        t.feed(fix(0, 1_000));
        let (lat, ms) = run(&mut t, 0, 1_000, 10, 3_000);
        let before = t.distance_mm;
        t.gap();
        t.feed(fix(lat + north(200_000), ms + 2_000)); // walked 200 m while paused
        run(&mut t, lat + north(200_000), ms + 2_000, 10, 3_000);
        let leg = t.distance_mm - before;
        assert!((27_000..=31_000).contains(&leg), "{leg}");
    }

    #[test]
    fn workout_counts_time_heart_rate_and_zones() {
        let mut w = Workout::start(false, 200, 0);
        let mut now = 0;
        let mut changes = vec![];
        for i in 0..20u32 {
            now += 1_000;
            w.clock(now);
            let bpm = if i < 10 { 130 } else { 165 }; // zone 2, then zone 4
            if let Some(c) = w.heart(true, bpm, now) {
                changes.push(c);
            }
        }
        assert_eq!(changes, vec![(2, 4)]);
        assert_eq!(w.active_ms, 20_000);
        assert_eq!(w.hr_max, 165);
        let avg = w.avg_hr().unwrap();
        assert!((140..=155).contains(&avg), "{avg}");
        // the readings before the change still count in zone 2 until it is shown
        assert_eq!(w.zone_ms[2] + w.zone_ms[4], 19_000);
        assert!(w.zone_ms[4] >= 7_000);

        w.pause(now);
        now += 60_000;
        w.clock(now);
        assert_eq!(w.active_ms, 20_000, "paused time does not count");
        assert_eq!(w.heart(true, 165, now), None);
        assert_eq!(w.hr_max, 165);
        w.resume(now);
        now += 1_000;
        w.clock(now);
        w.heart(true, 165, now);
        w.end(now);
        assert_eq!(w.phase, Phase::Done);
        assert_eq!(w.active_ms, 21_000);
    }

    #[test]
    fn no_zone_change_while_paused_or_from_the_first_reading_after() {
        let mut w = Workout::start(false, 200, 0);
        let mut now = 0;
        for _ in 0..5 {
            now += 1_000;
            assert_eq!(w.heart(true, 130, now), None);
        }
        assert_eq!(w.gate.shown(), Some(2));

        w.pause(now);
        for _ in 0..10 {
            now += 1_000;
            assert_eq!(w.heart(true, 165, now), None, "paused: zone 4 readings change nothing");
        }
        assert_eq!(w.gate.shown(), Some(2));
        assert_eq!(w.bpm(now), Some(165), "the reading itself is still shown");

        w.resume(now);
        assert_eq!(w.gate.shown(), None);
        for _ in 0..10 {
            now += 1_000;
            assert_eq!(w.heart(true, 165, now), None, "resumed in zone 4: the new zone is set, not announced");
        }
        assert_eq!(w.gate.shown(), Some(4));
        assert_eq!(w.zone_ms[4], 9_000);

        // a change after the resume is announced as before
        let mut changes = vec![];
        for _ in 0..ZONE_HOLD {
            now += 1_000;
            changes.extend(w.heart(true, 185, now));
        }
        assert_eq!(changes, vec![(4, 5)]);
    }

    #[test]
    fn a_change_half_counted_before_a_pause_is_dropped() {
        let mut w = Workout::start(false, 200, 0);
        w.heart(true, 130, 1_000);
        // one reading short of the change to zone 4
        for i in 1..ZONE_HOLD as u32 {
            assert_eq!(w.heart(true, 165, 1_000 + 1_000 * i), None);
        }
        w.pause(3_000);
        w.resume(4_000);
        assert_eq!(w.heart(true, 165, 5_000), None);
        assert_eq!(w.gate.shown(), Some(4));
    }

    #[test]
    fn no_reading_off_the_wrist() {
        let mut w = Workout::start(false, 190, 0);
        w.heart(true, 120, 1_000);
        assert_eq!(w.bpm(1_500), Some(120));
        w.heart(false, 0, 2_000);
        assert_eq!(w.bpm(2_000), None);
        w.heart(true, 121, 3_000);
        assert_eq!(w.bpm(9_000), None, "stale");
    }

    #[test]
    fn gps_counts_only_outdoors_and_running() {
        let mut w = Workout::start(false, 190, 0);
        w.gps(fix(0, 1_000));
        w.gps(fix(north(3_000), 2_000));
        w.gps(fix(north(6_000), 3_000));
        assert_eq!(w.track.distance_mm, 0);
        let mut w = Workout::start(true, 190, 0);
        for i in 0..10u32 {
            w.gps(fix(north(3_000 * i as i64), 1_000 * (i + 1)));
        }
        assert!(w.track.distance_mm > 25_000);
        w.active_ms = 9_000;
        assert!(w.avg_pace_s_km().is_some());
    }

    #[test]
    fn a_popup_pause_ends_with_the_popup() {
        let mut w = Workout::start(true, 190, 0);
        assert!(w.popup(5_000));
        assert_eq!(w.phase, Phase::Paused);
        assert!(w.popup_gone(20_000));
        assert_eq!(w.phase, Phase::Running);
        w.clock(21_000);
        assert_eq!(w.active_ms, 6_000, "the popup's time is not counted");
        // a pause the user made stays when a popup comes and goes over it
        w.pause(22_000);
        assert!(!w.popup(23_000));
        assert!(!w.popup_gone(24_000));
        assert_eq!(w.phase, Phase::Paused);
        // the user resumes under the popup's pause: the popup going does nothing more
        w.resume(25_000);
        assert!(w.popup(26_000));
        w.resume(27_000);
        assert!(!w.popup_gone(28_000));
        assert_eq!(w.phase, Phase::Running);
        // an ended workout stays ended
        w.end(29_000);
        assert!(!w.popup(30_000));
        assert_eq!(w.phase, Phase::Done);
    }

    #[test]
    fn had_fix_tells_a_run_without_gps() {
        let mut w = Workout::start(true, 190, 0);
        assert!(!w.track.had_fix());
        w.gps(Sample { lat_e7: 0, lon_e7: 0, ms: 1_000, fix: 1, sats: 2 });
        assert!(!w.track.had_fix(), "too few satellites");
        w.gps(fix(0, 2_000));
        assert!(w.track.had_fix());
    }

    #[test]
    fn the_setup_sensor_goes_off_after_a_minute_without_input() {
        assert!(!setup_idle(1_000, 1_000 + SETUP_SENSOR_MS - 1));
        assert!(setup_idle(1_000, 1_000 + SETUP_SENSOR_MS));
        assert!(setup_idle(u32::MAX - 10, SETUP_SENSOR_MS), "across the wrap");
    }
}
