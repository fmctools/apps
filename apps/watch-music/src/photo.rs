//! Cover pictures as real images: compressed by the phone to well under a kilobyte, unpacked on the watch into one
//! pixel buffer that an LVGL image object draws. No `Api` and no LVGL in here, so `cargo test` runs it on the
//! computer.
//!
//! Watch -> phone: `a` idx 44 150 1 `OK`, the list stopped on song `idx`: send its cover. (The middle bytes are what
//! an older phone app needs to read the request; `OK` asks for a real picture.)
//! Phone -> watch (1..=128 bytes):
//!
//!   `P` idx kind q(u16 LE) offset(u16 LE) total(u16 LE) bytes*
//!       bytes `offset..` of song `idx`'s picture, `total` bytes in all, sent in order. `kind` 0 = square
//!       (`SQUARE` x `SQUARE`), 1 = 16:9 (`WIDE_W` x `WIDE_H`). `q` is the quantiser. `total` 0 = no cover.
//!
//! The bytes are one stream of an adaptive binary range coder (as in LZMA) over 8 x 8 cosine-transform blocks of
//! Y, Cb, Cr (colour at half size), in groups of 16 x 16 pixels, row by row. First come the averages of all blocks
//! (enough for a soft preview after about the first message), then each group's detail, so the picture sharpens from
//! the top while the rest is still on its way. The phone's encoder (PhotoCodec.kt) mirrors this file exactly.

/// The watch's request for the cover of song `idx`.
pub fn request(idx: u8) -> [u8; 6] {
    [b'a', idx, 44, 150, 1, 1]
}

/// Where a song's picture stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// never asked for (or pushed out by newer ones)
    Unknown,
    /// asked; the picture has not fully arrived
    Waiting,
    /// all of it is here
    Ready,
    /// the phone has no cover for this song
    NoCover,
}
pub const SQUARE: usize = 88;
pub const WIDE_W: usize = 128;
pub const WIDE_H: usize = 72;
/// The pixel buffer holds the larger of the two.
pub const PIXELS: usize = WIDE_W * WIDE_H;
/// The longest picture accepted.
pub const MAX_BYTES: usize = 840;
/// How many songs' pictures stay in RAM, so scrolling back to one is instant.
pub const SLOTS: usize = 6;
const HEADER: usize = 9;
const NONE: u8 = 0xFF;
/// Blocks of the larger picture (padded to whole groups of 16 x 16): 8 x 5 groups of 6.
const MAX_BLOCKS: usize = 240;

#[derive(Clone, Copy)]
struct Slot {
    idx: u8,
    wide: bool,
    no_cover: bool,
    q: u16,
    have: u16,
    total: u16,
    data: [u8; MAX_BYTES],
}

const EMPTY: Slot = Slot { idx: NONE, wide: false, no_cover: false, q: 0, have: 0, total: 0, data: [0; MAX_BYTES] };

pub struct Photos {
    slots: [Slot; SLOTS],
    next: usize,
}

pub fn size(wide: bool) -> (usize, usize) {
    if wide { (WIDE_W, WIDE_H) } else { (SQUARE, SQUARE) }
}

/// What is held of one picture.
pub struct Held<'a> {
    pub wide: bool,
    pub q: u16,
    pub data: &'a [u8],
}

impl Photos {
    pub const fn new() -> Photos {
        Photos { slots: [EMPTY; SLOTS], next: 0 }
    }

    /// Forgets every picture (another list is on the watch). Done in place: no second copy on the small stack.
    pub fn clear(&mut self) {
        for s in self.slots.iter_mut() {
            reset(s, NONE);
        }
        self.next = 0;
    }

    fn find(&self, idx: u8) -> Option<usize> {
        if idx == NONE {
            return None;
        }
        self.slots.iter().position(|s| s.idx == idx)
    }

    /// Song `idx` is asked for: it keeps its slot (and what has arrived), or takes the oldest one.
    pub fn begin(&mut self, idx: u8) {
        if idx == NONE || self.find(idx).is_some() {
            return;
        }
        let i = self.next;
        self.next = (self.next + 1) % SLOTS;
        reset(&mut self.slots[i], idx);
    }

