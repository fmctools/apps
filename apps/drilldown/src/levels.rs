//! The charts. Each one is a sunburst: rings of segments around the core, where a ring further out splits the
//! segments of the ring inside it, so the edges line up from ring to ring the way they do in a spreadsheet's chart.
//! A segment is a brick. A branch without children is a missing wedge.

/// Ring slots, counted from the core outwards. A chart need not fill them all.
pub const RINGS: usize = 5;
/// The most segments (gaps included) one ring holds.
pub const CELLS: usize = 32;
/// A ring is cut into this many equal units; a segment is some of them wide.
pub const UNITS: u32 = 96;
/// Inner radius of slot 0, the step from one slot to the next and how thick a ring is, in px.
pub const RING_R0: i32 = 56;
pub const RING_PITCH: i32 = 25;
pub const RING_THICK: i32 = 22;
/// The number of charts.
pub const CHARTS: usize = 5;

/// One segment: its width in units, the hits it takes (0: nothing there) and which of the three hues its branch has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub width: u8,
    pub hits: u8,
    pub hue: u8,
}

const fn c(width: u8, hits: u8, hue: u8) -> Cell {
    Cell { width, hits, hue }
}

/// An empty stretch.
const fn gap(width: u8) -> Cell {
    Cell { width, hits: 0, hue: 0 }
}

pub struct Chart {
    /// Where the first segment of every ring starts.
    pub rot: u16,
    /// Slot by slot from the core; an empty slice is an empty slot.
    pub rings: [&'static [Cell]; RINGS],
}

/// Inner and outer radius of a ring slot, in px.
pub const fn band(slot: usize) -> (i32, i32) {
    let r0 = RING_R0 + slot as i32 * RING_PITCH;
    (r0, r0 + RING_THICK)
}

// Chart 1: four branches on three rings, two of them without a third level.
const ONE: Chart = Chart {
    rot: 49152,
    rings: [
        &[],
        &[c(30, 1, 0), c(26, 1, 1), c(22, 1, 2), c(18, 1, 1)],
        &[c(16, 1, 0), c(14, 1, 0), c(14, 1, 1), c(12, 1, 1), c(12, 1, 2), c(10, 1, 2), c(10, 1, 1), c(8, 1, 1)],
        &[c(8, 1, 0), c(8, 1, 0), c(7, 1, 0), c(7, 1, 0), gap(26), c(6, 1, 2), c(6, 1, 2), c(5, 1, 2), c(5, 1, 2), gap(18)],
        &[],
    ],
};

// Chart 2: a fifth of the turn has no data at all, and the outer ring holds two short runs.
const TWO: Chart = Chart {
    rot: 8192,
    rings: [
        &[],
        &[c(22, 1, 0), c(18, 1, 1), c(14, 1, 2), c(12, 1, 0), c(10, 1, 1), gap(20)],
        &[c(12, 1, 0), c(10, 1, 0), c(10, 1, 1), c(8, 1, 1), c(8, 1, 2), c(6, 1, 2), c(12, 1, 0), c(10, 1, 1), gap(20)],
        &[c(6, 1, 0), c(6, 1, 0), c(5, 1, 0), c(5, 1, 0), gap(18), c(4, 1, 2), c(4, 1, 2), c(6, 1, 2), c(6, 1, 0), c(6, 1, 0), gap(30)],
        &[c(6, 1, 0), c(6, 1, 0), gap(42), c(6, 1, 0), c(6, 1, 0), gap(30)],
    ],
};

// Chart 3: all five rings, and the three inner segments take two hits.
const THREE: Chart = Chart {
    rot: 30000,
    rings: [
        &[c(36, 2, 0), c(28, 2, 1), c(32, 2, 2)],
        &[c(20, 1, 0), c(16, 1, 0), c(16, 1, 1), c(12, 1, 1), c(18, 1, 2), c(14, 1, 2)],
        &[c(10, 1, 0), c(10, 1, 0), c(8, 1, 0), c(8, 1, 0), c(8, 1, 1), c(8, 1, 1), gap(12), c(10, 1, 2), c(8, 1, 2), gap(14)],
        &[c(5, 1, 0), c(5, 1, 0), c(5, 1, 0), c(5, 1, 0), gap(16), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), gap(12), c(5, 1, 2), c(5, 1, 2), c(4, 1, 2), c(4, 1, 2), gap(14)],
        &[c(5, 1, 0), c(5, 1, 0), c(5, 1, 0), c(5, 1, 0), gap(16), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), gap(44)],
    ],
};

