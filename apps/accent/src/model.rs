//! What the screen shows and what a turn, a press or the phone changes. No watch calls here: host-tested.

use cmf_wp2_app::accent::{COLORS, CUSTOM, FOLLOW_FACE, STOCK, Setting, Source, parse_hex, rgb565, rgb888};

/// Choices on the crown: Follow face, then every color, then Custom once the phone has set one.
pub const CHOICES: usize = COLORS.len() + 1;
pub const MOST: usize = CHOICES + 1;

/// What a phone value asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Follow face or a palette color.
    Choice(u8),
    /// The user's own color, RGB565.
    Rgb(u16),
}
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
    /// A new phone value, taken as applied only once the loader set it (`applied`): one an older loader refuses
    /// is tried again the next time the app opens.
    pending: [u8; PHONE_MAX],
    pending_len: u8,
}

impl Model {
    pub fn new(now: Setting) -> Model {
        let at = if now.choice == CUSTOM { CUSTOM } else { now.choice.min(COLORS.len() as u8) };
        Model { at, now, phone: [0; PHONE_MAX], phone_len: 0, pending: [0; PHONE_MAX], pending_len: 0 }
    }

    /// Stops on the crown: Custom only while the watch has a custom color saved.
    pub fn stops(&self) -> usize {
        if self.now.custom.is_some() { MOST } else { CHOICES }
    }

    /// The choice at stop `i`.
    pub fn choice(i: usize) -> u8 {
        if i == CHOICES { CUSTOM } else { i as u8 }
    }

    /// The stop of the choice under the crown.
    pub fn stop(&self) -> usize {
        if self.at == CUSTOM { CHOICES } else { usize::from(self.at) }
    }

    /// Crown: a step per detent, round the list both ways.
    pub fn turn(&mut self, delta: i32) {
        let n = self.stops() as i32;
        self.at = Model::choice((self.stop() as i32 + delta).rem_euclid(n) as usize);
    }

    /// Name of the choice under the crown.
    pub fn name(&self) -> &'static str {
        name(self.at)
    }

    /// The custom color as `#RRGGBB` when Custom is under the crown.
    pub fn hex(&self) -> Option<[u8; 7]> {
        let c = self.now.custom.filter(|_| self.at == CUSTOM)?;
        Some(hex(rgb888(c)))
    }

    /// The color to preview: the face's for Follow face (the stock accent when nobody knows it).
    pub fn preview(&self) -> u16 {
        match self.at {
            FOLLOW_FACE if self.now.face_rgb != 0 => self.now.face_rgb,
            FOLLOW_FACE => STOCK,
            CUSTOM => self.now.custom.unwrap_or(STOCK),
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

    /// A value from the phone (key `accent`). `Some(wish)` when it is new and names a choice or a color; the caller
    /// sets it and then calls `applied`. A value applied before does nothing, so a later pick on the watch is kept;
    /// the phone adds a pick number (`;N`) so the same color picked again is a new value.
    pub fn from_phone(&mut self, value: &[u8]) -> Option<Wish> {
        let v = &value[..value.len().min(PHONE_MAX)];
        if v == &self.phone[..usize::from(self.phone_len)] {
            return None;
        }
        let wish = parse(v)?;
        self.pending[..v.len()].copy_from_slice(v);
        self.pending_len = v.len() as u8;
        self.at = match wish {
            Wish::Choice(c) => c,
            Wish::Rgb(_) => CUSTOM,
        };
        Some(wish)
    }

    /// The loader set the phone's value: it is not applied again.
    pub fn applied(&mut self) {
        self.phone = self.pending;
        self.phone_len = self.pending_len;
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
        CUSTOM => "Custom",
        c => COLORS.get(usize::from(c) - 1).map_or("", |c| c.0),
    }
}

/// `#RRGGBB` in capitals.
pub fn hex(rgb: u32) -> [u8; 7] {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = *b"#000000";
    for i in 0..6 {
        out[6 - i] = DIGITS[(rgb >> (4 * i) & 0xF) as usize];
    }
    out
}

/// A phone value: a color's name, "Follow face" or "face" (any case, spaces around ignored), its number 0..=8, or
/// a hex color: `#22CFE0`, `#2CE`, or six digits without the `#`; then, from FMC Companion, `;` and a pick number.
pub fn parse(value: &[u8]) -> Option<Wish> {
    let v = value.split(|&b| b == b';').next().unwrap_or(value).trim_ascii();
    if v.eq_ignore_ascii_case(b"follow face") || v.eq_ignore_ascii_case(b"face") {
        return Some(Wish::Choice(FOLLOW_FACE));
    }
    if let [d @ b'0'..=b'9'] = v {
        let n = d - b'0';
        return (usize::from(n) < CHOICES).then_some(Wish::Choice(n));
    }
    if let Some(i) = COLORS.iter().position(|c| c.0.as_bytes().eq_ignore_ascii_case(v)) {
        return Some(Wish::Choice(i as u8 + 1));
    }
    // a bare hex value has all six digits, so a name or a number never reads as one
    if v.first() == Some(&b'#') || v.len() == 6 {
        let rgb = parse_hex(core::str::from_utf8(v).ok()?)?;
        return Some(Wish::Rgb(rgb565(rgb)));
    }
    None
}

/// What the screen says under the name: whether it is the watch's choice, where Follow face takes its color, and
/// how to set the one shown or leave without setting it.
pub fn note(m: &Model) -> &'static str {
    match (m.current(), m.at, m.now.source) {
        (true, FOLLOW_FACE, Source::Stock) => "Set, face color unknown",
        (true, ..) => "Set. Swipe right to leave",
        (false, FOLLOW_FACE, _) if m.face_unknown() => "Face unknown. Press to set",
        _ => "Press to set, swipe to leave",
    }
}