    pub fn status(&self, idx: u8) -> Status {
        match self.find(idx).map(|i| &self.slots[i]) {
            None => Status::Unknown,
            Some(s) if s.no_cover => Status::NoCover,
            Some(s) if s.total != 0 && s.have == s.total => Status::Ready,
            Some(_) => Status::Waiting,
        }
    }

    /// The bytes of song `idx`'s picture so far, if any.
    pub fn held(&self, idx: u8) -> Option<Held<'_>> {
        let s = &self.slots[self.find(idx)?];
        if s.have == 0 {
            return None;
        }
        Some(Held { wide: s.wide, q: s.q, data: &s.data[..s.have as usize] })
    }

    /// Applies one `P` message; true when it added something. Anything unasked, out of order or malformed is ignored.
    pub fn apply(&mut self, m: &[u8]) -> bool {
        if m.len() < HEADER || m[0] != b'P' || m[2] > 1 {
            return false;
        }
        let Some(i) = self.find(m[1]) else { return false };
        let wide = m[2] == 1;
        let q = u16::from_le_bytes([m[3], m[4]]);
        let at = u16::from_le_bytes([m[5], m[6]]) as usize;
        let total = u16::from_le_bytes([m[7], m[8]]) as usize;
        let bytes = &m[HEADER..];
        let s = &mut self.slots[i];
        if total == 0 {
            reset(s, m[1]);
            s.no_cover = true;
            return true;
        }
        if q == 0 || q > 2048 || total > MAX_BYTES || bytes.is_empty() || at + bytes.len() > total {
            return false;
        }
        if s.total as usize != total || s.q != q || s.wide != wide {
            // another picture than the half held (the cover changed): only its first piece starts it
            if at != 0 {
                return false;
            }
            reset(s, m[1]);
            s.wide = wide;
            s.q = q;
            s.total = total as u16;
        }
        let have = s.have as usize;
        // pieces come in order; one sent again overlaps what is here and adds nothing
        if at > have || at + bytes.len() <= have {
            return false;
        }
        s.data[at..at + bytes.len()].copy_from_slice(bytes);
        s.have = (at + bytes.len()) as u16;
        true
    }
}

fn reset(s: &mut Slot, idx: u8) {
    s.idx = idx;
    s.wide = false;
    s.no_cover = false;
    s.q = 0;
    s.have = 0;
    s.total = 0;
}

// ---- unpacking --------------------------------------------------------------------------------------------------

/// The cosine basis, 12 bits: `BASIS[u][x]`.
const BASIS: [[i32; 8]; 8] = [
    [1448, 1448, 1448, 1448, 1448, 1448, 1448, 1448],
    [2009, 1703, 1138, 400, -400, -1138, -1703, -2009],
    [1892, 784, -784, -1892, -1892, -784, 784, 1892],
    [1703, -400, -2009, -1138, 1138, 2009, 400, -1703],
    [1448, -1448, -1448, 1448, 1448, -1448, -1448, 1448],
    [1138, -2009, 400, 1703, -1703, -400, 2009, -1138],
    [784, -1892, 1892, -784, -784, 1892, -1892, 784],
    [400, -1138, 1703, -2009, 2009, -1703, 1138, -400],
];
/// The order of a block's coefficients, from coarse to fine (row * 8 + column).
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61,
    54, 47, 55, 62, 63,
];
const BAYER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
const HALF: u16 = 1024;
const LEVEL_MAX: i32 = 2047;

/// Which group of coefficient positions shares the "bigger than one" odds.
fn band(p: usize) -> usize {
    match p {
        0..=2 => 0,
        3..=5 => 1,
        6..=9 => 2,
        10..=14 => 3,
        15..=21 => 4,
        22..=35 => 5,
        _ => 6,
    }
}

/// Working memory of the unpacker, kept off the watch's small stack.
pub struct Work {
    /// the average of every block (the preview, and each block's prediction)
    dc: [i16; MAX_BLOCKS],
    // the odds
    dc_zero: [u16; 2],
    dc_mag: [u16; 24],
    more: [u16; 128],
    nonzero: [u16; 128],
    one: [u16; 14],
    mag: [u16; 24],
    block: [i32; 64],
    pixels: [u8; 6 * 64],
}

