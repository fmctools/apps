//! Who is here, the lamp, the pets, what is kept and how the phone sends a resident.
//!
//! The Slumber Cafe app on the phone talks to this app directly. Every message starts with `SC1`:
//!
//! | From | Message | |
//! |---|---|---|
//! | phone | `P` `0` `id:u32` `tucked:u16` `n` `n * rgb` `name` | a resident comes along; `n` is 1-8 |
//! | phone | `P` `1`-`4` `row[12]:u64` | their three pictures of 16 x 16: one digit a pixel, 0 see-through, 1-8 a color |
//! | watch | `A` `part` | this part is here; after the last one `W` follows |
//! | phone | `H` `id:u32` | they go home |
//! | phone | `?` | who is here? |
//! | watch | `W` `id:u32` `tucked:u16` | who is here and how often they were tucked in: said when asked, when the app opens and when either changes |
//!
//! Numbers are little-endian, rows big-endian (the first digit is the left pixel). An `id` of all ones is nobody.

use cmf_wp2_ui::color::Rgb;

pub const PETS: u8 = 12;
/// From this many pets the eyes stay shut.
const DROWSY: u8 = 8;
/// How long a nap lasts while the app is open: then they wake and can be petted to sleep again.
pub const NAP_MS: u32 = 60_000;
pub const LAMP_FULL: u8 = 3;

const NAME: usize = 72;
const COLORS: usize = 8;
const ROWS: usize = 48;
const PART_ROWS: usize = 12;
const PARTS: u8 = 1 + (ROWS / PART_ROWS) as u8;
const NOBODY: u32 = u32::MAX;

const MAGIC: [u8; 4] = *b"SLC2";
/// Residents whose count is kept.
const KNOWN: usize = 16;
const COUNTS: usize = 5;
const GUEST: usize = COUNTS + KNOWN * 6;
pub const BLOB: usize = GUEST + ROWS * 8 + 4 + 1 + COLORS * 3 + 1 + NAME;

pub const STATUS: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Guest {
    pub id: u32,
    pub colors: [Rgb; COLORS],
    pub rows: [u64; ROWS],
    name: [u8; NAME],
    named: usize,
}

