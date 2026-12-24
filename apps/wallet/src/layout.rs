//! Where a code goes on the round screen: the biggest whole-pixel module that keeps the code and its quiet zone on
//! the glass, under the title.

use crate::pdf417;
use crate::symbol::Kind;
use cmf_wp2_ui::C;

/// Radius the quiet zone's corners stay inside (the panel's is 233).
const R: i32 = 229;
/// Lowest top of the quiet zone: the title and the dots sit above it.
pub const TOP: i32 = 96;
/// Bars at least this tall, and 15 % of their width (ISO/IEC 15417 recommends either).
const BAR_MIN: i32 = 80;
const BAR_MAX: i32 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    /// Pixels per module.
    pub m: i32,
    /// Top left of the first module.
    pub x: i32,
    pub y: i32,
    /// Pixels one grid row is tall.
    pub row: i32,
}

/// The centre's y for a `w` x `h` box, or `None` if no y keeps it on the screen below [`TOP`].
fn centre(w: i32, h: i32) -> Option<i32> {
    let cy = C.max(TOP + h / 2 + h % 2);
    let fits = |dy: i32| (w / 2 + w % 2).pow(2) + dy.pow(2) <= R * R;
    (fits(cy - h / 2 - C) && fits(cy + h / 2 + h % 2 - C)).then_some(cy)
}

/// A grid of `w` x `h` modules (one module rows unless `kind` says otherwise).
pub fn grid(kind: Kind, w: usize, h: usize) -> Option<Place> {
    let q = kind.quiet();
    let (w, h) = (w as i32, h as i32);
    (1..=24).rev().find_map(|m| {
        let row = kind.row() * m;
        let (bw, bh) = ((w + 2 * q) * m, h * row + 2 * q * m);
        let cy = centre(bw, bh)?;
        Some(Place { m, x: C - w * m / 2, y: cy - h * row / 2, row })
    })
}

/// A one-row code of `w` modules: bars as tall as fit, at least [`BAR_MIN`].
pub fn bars(w: usize) -> Option<Place> {
    let w = w as i32;
    let q = Kind::Code128.quiet();
    (1..=24).rev().find_map(|m| {
        let bw = (w + 2 * q) * m;
        let least = BAR_MIN.max(bw * 15 / 100);
        centre(bw, least)?;
        let h = (least..=BAR_MAX).rev().find(|&h| centre(bw, h).is_some())?;
        let cy = centre(bw, h)?;
        Some(Place { m, x: C - w * m / 2, y: cy - h / 2, row: h })
    })
}

/// The PDF417 columns that give the biggest modules, and the place.
pub fn pdf417(len: usize) -> Option<(usize, Place)> {
    let mut best: Option<(usize, Place, usize)> = None;
    for cols in 1..=30 {
        let Some(rows) = pdf417::rows(len, cols) else { continue };
        let Some(p) = grid(Kind::Pdf417, pdf417::width(cols), rows) else { continue };
        let tall = rows * p.row as usize;
        if best.is_none_or(|(_, b, t)| p.m > b.m || (p.m == b.m && tall < t)) {
            best = Some((cols, p, tall));
        }
    }
    best.map(|(c, p, _)| (c, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qr;

    fn on_glass(x: i32, y: i32, w: i32, h: i32) {
        for (cx, cy) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
            assert!((cx - C).pow(2) + (cy - C).pow(2) <= 233 * 233, "{cx},{cy}");
        }
        assert!(y >= TOP);
    }

    #[test]
    fn every_qr_version_fits_with_its_quiet_zone() {
        for v in 1..=qr::MAX_VERSION {
            let s = qr::side(v);
            let p = grid(Kind::Qr, s, s).unwrap();
            let q = 4 * p.m;
            on_glass(p.x - q, p.y - q, s as i32 * p.m + 2 * q, s as i32 * p.m + 2 * q);
            assert!(p.m >= 3, "v{v} m {}", p.m);
        }
    }

    #[test]
    fn small_qr_is_big() {
        assert!(grid(Kind::Qr, 21, 21).unwrap().m >= 10);
    }

    #[test]
    fn library_barcode() {
        // 14 digits: start, 7 pairs, check, stop = 9 * 11 + 13 modules
        let p = bars(112).unwrap();
        assert!(p.m >= 3 && p.row >= BAR_MIN, "{p:?}");
        let q = 10 * p.m;
        on_glass(p.x - q, p.y, 112 * p.m + 2 * q, p.row);
    }

    #[test]
    fn a_boarding_pass_in_pdf417() {
        let (cols, p) = pdf417(160).unwrap();
        assert!(p.m >= 2, "{cols} {p:?}");
        let rows = crate::pdf417::rows(160, cols).unwrap() as i32;
        let q = 2 * p.m;
        on_glass(p.x - q, p.y - q, pdf417::width(cols) as i32 * p.m + 2 * q, rows * p.row + 2 * q);
    }

    #[test]
    fn the_longest_card_still_fits() {
        assert!(pdf417(crate::card::DATA).is_some());
    }
}