impl Work {
    pub const fn new() -> Work {
        Work {
            dc: [0; MAX_BLOCKS],
            dc_zero: [HALF; 2],
            dc_mag: [HALF; 24],
            more: [HALF; 128],
            nonzero: [HALF; 128],
            one: [HALF; 14],
            mag: [HALF; 24],
            block: [0; 64],
            pixels: [0; 6 * 64],
        }
    }

    fn start(&mut self) {
        self.dc_zero = [HALF; 2];
        self.dc_mag = [HALF; 24];
        self.more = [HALF; 128];
        self.nonzero = [HALF; 128];
        self.one = [HALF; 14];
        self.mag = [HALF; 24];
    }
}

struct Coder<'a> {
    data: &'a [u8],
    at: usize,
    range: u32,
    code: u32,
}

impl<'a> Coder<'a> {
    fn new(data: &'a [u8]) -> Coder<'a> {
        let mut c = Coder { data, at: 0, range: u32::MAX, code: 0 };
        for _ in 0..4 {
            c.code = (c.code << 8) | c.byte();
        }
        c
    }

    fn byte(&mut self) -> u32 {
        let v = self.data.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        v as u32
    }

    /// Everything read so far had really arrived.
    fn whole(&self) -> bool {
        self.at <= self.data.len()
    }

    fn refill(&mut self) {
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.code = (self.code << 8) | self.byte();
        }
    }

    fn bit(&mut self, p: &mut u16) -> bool {
        let bound = (self.range >> 11) * *p as u32;
        let one = self.code >= bound;
        if one {
            self.code -= bound;
            self.range -= bound;
            *p -= *p >> 4;
        } else {
            self.range = bound;
            *p += (2048 - *p) >> 4;
        }
        self.refill();
        one
    }

    fn flat(&mut self) -> bool {
        self.range >>= 1;
        let one = self.code >= self.range;
        if one {
            self.code -= self.range;
        }
        self.refill();
        one
    }

    /// A number from 0 up: its length in ones (with odds), then its bits.
    fn number(&mut self, p: &mut [u16]) -> i32 {
        let mut n = 0;
        while n < 12 && self.bit(&mut p[n.min(11)]) {
            n += 1;
        }
        let mut v = 1i32;
        for _ in 0..n {
            v = (v << 1) | self.flat() as i32;
        }
        v - 1
    }
}

fn step(q: i32, chroma: bool, f: usize) -> i32 {
    let w = match (f, chroma) {
        (0, false) => 10,
        (0, true) => 12,
        (f, false) => 16 + 3 * f as i32,
        (f, true) => 14 + 4 * f as i32,
    };
    ((q * w + 8) / 16).max(1)
}

/// The level around the block's average, predicted from its neighbours left and above.
fn predict(left: Option<i32>, top: Option<i32>, corner: i32) -> i32 {
    match (left, top) {
        (None, None) => 0,
        (Some(l), None) => l,
        (None, Some(t)) => t,
        (Some(l), Some(t)) => {
            let (hi, lo) = (l.max(t), l.min(t));
            if corner >= hi { lo } else if corner <= lo { hi } else { l + t - corner }
        }
    }
}

/// Where each plane's averages sit in `Work::dc`: (first, blocks across). Y has 2 x 2 blocks per group.
fn plane(c: usize, groups: (usize, usize)) -> (usize, usize) {
    let (gw, gh) = groups;
    match c {
        0 => (0, 2 * gw),
        1 => (4 * gw * gh, gw),
        _ => (5 * gw * gh, gw),
    }
}

/// The six blocks of one group: (plane, column, row) of each.
fn group_blocks(gx: usize, gy: usize) -> [(usize, usize, usize); 6] {
    [
        (0, 2 * gx, 2 * gy), (0, 2 * gx + 1, 2 * gy), (0, 2 * gx, 2 * gy + 1), (0, 2 * gx + 1, 2 * gy + 1),
        (1, gx, gy), (2, gx, gy),
    ]
}

