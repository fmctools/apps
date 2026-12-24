//! The cover pictures of the song list: the small mosaic the song the list has stopped on shows next to its name.
//! No `Api` and no LVGL in here, so `cargo test` runs it on the computer.
//!
//! Watch -> phone:
//!   `a` idx edge blocks wide          the list stopped on song `idx`: send its cover as a list of at most `blocks`
//!                                     rectangles on an `edge` x `edge` grid (the phone chooses them); `wide` 1 =
//!                                     a 16:9 cover may be sent as one instead
//! Phone -> watch (first byte = kind, 1..=128 bytes):
//!   `I` idx edge start(u16 LE) n total (x y w h colour(u16 LE))*
//!                                     rectangles `start..start+n` of song `idx`'s picture, of `total` in all. They are
//!                                     painted in this order, each over the ones before it, so a thin line can lie on a
//!                                     big flat area. x, y, w, h are in grid squares; the colour is RGB565.
//!                                     The picture is complete when all `total` rectangles are here.
//!                                     `edge` 0 = the phone has no cover for this song.
//!                                     `edge` `WIDE` = a 16:9 cover (podcast episodes), on a `WIDE_W` x `WIDE_H` grid.
//!
//! The pictures live in RAM only (the few songs last shown) and are never written to the watch's storage.

/// The grid the watch asks for, squares per side.
pub const EDGE: u8 = 44;
/// The biggest grid the picture takes; a bigger answer is ignored.
pub const MAX_EDGE: usize = 44;
/// The `edge` byte of a 16:9 picture, and its grid.
pub const WIDE: u8 = 0x80;
pub const WIDE_W: usize = 64;
pub const WIDE_H: usize = 36;
/// The last byte of the watch's request: it can draw 16:9 pictures.
pub const WIDE_OK: u8 = 1;
/// The most objects the app keeps alive (its own screen test holds it under this).
const OBJECTS: usize = 192;
/// Objects of a song list besides its rows and the cover's squares: the page and its bar, the Back arrow's pieces, the
/// texts of the rows near the centre (2 x 9), the cover's box and its 4 corners, and some room to spare.
const OTHERS: usize = 8 + 18 + 5 + 8;
/// A cover never takes more squares than this, so it is drawn quickly.
pub const MAX_BLOCKS: usize = 150;
/// How many songs' pictures stay in RAM (the last few shown), so scrolling back to one is instant.
pub const SLOTS: usize = 3;
/// A slot that holds no song.
const NO_SONG: u8 = 0xFF;
/// Bytes of one rectangle in an `I` message, and the bytes before the first one.
const RECT_BYTES: usize = 6;
const HEADER: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// never asked for (or pushed out by newer ones)
    Unknown,
    /// asked; the picture has not fully arrived
    Waiting,
    /// every rectangle is here
    Ready,
    /// the phone has no cover for this song
    NoCover,
}

#[derive(Clone, Copy)]
struct Rect {
    x: u8,
    y: u8,
    w: u8,
    h: u8,
    c: u16,
}

const NO_RECT: Rect = Rect { x: 0, y: 0, w: 0, h: 0, c: 0 };

#[derive(Clone, Copy)]
pub struct Pic {
    idx: u8,
    /// grid squares across (0 until the first piece arrives)
    pub edge: u8,
    /// grid squares down: the same as `edge`, or fewer for a 16:9 picture
    pub rows: u8,
    /// how many rectangles, from the first, have arrived
    have: u16,
    /// how many rectangles the picture has (0 until the first piece arrives)
    total: u16,
    no_cover: bool,
    r: [Rect; MAX_BLOCKS],
}

impl Pic {
    pub fn wide(&self) -> bool {
        self.rows < self.edge
    }

    const EMPTY: Pic = Pic { idx: NO_SONG, edge: 0, rows: 0, have: 0, total: 0, no_cover: false, r: [NO_RECT; MAX_BLOCKS] };

    pub fn status(&self) -> Status {
        if self.idx == NO_SONG {
            Status::Unknown
        } else if self.no_cover {
            Status::NoCover
        } else if self.edge > 0 && self.total > 0 && self.have == self.total {
            Status::Ready
        } else {
            Status::Waiting
        }
    }
}