impl Guest {
    const EMPTY: Guest = Guest { id: NOBODY, colors: [Rgb(0, 0, 0); COLORS], rows: [0; ROWS], name: [0; NAME], named: 0 };

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.named]).unwrap_or("")
    }

    // `n`, the colors and the name
    fn look(&mut self, bytes: &[u8]) -> Option<()> {
        let (&n, rest) = bytes.split_first()?;
        let n = usize::from(n);
        if !(1..=COLORS).contains(&n) {
            return None;
        }
        let (colors, name) = rest.split_at_checked(3 * n)?;
        for (to, c) in self.colors.iter_mut().zip(colors.chunks_exact(3)) {
            *to = Rgb(c[0], c[1], c[2]);
        }
        let text = core::str::from_utf8(name).ok()?;
        if text.is_empty() || text.chars().any(char::is_control) {
            return None;
        }
        self.name.get_mut(..name.len())?.copy_from_slice(name);
        self.named = name.len();
        Some(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Got(u8),
    /// Say who is here; the room changed.
    Changed,
    /// Say who is here.
    Same,
}

pub struct Cafe {
    pub lamp: u8,
    pub guest: Option<Guest>,
    pub pets: u8,
    pub shut: bool,
    pub asleep: bool,
    /// Counts by resident, the latest first.
    known: [(u32, u16); KNOWN],
    coming: Guest,
    coming_tucked: u16,
    /// The part that comes next.
    part: u8,
}

impl Cafe {
    pub const fn new() -> Self {
        Cafe {
            lamp: LAMP_FULL,
            guest: None,
            pets: 0,
            shut: false,
            asleep: false,
            known: [(NOBODY, 0); KNOWN],
            coming: Guest::EMPTY,
            coming_tucked: 0,
            part: 0,
        }
    }

    pub fn tucked(&self) -> u16 {
        self.guest.map_or(0, |g| self.count(g.id))
    }

    fn count(&self, id: u32) -> u16 {
        self.known.iter().find(|k| k.0 == id).map_or(0, |k| k.1)
    }

    fn set_count(&mut self, id: u32, n: u16) {
        let at = self.known.iter().position(|k| k.0 == id).unwrap_or(KNOWN - 1);
        self.known[..=at].rotate_right(1);
        self.known[0] = (id, n);
    }

    /// Awake again after a nap; how often they were tucked in stays.
    pub fn wake(&mut self) {
        self.pets = 0;
        self.shut = false;
        self.asleep = false;
    }

    /// One pet; `true` when it was the one that put them to sleep.
    pub fn pet(&mut self) -> bool {
        let Some(guest) = self.guest else { return false };
        if self.asleep {
            return false;
        }
        self.pets += 1;
        self.shut = true;
        self.asleep = self.pets >= PETS;
        if self.asleep {
            self.set_count(guest.id, self.count(guest.id).saturating_add(1));
        }
        self.asleep
    }

    /// The purr is over: the eyes open again, unless they are half asleep.
    pub fn settle(&mut self) -> bool {
        let opens = self.settles();
        if opens {
            self.shut = false;
        }
        opens
    }

    pub fn settles(&self) -> bool {
        self.shut && !self.asleep && self.pets < DROWSY
    }

    pub fn turn_lamp(&mut self, steps: i32) -> bool {
        let next = (i32::from(self.lamp) + steps).clamp(0, i32::from(LAMP_FULL)) as u8;
        let changed = self.guest.is_some() && next != self.lamp;
        if changed {
            self.lamp = next;
        }
        changed
    }

    pub fn status(&self) -> [u8; STATUS] {
        let mut out = *b"SC1W\xFF\xFF\xFF\xFF\0\0";
        if let Some(guest) = &self.guest {
            out[4..8].copy_from_slice(&guest.id.to_le_bytes());
            out[8..].copy_from_slice(&self.count(guest.id).to_le_bytes());
        }
        out
    }

    /// One message from the phone.
    pub fn take(&mut self, m: &[u8]) -> Option<Answer> {
        let (kind, body) = m.strip_prefix(b"SC1")?.split_first()?;
        match kind {
            b'P' => {
                let (&part, body) = body.split_first()?;
                if part == 0 {
                    self.part = 0;
                    self.first(body)?;
                } else if part != self.part || !self.pictures(part, body) {
                    return None;
                }
                self.part = part + 1;
                if self.part < PARTS {
                    return Some(Answer::Got(part));
                }
                self.part = 0;
                self.arrive();
                Some(Answer::Changed)
            }
            b'H' => {
                let id = u32::from_le_bytes(body.try_into().ok()?);
                if self.guest.is_none_or(|g| g.id != id) {
                    return Some(Answer::Same);
                }
                self.guest = None;
                self.wake();
                Some(Answer::Changed)
            }
            b'?' => Some(Answer::Same),
            _ => None,
        }
    }

    fn first(&mut self, body: &[u8]) -> Option<()> {
        let (id, body) = body.split_first_chunk::<4>()?;
        let (tucked, body) = body.split_first_chunk::<2>()?;
        self.coming = Guest { id: u32::from_le_bytes(*id), ..Guest::EMPTY };
        self.coming_tucked = u16::from_le_bytes(*tucked);
        self.coming.look(body)?;
        (self.coming.id != NOBODY).then_some(())
    }

    fn pictures(&mut self, part: u8, body: &[u8]) -> bool {
        let first = usize::from(part - 1) * PART_ROWS;
        let good = body.len() == PART_ROWS * 8;
        if good {
            read_rows(&mut self.coming.rows[first..first + PART_ROWS], body);
        }
        good
    }

    fn arrive(&mut self) {
        let id = self.coming.id;
        // the same one in a new look goes on where they were
        if self.guest.is_none_or(|g| g.id != id) {
            self.wake();
        }
        self.guest = Some(self.coming);
        self.set_count(id, self.count(id).max(self.coming_tucked));
    }

    pub fn save(&self, out: &mut [u8; BLOB]) {
        out.fill(0);
        out[..4].copy_from_slice(&MAGIC);
        out[4] = self.lamp;
        for (to, (id, n)) in out[COUNTS..GUEST].chunks_exact_mut(6).zip(self.known) {
            to[..4].copy_from_slice(&id.to_le_bytes());
            to[4..].copy_from_slice(&n.to_le_bytes());
        }
        let guest = self.guest.as_ref().unwrap_or(&Guest::EMPTY);
        let (rows, rest) = out[GUEST..].split_at_mut(ROWS * 8);
        for (to, row) in rows.chunks_exact_mut(8).zip(guest.rows) {
            to.copy_from_slice(&row.to_be_bytes());
        }
        rest[..4].copy_from_slice(&guest.id.to_le_bytes());
        rest[4] = guest.named as u8;
        rest[5] = COLORS as u8;
        for (to, c) in rest[6..].chunks_exact_mut(3).zip(guest.colors) {
            to.copy_from_slice(&[c.0, c.1, c.2]);
        }
        rest[6 + COLORS * 3..].copy_from_slice(&guest.name);
    }

    pub fn load(&mut self, blob: &[u8]) {
        if blob.len() != BLOB || blob[..4] != MAGIC {
            return;
        }
        self.lamp = blob[4].min(LAMP_FULL);
        for (to, from) in self.known.iter_mut().zip(blob[COUNTS..GUEST].chunks_exact(6)) {
            *to = (u32::from_le_bytes([from[0], from[1], from[2], from[3]]), u16::from_le_bytes([from[4], from[5]]));
        }
        let (rows, rest) = blob[GUEST..].split_at(ROWS * 8);
        let id = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]);
        let mut guest = Guest { id, ..Guest::EMPTY };
        read_rows(&mut guest.rows, rows);
        let end = (6 + COLORS * 3 + usize::from(rest[4])).min(rest.len());
        self.guest = guest.look(&rest[5..end]).filter(|_| id != NOBODY).map(|()| guest);
    }
}