/// RGB565 of one pixel, with a fine fixed grain that hides the steps between the screen's colours.
fn pack(x: usize, y: usize, luma: i32, cb: i32, cr: i32) -> u16 {
    let (cb, cr) = (cb - 128, cr - 128);
    let r = luma + ((91881 * cr + 32768) >> 16);
    let g = luma - ((22554 * cb + 46802 * cr + 32768) >> 16);
    let b = luma + ((116130 * cb + 32768) >> 16);
    let t = BAYER[y & 3][x & 3];
    let r = (r + (t >> 1) - 4).clamp(0, 255) >> 3;
    let g = (g + (t >> 2) - 2).clamp(0, 255) >> 2;
    let b = (b + (t >> 1) - 4).clamp(0, 255) >> 3;
    ((r << 11) | (g << 5) | b) as u16
}

/// The soft preview: every pixel a smooth mix of the four block averages around it.
fn preview(w: &Work, q: i32, wide: bool, px: &mut [u16]) {
    let (width, height) = size(wide);
    let groups = (width.div_ceil(16), height.div_ceil(16));
    let value = |c: usize, i: usize| {
        let st = step(q, c > 0, 0);
        (((w.dc[i] as i32 * st + 4) >> 3) + 128).clamp(0, 255)
    };
    // `at` is a position in units of 1/`unit` of a block, from the first block's centre
    let mix = |c: usize, at_x: i32, at_y: i32, unit: i32| {
        let (first, across) = plane(c, groups);
        let down = if c == 0 { 2 * groups.1 } else { groups.1 };
        let split = |at: i32, n: usize| {
            let at = at.clamp(0, (n as i32 - 1) * unit);
            let i = (at / unit) as usize;
            (i, (i + 1).min(n - 1), at % unit)
        };
        let (x0, x1, fx) = split(at_x, across);
        let (y0, y1, fy) = split(at_y, down);
        let row = |y: usize| value(c, first + y * across + x0) * (unit - fx) + value(c, first + y * across + x1) * fx;
        (row(y0) * (unit - fy) + row(y1) * fy + unit * unit / 2) / (unit * unit)
    };
    for y in 0..height {
        for x in 0..width {
            let (lx, ly) = (2 * x as i32 - 7, 2 * y as i32 - 7);
            let (cx, cy) = (2 * x as i32 - 15, 2 * y as i32 - 15);
            px[y * width + x] = pack(x, y, mix(0, lx, ly, 16), mix(1, cx, cy, 32), mix(2, cx, cy, 32));
        }
    }
}

/// One block's levels in `w.block` to 8 x 8 pixels at `w.pixels[at..]`.
fn transform(w: &mut Work, at: usize) {
    let mut t = [0i32; 64];
    for x in 0..8 {
        for v in 0..8 {
            let mut sum = 0i32;
            for u in 0..8 {
                sum = sum.wrapping_add(BASIS[u][x].wrapping_mul(w.block[u * 8 + v]));
            }
            t[x * 8 + v] = (sum.wrapping_add(64) >> 7).clamp(-100_000, 100_000);
        }
    }
    for x in 0..8 {
        for y in 0..8 {
            let mut sum = 0i32;
            for v in 0..8 {
                sum = sum.wrapping_add(t[x * 8 + v].wrapping_mul(BASIS[v][y]));
            }
            w.pixels[at + x * 8 + y] = ((sum.wrapping_add(1 << 16) >> 17) + 128).clamp(0, 255) as u8;
        }
    }
}

