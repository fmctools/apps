#![allow(dead_code)]

//! Vela `n1` BLE navigation protocol parser and compact static model.
//! Matches Vela Android / `v-maps` framing: `S`, `T`, `B`/`R`/`E` (route), `N`/`G`/`O` (nearby streets),
//! and watch → phone commands `n1Q` (sync), `n1H` (Home), `n1W` (Work).

pub const ROUTE_MAX: usize = 512;
pub const ROAD_PTS_MAX: usize = 480;
pub const ROAD_LINES_MAX: usize = 40;
pub const ROAD_MAX_LEN: usize = 100;
pub const ROADS_CHUNK_MAX: usize = 28;
pub const ROUTE_CHUNK_MAX: usize = 30;

pub const F_ACTIVE: u8 = 1 << 0;
pub const F_ARRIVED: u8 = 1 << 1;
pub const F_IMPERIAL: u8 = 1 << 3;
pub const F_FIX: u8 = 1 << 4;
pub const F_SNAPSHOT: u8 = 1 << 6;

pub const ASK: [u8; 3] = *b"n1Q";
pub const HOME_CMD: [u8; 3] = *b"n1H";
pub const WORK_CMD: [u8; 3] = *b"n1W";
pub const P_HOME: u8 = 1;
pub const P_WORK: u8 = 2;
pub const START_FAILED: u8 = 2;
pub const START_ON_PHONE: u8 = 3;