// Chart 4: the middle ring is a closed wall of two-hit segments, and the outer ring has a hole in every branch.
const FOUR: Chart = Chart {
    rot: 54000,
    rings: [
        &[c(24, 1, 0), c(24, 1, 1), c(24, 1, 2), c(24, 1, 1)],
        &[c(12, 1, 0), c(12, 1, 0), c(12, 1, 1), c(12, 1, 1), c(12, 1, 2), c(12, 1, 2), c(12, 1, 1), c(12, 1, 1)],
        &[c(12, 2, 0), c(12, 2, 0), c(12, 2, 1), c(12, 2, 1), c(12, 2, 2), c(12, 2, 2), c(12, 2, 1), c(12, 2, 1)],
        &[c(6, 1, 0), c(6, 1, 0), c(6, 1, 0), c(6, 1, 0), c(6, 1, 1), c(6, 1, 1), c(6, 1, 1), c(6, 1, 1), c(6, 1, 2), c(6, 1, 2), c(6, 1, 2), c(6, 1, 2), c(6, 1, 1), c(6, 1, 1), c(6, 1, 1), c(6, 1, 1)],
        &[c(6, 1, 0), c(6, 1, 0), gap(6), c(6, 1, 0), c(6, 1, 1), c(6, 1, 1), gap(6), c(6, 1, 1), c(6, 1, 2), c(6, 1, 2), gap(6), c(6, 1, 2), c(6, 1, 1), c(6, 1, 1), gap(6), c(6, 1, 1)],
    ],
};

// Chart 5: every ring is full. Two-hit segments at the core, on the middle ring and every other one outside.
const FIVE: Chart = Chart {
    rot: 2000,
    rings: [
        &[c(16, 2, 0), c(16, 2, 1), c(16, 2, 2), c(16, 2, 0), c(16, 2, 1), c(16, 2, 2)],
        &[c(8, 1, 0), c(8, 1, 0), c(8, 1, 1), c(8, 1, 1), c(8, 1, 2), c(8, 1, 2), c(8, 1, 0), c(8, 1, 0), c(8, 1, 1), c(8, 1, 1), c(8, 1, 2), c(8, 1, 2)],
        &[c(8, 2, 0), c(4, 1, 0), c(4, 1, 0), c(8, 2, 1), c(4, 1, 1), c(4, 1, 1), c(8, 2, 2), c(4, 1, 2), c(4, 1, 2), c(8, 2, 0), c(4, 1, 0), c(4, 1, 0), c(8, 2, 1), c(4, 1, 1), c(4, 1, 1), c(8, 2, 2), c(4, 1, 2), c(4, 1, 2)],
        &[c(4, 1, 0), c(4, 1, 0), c(4, 1, 0), c(4, 1, 0), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), c(4, 1, 2), c(4, 1, 2), c(4, 1, 2), c(4, 1, 2), c(4, 1, 0), c(4, 1, 0), c(4, 1, 0), c(4, 1, 0), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), c(4, 1, 1), c(4, 1, 2), c(4, 1, 2), c(4, 1, 2), c(4, 1, 2)],
        &[c(4, 1, 0), c(4, 2, 0), c(4, 1, 0), c(4, 2, 0), c(4, 1, 1), c(4, 2, 1), c(4, 1, 1), c(4, 2, 1), c(4, 1, 2), c(4, 2, 2), c(4, 1, 2), c(4, 2, 2), c(4, 1, 0), c(4, 2, 0), c(4, 1, 0), c(4, 2, 0), c(4, 1, 1), c(4, 2, 1), c(4, 1, 1), c(4, 2, 1), c(4, 1, 2), c(4, 2, 2), c(4, 1, 2), c(4, 2, 2)],
    ],
};

pub static ALL: [Chart; CHARTS] = [ONE, TWO, THREE, FOUR, FIVE];

/// A chart being played: where each segment starts and how many hits it still takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    /// `edges[slot][i]..edges[slot][i + 1]` is segment `i`, clockwise.
    pub edges: [[u16; CELLS + 1]; RINGS],
    pub count: [u8; RINGS],
    pub hits: [[u8; CELLS]; RINGS],
    pub hue: [[u8; CELLS]; RINGS],
    /// Bricks still standing.
    pub left: u16,
}

impl Board {
    pub fn new(chart: &Chart) -> Board {
        let mut b = Board { edges: [[0; CELLS + 1]; RINGS], count: [0; RINGS], hits: [[0; CELLS]; RINGS], hue: [[0; CELLS]; RINGS], left: 0 };
        for (slot, cells) in chart.rings.iter().enumerate() {
            let mut units = 0u32;
            for (i, cell) in cells.iter().take(CELLS).enumerate() {
                b.edges[slot][i] = chart.rot.wrapping_add((units * 65536 / UNITS) as u16);
                units += u32::from(cell.width);
                b.edges[slot][i + 1] = chart.rot.wrapping_add((units * 65536 / UNITS) as u16);
                b.hits[slot][i] = cell.hits;
                b.hue[slot][i] = cell.hue;
                b.left += u16::from(cell.hits > 0);
                b.count[slot] = i as u8 + 1;
            }
        }
        b
    }

    /// Start and width of segment `i` of a slot, as angles. A width of 65536 is the whole turn.
    pub fn span(&self, slot: usize, i: usize) -> (u16, u32) {
        let (e0, e1) = (self.edges[slot][i], self.edges[slot][i + 1]);
        let w = u32::from(e1.wrapping_sub(e0));
        (e0, if w == 0 { 65536 } else { w })
    }