fn read_rows(to: &mut [u64], from: &[u8]) {
    for (row, bytes) in to.iter_mut().zip(from.as_chunks::<8>().0) {
        *row = u64::from_be_bytes(*bytes);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn parts(id: u32, tucked: u16, name: &str) -> Vec<Vec<u8>> {
        let mut first = [b"SC1P\0", &id.to_le_bytes()[..], &tucked.to_le_bytes(), &[2, 26, 20, 35, 243, 230, 200]].concat();
        first.extend(name.as_bytes());
        let mut out = vec![first];
        for part in 1..PARTS {
            out.push([b"SC1P", &[part][..], &[0x12; PART_ROWS * 8]].concat());
        }
        out
    }

    pub fn visit(cafe: &mut Cafe, id: u32, tucked: u16, name: &str) {
        let parts = parts(id, tucked, name);
        for (n, part) in parts.iter().enumerate() {
            assert!(part.len() <= 128);
            let want = if n + 1 == parts.len() { Answer::Changed } else { Answer::Got(n as u8) };
            assert_eq!(cafe.take(part), Some(want));
        }
    }

    #[test]
    fn twelve_pets_to_sleep() {
        let mut c = Cafe::new();
        assert!(!c.pet() && c.pets == 0, "nobody to pet");
        visit(&mut c, 30, 0, "Biscuit");
        c.pet();
        assert!(c.settle() && !c.shut);
        for _ in 2..PETS {
            assert!(!c.pet());
        }
        assert!(!c.settle(), "half asleep, the eyes stay shut");
        assert!(c.pet());
        assert_eq!((c.asleep, c.tucked()), (true, 1));
        assert!(!c.pet());
        assert_eq!(c.status(), *b"SC1W\x1e\0\0\0\x01\0");
    }

    #[test]
    fn everyone_keeps_their_count() {
        let mut c = Cafe::new();
        visit(&mut c, 1, 5, "Biscuit");
        visit(&mut c, 2, 0, "Pickle");
        assert_eq!(c.tucked(), 0);
        visit(&mut c, 1, 3, "Biscuit");
        assert_eq!(c.tucked(), 5);
        assert_eq!(c.take(b"SC1?"), Some(Answer::Same));
        assert_eq!(c.take(b"SC1H\x02\0\0\0"), Some(Answer::Same));
        assert_eq!(c.take(b"SC1H\x01\0\0\0"), Some(Answer::Changed));
        assert_eq!((c.guest, c.status()), (None, *b"SC1W\xFF\xFF\xFF\xFF\0\0"));
        assert_eq!(c.count(1), 5);
        for id in 10..10 + KNOWN as u32 {
            visit(&mut c, id, 1, "Moss");
        }
        assert_eq!((c.count(1), c.count(10)), (0, 1), "the oldest gives way");
    }

    #[test]
    fn refuses_anything_else() {
        let good = parts(1, 0, "Biscuit");
        let mut c = Cafe::new();
        for m in [&b"SC1P\0"[..], b"SC1P", b"SC1H\x01", b"SC1X", b"R1A", b"", &good[1], &parts(1, 0, "")[0], &parts(1, 0, "a\nb")[0]] {
            assert_eq!(c.take(m), None, "{m:?}");
        }
        assert_eq!(c.take(&parts(1, 0, &"a".repeat(NAME + 1))[0]), None);
        assert_eq!(c.take(&parts(NOBODY, 0, "Biscuit")[0]), None);
        c.take(&good[0]);
        assert_eq!(c.take(&good[2]), None, "a part is missing");
        assert_eq!(c.take(&good[1][..50]), None);
        assert!(c.guest.is_none());
    }

    #[test]
    fn saved_and_loaded() {
        let mut blob = [0; BLOB];
        let mut c = Cafe::new();
        c.save(&mut blob);
        let mut d = Cafe::new();
        d.load(&blob);
        assert_eq!(d.guest, None);
        visit(&mut c, 30, 300, &"a".repeat(NAME));
        c.turn_lamp(-2);
        c.save(&mut blob);
        d.load(&blob);
        assert_eq!((d.lamp, d.guest, d.tucked()), (1, c.guest, 300));
        d = Cafe::new();
        d.load(&blob[1..]);
        assert_eq!(d.guest, None);
    }

    #[test]
    fn after_a_nap_they_can_be_tucked_in_again() {
        let mut c = Cafe::new();
        visit(&mut c, 30, 0, "Biscuit");
        for _ in 0..PETS {
            c.pet();
        }
        assert!(c.asleep && !c.pet(), "asleep: a pet does nothing");
        c.wake();
        assert!(!c.asleep && c.pets == 0);
        assert_eq!(c.tucked(), 1, "the count stays");
        for _ in 0..PETS - 1 {
            assert!(!c.pet());
        }
        assert!(c.pet());
        assert_eq!(c.tucked(), 2);
    }
}