pub struct Thumbs {
    slots: [Pic; SLOTS],
    next: usize,
}

impl Thumbs {
    pub const fn new() -> Thumbs {
        Thumbs { slots: [Pic::EMPTY; SLOTS], next: 0 }
    }

    /// Forgets every picture (another list is on the watch). Done in place: no second copy on the small stack.
    pub fn clear(&mut self) {
        for p in self.slots.iter_mut() {
            p.idx = NO_SONG;
            p.edge = 0;
            p.rows = 0;
            p.have = 0;
            p.total = 0;
            p.no_cover = false;
        }
        self.next = 0;
    }

    fn find(&self, idx: u8) -> Option<usize> {
        if idx == NO_SONG {
            return None;
        }
        self.slots.iter().position(|p| p.idx == idx)
    }

    pub fn status(&self, idx: u8) -> Status {
        match self.find(idx) {
            Some(i) => self.slots[i].status(),
            None => Status::Unknown,
        }
    }

    /// Drops what is held for song `idx` (a picture that stopped half-way is asked for afresh).
    pub fn forget(&mut self, idx: u8) {
        if let Some(i) = self.find(idx) {
            self.slots[i].idx = NO_SONG;
            self.slots[i].have = 0;
            self.slots[i].total = 0;
            self.slots[i].edge = 0;
            self.slots[i].rows = 0;
        }
    }

    /// The picture of song `idx`, once it is complete.
    pub fn ready(&self, idx: u8) -> Option<&Pic> {
        let i = self.find(idx)?;
        let p = &self.slots[i];
        if p.status() == Status::Ready { Some(p) } else { None }
    }

    /// Starts (or restarts) the picture of song `idx`: it keeps its slot, or takes the oldest one.
    pub fn begin(&mut self, idx: u8) {
        if idx == NO_SONG {
            return;
        }
        let i = match self.find(idx) {
            Some(i) => i,
            None => {
                let i = self.next;
                self.next = (self.next + 1) % SLOTS;
                i
            }
        };
        let p = &mut self.slots[i];
        p.idx = idx;
        p.edge = 0;
        p.rows = 0;
        p.have = 0;
        p.total = 0;
        p.no_cover = false;
    }

    /// Applies one `I` message. Returns the song whose picture just became complete (or turned out to have no cover).
    /// Anything that was not asked for, repeats a finished picture, leaves a gap or does not fit is ignored.
    pub fn apply(&mut self, m: &[u8]) -> Option<u8> {
        if m.len() < 3 || m[0] != b'I' {
            return None;
        }
        let idx = m[1];
        let edge = m[2] as usize;
        let i = self.find(idx)?;
        let p = &mut self.slots[i];
        if matches!(p.status(), Status::Ready | Status::NoCover) {
            return None;
        }
        if edge == 0 {
            p.no_cover = true;
            return Some(idx);
        }
        let (edge, rows) = if m[2] == WIDE {
            (WIDE_W, WIDE_H)
        } else if edge < 2 || edge > MAX_EDGE {
            return None;
        } else {
            (edge, edge)
        };
        if m.len() < HEADER {
            return None;
        }
        let start = u16::from_le_bytes([m[3], m[4]]) as usize;
        let n = m[5] as usize;
        let total = m[6] as usize;
        if total == 0 || total > MAX_BLOCKS || n == 0 || start + n > total || m.len() < HEADER + RECT_BYTES * n {
            return None;
        }
        if p.edge != 0 && (p.edge as usize != edge || p.rows as usize != rows || p.total as usize != total) {
            return None;
        }
        // pieces come in order; a piece sent twice (the phone resends its window) overlaps what is here, which is fine
        if start > p.have as usize {
            return None;
        }
        // every rectangle must lie inside the grid, or the whole piece is ignored
        for k in 0..n {
            let b = HEADER + RECT_BYTES * k;
            let (x, y, w, h) = (m[b] as usize, m[b + 1] as usize, m[b + 2] as usize, m[b + 3] as usize);
            if w == 0 || h == 0 || x + w > edge || y + h > rows {
                return None;
            }
        }
        p.edge = edge as u8;
        p.rows = rows as u8;
        p.total = total as u16;
        for k in 0..n {
            let b = HEADER + RECT_BYTES * k;
            p.r[start + k] = Rect { x: m[b], y: m[b + 1], w: m[b + 2], h: m[b + 3], c: u16::from_le_bytes([m[b + 4], m[b + 5]]) };
        }
        let end = start + n;
        if end > p.have as usize {
            p.have = end as u16;
        }
        if p.have == p.total { Some(idx) } else { None }
    }
}