    /// The segment of a slot that covers angle `a`, standing or not.
    pub fn cell_at(&self, slot: usize, a: u16) -> Option<usize> {
        (0..usize::from(self.count[slot])).find(|&i| {
            let (start, width) = self.span(slot, i);
            u32::from(a.wrapping_sub(start)) < width
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{CORE_R, PAD_R0, REACH};

    #[test]
    fn every_ring_adds_up_to_a_full_turn() {
        for (n, chart) in ALL.iter().enumerate() {
            for (slot, cells) in chart.rings.iter().enumerate() {
                if cells.is_empty() {
                    continue;
                }
                assert!(cells.len() <= CELLS, "chart {n} slot {slot}");
                assert_eq!(cells.iter().map(|c| u32::from(c.width)).sum::<u32>(), UNITS, "chart {n} slot {slot}");
                assert!(cells.iter().all(|c| c.width > 0 && c.hits <= 2 && c.hue <= 2), "chart {n} slot {slot}");
            }
        }
    }

    #[test]
    fn every_chart_has_bricks_between_the_core_and_the_rim() {
        for (n, chart) in ALL.iter().enumerate() {
            let b = Board::new(chart);
            assert!(b.left >= 20, "chart {n}: {}", b.left);
            let live: u16 = b.hits.iter().flatten().map(|&h| u16::from(h > 0)).sum();
            assert_eq!(live, b.left);
        }
        for slot in 0..RINGS {
            let (r0, r1) = band(slot);
            assert!(r0 > CORE_R + 2, "slot {slot} overlaps the core");
            // the ball fits between the outer face of the outer ring and the paddle
            assert!(r1 + 2 * REACH < PAD_R0, "slot {slot} leaves the ball no room");
            assert!(slot == 0 || r0 >= band(slot - 1).1 + 3, "slot {slot} touches the one inside it");
        }
    }

    #[test]
    fn charts_get_harder() {
        let work = |chart: &Chart| -> u32 { chart.rings.iter().flat_map(|r| r.iter()).map(|c| u32::from(c.hits)).sum() };
        for pair in ALL.windows(2) {
            assert!(work(&pair[0]) < work(&pair[1]));
        }
    }

    #[test]
    fn segments_are_wide_enough_to_see_and_two_hit_ones_to_show_their_plate() {
        for (n, chart) in ALL.iter().enumerate() {
            for (slot, cells) in chart.rings.iter().enumerate() {
                let (r0, _) = band(slot);
                for cell in cells.iter().filter(|c| c.hits > 0) {
                    let px = i32::from(cell.width) * 65536 / UNITS as i32 * r0 / 10430;
                    assert!(px >= if cell.hits == 2 { 28 } else { 16 }, "chart {n} slot {slot}: {px} px");
                }
            }
        }
    }

    #[test]
    fn children_split_their_parents() {
        // every edge of a ring is also an edge of the next ring out, or lies in one of its gaps
        for (n, chart) in ALL.iter().enumerate() {
            let b = Board::new(chart);
            let filled: Vec<usize> = (0..RINGS).filter(|&s| b.count[s] > 0).collect();
            for pair in filled.windows(2) {
                let (inner, outer) = (pair[0], pair[1]);
                for i in 0..usize::from(b.count[inner]) {
                    let e = b.edges[inner][i];
                    let lines_up = (0..=usize::from(b.count[outer])).any(|j| b.edges[outer][j] == e);
                    let in_gap = b.cell_at(outer, e).is_some_and(|j| b.hits[outer][j] == 0);
                    assert!(lines_up || in_gap, "chart {n}: edge {i} of slot {inner}");
                }
            }
        }
    }

    #[test]
    fn a_segment_is_found_by_its_angle_across_the_seam() {
        let b = Board::new(&ALL[0]);
        // chart 1 starts at the top (49152); its first inner segment is 30 units wide and crosses angle 0
        let (start, width) = b.span(1, 0);
        assert_eq!((start, width), (49152, 30 * 65536 / 96));
        assert!(u32::from(start) + width > 65536);
        assert_eq!(b.cell_at(1, 49152), Some(0));
        assert_eq!(b.cell_at(1, 65535), Some(0));
        assert_eq!(b.cell_at(1, 0), Some(0));
        assert_eq!(b.cell_at(1, 4095), Some(0));
        assert_eq!(b.cell_at(1, 4096), Some(1));
        assert_eq!(b.cell_at(1, 49151), Some(3));
        // the edges are shared: the last unit of one segment and the first of the next
        for slot in 1..4 {
            for i in 0..usize::from(b.count[slot]) {
                let (start, width) = b.span(slot, i);
                assert_eq!(b.cell_at(slot, start), Some(i));
                assert_eq!(b.cell_at(slot, start.wrapping_add((width - 1) as u16)), Some(i));
                assert_eq!(b.cell_at(slot, start.wrapping_sub(1)), Some((i + usize::from(b.count[slot]) - 1) % usize::from(b.count[slot])));
            }
        }
        assert_eq!(b.cell_at(0, 100), None, "an empty slot has no segments");
    }
}
