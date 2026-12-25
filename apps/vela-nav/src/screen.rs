//! Where a frame goes: straight into the loader's back buffer when it has one to lease (`Api::display`), else through
//! the loader's `rect`. And the tape: what is expensive to draw but seldom changes (text, signs, the arc) is recorded
//! once as runs of pixels and played back every frame.

use cmf_wp2_app::Api;
use cmf_wp2_ui::{Fb, SIZE, Surface, geom};

const W: usize = SIZE as usize;

pub enum Screen<'a> {
    /// The 466 x 466 pixels of a frame.
    Px(&'a mut [u16]),
    /// The loader's own drawing calls: loaders without the direct display.
    Api(&'a Api),
    /// Not drawn but recorded: the first `n` runs. `full`: there were more than fit, the recording is no use.
    Tape { runs: &'a mut [Run], n: usize, full: bool },
}

/// `n` pixels of colour `c` from offset `at` (row * 466 + column), within one row.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Run {
    at: u32,
    n: u16,
    c: u16,
}

impl Surface for Screen<'_> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        if let Screen::Api(api) = self {
            return Surface::rect(api, x, y, w, h, c);
        }
        let (x0, x1, y0, y1) = (x.max(0), (x + w).min(SIZE), y.max(0), (y + h).min(SIZE));
        if x0 >= x1 {
            return;
        }
        for row in y0..y1 {
            self.run(Run { at: (row * SIZE + x0) as u32, n: (x1 - x0) as u16, c });
        }
    }

    fn text(&mut self, x: i32, y: i32, t: &str, c: u16) {
        match self {
            Screen::Px(px) => Fb::new(px).text(x, y, t, c),
            Screen::Api(api) => Surface::text(api, x, y, t, c),
            // the loader's font at the size its `text` draws it
            Screen::Tape { .. } => cmf_wp2_ui::text::big(self, x, y, t, 2, c),
        }
    }
}

impl Screen<'_> {
    #[inline]
    fn run(&mut self, r: Run) {
        match self {
            Screen::Px(px) => fill(px, r),
            Screen::Api(api) => {
                let at = r.at as i32;
                Surface::rect(api, at % SIZE, at / SIZE, r.n as i32, 1, r.c)
            }
            Screen::Tape { runs, n, full } => match runs.get_mut(*n) {
                Some(slot) => {
                    *slot = r;
                    *n += 1;
                }
                None => *full = true,
            },
        }
    }

    pub fn play(&mut self, runs: &[Run]) {
        match self {
            Screen::Px(px) => runs.iter().for_each(|&r| fill(px, r)),
            _ => runs.iter().for_each(|&r| self.run(r)),
        }
    }

    /// All black, for a frame drawn from scratch: of a back buffer only the round panel's own pixels.
    pub fn clear(&mut self) {
        let Screen::Px(px) = self else { return self.rect(0, 0, SIZE, SIZE, 0) };
        for (y, row) in px.chunks_exact_mut(W).enumerate() {
            let h = geom::half(y as i32) as usize + 2;
            let row = &mut row[(W / 2).saturating_sub(h)..(W / 2 + h).min(W)];
            // SAFETY: a [u32; 8] is plain pixels, any bits are valid.
            let (a, mid, b) = unsafe { row.align_to_mut::<[u32; 8]>() };
            a.fill(0);
            mid.fill([0; 8]);
            b.fill(0);
        }
    }
}

#[inline]
fn fill(px: &mut [u16], r: Run) {
    if let Some(d) = px.get_mut(r.at as usize..r.at as usize + r.n as usize) {
        // most runs are a few pixels: a loop beats a call to memset
        for p in d {
            *p = r.c;
        }
    }
}

/// The recorded pieces: each has its own stretch of `runs`, and a key of what it shows.
pub struct Tape<const P: usize> {
    pub key: [u32; P],
    len: [usize; P],
}

impl<const P: usize> Tape<P> {
    pub const fn new() -> Tape<P> {
        Tape { key: [0; P], len: [0; P] }
    }

    /// Records piece `i` anew with `draw`. `false`: it does not fit, and is left empty.
    pub fn record(&mut self, runs: &mut [Run], i: usize, key: u32, draw: impl FnOnce(&mut Screen)) -> bool {
        let each = runs.len() / P;
        let mut screen = Screen::Tape { runs: &mut runs[i * each..(i + 1) * each], n: 0, full: false };
        draw(&mut screen);
        let Screen::Tape { n, full, .. } = screen else { return false };
        (self.key[i], self.len[i]) = (key, if full { 0 } else { n });
        !full
    }

    pub fn piece<'r>(&self, runs: &'r [Run], i: usize) -> &'r [Run] {
        let at = i * (runs.len() / P);
        &runs[at..at + self.len[i]]
    }
}
