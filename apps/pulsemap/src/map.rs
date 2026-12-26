#![allow(dead_code)]

pub const ROUTE_MAX: usize = 512;
pub const ROAD_PTS_MAX: usize = 480;
pub const ROAD_LINES_MAX: usize = 40;
pub const ROAD_MAX_LEN: usize = 100;

pub const F_ACTIVE: u8 = 1 << 0;
pub const F_ARRIVED: u8 = 1 << 1;
pub const F_IMPERIAL: u8 = 1 << 3;
pub const F_FIX: u8 = 1 << 4;
pub const F_SNAPSHOT: u8 = 1 << 6;

pub const ASK: [u8; 3] = [b'n', b'1', b'Q'];
pub const HOME_CMD: [u8; 3] = [b'n', b'1', b'H'];
pub const WORK_CMD: [u8; 3] = [b'n', b'1', b'W'];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Ignored,
    Changed,
    Resync,
}

#[derive(Clone, Copy, Default)]
pub struct NavState {
    pub flags: u8,
    pub maneuver: u8,
    pub dist_m: u16,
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
}

#[derive(Clone, Copy, Default)]
pub struct Pt {
    pub x: i16,
    pub y: i16,
}

#[derive(Clone, Copy, Default)]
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

    // Nearby streets from N/G/O (matches v-maps / Vela Android)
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

    pub zoom: u8, // 0..=4 (metres per pixel)
    pub heading_up: bool,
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
        }
    }

    pub fn on_disconnect(&mut self) {
        self.seq = None;
        self.synced = false;
        self.has_state = false;
        self.route_building = false;
        self.roads_building = false;
    }

    pub fn road_str(&self) -> &str {
        core::str::from_utf8(&self.road[..self.road_len]).unwrap_or("")
    }

    pub fn adjust_zoom(&mut self, delta: i32) {
        self.zoom = (self.zoom as i32 + delta).clamp(0, 4) as u8;
    }

    pub fn metres_per_px(&self) -> i32 {
        match self.zoom {
            0 => 1,
            1 => 2,
            2 => 3,
            3 => 5,
            _ => 8,
        }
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
        if msg.len() < 4 || msg[0] != b'n' || msg[1] != b'1' {
            return Effect::Ignored;
        }
        let kind = msg[2];
        let seq = msg[3];
        let body = &msg[4..];

        let mut resync = false;
        if let Some(prev) = self.seq {
            if seq != prev.wrapping_add(1) {
                self.synced = false;
                resync = true;
            }
        }
        self.seq = Some(seq);

        match kind {
            b'S' if body.len() >= 24 => {
                self.state = NavState {
                    flags: body[0],
                    maneuver: body[1],
                    dist_m: u16le(body, 2),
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
                if resync { Effect::Resync } else { Effect::Changed }
            }
            b'T' => {
                let n = body.len().min(ROAD_MAX_LEN);
                self.road[..n].copy_from_slice(&body[..n]);
                self.road_len = n;
                if resync { Effect::Resync } else { Effect::Changed }
            }
            // Begin route: id u8, count u16, scale u8
            b'B' if body.len() >= 4 => {
                let count = u16le(body, 1) as usize;
                if count == 0 || count > ROUTE_MAX {
                    self.route_building = false;
                    return if resync { Effect::Resync } else { Effect::Ignored };
                }
                self.route_building = true;
                self.route_build_id = body[0];
                self.route_build_target = count;
                self.route_build_scale = body[3].max(1);
                for w in self.route_got.iter_mut() {
                    *w = 0;
                }
                if resync { Effect::Resync } else { Effect::Ignored }
            }
            // Route chunk: id u8, start u16, n u8, n * (x i16, y i16)
            b'R' if self.route_building && body.len() >= 4 && body[0] == self.route_build_id => {
                let start = u16le(body, 1) as usize;
                let n = body[3] as usize;
                let mut off = 4;
                for i in 0..n {
                    if off + 4 > body.len() {
                        break;
                    }
                    let idx = start + i;
                    if idx < self.route_build_target && idx < ROUTE_MAX {
                        self.route_build[idx] = Pt { x: i16le(body, off), y: i16le(body, off + 2) };
                        self.route_got[idx / 64] |= 1u64 << (idx % 64);
                    }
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
                    if resync { Effect::Resync } else { Effect::Ignored }
                }
            }
            // Nearby roads begin (Vela Android / v-maps N): id u8, lines u8, scale u8, cx i32, cy i32
            b'N' if body.len() >= 11 => {
                self.roads_building = true;
                self.roads_build_id = body[0];
                self.roads_build_expected_lines = body[1];
                self.roads_build_scale = body[2].max(1);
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
                let n = body[3] as usize;
                if self.roads_build_cur_line != Some(line) {
                    self.flush_cur_road_line();
                    self.roads_build_cur_line = Some(line);
                    self.roads_build_cur_start = self.roads_build_pts_len;
                    self.roads_build_cur_len = 0;
                }
                let mut off = 4;
                for _ in 0..n {
                    if off + 4 > body.len() || self.roads_build_pts_len >= ROAD_PTS_MAX {
                        break;
                    }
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
                if lines == self.roads_build_expected_lines && points == self.roads_build_pts_len {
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
                    if resync { Effect::Resync } else { Effect::Ignored }
                }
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
        2 => "Slight L",
        3 => "Turn Left",
        4 => "Sharp L",
        5 => "Slight R",
        6 => "Turn Right",
        7 => "Sharp R",
        8 => "Keep Left",
        9 => "Keep Right",
        10 => "U-Turn",
        11 => "Roundabout",
        12 => "Off Route",
        13 => "Arrived",
        _ => "Continue",
    }
}

/// Fixed-point sin(turns * 2*pi) scaled by 256 for 0..=63 (quarter-circle LUT).
const SIN_Q: [i16; 17] = [
    0, 25, 50, 74, 98, 121, 142, 162, 181, 198, 213, 226, 237, 245, 251, 255, 256,
];

pub fn sin_cos_256(course: u16) -> (i32, i32) {
    let idx = ((course as u32 + 512) >> 10) & 63;
    let s = sin64(idx) as i32;
    let c = sin64((idx + 16) & 63) as i32;
    (s, c)
}

fn sin64(i: u32) -> i16 {
    match i {
        0..=16 => SIN_Q[i as usize],
        17..=32 => SIN_Q[(32 - i) as usize],
        33..=48 => -SIN_Q[(i - 32) as usize],
        _ => -SIN_Q[(64 - i) as usize],
    }
}
