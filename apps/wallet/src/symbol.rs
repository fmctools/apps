//! A barcode as a grid of modules, what the encoders write and the view draws.

/// Bits for the largest grid: a version 13 QR code (69 x 69), a PDF417 symbol of up to 16 384 modules.
pub const BITS: usize = 16_384;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Qr,
    Code128,
    Pdf417,
}

impl Kind {
    /// Light modules each scanner needs around the symbol: 4 for QR, 10 for Code 128, 2 for PDF417.
    pub fn quiet(self) -> i32 {
        match self {
            Kind::Qr => 4,
            Kind::Code128 => 10,
            Kind::Pdf417 => 2,
        }
    }

    /// Height of one grid row in modules: PDF417 rows are 3 modules tall; a Code 128 symbol is one row that the
    /// view stretches.
    pub fn row(self) -> i32 {
        match self {
            Kind::Pdf417 => 3,
            _ => 1,
        }
    }
}

pub struct Symbol {
    pub kind: Kind,
    pub w: usize,
    pub h: usize,
    bits: [u8; BITS / 8],
}

impl Symbol {
    pub const fn new() -> Symbol {
        Symbol { kind: Kind::Qr, w: 0, h: 0, bits: [0; BITS / 8] }
    }

    /// An empty, light grid; `false` if it does not fit.
    pub fn reset(&mut self, kind: Kind, w: usize, h: usize) -> bool {
        self.bits.fill(0);
        self.kind = kind;
        if w * h > BITS {
            self.w = 0;
            self.h = 0;
            return false;
        }
        self.w = w;
        self.h = h;
        true
    }

    pub fn get(&self, x: usize, y: usize) -> bool {
        let i = y * self.w + x;
        self.bits[i / 8] >> (i % 8) & 1 == 1
    }

    pub fn set(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.w + x;
        if dark {
            self.bits[i / 8] |= 1 << (i % 8);
        } else {
            self.bits[i / 8] &= !(1 << (i % 8));
        }
    }

    pub fn flip(&mut self, x: usize, y: usize) {
        let i = y * self.w + x;
        self.bits[i / 8] ^= 1 << (i % 8);
    }

    /// Appends `n` modules of `pattern`, highest bit first, to row `y` from column `x`; the column after them.
    pub fn put(&mut self, x: usize, y: usize, pattern: u32, n: usize) -> usize {
        for i in 0..n {
            self.set(x + i, y, pattern >> (n - 1 - i) & 1 == 1);
        }
        x + n
    }
}

/// Text on stdout as `#` and `.`, for a failing test.
#[cfg(test)]
pub fn dump(s: &Symbol) -> String {
    let mut out = String::new();
    for y in 0..s.h {
        for x in 0..s.w {
            out.push(if s.get(x, y) { '#' } else { '.' });
        }
        out.push('\n');
    }
    out
}
