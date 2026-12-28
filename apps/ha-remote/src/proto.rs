//! The controls and their states, and the frames the bridge feeds them (`H1`, a type byte, fixed fields): a state
//! (`S`), an acknowledgement (`A`) or an error (`E`) from Home Assistant, and the tap (`T`) and level (`B`) frames a
//! control makes. The frames are the app's own, inside the watch: nothing sends them over Bluetooth any more.

pub const MAX_BUTTONS: usize = 10;
pub const MAX_FAVORITES: usize = 5;
pub const HALF: usize = 5;
pub const NAME_MAX: usize = 15;
pub const SECTION_MAX: usize = 10;

pub const KIND_TOGGLE: u8 = 0;
pub const KIND_DIMMER: u8 = 1;
/// No icon picked (an empty slot, or a control saved before the phone picked icons): drawn as power, like `ICON_DEVICE`.
pub const ICON_NONE: u8 = 0;
pub const ICON_LIGHT_BULB: u8 = 1;
pub const ICON_CEILING_LIGHT: u8 = 2;
pub const ICON_FAN: u8 = 3;
pub const ICON_DEVICE: u8 = 4;

pub const STATE: u8 = b'S';
pub const ACK: u8 = b'A';
pub const ERROR: u8 = b'E';
pub const TOGGLE: u8 = b'T';
pub const BRIGHTNESS: u8 = b'B';
pub const RESULT_OK: u8 = 0;

/// One persisted controls blob: `D4`, count, favorites, then ten fixed records including an icon id.
pub const SAVE_LEN: usize = 3 + MAX_FAVORITES + MAX_BUTTONS * (6 + NAME_MAX + 1 + SECTION_MAX);
const SAVE_LEN_V3: usize = 3 + MAX_FAVORITES + MAX_BUTTONS * (4 + NAME_MAX + 1 + SECTION_MAX);

/// No favorite in a favorites slot.
pub const NO_FAVORITE: u8 = 0xFF;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Button {
    pub enabled: bool,
    pub on: bool,
    /// Last HA availability; runtime-only (not persisted): true until the phone says otherwise.
    pub available: bool,
    /// Brightness percent 0..=100 for a dimmer; 0 or 100 mirrors `on` for a toggle.
    pub value: u8,
    pub kind: u8,
    pub icon: u8,
    pub name: [u8; NAME_MAX],
    pub len: u8,
    pub section: [u8; SECTION_MAX],
    pub sec_len: u8,
}

impl Button {
    pub const EMPTY: Self = Self {
        enabled: false,
        on: false,
        available: true,
        value: 0,
        kind: KIND_TOGGLE,
        icon: ICON_NONE,
        name: [0; NAME_MAX],
        len: 0,
        section: [0; SECTION_MAX],
        sec_len: 0,
    };

    pub fn label(&self) -> &str {
        core::str::from_utf8(&self.name[..self.len as usize]).unwrap_or("Control")
    }

    pub fn section_label(&self) -> &str {
        core::str::from_utf8(&self.section[..self.sec_len as usize]).unwrap_or("")
    }

    pub fn is_dimmer(&self) -> bool { self.kind == KIND_DIMMER }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    Ignored,
    Changed,
    /// The controls themselves changed: redraw and persist.
    Configured,
    Ack(u8),
    Error(u8),
}

pub struct Model {
    pub buttons: [Button; MAX_BUTTONS],
    pub favorites: [u8; MAX_FAVORITES],
    pub connected: bool,
    pub pending: Option<u8>,
    pub pending_target: Option<bool>,
    pub pending_value: Option<u8>,
    pub pending_seq: Option<u8>,
    /// The user's latest command while another was in flight: (slot, TOGGLE or BRIGHTNESS, on or level). Only
    /// the newest is kept, so an older one never lands after a newer one.
    pub later: Option<(u8, u8, u8)>,
    pub error: Option<u8>,
    /// Why there is no link to Home Assistant, for the status row ("Set up", "Allow"...); None when linked.
    pub note: Option<&'static str>,
}

impl Model {
    pub const fn new() -> Self {
        Self {
            buttons: [Button::EMPTY; MAX_BUTTONS],
            favorites: [NO_FAVORITE; MAX_FAVORITES],
            connected: false,
            pending: None,
            pending_target: None,
            pending_value: None,
            pending_seq: None,
            later: None,
            error: None,
            note: None,
        }
    }

