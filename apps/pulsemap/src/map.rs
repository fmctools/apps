#![allow(dead_code)]

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Map,
    Menu,
}

#[derive(Clone, Copy)]
pub struct RoutePreset {
    pub name: &'static str,
    pub next_turn: &'static str,
    pub dist_m: u16,
    pub eta_min: u16,
    pub rem_tenths_km: u16,
}

pub const PRESETS: [RoutePreset; 4] = [
    RoutePreset { name: "Railway Stn", next_turn: "L Station Rd", dist_m: 240, eta_min: 6, rem_tenths_km: 18 },
    RoutePreset { name: "Moti Bagh", next_turn: "L Garden Gate", dist_m: 180, eta_min: 4, rem_tenths_km: 11 },
    RoutePreset { name: "Tehsil Mall", next_turn: "S Khurja Rd", dist_m: 420, eta_min: 7, rem_tenths_km: 24 },
    RoutePreset { name: "Kala Aam", next_turn: "R Kala Aam Rd", dist_m: 310, eta_min: 5, rem_tenths_km: 15 },
];

pub struct MapState {
    pub view: View,
    pub route_idx: usize,
    pub zoom: u8,
    pub heading_up: bool,
    pub step_progress: u8,
}

impl Default for MapState {
    fn default() -> Self {
        Self {
            view: View::Map,
            route_idx: 0,
            zoom: 16,
            heading_up: true,
            step_progress: 0,
        }
    }
}

impl MapState {
    pub fn preset(&self) -> RoutePreset {
        PRESETS[self.route_idx % PRESETS.len()]
    }

    pub fn adjust_zoom(&mut self, delta: i32) {
        let next = (self.zoom as i32 + delta).clamp(12, 18);
        self.zoom = next as u8;
    }

    pub fn next_route(&mut self) {
        self.route_idx = (self.route_idx + 1) % PRESETS.len();
        self.step_progress = 0;
    }

    pub fn toggle_heading(&mut self) {
        self.heading_up = !self.heading_up;
    }

    pub fn tick(&mut self) {
        self.step_progress = (self.step_progress + 1) % 100;
    }
}
