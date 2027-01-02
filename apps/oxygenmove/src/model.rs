//! Pure `no_std` oxygenmove math, gesture detection, settings persistence, and wire packets.

pub const SETTINGS_MAGIC: [u8; 4] = *b"OM01";
pub const DEFAULT_SENSITIVITY: u8 = 40;
pub const MIN_SENSITIVITY: u8 = 10;
pub const MAX_SENSITIVITY: u8 = 100;
/// Deadzone in 0.1 deg/s (15 = 1.5 deg/s) to suppress resting gyro noise.
pub const GYRO_DEADZONE: i32 = 15;

/// Gesture thresholds and cooldown.
pub const TAP_ACCEL_DELTA_MG: i32 = 1150;
pub const ROLL_GYRO_THRESH: i32 = 1850; // 185 deg/s
pub const GESTURE_COOLDOWN_MS: u32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    LeftClick,
    RightClick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OxygenModel {
    pub paused: bool,
    pub show_pause: bool,
    pub show_middle: bool,
    pub show_crown_hint: bool,
    pub gestures: bool,
    pub swap_xy: bool,
    pub invert_x: bool,
    pub invert_y: bool,
    pub sensitivity: u8,
    pub gyro_ok: bool,
    pub host_linked: bool,
    pub acc_x: i32,
    pub acc_y: i32,
    pub last_gesture_ms: u32,
}

impl OxygenModel {
    pub const fn new() -> Self {
        Self {
            paused: false,
            show_pause: false,
            show_middle: true,
            show_crown_hint: true,
            gestures: false,
            swap_xy: false,
            invert_x: false,
            invert_y: false,
            sensitivity: DEFAULT_SENSITIVITY,
            gyro_ok: false,
            host_linked: false,
            acc_x: 0,
            acc_y: 0,
            last_gesture_ms: 0,
        }
    }

    pub fn set_sensitivity(&mut self, val: i32) {
        self.sensitivity = val.clamp(MIN_SENSITIVITY as i32, MAX_SENSITIVITY as i32) as u8;
    }

    /// Accumulates a gyro sample `[gx, gy, gz]` (0.1 deg/s) and returns `(dx, dy)` mouse pixels.
    pub fn integrate_gyro(&mut self, gyro: [i16; 3]) -> (i16, i16) {
        if self.paused {
            return (0, 0);
        }
        let base_x = -(gyro[2] as i32);
        let base_y = -(gyro[0] as i32);
        let (mut raw_x, mut raw_y) = if self.swap_xy {
            (base_y, base_x)
        } else {
            (base_x, base_y)
        };
        if self.invert_x {
            raw_x = -raw_x;
        }
        if self.invert_y {
            raw_y = -raw_y;
        }

        let gx = if raw_x.abs() <= GYRO_DEADZONE { 0 } else { raw_x };
        let gy = if raw_y.abs() <= GYRO_DEADZONE { 0 } else { raw_y };

        let sens = self.sensitivity as i32;
        self.acc_x += gx * sens;
        self.acc_y += gy * sens;

        const SCALE: i32 = 1000;
        let dx = (self.acc_x / SCALE).clamp(-127, 127) as i16;
        let dy = (self.acc_y / SCALE).clamp(-127, 127) as i16;
        self.acc_x -= (dx as i32) * SCALE;
        self.acc_y -= (dy as i32) * SCALE;
        (dx, dy)
    }

    /// Detects a quick tap flick (Left Click) or twist flick (Right Click) with cooldown.
    pub fn detect_gesture(&mut self, accel: [i16; 3], gyro: [i16; 3], now_ms: u32) -> Option<Gesture> {
        if !self.gestures || self.paused {
            return None;
        }
        if now_ms.wrapping_sub(self.last_gesture_ms) < GESTURE_COOLDOWN_MS {
            return None;
        }
        let az_delta = (accel[2] as i32 - 1000).abs();
        if az_delta > TAP_ACCEL_DELTA_MG {
            self.last_gesture_ms = now_ms;
            self.acc_x = 0;
            self.acc_y = 0;
            return Some(Gesture::LeftClick);
        }
        if (gyro[1] as i32).abs() > ROLL_GYRO_THRESH {
            self.last_gesture_ms = now_ms;
            self.acc_x = 0;
            self.acc_y = 0;
            return Some(Gesture::RightClick);
        }
        None
    }

    pub fn serialize_settings(&self) -> [u8; 7] {
        let flags = (u8::from(self.show_pause))
            | (u8::from(self.show_middle) << 1)
            | (u8::from(self.show_crown_hint) << 2)
            | (u8::from(self.gestures) << 3)
            | (u8::from(self.swap_xy) << 4)
            | (u8::from(self.invert_x) << 5)
            | (u8::from(self.invert_y) << 6);
        [
            SETTINGS_MAGIC[0],
            SETTINGS_MAGIC[1],
            SETTINGS_MAGIC[2],
            SETTINGS_MAGIC[3],
            self.sensitivity,
            flags,
            0,
        ]
    }

    pub fn deserialize_settings(&mut self, data: &[u8]) {
        if data.len() < 6 || data[..4] != SETTINGS_MAGIC {
            return;
        }
        self.set_sensitivity(data[4] as i32);
        let f = data[5];
        self.show_pause = (f & 1) != 0;
        self.show_middle = (f & 2) != 0;
        self.show_crown_hint = (f & 4) != 0;
        self.gestures = (f & 8) != 0;
        self.swap_xy = (f & 16) != 0;
        self.invert_x = (f & 32) != 0;
        self.invert_y = (f & 64) != 0;
    }
}

pub fn encode_move(dx: i16, dy: i16) -> [u8; 5] {
    let x = dx.to_le_bytes();
    let y = dy.to_le_bytes();
    [b'M', x[0], x[1], y[0], y[1]]
}

pub fn encode_click(button: u8, down: bool) -> [u8; 3] {
    [b'C', button, u8::from(down)]
}

pub fn encode_scroll(delta: i16) -> [u8; 3] {
    let d = delta.to_le_bytes();
    [b'S', d[0], d[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_suppresses_noise() {
        let mut m = OxygenModel::new();
        assert_eq!(m.integrate_gyro([10, 5, -12]), (0, 0));
    }

    #[test]
    fn gesture_detection_and_cooldown() {
        let mut m = OxygenModel::new();
        m.gestures = true;
        assert_eq!(m.detect_gesture([0, 0, 2300], [0, 0, 0], 1000), Some(Gesture::LeftClick));
        assert_eq!(m.detect_gesture([0, 0, 2300], [0, 0, 0], 1200), None);
        assert_eq!(m.detect_gesture([0, 0, 1000], [0, 2000, 0], 1600), Some(Gesture::RightClick));
    }

    #[test]
    fn settings_roundtrip_and_middle_click() {
        let mut m = OxygenModel::new();
        m.set_sensitivity(75);
        m.show_pause = true;
        m.show_middle = false;
        m.show_crown_hint = false;
        m.gestures = true;
        m.swap_xy = true;
        m.invert_x = true;
        let blob = m.serialize_settings();

        let mut m2 = OxygenModel::new();
        m2.deserialize_settings(&blob);
        assert_eq!(m2.sensitivity, 75);
        assert!(m2.show_pause);
        assert!(!m2.show_middle);
        assert!(!m2.show_crown_hint);
        assert!(m2.gestures);
        assert!(m2.swap_xy);
        assert!(m2.invert_x);
        assert!(!m2.invert_y);
        assert_eq!(encode_click(3, true), [b'C', 3, 1]);
    }
}