    /// The widget's control: the first favorite, else the first enabled slot.
    pub fn primary(&self) -> Option<usize> {
        self.favorites
            .iter()
            .filter(|&&f| f != NO_FAVORITE)
            .map(|&f| f as usize)
            .find(|&i| i < MAX_BUTTONS && self.buttons[i].enabled)
            .or_else(|| self.buttons.iter().position(|b| b.enabled))
    }

    pub fn is_favorite(&self, slot: usize) -> bool {
        self.favorites.iter().any(|&f| f as usize == slot)
    }

    pub fn apply(&mut self, msg: &[u8]) -> Effect {
        if msg.len() < 3 || &msg[..2] != b"H1" { return Effect::Ignored; }
        match msg[2] {
            STATE if matches!(msg.len(), 6 | 7 | 8) => {
                let i = msg[3] as usize;
                if i >= MAX_BUTTONS || msg[4] > 1 { return Effect::Ignored; }
                let (value, result, available) = match msg.len() {
                    8 => {
                        if msg[5] > 100 || msg[7] > 1 { return Effect::Ignored; }
                        (msg[5], msg[6], msg[7] == 1)
                    }
                    7 => {
                        if msg[5] > 100 { return Effect::Ignored; }
                        (msg[5], msg[6], true)
                    }
                    _ => (if msg[4] == 1 { 100 } else { 0 }, msg[5], true),
                };
                let b = &mut self.buttons[i];
                b.on = msg[4] == 1;
                b.value = value;
                b.available = available;
                self.connected = true;
                let was_pending = self.pending == Some(i as u8);
                if self.pending == Some(i as u8) {
                    self.pending = None;
                    self.pending_target = None;
                    self.pending_value = None;
                    self.pending_seq = None;
                }
                if available {
                    if result != RESULT_OK { self.error = Some(result); } else { self.error = None; }
                } else if was_pending {
                    // The device itself is offline; the command is resolved and that is a
                    // device state, not an app/link failure.
                    self.error = None;
                }
                Effect::Changed
            }
            ACK if msg.len() == 4 && self.pending_seq == Some(msg[3]) => {
                self.error = None;
                Effect::Ack(msg[3])
            }
            ERROR if msg.len() == 5 && self.pending_seq == Some(msg[3]) => {
                let code = msg[4];
                self.cancel_pending(code);
                Effect::Error(code)
            }
            _ => Effect::Ignored,
        }
    }

    /// Whether slot `i` will be on once the commands sent and queued for it have run.
    pub fn will_be_on(&self, i: usize) -> bool {
        match self.later {
            Some((j, TOGGLE, on)) if j as usize == i => return on == 1,
            Some((j, _, v)) if j as usize == i => return v > 0,
            _ => {}
        }
        if self.pending == Some(i as u8) {
            if let Some(t) = self.pending_target { return t; }
            if let Some(v) = self.pending_value { return v > 0; }
        }
        self.buttons[i].on
    }

    /// Starts (or queues, like [`brightness_frame`]) turning slot `i` the other way.
    pub fn toggle_frame(&mut self, i: usize, seq: u8) -> Option<[u8; 6]> {
        if i >= MAX_BUTTONS || !self.connected || !self.buttons[i].enabled {
            return None;
        }
        let target = !self.will_be_on(i);
        if self.pending.is_some() {
            self.later = Some((i as u8, TOGGLE, target as u8));
            return None;
        }
        self.later = None;
        self.pending = Some(i as u8);
        self.pending_target = Some(target);
        self.pending_value = None;
        self.pending_seq = Some(seq);
        Some([b'H', b'1', TOGGLE, seq, i as u8, target as u8])
    }

    /// Starts (or queues) a brightness change. Returns the frame to send now, or None when
    /// another command is in flight (the value is remembered and flushed by [`take_later`]).
    pub fn brightness_frame(&mut self, i: usize, value: u8, seq: u8) -> Option<[u8; 6]> {
        if i >= MAX_BUTTONS || !self.connected || !self.buttons[i].enabled || !self.buttons[i].is_dimmer() {
            return None;
        }
        let value = value.min(100);
        // Show the dragged/pressed value immediately; the phone's state confirms it.
        self.buttons[i].value = value;
        if self.pending.is_some() {
            self.later = Some((i as u8, BRIGHTNESS, value));
            return None;
        }
        self.later = None;
        self.pending = Some(i as u8);
        self.pending_value = Some(value);
        self.pending_target = None;
        self.pending_seq = Some(seq);
        Some([b'H', b'1', BRIGHTNESS, seq, i as u8, value])
    }

