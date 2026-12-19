//! What the screen shows and what a turn, a press or the phone changes. No watch calls here: host-tested.

use cmf_wp2_app::accent::{COLORS, FOLLOW_FACE, STOCK, Setting, Source};

/// Choices on the crown: Follow face, then every color.
pub const CHOICES: usize = COLORS.len() + 1;
/// The longest phone value kept to tell a new one from the last.
pub const PHONE_MAX: usize = 24;
/// Save blob: version, the phone value last applied (length, bytes).
pub const BLOB_MAX: usize = 2 + PHONE_MAX;
const VERSION: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    /// The choice under the crown.
    pub at: u8,
    /// What the watch has now (the loader's answer).
    pub now: Setting,
    /// The phone's value that was last applied, so a phone value is applied once and a watch choice after it stays.
    phone: [u8; PHONE_MAX],
    phone_len: u8,
}

impl Model {
    pub fn new(now: Setting) -> Model {
        Model { at: now.choice.min(COLORS.len() as u8), now, phone: [0; PHONE_MAX], phone_len: 0 }
    }

    /// Crown: a step per detent, round the list both ways.
    pub fn turn(&mut self, delta: i32) {
        let n = CHOICES as i32;
        self.at = (i32::from(self.at) + delta).rem_euclid(n) as u8;
    }

    /// Name of the choice under the crown.
    pub fn name(&self) -> &'static str {
        name(self.at)
    }

    /// The color to preview: the face's for Follow face (the stock accent when nobody knows it).
    pub fn preview(&self) -> u16 {
        match self.at {
            FOLLOW_FACE if self.now.face_rgb != 0 => self.now.face_rgb,
            FOLLOW_FACE => STOCK,
            c => COLORS[usize::from(c) - 1].1,
        }
    }

    /// The choice under the crown is the one the watch has.
    pub fn current(&self) -> bool {
        self.at == self.now.choice
    }

    /// Following the face, and the face's color is not one the watch knows.
    pub fn face_unknown(&self) -> bool {
        self.at == FOLLOW_FACE && self.now.face_rgb == 0
    }

    /// A value from the phone (key `accent`). `Some(choice)` when it is new and names a choice; the caller sets it.
    /// A value seen before does nothing, so a later pick on the watch is kept.
    pub fn from_phone(&mut self, value: &[u8]) -> Option<u8> {
        let v = &value[..value.len().min(PHONE_MAX)];
        if v == &self.phone[..usize::from(self.phone_len)] {
            return None;
        }
        let choice = parse(v)?;
        self.phone[..v.len()].copy_from_slice(v);
        self.phone_len = v.len() as u8;
        self.at = choice;
        Some(choice)
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[0] = VERSION;
        out[1] = self.phone_len;
        let n = usize::from(self.phone_len);
        out[2..2 + n].copy_from_slice(&self.phone[..n]);
        2 + n
    }

    pub fn load(&mut self, blob: &[u8]) {
        if let [VERSION, n, rest @ ..] = blob {
            let n = usize::from(*n);
            if n <= PHONE_MAX && rest.len() >= n {
                self.phone[..n].copy_from_slice(&rest[..n]);
                self.phone_len = n as u8;
            }
        }
    }
}

pub fn name(choice: u8) -> &'static str {
    match choice {
        FOLLOW_FACE => "Follow face",
        c => COLORS.get(usize::from(c) - 1).map_or("", |c| c.0),
    }
}

/// A phone value: a color's name, "Follow face" or "face" (any case, spaces around ignored), or its number 0..=8.
pub fn parse(value: &[u8]) -> Option<u8> {
    let v = value.trim_ascii();
    if v.eq_ignore_ascii_case(b"follow face") || v.eq_ignore_ascii_case(b"face") {
        return Some(FOLLOW_FACE);
    }
    if let [d @ b'0'..=b'9'] = v {
        let n = d - b'0';
        return (usize::from(n) < CHOICES).then_some(n);
    }
    COLORS.iter().position(|c| c.0.as_bytes().eq_ignore_ascii_case(v)).map(|i| i as u8 + 1)
}

/// What the screen says under the name: whether it is the watch's choice, and where Follow face takes its color.
pub fn note(m: &Model) -> &'static str {
    match (m.current(), m.at, m.now.source) {
        (true, FOLLOW_FACE, Source::Stock) => "Set, face color unknown",
        (true, ..) => "Set",
        (false, FOLLOW_FACE, _) if m.face_unknown() => "Face color unknown",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(choice: u8, face_rgb: u16) -> Setting {
        let source = match (choice, face_rgb) {
            (0, 0) => Source::Stock,
            (0, _) => Source::Face,
            _ => Source::User,
        };
        Setting { choice, source, rgb: 0, count: 8, model: 1, face_color: 1, face_rgb }
    }

    #[test]
    fn turns_round_the_list() {
        let mut m = Model::new(setting(0, 0xF202));
        m.turn(-1);
        assert_eq!((m.at, m.name()), (8, "Pink"));
        m.turn(2);
        assert_eq!((m.at, m.name()), (1, "Orange"));
        m.turn(CHOICES as i32 * 3);
        assert_eq!(m.at, 1);
    }

    #[test]
    fn previews_the_face_or_the_color() {
        let mut m = Model::new(setting(0, 0xF202));
        assert_eq!((m.preview(), m.current(), note(&m)), (0xF202, true, "Set"));
        m.turn(5);
        assert_eq!((m.name(), m.preview(), m.current(), note(&m)), ("Teal", 0x267C, false, ""));
        let m = Model::new(setting(0, 0));
        assert_eq!((m.preview(), note(&m)), (STOCK, "Set, face color unknown"));
        let mut m = Model::new(setting(3, 0));
        assert_eq!((m.name(), note(&m)), ("Amber", "Set"));
        m.turn(-3);
        assert_eq!(note(&m), "Face color unknown");
    }

    #[test]
    fn reads_phone_values() {
        assert_eq!(parse(b"Teal"), Some(5));
        assert_eq!(parse(b"  violet\n"), Some(7));
        assert_eq!(parse(b"Follow Face"), Some(0));
        assert_eq!(parse(b"face"), Some(0));
        assert_eq!(parse(b"8"), Some(8));
        assert_eq!(parse(b"9"), None);
        assert_eq!(parse(b"Magenta"), None);
        assert_eq!(parse(b""), None);
    }

    #[test]
    fn a_phone_value_applies_once() {
        let mut m = Model::new(setting(0, 0));
        assert_eq!(m.from_phone(b"Blue"), Some(6));
        assert_eq!(m.at, 6);
        // the user picks on the watch; the same phone value again changes nothing
        m.at = 2;
        assert_eq!(m.from_phone(b"Blue"), None);
        assert_eq!(m.from_phone(b"Nonsense"), None);
        assert_eq!(m.from_phone(b"Green"), Some(4));
    }

    #[test]
    fn keeps_the_last_phone_value() {
        let mut m = Model::new(setting(0, 0));
        m.from_phone(b"Pink");
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new(setting(8, 0));
        back.load(&out[..n]);
        assert_eq!(back.from_phone(b"Pink"), None);
        // a damaged blob is ignored
        let mut fresh = Model::new(setting(0, 0));
        fresh.load(&[1, 200, 1]);
        assert_eq!(fresh.from_phone(b"Pink"), Some(8));
    }
}