/// Alternate Home/Work command used by `esp32-vela` and FMC Companion (`n1A` + 1 or 2).
pub fn action_cmd(is_home: bool) -> [u8; 4] {
    [b'n', b'1', b'A', if is_home { P_HOME } else { P_WORK }]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Ignored,
    Changed,
    Resync,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct NavState {
    pub flags: u8,
    pub maneuver: u8,
    pub dist_m: u16,
    pub after: u8,
    pub after_m: u16,
    pub remaining_10m: u16,
    pub remaining_s: u16,
    pub limit: u8,
    pub x: i32,
    pub y: i32,
    pub course: u16, // 1/65536 turns clockwise from north
    pub progress: u16,
}

impl NavState {
    pub fn active(&self) -> bool {
        self.flags & F_ACTIVE != 0
    }
    pub fn arrived(&self) -> bool {
        self.flags & F_ARRIVED != 0
    }
    pub fn imperial(&self) -> bool {
        self.flags & F_IMPERIAL != 0
    }
    pub fn fix(&self) -> bool {
        self.flags & F_FIX != 0
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Pt {
    pub x: i16,
    pub y: i16,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct RoadLine {
    pub start: u16,
    pub len: u8,
}

pub struct Model {
    pub state: NavState,
    pub has_state: bool,
    pub synced: bool,
    pub seq: Option<u8>,
    pub road: [u8; ROAD_MAX_LEN],
    pub road_len: usize,

    // Active route (up to 512 points)
    pub route: [Pt; ROUTE_MAX],
    pub route_len: usize,
    pub route_scale: u8,
    route_building: bool,
    route_build_id: u8,
    route_build_target: usize,
    route_build_scale: u8,
    route_build: [Pt; ROUTE_MAX],
    route_got: [u64; ROUTE_MAX / 64],

    // Nearby streets from N/G/O (matches Vela Android / v-maps)
    pub roads_ox: i32,
    pub roads_oy: i32,
    pub roads_scale: u8,
    pub road_pts: [Pt; ROAD_PTS_MAX],
    pub road_lines: [RoadLine; ROAD_LINES_MAX],
    pub road_line_count: usize,
    roads_building: bool,
    roads_build_id: u8,
    roads_build_ox: i32,
    roads_build_oy: i32,
    roads_build_scale: u8,
    roads_build_expected_lines: u8,
    roads_build_pts: [Pt; ROAD_PTS_MAX],
    roads_build_lines: [RoadLine; ROAD_LINES_MAX],
    roads_build_pts_len: usize,
    roads_build_lines_len: usize,
    roads_build_cur_line: Option<u8>,
    roads_build_cur_start: usize,
    roads_build_cur_len: usize,

    pub zoom: u8, // 0..=5 (metres per pixel)
    pub heading_up: bool,
    pub has_places: bool,
    pub places: u8,
    pub place_status: u8,
}

fn u16le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn i16le(b: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([b[i], b[i + 1]])
}
fn i32le(b: &[u8], i: usize) -> i32 {
    i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

impl Model {
    pub const fn new() -> Self {
        Self {
            state: NavState {
                flags: 0,
                maneuver: 0,
                dist_m: 0,
                after: 0,
                after_m: 0,
                remaining_10m: 0,
                remaining_s: 0,
                limit: 0,
                x: 0,
                y: 0,
                course: 0,
                progress: 0,
            },
            has_state: false,
            synced: false,
            seq: None,
            road: [0; ROAD_MAX_LEN],
            road_len: 0,
            route: [Pt { x: 0, y: 0 }; ROUTE_MAX],
            route_len: 0,
            route_scale: 1,
            route_building: false,
            route_build_id: 0,
            route_build_target: 0,
            route_build_scale: 1,
            route_build: [Pt { x: 0, y: 0 }; ROUTE_MAX],
            route_got: [0; ROUTE_MAX / 64],
            roads_ox: 0,
            roads_oy: 0,
            roads_scale: 1,
            road_pts: [Pt { x: 0, y: 0 }; ROAD_PTS_MAX],
            road_lines: [RoadLine { start: 0, len: 0 }; ROAD_LINES_MAX],
            road_line_count: 0,
            roads_building: false,
            roads_build_id: 0,
            roads_build_ox: 0,
            roads_build_oy: 0,
            roads_build_scale: 1,
            roads_build_expected_lines: 0,
            roads_build_pts: [Pt { x: 0, y: 0 }; ROAD_PTS_MAX],
            roads_build_lines: [RoadLine { start: 0, len: 0 }; ROAD_LINES_MAX],
            roads_build_pts_len: 0,
            roads_build_lines_len: 0,
            roads_build_cur_line: None,
            roads_build_cur_start: 0,
            roads_build_cur_len: 0,
            zoom: 2,
            heading_up: true,
            has_places: false,
            places: 0,
            place_status: 0,
        }
    }

    pub fn on_disconnect(&mut self) {
        self.seq = None;
        self.synced = false;
        self.has_state = false;
        self.route_building = false;
        self.roads_building = false;
        self.has_places = false;
        self.places = 0;
        self.place_status = 0;
    }

    pub fn road_str(&self) -> &str {
        let mut end = self.road_len.min(ROAD_MAX_LEN);
        while end > 0 && core::str::from_utf8(&self.road[..end]).is_err() {
            end -= 1;
        }
        core::str::from_utf8(&self.road[..end]).unwrap_or("")
    }

    pub fn adjust_zoom(&mut self, delta: i32) {
        self.zoom = (self.zoom as i32 + delta).clamp(0, 5) as u8;
    }

    pub fn metres_per_px(&self) -> i32 {
        match self.zoom {
            0 => 1,
            1 => 2,
            2 => 3,
            3 => 5,
            4 => 8,
            _ => 12,
        }
    }

    /// Progress along the current route, 0..=1000 (permille).
    pub fn progress_permille(&self) -> i32 {
        if self.state.arrived() {
            return 1000;
        }
        if self.route_len <= 1 {
            return 0;
        }
        let max_idx = (self.route_len - 1) as u32;
        let idx = (self.state.progress as u32).min(max_idx);
        ((idx * 1000) / max_idx) as i32
    }

    fn all_route_points_got(&self, count: usize) -> bool {
        if count == 0 || count > ROUTE_MAX {
            return false;
        }
        let full_words = count / 64;
        for w in 0..full_words {
            if self.route_got[w] != u64::MAX {
                return false;
            }
        }
        let rem = count % 64;
        if rem > 0 {
            let mask = (1u64 << rem) - 1;
            if (self.route_got[full_words] & mask) != mask {
                return false;
            }
        }
        true
    }

    fn flush_cur_road_line(&mut self) {
        if self.roads_build_cur_line.take().is_some()
            && self.roads_build_cur_len >= 2
            && self.roads_build_lines_len < ROAD_LINES_MAX
        {
            self.roads_build_lines[self.roads_build_lines_len] = RoadLine {
                start: self.roads_build_cur_start as u16,
                len: self.roads_build_cur_len.min(u8::MAX as usize) as u8,
            };
            self.roads_build_lines_len += 1;
        }
        self.roads_build_cur_len = 0;
    }

    pub fn apply(&mut self, msg: &[u8]) -> Effect {
        let [b'n', b'1', kind, seq, body @ ..] = msg else {
            return Effect::Ignored;
        };

        let mut resync = false;
        if let Some(prev) = self.seq {
            if *seq != prev.wrapping_add(1) {
                self.synced = false;
                resync = true;
            }
        }
        self.seq = Some(*seq);

        match *kind {
            b'S' if body.len() >= 24 => {
                self.state = NavState {
                    flags: body[0],
                    maneuver: body[1],
                    dist_m: u16le(body, 2),
                    after: body[4],
                    after_m: u16le(body, 5),
                    remaining_10m: u16le(body, 7),
                    remaining_s: u16le(body, 9),
                    limit: body[11],
                    x: i32le(body, 12),
                    y: i32le(body, 16),
                    course: u16le(body, 20),
                    progress: u16le(body, 22),
                };
                self.has_state = true;
                if self.state.flags & F_SNAPSHOT != 0 {
                    self.synced = true;
                }
                if !self.state.active() {
                    // Drop completed/cancelled route geometry so the next trip starts clean.
                    self.route_len = 0;
                    self.route_building = false;
                    self.road_line_count = 0;
                    self.roads_building = false;
                }
                if resync { Effect::Resync } else { Effect::Changed }
            }
            b'T' => {
                let mut n = body.len().min(ROAD_MAX_LEN);
                while n > 0 && core::str::from_utf8(&body[..n]).is_err() {
                    n -= 1;
                }
                self.road[..n].copy_from_slice(&body[..n]);
                self.road_len = n;
                if resync { Effect::Resync } else { Effect::Changed }
            }
            // Begin route: id u8, count u16, scale u8
            b'B' if body.len() >= 4 => {
                let count = u16le(body, 1) as usize;
                if count == 0 || count > ROUTE_MAX || body[3] == 0 {
                    self.route_building = false;
                    return if resync { Effect::Resync } else { Effect::Ignored };
                }
                self.route_building = true;
                self.route_build_id = body[0];
                self.route_build_target = count;
                self.route_build_scale = body[3];
                for w in self.route_got.iter_mut() {
                    *w = 0;
                }
                if resync { Effect::Resync } else { Effect::Ignored }
            }
            // Route chunk: id u8, start u16, n u8, n * (x i16, y i16)
            b'R' if self.route_building && body.len() >= 4 && body[0] == self.route_build_id => {
                let start = u16le(body, 1) as usize;
                let n = body[3] as usize;
                if n > ROUTE_CHUNK_MAX || body.len() < 4 + n * 4 || start + n > self.route_build_target {
                    self.route_building = false;
                    return Effect::Resync;
                }
                let mut off = 4;
                for i in 0..n {
                    let idx = start + i;
                    self.route_build[idx] = Pt { x: i16le(body, off), y: i16le(body, off + 2) };
                    self.route_got[idx / 64] |= 1u64 << (idx % 64);
                    off += 4;
                }
                if resync { Effect::Resync } else { Effect::Ignored }
            }
            // End route: id u8, count u16 (reject if count mismatches or any chunk is missing)
            b'E' if self.route_building && body.len() >= 3 && body[0] == self.route_build_id => {
                let count = u16le(body, 1) as usize;
                self.route_building = false;
                if count == self.route_build_target && self.all_route_points_got(count) {
                    self.route[..count].copy_from_slice(&self.route_build[..count]);
                    self.route_len = count;
                    self.route_scale = self.route_build_scale;
                    if resync { Effect::Resync } else { Effect::Changed }
                } else {
                    Effect::Resync
                }
            }
            // Nearby roads begin (Vela Android / v-maps N): id u8, lines u8, scale u8, cx i32, cy i32
            b'N' if body.len() >= 11 => {
                let lines = body[1] as usize;
                if lines > ROAD_LINES_MAX || body[2] == 0 {
                    self.roads_building = false;
                    return if resync { Effect::Resync } else { Effect::Ignored };
                }
                self.roads_building = true;
                self.roads_build_id = body[0];
                self.roads_build_expected_lines = body[1];
                self.roads_build_scale = body[2];
                self.roads_build_ox = i32le(body, 3);
                self.roads_build_oy = i32le(body, 7);
                self.roads_build_pts_len = 0;
                self.roads_build_lines_len = 0;
                self.roads_build_cur_line = None;
                self.roads_build_cur_len = 0;
                if resync { Effect::Resync } else { Effect::Ignored }
            }
            // Nearby roads chunk (Vela Android / v-maps G): id u8, line u8, start u8, n u8, n * (x i16, y i16)
            b'G' if self.roads_building && body.len() >= 4 && body[0] == self.roads_build_id => {
                let line = body[1];
                let start = body[2] as usize;
                let n = body[3] as usize;
                if line >= self.roads_build_expected_lines
                    || n == 0
                    || n > ROADS_CHUNK_MAX
                    || body.len() < 4 + n * 4
                    || self.roads_build_pts_len + n > ROAD_PTS_MAX
                {
                    self.roads_building = false;
                    return Effect::Resync;
                }
                if self.roads_build_cur_line != Some(line) {
                    if start != 0 {
                        self.roads_building = false;
                        return Effect::Resync;
                    }
                    self.flush_cur_road_line();
                    self.roads_build_cur_line = Some(line);
                    self.roads_build_cur_start = self.roads_build_pts_len;
                    self.roads_build_cur_len = 0;
                } else if start != self.roads_build_cur_len {
                    self.roads_building = false;
                    return Effect::Resync;
                }
                let mut off = 4;
                for _ in 0..n {
                    self.roads_build_pts[self.roads_build_pts_len] = Pt {
                        x: i16le(body, off),
                        y: i16le(body, off + 2),
                    };
                    self.roads_build_pts_len += 1;
                    self.roads_build_cur_len += 1;
                    off += 4;
                }
                if resync { Effect::Resync } else { Effect::Ignored }
            }
            // Nearby roads end (Vela Android / v-maps O): id u8, lines u8, points u16
            b'O' if self.roads_building && body.len() >= 4 && body[0] == self.roads_build_id => {
                let lines = body[1];
                let points = u16le(body, 2) as usize;
                self.flush_cur_road_line();
                self.roads_building = false;
                if lines == self.roads_build_expected_lines
                    && self.roads_build_lines_len == lines as usize
                    && points == self.roads_build_pts_len
                {
                    let pl = self.roads_build_pts_len;
                    let ll = self.roads_build_lines_len;
                    self.road_pts[..pl].copy_from_slice(&self.roads_build_pts[..pl]);
                    self.road_lines[..ll].copy_from_slice(&self.roads_build_lines[..ll]);
                    self.road_line_count = ll;
                    self.roads_ox = self.roads_build_ox;
                    self.roads_oy = self.roads_build_oy;
                    self.roads_scale = self.roads_build_scale;
                    if resync { Effect::Resync } else { Effect::Changed }
                } else {
                    Effect::Resync
                }
            }
            // Shortcut availability/status (esp32-vela / FMC Companion P): flags u8, status u8
            b'P' if body.len() >= 2 => {
                let flags = body[0] & (P_HOME | P_WORK);
                let status = body[1];
                let changed = !self.has_places || self.places != flags || self.place_status != status;
                self.has_places = true;
                self.places = flags;
                self.place_status = status;
                if resync { Effect::Resync } else if changed { Effect::Changed } else { Effect::Ignored }
            }
            _ => {
                if resync { Effect::Resync } else { Effect::Ignored }
            }
        }
    }
}

pub fn maneuver_label(m: u8) -> &'static str {
    match m {
        1 => "Straight",
        2 => "Slight left",
        3 => "Turn left",
        4 => "Sharp left",
        5 => "Slight right",
        6 => "Turn right",
        7 => "Sharp right",
        8 => "Keep left",
        9 => "Keep right",
        10 => "U-turn",
        11 => "Roundabout",
        12 => "Off route",
        13 => "Arrived",
        _ => "Continue",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkt(kind: u8, seq: u8, body: &[u8]) -> std::vec::Vec<u8> {
        let mut v = std::vec![b'n', b'1', kind, seq];
        v.extend_from_slice(body);
        v
    }

    fn state_pkt(seq: u8, flags: u8, maneuver: u8, dist_m: u16, x: i32, y: i32, course: u16, progress: u16) -> std::vec::Vec<u8> {
        let mut b = std::vec![0u8; 24];
        b[0] = flags;
        b[1] = maneuver;
        b[2..4].copy_from_slice(&dist_m.to_le_bytes());
        b[7..9].copy_from_slice(&120u16.to_le_bytes()); // 1200 m
        b[9..11].copy_from_slice(&240u16.to_le_bytes()); // 4 min
        b[11] = 50; // 50 km/h
        b[12..16].copy_from_slice(&x.to_le_bytes());
        b[16..20].copy_from_slice(&y.to_le_bytes());
        b[20..22].copy_from_slice(&course.to_le_bytes());
        b[22..24].copy_from_slice(&progress.to_le_bytes());
        pkt(b'S', seq, &b)
    }

    #[test]
    fn route_rejects_missing_chunks_and_accepts_full_512() {
        let mut m = Model::new();
        // Bare B -> E with 3 missing points must be rejected
        assert_eq!(m.apply(&pkt(b'B', 0, &[1, 3, 0, 1])), Effect::Ignored);
        assert_eq!(m.apply(&pkt(b'E', 1, &[1, 3, 0])), Effect::Resync);
        assert_eq!(m.route_len, 0);

        // Full 512-point route in chunks of 30
        assert_eq!(m.apply(&pkt(b'B', 2, &[2, 0, 2, 1])), Effect::Ignored); // 512 = 0x0200
        let mut seq = 3u8;
        let mut start = 0usize;
        while start < 512 {
            let n = (512 - start).min(ROUTE_CHUNK_MAX);
            let mut body = std::vec![2u8];
            body.extend_from_slice(&(start as u16).to_le_bytes());
            body.push(n as u8);
            for i in 0..n {
                body.extend_from_slice(&((start + i) as i16).to_le_bytes());
                body.extend_from_slice(&0i16.to_le_bytes());
            }
            assert_eq!(m.apply(&pkt(b'R', seq, &body)), Effect::Ignored);
            seq = seq.wrapping_add(1);
            start += n;
        }
        assert_eq!(m.apply(&pkt(b'E', seq, &[2, 0, 2])), Effect::Changed);
        assert_eq!(m.route_len, 512);
    }

    #[test]
    fn nearby_roads_validate_start_and_counts() {
        let mut m = Model::new();
        let mut nbody = std::vec![7u8, 1, 1];
        nbody.extend_from_slice(&100i32.to_le_bytes());
        nbody.extend_from_slice(&200i32.to_le_bytes());
        assert_eq!(m.apply(&pkt(b'N', 0, &nbody)), Effect::Ignored);

        // Bad start != 0 on new line triggers Resync
        let bad = pkt(b'G', 1, &[7, 0, 2, 1, 0, 0, 10, 0]);
        assert_eq!(m.apply(&bad), Effect::Resync);
        assert_eq!(m.road_line_count, 0);

        // Valid N -> G -> O sequence
        assert_eq!(m.apply(&pkt(b'N', 2, &nbody)), Effect::Ignored);
        let g = pkt(b'G', 3, &[7, 0, 0, 2, 0, 0, 0, 0, 50, 0, 25, 0]);
        assert_eq!(m.apply(&g), Effect::Ignored);
        let o = pkt(b'O', 4, &[7, 1, 2, 0]);
        assert_eq!(m.apply(&o), Effect::Changed);
        assert_eq!(m.road_line_count, 1);
        assert_eq!(m.roads_ox, 100);
        assert_eq!(m.roads_oy, 200);
    }

    #[test]
    fn inactive_state_and_disconnect_clear_stale_data() {
        let mut m = Model::new();
        assert_eq!(m.apply(&state_pkt(0, F_ACTIVE | F_SNAPSHOT, 6, 150, 0, 0, 0, 1)), Effect::Changed);
        assert!(m.has_state && m.synced && m.state.active());
        m.apply(&pkt(b'B', 1, &[1, 2, 0, 1]));
        m.apply(&pkt(b'R', 2, &[1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 100, 0]));
        m.apply(&pkt(b'E', 3, &[1, 2, 0]));
        assert_eq!(m.route_len, 2);

        // Inactive state clears route
        assert_eq!(m.apply(&state_pkt(4, 0, 0, 0, 0, 0, 0, 0)), Effect::Changed);
        assert_eq!(m.route_len, 0);

        // Disconnect clears has_state and synced
        m.on_disconnect();
        assert!(!m.has_state && !m.synced);
    }

    #[test]
    fn places_packet_and_action_cmd_work() {
        assert_eq!(action_cmd(true), *b"n1A\x01");
        assert_eq!(action_cmd(false), *b"n1A\x02");

        let mut m = Model::new();
        assert!(!m.has_places);
        assert_eq!(m.apply(&pkt(b'P', 0, &[P_HOME | P_WORK, 0])), Effect::Changed);
        assert!(m.has_places);
        assert_eq!(m.places, P_HOME | P_WORK);
        assert_eq!(m.place_status, 0);
        // Identical P frame does not force a redraw
        assert_eq!(m.apply(&pkt(b'P', 1, &[P_HOME | P_WORK, 0])), Effect::Ignored);
        assert_eq!(m.apply(&pkt(b'P', 2, &[P_HOME, START_FAILED])), Effect::Changed);
        assert_eq!(m.places, P_HOME);
        assert_eq!(m.place_status, START_FAILED);
        m.on_disconnect();
        assert!(!m.has_places && m.places == 0 && m.place_status == 0);
    }
}