    /// Sends the queued command once the line is free again.
    pub fn take_later(&mut self, seq: u8) -> Option<[u8; 6]> {
        if self.pending.is_some() { return None; }
        let (i, kind, v) = self.later.take()?;
        let i = i as usize;
        if kind == BRIGHTNESS { return self.brightness_frame(i, v, seq); }
        if !self.connected || !self.buttons[i].enabled { return None; }
        self.pending = Some(i as u8);
        self.pending_target = Some(v == 1);
        self.pending_value = None;
        self.pending_seq = Some(seq);
        Some([b'H', b'1', TOGGLE, seq, i as u8, v])
    }

    /// A read after slot `i`'s command came back: the command is over, whatever state the read showed.
    pub fn settle(&mut self, i: usize) {
        if self.pending == Some(i as u8) {
            self.pending = None;
            self.pending_target = None;
            self.pending_value = None;
            self.pending_seq = None;
            self.error = None;
        }
    }

    /// A send failed or a command was rejected: drop every trace of it and show the code.
    pub fn cancel_pending(&mut self, code: u8) {
        self.pending = None;
        self.pending_target = None;
        self.pending_value = None;
        self.pending_seq = None;
        self.later = None;
        self.error = Some(code);
    }

    pub fn mark_disconnected(&mut self) {
        self.connected = false;
        self.pending = None;
        self.pending_target = None;
        self.pending_value = None;
        self.pending_seq = None;
        self.later = None;
        self.error = None;
    }