/// How many squares a cover may take on a list of `rows` rows (songs, plus Back if it has one).
pub fn budget(rows: usize) -> usize {
    OBJECTS.saturating_sub(OTHERS + rows).clamp(1, MAX_BLOCKS)
}

/// How many squares `rects` draws for this picture.
pub fn count(p: &Pic) -> usize {
    p.have as usize
}

/// Where grid line `i` (0..=`n`) of a picture `side` pixels wide falls: always an even number, so every square has
/// an even size and sits on whole pixels. `side` must be even; the squares then fill it exactly.
pub fn line(i: usize, n: usize, side: usize) -> usize {
    (i * (side / 2) + n / 2) / n * 2
}

/// Calls `f(x, y, w, h, colour)` for the rectangles of the picture, in the order they are to be painted (each one over
/// the ones before it). Every rectangle is something the watch has to create.
pub fn rects<E>(
    p: &Pic,
    f: &mut dyn FnMut(usize, usize, usize, usize, u16) -> Result<(), E>,
) -> Result<(), E> {
    if p.edge == 0 {
        return Ok(());
    }
    for r in p.r[..p.have as usize].iter() {
        f(r.x as usize, r.y as usize, r.w as usize, r.h as usize, r.c)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `I` message: `rs` are the rectangles `start..` of a picture of `total` rectangles.
    fn chunk(idx: u8, edge: u8, total: u8, start: u16, rs: &[(u8, u8, u8, u8, u16)]) -> Vec<u8> {
        let [lo, hi] = start.to_le_bytes();
        let mut m = vec![b'I', idx, edge, lo, hi, rs.len() as u8, total];
        for &(x, y, w, h, c) in rs {
            m.extend_from_slice(&[x, y, w, h]);
            m.extend_from_slice(&c.to_le_bytes());
        }
        m
    }

    #[test]
    fn a_picture_arrives_in_two_pieces() {
        let mut t = Thumbs::new();
        t.begin(3);
        assert_eq!(t.status(3), Status::Waiting);
        let first = [(0, 0, 4, 4, 1), (1, 1, 2, 2, 2)];
        assert_eq!(t.apply(&chunk(3, 4, 3, 0, &first)), None);
        assert_eq!(t.status(3), Status::Waiting);
        // the same piece again (the phone resent its window) changes nothing
        assert_eq!(t.apply(&chunk(3, 4, 3, 0, &first)), None);
        assert_eq!(t.apply(&chunk(3, 4, 3, 2, &[(3, 3, 1, 1, 3)])), Some(3));
        assert_eq!(t.status(3), Status::Ready);
        assert_eq!(count(t.ready(3).unwrap()), 3);
    }

    #[test]
    fn strangers_gaps_and_no_cover() {
        let mut t = Thumbs::new();
        // never asked for: ignored
        assert_eq!(t.apply(&chunk(5, 4, 2, 0, &[(0, 0, 4, 4, 1)])), None);
        assert_eq!(t.status(5), Status::Unknown);
        t.begin(5);
        // rectangle 1.. before 0..1: a gap, ignored
        assert_eq!(t.apply(&chunk(5, 4, 3, 1, &[(0, 0, 4, 4, 1)])), None);
        // bigger than the buffers: ignored
        assert_eq!(t.apply(&chunk(5, 45, 2, 0, &[(0, 0, 4, 4, 1)])), None);
        // a rectangle that sticks out of the grid: ignored
        assert_eq!(t.apply(&chunk(5, 4, 2, 0, &[(2, 2, 3, 3, 1)])), None);
        assert_eq!(t.status(5), Status::Waiting);
        assert_eq!(t.apply(&[b'I', 5, 0]), Some(5));
        assert_eq!(t.status(5), Status::NoCover);
    }

    #[test]
    fn the_oldest_slot_is_reused_and_clear_forgets() {
        let mut t = Thumbs::new();
        for i in 0..4 {
            t.begin(i);
        }
        assert_eq!(t.status(0), Status::Unknown);
        assert_eq!(t.status(3), Status::Waiting);
        t.clear();
        assert_eq!(t.status(3), Status::Unknown);
    }

    #[test]
    fn a_full_size_picture_fits_in_small_messages() {
        let mut t = Thumbs::new();
        t.begin(2);
        let all: Vec<(u8, u8, u8, u8, u16)> =
            (0..MAX_BLOCKS).map(|i| ((i % 40) as u8, (i / 4 % 40) as u8, 4, 4, i as u16)).collect();
        let mut done = None;
        for (i, part) in all.chunks(18).enumerate() {
            let m = chunk(2, 44, MAX_BLOCKS as u8, (i * 18) as u16, part);
            assert!(m.len() <= 128);
            done = t.apply(&m);
        }
        assert_eq!(done, Some(2));
        assert_eq!(count(t.ready(2).unwrap()), MAX_BLOCKS);
    }

    #[test]
    fn grid_lines_fill_the_square_with_even_sizes() {
        assert_eq!((line(0, 44, 88), line(44, 44, 88)), (0, 88));
        for i in 0..44 {
            assert_eq!(line(i + 1, 44, 88) - line(i, 44, 88), 2);
        }
    }

    #[test]
    fn a_wide_picture_has_its_own_grid() {
        let mut t = Thumbs::new();
        t.begin(6);
        // below the 36th row: outside a 16:9 grid, ignored
        assert_eq!(t.apply(&chunk(6, WIDE, 1, 0, &[(0, 30, 4, 8, 1)])), None);
        assert_eq!(t.apply(&chunk(6, WIDE, 1, 0, &[(0, 0, 64, 36, 1)])), Some(6));
        let p = t.ready(6).unwrap();
        assert!(p.wide());
        assert_eq!((p.edge, p.rows), (64, 36));
        // a square one is not wide
        t.begin(7);
        t.apply(&chunk(7, 44, 1, 0, &[(0, 0, 44, 44, 1)]));
        assert!(!t.ready(7).unwrap().wide());
        // 128 x 72 pixels: every square is 2 x 2
        assert_eq!((line(1, WIDE_W, 128), line(WIDE_W, WIDE_W, 128)), (2, 128));
        assert_eq!((line(1, WIDE_H, 72), line(WIDE_H, WIDE_H, 72)), (2, 72));
    }

    #[test]
    fn the_budget_leaves_room_for_the_list() {
        assert_eq!(budget(3), MAX_BLOCKS);
        assert_eq!(budget(51), 102);
        // rows + everything else + the cover's squares stay under the limit
        for rows in 1..=51 {
            assert!(rows + OTHERS + budget(rows) <= OBJECTS);
        }
    }

    #[test]
    fn a_half_picture_can_be_forgotten_and_squares_counted() {
        let mut t = Thumbs::new();
        t.begin(4);
        t.apply(&chunk(4, 4, 2, 0, &[(0, 0, 4, 4, 1)]));
        t.forget(4);
        assert_eq!(t.status(4), Status::Unknown);
        t.begin(4);
        assert_eq!(t.apply(&chunk(4, 4, 1, 0, &[(0, 0, 4, 4, 1)])), Some(4));
        assert_eq!(count(t.ready(4).unwrap()), 1);
    }

    #[test]
    fn rects_come_back_in_painting_order() {
        let mut t = Thumbs::new();
        t.begin(1);
        let rs = [(0, 0, 4, 4, 7), (1, 1, 2, 2, 8), (0, 3, 4, 1, 9)];
        assert_eq!(t.apply(&chunk(1, 4, 3, 0, &rs)), Some(1));
        let p = t.ready(1).unwrap();
        let mut got = Vec::new();
        rects::<()>(p, &mut |x, y, w, h, c| {
            got.push((x as u8, y as u8, w as u8, h as u8, c));
            Ok(())
        })
        .unwrap();
        assert_eq!(got, rs.to_vec());
    }
}