/// Draws group (`gx`, `gy`) from `w.pixels` into the picture.
fn paint(w: &Work, gx: usize, gy: usize, wide: bool, px: &mut [u16]) {
    let (width, height) = size(wide);
    // the colour between four half-size samples, in quarters
    let colour = |at: usize, x: usize, y: usize| {
        let split = |v: usize| {
            let p = (2 * v as i32 - 1).clamp(0, 28) as usize;
            (p / 4, (p / 4 + 1).min(7), (p % 4) as i32)
        };
        let (x0, x1, fx) = split(x);
        let (y0, y1, fy) = split(y);
        let row = |r: usize| w.pixels[at + r * 8 + x0] as i32 * (4 - fx) + w.pixels[at + r * 8 + x1] as i32 * fx;
        (row(y0) * (4 - fy) + row(y1) * fy + 8) / 16
    };
    for y in 0..16 {
        let py = gy * 16 + y;
        if py >= height {
            break;
        }
        for x in 0..16 {
            let px_x = gx * 16 + x;
            if px_x >= width {
                break;
            }
            let luma = w.pixels[(y / 8 * 2 + x / 8) * 64 + (y % 8) * 8 + x % 8] as i32;
            px[py * width + px_x] = pack(px_x, py, luma, colour(4 * 64, x, y), colour(5 * 64, x, y));
        }
    }
}

/// How far a picture has been drawn: whole groups of 16 x 16 pixels, from the top left.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Drawn {
    pub groups: usize,
    pub all: bool,
}