    pub fn load(&mut self, bytes: &[u8]) {
        if bytes.len() == SAVE_LEN && &bytes[..2] == b"D4" && bytes[2] as usize == MAX_BUTTONS {
            let base = 3 + MAX_FAVORITES;
            let stride = 6 + NAME_MAX + 1 + SECTION_MAX;
            let mut buttons = [Button::EMPTY; MAX_BUTTONS];
            let mut favs = [NO_FAVORITE; MAX_FAVORITES];
            for (f, &b) in favs.iter_mut().zip(&bytes[3..3 + MAX_FAVORITES]) {
                if b != NO_FAVORITE && b as usize >= MAX_BUTTONS { return; }
                *f = b;
            }
            for i in 0..MAX_BUTTONS {
                let p = base + i * stride;
                let len = bytes[p + 5] as usize;
                let sec_len = bytes[p + 6 + NAME_MAX] as usize;
                if bytes[p] > 1
                    || (bytes[p + 1] != KIND_TOGGLE && bytes[p + 1] != KIND_DIMMER)
                    || bytes[p + 2] > ICON_DEVICE
                    || bytes[p + 3] > 1
                    || bytes[p + 4] > 100
                    || len > NAME_MAX
                    || sec_len > SECTION_MAX
                    || core::str::from_utf8(&bytes[p + 6..p + 6 + len]).is_err()
                    || core::str::from_utf8(&bytes[p + 7 + NAME_MAX..p + 7 + NAME_MAX + sec_len]).is_err()
                {
                    return;
                }
                let b = &mut buttons[i];
                b.enabled = bytes[p] == 1;
                b.kind = bytes[p + 1];
                b.icon = bytes[p + 2];
                b.on = bytes[p + 3] == 1;
                b.value = bytes[p + 4];
                b.len = len as u8;
                b.name[..len].copy_from_slice(&bytes[p + 6..p + 6 + len]);
                b.sec_len = sec_len as u8;
                b.section[..sec_len].copy_from_slice(&bytes[p + 7 + NAME_MAX..p + 7 + NAME_MAX + sec_len]);
            }
            self.buttons = buttons;
            self.favorites = favs;
            return;
        }
        // D3: the previous ten-slot format had no per-control icon.
        if bytes.len() == SAVE_LEN_V3 && &bytes[..2] == b"D3" && bytes[2] as usize == MAX_BUTTONS {
            let base = 3 + MAX_FAVORITES;
            let stride = 4 + NAME_MAX + 1 + SECTION_MAX;
            let mut migrated = [0u8; SAVE_LEN];
            migrated[..2].copy_from_slice(b"D4");
            migrated[2] = MAX_BUTTONS as u8;
            migrated[3..3 + MAX_FAVORITES].copy_from_slice(&bytes[3..3 + MAX_FAVORITES]);
            for i in 0..MAX_BUTTONS {
                let old = base + i * stride;
                let new = base + i * (6 + NAME_MAX + 1 + SECTION_MAX);
                let len = bytes[old + 4] as usize;
                let old_section_len = bytes[old + 5 + NAME_MAX] as usize;
                // D3's stride overlapped the prior row's final section byte with this row's
                // enabled flag, so retain only the bytes that were independently stored.
                let section_len = old_section_len.min(SECTION_MAX - 1);
                if bytes[old] > 1
                    || (bytes[old + 1] != KIND_TOGGLE && bytes[old + 1] != KIND_DIMMER)
                    || bytes[old + 2] > 1 || bytes[old + 3] > 100 || len > NAME_MAX
                    || old_section_len > SECTION_MAX
                    || core::str::from_utf8(&bytes[old + 5..old + 5 + len]).is_err()
                    || core::str::from_utf8(&bytes[old + 6 + NAME_MAX..old + 6 + NAME_MAX + section_len]).is_err()
                {
                    return;
                }
                migrated[new] = bytes[old];
                migrated[new + 1] = bytes[old + 1];
                migrated[new + 2] = ICON_NONE;
                migrated[new + 3] = bytes[old + 2];
                migrated[new + 4] = bytes[old + 3];
                migrated[new + 5] = len as u8;
                migrated[new + 6..new + 6 + len].copy_from_slice(&bytes[old + 5..old + 5 + len]);
                migrated[new + 6 + NAME_MAX] = section_len as u8;
                migrated[new + 7 + NAME_MAX..new + 7 + NAME_MAX + section_len]
                    .copy_from_slice(&bytes[old + 6 + NAME_MAX..old + 6 + NAME_MAX + section_len]);
            }
            self.load(&migrated);
            return;
        }
        // D2: the old five-slot blob (enabled, len, on, name[15], sec_len, section[10]).
        if bytes.len() == 4 + HALF * (3 + NAME_MAX + 1 + SECTION_MAX) && &bytes[..2] == b"D2" && bytes[2] as usize == HALF {
            let stride = 3 + NAME_MAX + 1 + SECTION_MAX;
            let mut buttons = [Button::EMPTY; MAX_BUTTONS];
            let fav = bytes[3];
            if fav != NO_FAVORITE && fav as usize >= HALF { return; }
            for i in 0..HALF {
                let p = 4 + i * stride;
                let len = bytes[p + 1] as usize;
                let sec_len = bytes[p + 3 + NAME_MAX] as usize;
                if bytes[p] > 1 || bytes[p + 2] > 1 || len > NAME_MAX || sec_len > SECTION_MAX
                    || core::str::from_utf8(&bytes[p + 3..p + 3 + len]).is_err()
                    || core::str::from_utf8(&bytes[p + 4 + NAME_MAX..p + 4 + NAME_MAX + sec_len]).is_err()
                {
                    return;
                }
                let b = &mut buttons[i];
                b.enabled = bytes[p] == 1;
                b.on = bytes[p + 2] == 1;
                b.value = if b.on { 100 } else { 0 };
                b.len = len as u8;
                b.name[..len].copy_from_slice(&bytes[p + 3..p + 3 + len]);
                b.sec_len = sec_len as u8;
                b.section[..sec_len].copy_from_slice(&bytes[p + 4 + NAME_MAX..p + 4 + NAME_MAX + sec_len]);
            }
            self.buttons = buttons;
            self.favorites = [NO_FAVORITE; MAX_FAVORITES];
            self.favorites[0] = fav;
        }
    }