/// What FMC Companion shows as the watch's setting (key `on-watch`): the choice's name or the custom color as
/// `#RRGGBB`, then `;older-loader` when the loader refused a custom color from the phone. Its length.
pub fn on_watch(now: &Setting, refused: bool, out: &mut [u8; 32]) -> usize {
    let hex_text;
    let what: &[u8] = match (now.choice, now.custom) {
        (CUSTOM, Some(c)) => {
            hex_text = hex(rgb888(c));
            &hex_text
        }
        (c, _) => name(c).as_bytes(),
    };
    let tail: &[u8] = if refused { b";older-loader" } else { b"" };
    out[..what.len()].copy_from_slice(what);
    out[what.len()..what.len() + tail.len()].copy_from_slice(tail);
    what.len() + tail.len()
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
        Setting { choice, source, rgb: 0, count: 8, model: 1, face_color: 1, face_rgb, custom: None }
    }

    #[test]
    fn custom_joins_the_crown_once_saved() {
        let mut m = Model::new(setting(8, 0));
        m.turn(1);
        assert_eq!(m.at, FOLLOW_FACE);
        let mut own = setting(CUSTOM, 0);
        own.custom = Some(0x8010);
        let mut m = Model::new(own);
        assert_eq!((m.at, m.name(), m.preview(), m.current()), (CUSTOM, "Custom", 0x8010, true));
        assert_eq!(&m.hex().unwrap(), b"#840084");
        m.turn(1);
        assert_eq!((m.at, m.hex()), (FOLLOW_FACE, None));
        m.turn(-2);
        assert_eq!(m.at, 8);
        m.turn(1);
        assert_eq!(m.at, CUSTOM);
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
        assert_eq!((m.preview(), m.current(), note(&m)), (0xF202, true, "Set. Swipe right to leave"));
        m.turn(5);
        assert_eq!((m.name(), m.preview(), m.current(), note(&m)), ("Teal", 0x267C, false, "Press to set, swipe to leave"));
        let m = Model::new(setting(0, 0));
        assert_eq!((m.preview(), note(&m)), (STOCK, "Set, face color unknown"));
        let mut m = Model::new(setting(3, 0));
        assert_eq!((m.name(), note(&m)), ("Amber", "Set. Swipe right to leave"));
        m.turn(-3);
        assert_eq!(note(&m), "Face unknown. Press to set");
    }

    #[test]
    fn reads_phone_values() {
        use Wish::*;
        assert_eq!(parse(b"Teal"), Some(Choice(5)));
        assert_eq!(parse(b"  violet\n"), Some(Choice(7)));
        assert_eq!(parse(b"Follow Face"), Some(Choice(0)));
        assert_eq!(parse(b"face"), Some(Choice(0)));
        assert_eq!(parse(b"8"), Some(Choice(8)));
        assert_eq!(parse(b"9"), None);
        assert_eq!(parse(b"Magenta"), None);
        assert_eq!(parse(b""), None);
        assert_eq!(parse(b"#22CFE0"), Some(Rgb(0x267C)));
        assert_eq!(parse(b"22cfe0"), Some(Rgb(0x267C)));
        assert_eq!(parse(b"#FFF"), Some(Rgb(0xFFFF)));
        assert_eq!(parse(b"#12345"), None);
        assert_eq!(parse(b"123"), None);
        assert_eq!(parse(b"Violet!"), None);
        // FMC Companion's pick number
        assert_eq!(parse(b"Teal;12"), Some(Choice(5)));
        assert_eq!(parse(b"#22CFE0;3"), Some(Rgb(0x267C)));
        assert_eq!(parse(b";4"), None);
        assert_eq!(&hex(0x22CFE0), b"#22CFE0");
    }

    #[test]
    fn a_phone_value_applies_once() {
        let mut m = Model::new(setting(0, 0));
        assert_eq!(m.from_phone(b"Blue"), Some(Wish::Choice(6)));
        assert_eq!(m.at, 6);
        m.applied();
        // the user picks on the watch; the same phone value again changes nothing
        m.at = 2;
        assert_eq!(m.from_phone(b"Blue"), None);
        assert_eq!(m.from_phone(b"Nonsense"), None);
        assert_eq!(m.from_phone(b"Green"), Some(Wish::Choice(4)));
        assert_eq!(m.from_phone(b"#800080"), Some(Wish::Rgb(0x8010)));
        assert_eq!(m.at, CUSTOM);
    }

    #[test]
    fn the_same_color_picked_again_on_the_phone_applies() {
        let mut m = Model::new(setting(0, 0));
        assert_eq!(m.from_phone(b"Teal;1"), Some(Wish::Choice(5)));
        m.applied();
        m.at = 2; // then Amber on the watch
        assert_eq!(m.from_phone(b"Teal;1"), None);
        assert_eq!(m.from_phone(b"Teal;2"), Some(Wish::Choice(5)));
    }

    #[test]
    fn a_refused_custom_color_is_tried_again() {
        let mut m = Model::new(setting(0, 0));
        assert_eq!(m.from_phone(b"#800080;1"), Some(Wish::Rgb(0x8010)));
        // the loader refused it: not applied, so the next open asks again
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut next = Model::new(setting(0, 0));
        next.load(&out[..n]);
        assert_eq!(next.from_phone(b"#800080;1"), Some(Wish::Rgb(0x8010)));
    }

    #[test]
    fn tells_the_phone_what_the_watch_has() {
        let mut out = [0u8; 32];
        let n = on_watch(&setting(5, 0), false, &mut out);
        assert_eq!(&out[..n], b"Teal");
        let n = on_watch(&setting(0, 0), true, &mut out);
        assert_eq!(&out[..n], b"Follow face;older-loader");
        let mut own = setting(CUSTOM, 0);
        own.custom = Some(0x8010);
        let n = on_watch(&own, false, &mut out);
        assert_eq!(&out[..n], b"#840084");
    }

    #[test]
    fn keeps_the_last_phone_value() {
        let mut m = Model::new(setting(0, 0));
        m.from_phone(b"Pink");
        m.applied();
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new(setting(8, 0));
        back.load(&out[..n]);
        assert_eq!(back.from_phone(b"Pink"), None);
        // a damaged blob is ignored
        let mut fresh = Model::new(setting(0, 0));
        fresh.load(&[1, 200, 1]);
        assert_eq!(fresh.from_phone(b"Pink"), Some(Wish::Choice(8)));
    }
}