/// Unpacks what has arrived of a picture into `px` (`size(wide)`, row by row). `None` while not even the preview is
/// there. With `done` 0 the preview is drawn first; with the groups already on show, only the later ones are written,
/// so a picture on the screen never goes back to the blur.
pub fn draw(w: &mut Work, wide: bool, q: u16, data: &[u8], done: usize, px: &mut [u16]) -> Option<Drawn> {
    let (width, height) = size(wide);
    let groups = (width.div_ceil(16), height.div_ceil(16));
    let q = q as i32;
    if px.len() < width * height {
        return None;
    }
    w.start();
    let mut c = Coder::new(data);
    for gy in 0..groups.1 {
        for gx in 0..groups.0 {
            for (p, x, y) in group_blocks(gx, gy) {
                let k = (p > 0) as usize;
                let (first, across) = plane(p, groups);
                let at = first + y * across + x;
                let mut diff = 0;
                if c.bit(&mut w.dc_zero[k]) {
                    let negative = c.flat();
                    diff = c.number(&mut w.dc_mag[k * 12..k * 12 + 12]) + 1;
                    if negative {
                        diff = -diff;
                    }
                }
                let left = (x > 0).then(|| w.dc[at - 1] as i32);
                let top = (y > 0).then(|| w.dc[at - across] as i32);
                let corner = if x > 0 && y > 0 { w.dc[at - across - 1] as i32 } else { 0 };
                w.dc[at] = (predict(left, top, corner) + diff).clamp(-LEVEL_MAX, LEVEL_MAX) as i16;
            }
        }
    }
    if !c.whole() {
        return None;
    }
    if done == 0 {
        preview(w, q, wide, px);
    }
    let mut count = 0;
    for gy in 0..groups.1 {
        for gx in 0..groups.0 {
            for (n, (p, x, y)) in group_blocks(gx, gy).into_iter().enumerate() {
                let k = (p > 0) as usize;
                let (first, across) = plane(p, groups);
                w.block = [0; 64];
                w.block[0] = w.dc[first + y * across + x] as i32 * step(q, p > 0, 0);
                let mut i = 1;
                let mut ask = true;
                while i < 64 {
                    if ask && !c.bit(&mut w.more[k * 64 + i]) {
                        break;
                    }
                    // the last place needs no "is it zero": something was promised, so it is there
                    if i < 63 && !c.bit(&mut w.nonzero[k * 64 + i]) {
                        i += 1;
                        ask = false;
                        continue;
                    }
                    let negative = c.flat();
                    let mut v = 1;
                    if c.bit(&mut w.one[k * 7 + band(i)]) {
                        v = (c.number(&mut w.mag[k * 12..k * 12 + 12]) + 2).min(LEVEL_MAX);
                    }
                    if negative {
                        v = -v;
                    }
                    let z = ZIGZAG[i] as usize;
                    w.block[z] = (v * step(q, p > 0, z / 8 + z % 8)).clamp(-2048, 2048);
                    i += 1;
                    ask = true;
                }
                if !c.whole() {
                    return Some(Drawn { groups: count, all: false });
                }
                if count >= done {
                    transform(w, n * 64);
                }
            }
            if count >= done {
                paint(w, gx, gy, wide, px);
            }
            count += 1;
        }
    }
    Some(Drawn { groups: count, all: true })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{boxed::Box, vec, vec::Vec};

    fn msg(idx: u8, kind: u8, q: u16, at: u16, total: u16, bytes: &[u8]) -> Vec<u8> {
        let mut m = vec![b'P', idx, kind];
        for v in [q, at, total] {
            m.extend_from_slice(&v.to_le_bytes());
        }
        m.extend_from_slice(bytes);
        m
    }

    #[test]
    fn pieces_collect_in_order() {
        let mut p = Box::new(Photos::new());
        // never asked for
        assert!(!p.apply(&msg(3, 0, 20, 0, 6, &[1, 2, 3])));
        p.begin(3);
        assert!(p.status(3) == Status::Waiting && p.held(3).is_none());
        // a gap
        assert!(!p.apply(&msg(3, 0, 20, 3, 6, &[4, 5, 6])));
        assert!(p.apply(&msg(3, 0, 20, 0, 6, &[1, 2, 3])));
        // sent again: nothing new; asked again: what arrived stays
        assert!(!p.apply(&msg(3, 0, 20, 0, 6, &[1, 2, 3])));
        p.begin(3);
        assert_eq!(p.status(3), Status::Waiting);
        assert!(p.apply(&msg(3, 0, 20, 3, 6, &[4, 5, 6])));
        assert_eq!(p.status(3), Status::Ready);
        assert_eq!(p.held(3).unwrap().data, &[1, 2, 3, 4, 5, 6]);
        // longer than said, or than the buffer
        p.begin(4);
        assert!(!p.apply(&msg(4, 0, 20, 0, 2, &[1, 2, 3])));
        assert!(!p.apply(&msg(4, 0, 20, 0, MAX_BYTES as u16 + 1, &[1])));
        assert!(p.apply(&msg(4, 0, 1, 0, 0, &[])));
        assert_eq!(p.status(4), Status::NoCover);
    }

    #[test]
    fn the_oldest_slot_is_reused_and_clear_forgets() {
        let mut p = Box::new(Photos::new());
        for i in 0..=SLOTS as u8 {
            p.begin(i);
        }
        assert!(p.status(0) == Status::Unknown && p.status(SLOTS as u8) == Status::Waiting);
        p.clear();
        assert_eq!(p.status(1), Status::Unknown);
    }

    #[test]
    fn noise_and_cut_off_bytes_never_break_it() {
        let mut w = Box::new(Work::new());
        let mut px = vec![0u16; PIXELS];
        let mut seed = 7u32;
        for round in 0..300 {
            let data: Vec<u8> = (0..1 + round * 7 % MAX_BYTES)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8
                })
                .collect();
            draw(&mut w, round % 2 == 0, 1 + (round * 31 % 2048) as u16, &data, round % 9, &mut px);
        }
        assert_eq!(draw(&mut w, false, 20, &[1], 0, &mut px), None);
    }

    /// The phone's encoder and this unpacker agree: pictures made by PhotoCodec.kt come out as expected, whole and
    /// piece by piece.
    #[test]
    fn pictures_from_the_phone_unpack() {
        for (wide, q, data, sum) in crate::photo_vectors::VECTORS {
            let mut w = Box::new(Work::new());
            let (width, height) = size(*wide);
            let mut whole = vec![0u16; width * height];
            assert!(draw(&mut w, *wide, *q, data, 0, &mut whole).unwrap().all);
            let hash = whole.iter().fold(0u32, |h, &v| h.wrapping_mul(31).wrapping_add(v as u32));
            assert_eq!(hash, *sum);
            let mut grown = vec![0u16; width * height];
            let mut done = 0;
            let mut previews = 0;
            for end in (119..data.len() + 119).step_by(119) {
                let Some(d) = draw(&mut w, *wide, *q, &data[..end.min(data.len())], done, &mut grown) else { continue };
                assert!(d.groups >= done);
                previews += (done == 0) as usize;
                done = d.groups;
            }
            assert!(previews >= 1);
            assert_eq!(grown, whole);
        }
    }
}