    pub fn save(&self, bytes: &mut [u8]) -> usize {
        if bytes.len() < SAVE_LEN { return 0; }
        bytes[..SAVE_LEN].fill(0);
        bytes[..2].copy_from_slice(b"D4");
        bytes[2] = MAX_BUTTONS as u8;
        bytes[3..3 + MAX_FAVORITES].copy_from_slice(&self.favorites);
        let base = 3 + MAX_FAVORITES;
        let stride = 6 + NAME_MAX + 1 + SECTION_MAX;
        for i in 0..MAX_BUTTONS {
            let p = base + i * stride;
            let b = &self.buttons[i];
            bytes[p] = b.enabled as u8;
            bytes[p + 1] = b.kind;
            bytes[p + 2] = b.icon;
            bytes[p + 3] = b.on as u8;
            bytes[p + 4] = b.value;
            bytes[p + 5] = b.len;
            bytes[p + 6..p + 6 + b.len as usize].copy_from_slice(&b.name[..b.len as usize]);
            bytes[p + 6 + NAME_MAX] = b.sec_len;
            bytes[p + 7 + NAME_MAX..p + 7 + NAME_MAX + b.sec_len as usize]
                .copy_from_slice(&b.section[..b.sec_len as usize]);
        }
        SAVE_LEN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten slots as the bridge sets them from the phone's picks.
    fn ten_slots() -> Model {
        let mut m = Model::new();
        let specs = [("Lamp", true, KIND_DIMMER, "Room"), ("Fan", true, KIND_TOGGLE, "Room"), ("Desk", true, KIND_TOGGLE, ""),
            ("Hall", false, KIND_TOGGLE, ""), ("Plug", true, KIND_TOGGLE, ""), ("Strip", true, KIND_DIMMER, ""),
            ("Porch", false, KIND_TOGGLE, ""), ("Bed", true, KIND_DIMMER, "Room"), ("TV", true, KIND_TOGGLE, ""),
            ("Heater", true, KIND_TOGGLE, "")];
        for (b, (name, enabled, kind, section)) in m.buttons.iter_mut().zip(specs) {
            b.enabled = enabled;
            b.kind = kind;
            b.name[..name.len()].copy_from_slice(name.as_bytes());
            b.len = name.len() as u8;
            b.section[..section.len()].copy_from_slice(section.as_bytes());
            b.sec_len = section.len() as u8;
        }
        m.favorites = [0, 5, 7, 9, NO_FAVORITE];
        m.connected = true;
        m
    }

    #[test]
    fn favorites_and_the_primary_control() {
        let m = ten_slots();
        assert!(m.is_favorite(9) && !m.is_favorite(1));
        assert_eq!(m.primary(), Some(0));
        assert_eq!(m.buttons[7].section_label(), "Room");
    }

    #[test]
    fn toggle_state_old_and_new_brightness_flow() {
        let mut m = ten_slots();
        assert_eq!(m.toggle_frame(0, 7), Some(*b"H1T\x07\x00\x01"));
        assert!(m.toggle_frame(0, 8).is_none());
        // old 6-byte state from an older companion: value mirrors on/off
        assert_eq!(m.apply(b"H1S\x00\x01\x00"), Effect::Changed);
        assert!(m.buttons[0].on);
        assert_eq!(m.buttons[0].value, 100);
        assert!(m.pending.is_none());
        // new 7-byte state: authoritative brightness
        assert_eq!(m.apply(b"H1S\x05\x01\x19\x00"), Effect::Changed);
        assert_eq!(m.buttons[5].value, 25);
        // drag while busy is queued, then flushed when the line frees
        assert_eq!(m.apply(b"H1S\x05\x01\x19\x00"), Effect::Changed);
        let f = m.brightness_frame(7, 40, 1).unwrap();
        assert_eq!(f, [b'H', b'1', b'B', 1, 7, 40]);
        assert_eq!(m.buttons[7].value, 40);
        assert!(m.brightness_frame(7, 80, 2).is_none());
        assert_eq!(m.later, Some((7, BRIGHTNESS, 80)));
        assert_eq!(m.apply(b"H1S\x07\x01\x19\x00"), Effect::Changed);
        let f2 = m.take_later(3).unwrap();
        assert_eq!(f2, [b'H', b'1', b'B', 3, 7, 80]);
        assert_eq!(m.buttons[7].value, 80);
    }

    #[test]
    fn the_newest_command_wins() {
        let mut m = ten_slots();
        m.apply(b"H1S\x05\x01\x19\x00");
        // 40 % goes out; 2 % waits behind it; then a tap: off replaces the 2 %, which never goes out
        m.brightness_frame(5, 40, 1).unwrap();
        assert!(m.brightness_frame(5, 2, 2).is_none());
        assert!(m.toggle_frame(5, 3).is_none());
        assert_eq!(m.later, Some((5, TOGGLE, 0)));
        assert_eq!(m.apply(b"H1S\x05\x01\x28\x00"), Effect::Changed);
        assert_eq!(m.take_later(4), Some([b'H', b'1', TOGGLE, 4, 5, 0]));
        assert_eq!(m.later, None);
        // a tap while busy is not dropped: queued, and a second tap takes it back
        assert!(m.toggle_frame(5, 5).is_none());
        assert_eq!(m.later, Some((5, TOGGLE, 1)));
        assert!(m.toggle_frame(5, 6).is_none());
        assert_eq!(m.later, Some((5, TOGGLE, 0)));
        // a drag after the tap replaces it in turn
        assert!(m.brightness_frame(5, 30, 7).is_none());
        assert_eq!(m.later, Some((5, BRIGHTNESS, 30)));
    }

    #[test]
    fn errors_timeouts_and_disconnect_clear_pending_state() {
        let mut m = ten_slots();
        m.toggle_frame(0, 19).unwrap();
        assert_eq!(m.apply(b"H1A\x12"), Effect::Ignored);
        assert_eq!(m.apply(b"H1E\x13\x02"), Effect::Error(2));
        assert_eq!(m.pending, None);
        assert_eq!(m.error, Some(2));
        m.brightness_frame(5, 60, 1).unwrap();
        m.brightness_frame(5, 75, 2); // queued
        assert_eq!(m.later, Some((5, BRIGHTNESS, 75)));
        m.cancel_pending(107);
        assert_eq!(m.pending, None);
        assert_eq!(m.later, None);
        assert_eq!(m.error, Some(107));
        m.mark_disconnected();
        assert!(!m.connected);
        assert_eq!(m.error, None);
        assert!(m.toggle_frame(0, 1).is_none());
        assert!(m.brightness_frame(0, 10, 1).is_none());
        // the old companion's frames mean nothing now
        for old in [&b"H1P"[..], b"H1C\x01\x01\x01X", b"H1G\x01\x01X", b"H1U\x00", b"H1I\x00"] {
            assert_eq!(m.apply(old), Effect::Ignored);
        }
        assert!(!m.connected);
    }

    #[test]
    fn availability_marks_a_device_inactive_without_an_app_error() {
        let mut m = ten_slots();
        m.toggle_frame(0, 9).unwrap();
        // 8-byte state: slot, on, value, result, available
        assert_eq!(m.apply(b"H1S\x00\x00\x00\x00\x00"), Effect::Changed);
        assert!(!m.buttons[0].available);
        assert!(m.pending.is_none());
        assert_eq!(m.error, None);
        // HA reports the entity again
        assert_eq!(m.apply(b"H1S\x00\x01\x64\x00\x01"), Effect::Changed);
        assert!(m.buttons[0].available);
        // an availability byte other than 0/1 is rejected
        assert_eq!(m.apply(b"H1S\x01\x00\x00\x00\x02"), Effect::Ignored);
        assert!(m.buttons[1].available);
    }

    #[test]
    fn malformed_states_are_ignored_without_mutation() {
        let mut m = ten_slots();
        assert_eq!(m.apply(b"H1S\x0A\x01\x32\x00"), Effect::Ignored); // slot 10
        assert_eq!(m.apply(b"H1S\x00\x01\x65\x00"), Effect::Ignored); // 101 percent
        assert!(!m.buttons[0].on);
    }

    #[test]
    fn d3_round_trip_and_d2_migration() {
        let mut m = ten_slots();
        m.buttons[0].on = true;
        m.buttons[0].value = 65;
        m.buttons[7].on = true;
        m.buttons[7].value = 100;
        let mut data = [0u8; SAVE_LEN];
        let n = m.save(&mut data);
        let mut loaded = Model::new();
        loaded.load(&data[..n]);
        assert_eq!(loaded.buttons[0].label(), "Lamp");
        assert_eq!(loaded.buttons[0].value, 65);
        assert!(loaded.buttons[7].is_dimmer());
        assert_eq!(loaded.favorites, m.favorites);
        // the old five-slot blob migrates: toggles, one favorite, slots 5.. empty
        let mut old = [0u8; 4 + HALF * (3 + NAME_MAX + 1 + SECTION_MAX)];
        old[..2].copy_from_slice(b"D2");
        old[2] = HALF as u8;
        old[3] = 1;
        let p = 4;
        old[p] = 1; old[p + 1] = 4; old[p + 2] = 1;
        old[p + 3..p + 7].copy_from_slice(b"Desk");
        let mut mig = Model::new();
        mig.load(&old);
        assert!(mig.buttons[0].enabled && mig.buttons[0].on);
        assert_eq!(mig.buttons[0].value, 100);
        assert!(!mig.buttons[0].is_dimmer());
        assert_eq!(mig.favorites[0], 1);
        for i in HALF..MAX_BUTTONS { assert!(!mig.buttons[i].enabled); }
    }
}
