//! Simulator only (`--cfg wp2_sim`, and the host tests): the simulator has no GPS, so this makes up a ride that the
//! app's real code path measures. Not part of the watch build.
//!
//! Per 100 s cycle after a 6 s search (0 to 5 satellites, no fix): 6 s standing with ±1 m of jitter, a ramp to
//! 32 km/h, 40 s between 22 and 43 km/h with one 3 km glitch, a slow-down to 14 km/h and 4 s without a fix
//! (long enough to show "GPS signal lost", short enough not to break the track). The
//! heading turns every 25 s, the road climbs 4 m per cycle and dips back. The position is synthetic.

use crate::trip::Sample;

const SEARCH_S: u32 = 6;
const CYCLE_S: u32 = 100;
/// Synthetic start: 45°N 0°E, a round number on purpose.
const START_LAT_E7: i64 = 450_000_000;
const START_LON_E7: i64 = 0;
/// 1e-7° per metre at 45°N: north 1e7 / 111.132 km, east 1e7 / 78.85 km (×1000 for mm below).
const E7_PER_KM_NORTH: i64 = 89_982;
const E7_PER_KM_EAST: i64 = 126_824;
/// Unit headings ×1000: N, NE, E, SE, S, SW, W, NW.
const HEADINGS: [(i64, i64); 8] = [(1000, 0), (707, 707), (0, 1000), (-707, 707), (-1000, 0), (-707, -707), (0, -1000), (707, -707)];

pub struct Track {
    start: Option<u32>,
    last: u32,
    north_mm: i64,
    east_mm: i64,
    seed: u32,
}

impl Default for Track {
    fn default() -> Self {
        Self::new()
    }
}

impl Track {
    pub const fn new() -> Self {
        Track { start: None, last: 0, north_mm: 0, east_mm: 0, seed: 0x2545_F491 }
    }

    fn noise_mm(&mut self) -> i64 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 16) as i64 % 2_001 - 1_000
    }

    /// Ground speed in mm/s `s` seconds into a cycle; `None` for no fix.
    fn speed(s: u32) -> Option<i64> {
        let s = s as i64;
        Some(match s {
            0..6 => 0,
            6..24 => (s - 6) * 500,                    // to 9 m/s
            24..64 => 9_000 + tri(s - 24, 20) * 3_000 / 10, // 6..12 m/s
            64..74 => 9_000 - (s - 64) * 500,          // down to 4 m/s
            74..96 => 4_000,
            _ => return None,
        })
    }

    /// The reading at `now` (ms); call it about once a second.
    pub fn at(&mut self, now: u32) -> Sample {
        let start = *self.start.get_or_insert(now);
        let t = now.wrapping_sub(start);
        let dt = now.wrapping_sub(self.last).min(5_000) as i64;
        self.last = now;
        let secs = t / 1_000;
        if secs < SEARCH_S {
            return Sample { ms: now, fix: 0, sats: secs as u8, ..Sample::default() };
        }
        let cycle = (secs - SEARCH_S) / CYCLE_S;
        let s = (secs - SEARCH_S) % CYCLE_S;
        let (hn, he) = HEADINGS[((secs / 25) % 8) as usize];
        let Some(v) = Self::speed(s) else {
            return Sample { ms: now, fix: 0, sats: 3, ..Sample::default() };
        };
        self.north_mm += v * dt / 1_000 * hn / 1_000;
        self.east_mm += v * dt / 1_000 * he / 1_000;
        let glitch = if s == 40 { 3_000_000 } else { 0 };
        let north = self.north_mm + self.noise_mm() + glitch;
        let east = self.east_mm + self.noise_mm();
        let alt_dm = 1_200 + cycle.min(3) as i32 * 40 + tri(s as i64, CYCLE_S as i64 / 2) as i32 * 4;
        Sample {
            lat_e7: (START_LAT_E7 + north * E7_PER_KM_NORTH / 1_000_000) as i32,
            lon_e7: (START_LON_E7 + east * E7_PER_KM_EAST / 1_000_000) as i32,
            alt_dm,
            ms: now,
            fix: 1,
            sats: 9,
        }
    }
}

/// Triangle wave: 0 → 10 → 0 → -10 → 0 over `period`.
fn tri(t: i64, period: i64) -> i64 {
    let q = (t % period) * 40 / period; // 0..40
    match q {
        0..10 => q,
        10..30 => 20 - q,
        _ => q - 40,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trip::{Feed, Status, Trip, Totals};

    #[test]
    fn the_synthetic_ride_measures_sensibly() {
        let mut track = Track::new();
        let mut trip = Trip::new(Totals::default(), false);
        let (mut rejected, mut searching_seen) = (0, false);
        for i in 0..(SEARCH_S + 2 * CYCLE_S) {
            let now = 10_000 + i * 1_000;
            trip.clock(now);
            if trip.feed(track.at(now)) == Feed::Rejected {
                rejected += 1;
            }
            searching_seen |= matches!(trip.status(now), Status::Searching(_));
        }
        assert!(searching_seen);
        assert_eq!(rejected, 2, "one glitch per cycle");
        // two cycles: ~2 × (81 + 360 + 65 + 92) m ≈ 1.2 km
        let d = trip.totals.distance_mm as i64;
        assert!((1_100_000..1_350_000).contains(&d), "{d}");
        let max = trip.totals.max_mm_s as i64;
        assert!((11_000..13_000).contains(&max), "{max}");
        assert!(trip.totals.moving_ms > 150_000);
    }
}
