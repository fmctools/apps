//! The mazes, built by hand as data, and their geometry made ready for the physics and the drawing.
//!
//! A maze is a set of ring walls around the lamp at the center, each with gaps, and short straight walls ("spokes")
//! across a ring from one ring wall to the next. Angles are degrees clockwise from the right of the screen (y grows
//! downwards), so 90 is the bottom and 270 the top. Distances are pixels from the maze's center.
//!
//! Every maze follows one rule so it can be played on a control that answers a fifth of a second late: along its
//! route the ball can come to rest between tilts. The way in through each gap is "roll to the gap, then tilt across
//! the center", and no step needs timing. The tests drive each maze that way in the physics.

use cmf_wp2_ui::motion::{cos, sin};

/// The rim: the outermost ring wall of every maze.
pub const RIM: i32 = 196;
/// Half the width of a painted wall.
pub const HALF: i32 = 2;
/// The ball's radius.
pub const BALL: i32 = 9;
/// How close the ball's center may come to a wall's center line.
pub const REACH: i32 = BALL + HALF;

pub const MAX_WALLS: usize = 7;
pub const MAX_GAPS: usize = 3;
pub const MAX_SPOKES: usize = 16;

/// A ring wall: its radius and its gaps as (center angle in degrees, width along the wall in pixels).
pub struct Wall {
    pub r: i32,
    pub gaps: &'static [(i32, i32)],
}

/// A straight wall across ring `ring` (between `walls[ring]` and `walls[ring + 1]`) at `at` degrees.
pub struct Spoke {
    pub ring: usize,
    pub at: i32,
}

pub struct Maze {
    /// What the sign on this deck says.
    pub name: &'static str,
    /// From the one around the lamp out to the rim. The rim has no gaps.
    pub walls: &'static [Wall],
    pub spokes: &'static [Spoke],
    /// Where the ball starts, in the outermost ring, in degrees.
    pub start: i32,
}

const fn spoke(ring: usize, at: i32) -> Spoke {
    Spoke { ring, at }
}

pub const MAZES: [Maze; 6] = [
    Maze {
        name: "Compact Only",
        walls: &[
            Wall { r: 46, gaps: &[(90, 52)] },
            Wall { r: 96, gaps: &[(270, 60)] },
            Wall { r: 146, gaps: &[(90, 64)] },
            Wall { r: RIM, gaps: &[] },
        ],
        spokes: &[],
        start: 270,
    },
    Maze {
        name: "Ramp Down",
        walls: &[
            Wall { r: 46, gaps: &[(190, 50)] },
            Wall { r: 96, gaps: &[(30, 56), (240, 56)] },
            Wall { r: 146, gaps: &[(120, 60), (330, 60)] },
            Wall { r: RIM, gaps: &[] },
        ],
        spokes: &[spoke(2, 250), spoke(2, 60), spoke(1, 0), spoke(1, 180), spoke(0, 300)],
        start: 200,
    },
    Maze {
        name: "Monthly Only",
        walls: &[
            Wall { r: 40, gaps: &[(290, 44)] },
            Wall { r: 79, gaps: &[(20, 46), (215, 46)] },
            Wall { r: 118, gaps: &[(100, 50), (225, 50)] },
            Wall { r: 157, gaps: &[(315, 54), (180, 54)] },
            Wall { r: RIM, gaps: &[] },
        ],
        spokes: &[spoke(3, 45), spoke(2, 250), spoke(1, 180), spoke(1, 330), spoke(0, 110)],
        start: 90,
    },
    Maze {
        name: "Low Clearance",
        walls: &[
            Wall { r: 40, gaps: &[(80, 44)] },
            Wall { r: 79, gaps: &[(215, 44), (280, 44), (350, 44)] },
            Wall { r: 118, gaps: &[(160, 50), (290, 50)] },
            Wall { r: 157, gaps: &[(60, 50), (225, 50)] },
            Wall { r: RIM, gaps: &[] },
        ],
        spokes: &[
            spoke(3, 300),
            spoke(3, 150),
            spoke(2, 20),
            spoke(2, 200),
            spoke(1, 110),
            spoke(1, 250),
            spoke(1, 310),
            spoke(0, 248),
        ],
        start: 0,
    },
    Maze {
        name: "No Overnight",
        walls: &[
            Wall { r: 36, gaps: &[(10, 40)] },
            Wall { r: 68, gaps: &[(190, 34), (100, 34)] },
            Wall { r: 100, gaps: &[(240, 36), (60, 36)] },
            Wall { r: 132, gaps: &[(270, 38), (170, 38)] },
            Wall { r: 164, gaps: &[(300, 40), (45, 40)] },
            Wall { r: RIM, gaps: &[] },
        ],
        spokes: &[
            spoke(4, 180),
            spoke(3, 0),
            spoke(3, 90),
            spoke(3, 240),
            spoke(2, 210),
            spoke(2, 330),
            spoke(1, 150),
            spoke(1, 290),
            spoke(0, 150),
        ],
        start: 135,
    },
    Maze {
        name: "Lost Ticket",
        walls: &[
            Wall { r: 34, gaps: &[(300, 34)] },
            Wall { r: 61, gaps: &[(140, 32), (20, 32)] },
            Wall { r: 88, gaps: &[(200, 32), (0, 32)] },
            Wall { r: 115, gaps: &[(110, 32), (330, 32)] },
            Wall { r: 142, gaps: &[(40, 32), (250, 32)] },
            Wall { r: 169, gaps: &[(90, 32), (230, 32)] },
            Wall { r: RIM, gaps: &[] },
        ],
        spokes: &[
            spoke(5, 180),
            spoke(4, 10),
            spoke(4, 120),
            spoke(4, 200),
            spoke(4, 280),
            spoke(3, 15),
            spoke(3, 135),
            spoke(3, 230),
            spoke(3, 300),
            spoke(2, 80),
            spoke(2, 225),
            spoke(1, 100),
            spoke(1, 235),
            spoke(0, 345),
        ],
        start: 270,
    },
];

/// Degrees to the kit's angle: 65536 a turn.
pub fn turns(deg: i32) -> u16 {
    (deg.rem_euclid(360) as u32 * 65536 / 360) as u16
}

/// Half of a gap `arc` pixels wide on a wall of radius `r`, as an angle in turns.
pub fn half_gap(arc: i32, r: i32) -> u16 {
    // arc / (2 * 2 pi r) of a turn
    (arc as i64 * 65536 * 10_000 / (125_664 * r as i64)) as u16
}

/// A direction as a unit vector, Q14.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dir {
    pub x: i32,
    pub y: i32,
}

impl Dir {
    pub fn at(a: u16) -> Dir {
        Dir { x: cos(a), y: sin(a) }
    }

    /// Positive when (x, y) lies clockwise of this direction, by the distance to its line (Q14 times the unit of x).
    pub fn cross(self, x: i32, y: i32) -> i64 {
        self.x as i64 * y as i64 - self.y as i64 * x as i64
    }

    pub fn dot(self, x: i32, y: i32) -> i64 {
        self.x as i64 * x as i64 + self.y as i64 * y as i64
    }
}

/// A ring wall ready for use: each gap as the directions of its two ends, clockwise.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ring {
    pub r: i32,
    pub n: usize,
    pub gaps: [[Dir; 2]; MAX_GAPS],
}

impl Ring {
    /// The gap whose opening the direction of (x, y) falls in.
    pub fn gap_at(&self, x: i32, y: i32) -> Option<&[Dir; 2]> {
        self.gaps[..self.n].iter().find(|g| g[0].cross(x, y) >= 0 && g[1].cross(x, y) <= 0)
    }
}

/// A spoke ready for use: its direction and the radii it runs between.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bar {
    pub dir: Dir,
    pub r0: i32,
    pub r1: i32,
}

/// One maze's geometry, worked out once when the maze starts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Prep {
    pub rings: [Ring; MAX_WALLS],
    pub nr: usize,
    pub bars: [Bar; MAX_SPOKES],
    pub nb: usize,
    /// The ball's start, in pixels from the center.
    pub start: (i32, i32),
}

impl Prep {
    pub fn new(m: &Maze) -> Prep {
        let mut p = Prep { nr: m.walls.len().min(MAX_WALLS), nb: m.spokes.len().min(MAX_SPOKES), ..Prep::default() };
        for (ring, w) in p.rings.iter_mut().zip(m.walls) {
            ring.r = w.r;
            ring.n = w.gaps.len().min(MAX_GAPS);
            for (g, &(at, arc)) in ring.gaps.iter_mut().zip(w.gaps) {
                let (a, h) = (turns(at), half_gap(arc, w.r));
                *g = [Dir::at(a.wrapping_sub(h)), Dir::at(a.wrapping_add(h))];
            }
        }
        for (bar, s) in p.bars.iter_mut().zip(m.spokes) {
            *bar = Bar { dir: Dir::at(turns(s.at)), r0: m.walls[s.ring].r, r1: m.walls[s.ring + 1].r };
        }
        let n = m.walls.len();
        let mid = (m.walls[n - 2].r + m.walls[n - 1].r) / 2;
        let d = Dir::at(turns(m.start));
        p.start = ((mid * d.x) >> 14, (mid * d.y) >> 14);
        p
    }

    pub fn rings(&self) -> &[Ring] {
        &self.rings[..self.nr]
    }

    pub fn bars(&self) -> &[Bar] {
        &self.bars[..self.nb]
    }

    /// The radius of the wall around the lamp.
    pub fn inner(&self) -> i32 {
        self.rings[0].r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest way between two angles, in degrees.
    fn apart(a: i32, b: i32) -> i32 {
        let d = (a - b).rem_euclid(360);
        d.min(360 - d)
    }

    /// Degrees to pixels along a wall of radius `r`.
    fn arc(deg: f64, r: i32) -> f64 {
        deg.to_radians() * r as f64
    }

    fn gap_half_deg(arc_px: i32, r: i32) -> f64 {
        (arc_px as f64 / (2.0 * r as f64)).to_degrees()
    }

    /// The spokes of `ring`, sorted.
    fn spokes_of(m: &Maze, ring: usize) -> Vec<i32> {
        let mut v: Vec<i32> = m.spokes.iter().filter(|s| s.ring == ring).map(|s| s.at.rem_euclid(360)).collect();
        v.sort();
        v
    }

    /// Which stretch of `ring` the angle `at` is in: stretches are numbered by the spoke that starts them.
    fn cell(m: &Maze, ring: usize, at: i32) -> usize {
        let s = spokes_of(m, ring);
        if s.is_empty() {
            return 0;
        }
        let at = at.rem_euclid(360);
        s.iter().rposition(|&a| a <= at).unwrap_or(s.len() - 1)
    }

    #[test]
    fn walls_are_consistent() {
        for m in &MAZES {
            let n = m.walls.len();
            assert!((3..=MAX_WALLS).contains(&n), "{}", m.name);
            assert!(m.spokes.len() <= MAX_SPOKES, "{}", m.name);
            assert_eq!(m.walls[n - 1].r, RIM, "{}: the last wall is the rim", m.name);
            assert!(m.walls[n - 1].gaps.is_empty(), "{}: the rim is closed", m.name);
            // the lamp's own room holds the ball
            assert!(m.walls[0].r >= 2 * REACH + 8, "{}", m.name);
            for (j, w) in m.walls.iter().enumerate() {
                assert!(w.gaps.len() <= MAX_GAPS, "{}", m.name);
                if j > 0 {
                    // a lane holds the ball with room to spare
                    assert!(w.r - m.walls[j - 1].r >= 2 * REACH + 4, "{} wall {j}", m.name);
                }
                if j < n - 1 {
                    assert!(!w.gaps.is_empty(), "{} wall {j} has no way through", m.name);
                }
                for (i, &(at, px)) in w.gaps.iter().enumerate() {
                    // the ball fits through with room to spare, and a gap is well under half a turn
                    assert!(px >= 2 * REACH + 8, "{} wall {j} gap at {at} is too narrow", m.name);
                    let half = gap_half_deg(px, w.r);
                    assert!(half < 40.0, "{} wall {j} gap at {at} is too wide", m.name);
                    for &(other, opx) in &w.gaps[i + 1..] {
                        let between = apart(at, other) as f64 - half - gap_half_deg(opx, w.r);
                        assert!(arc(between, w.r) >= 24.0, "{} wall {j}: gaps at {at} and {other} run together", m.name);
                    }
                    // a spoke ends on solid wall, clear of the gap, on either side of the wall
                    for s in m.spokes.iter().filter(|s| s.ring == j || s.ring + 1 == j) {
                        let clear = arc(apart(at, s.at) as f64 - half, w.r);
                        assert!(clear >= 6.0, "{} wall {j}: spoke at {} ends in the gap at {at}", m.name, s.at);
                    }
                }
            }
            for s in m.spokes {
                assert!(s.ring + 1 < n, "{}", m.name);
            }
            for ring in 0..n - 1 {
                // the stretches between spokes hold the ball
                let s = spokes_of(m, ring);
                for (i, &a) in s.iter().enumerate() {
                    let b = s[(i + 1) % s.len()];
                    let width = if s.len() == 1 { 360 } else { (b - a).rem_euclid(360) };
                    assert!(arc(width as f64, m.walls[ring].r) >= (4 * REACH) as f64, "{} ring {ring} at {a}", m.name);
                }
            }
            // the start is in the outermost ring, clear of its spokes
            for s in m.spokes.iter().filter(|s| s.ring == n - 2) {
                assert!(arc(apart(m.start, s.at) as f64, m.walls[n - 2].r) >= (2 * REACH) as f64, "{}", m.name);
            }
        }
    }

    /// Cells: (ring, stretch between spokes), plus the lamp's room. A gap joins the cells on its two sides.
    fn reachable(m: &Maze) -> (bool, usize, usize) {
        let n = m.walls.len();
        let id = |ring: usize, c: usize| ring * MAX_SPOKES + c;
        const HOME: usize = usize::MAX;
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for (j, w) in m.walls.iter().enumerate().take(n - 1) {
            for &(at, _) in w.gaps {
                let outer = id(j, cell(m, j, at));
                let inner = if j == 0 { HOME } else { id(j - 1, cell(m, j - 1, at)) };
                edges.push((outer, inner));
            }
        }
        let start = id(n - 2, cell(m, n - 2, m.start));
        let mut seen = vec![start];
        let mut at = 0;
        while at < seen.len() {
            let c = seen[at];
            at += 1;
            for &(a, b) in &edges {
                for (from, to) in [(a, b), (b, a)] {
                    if from == c && !seen.contains(&to) {
                        seen.push(to);
                    }
                }
            }
        }
        let cells: usize = (0..n - 1).map(|ring| spokes_of(m, ring).len().max(1)).sum();
        (seen.contains(&HOME), seen.len(), cells + 1)
    }

    #[test]
    fn every_maze_has_a_way_to_the_lamp() {
        for m in &MAZES {
            let (home, _, _) = reachable(m);
            assert!(home, "{}: no way from the start to the center", m.name);
        }
    }

    #[test]
    fn mazes_grow_harder() {
        // more rings or more walls from one maze to the next, never fewer, and narrower gaps
        let size = |m: &Maze| (m.walls.len(), m.spokes.len());
        let narrowest = |m: &Maze| m.walls.iter().flat_map(|w| w.gaps.iter().map(|g| g.1)).min().unwrap();
        for pair in MAZES.windows(2) {
            assert!(size(&pair[1]) > size(&pair[0]), "{}", pair[1].name);
            assert!(narrowest(&pair[1]) <= narrowest(&pair[0]), "{}", pair[1].name);
        }
        // from the second maze on there is a way that leads nowhere near the lamp: more cells than the route needs
        for m in &MAZES[1..] {
            let (_, seen, cells) = reachable(m);
            assert!(seen > m.walls.len() || cells > m.walls.len(), "{}", m.name);
        }
    }

    #[test]
    fn names_are_unique_and_short() {
        for (i, m) in MAZES.iter().enumerate() {
            assert!(m.name.len() <= 14, "{}", m.name);
            assert!(MAZES[i + 1..].iter().all(|o| o.name != m.name));
        }
    }

    #[test]
    fn gap_ends_sit_on_the_wall_around_the_gap() {
        let m = &MAZES[0];
        let p = Prep::new(m);
        // the first maze's lamp wall has its gap at the bottom
        let ring = &p.rings()[0];
        assert!(ring.gap_at(0, 100).is_some());
        assert!(ring.gap_at(0, -100).is_none());
        assert!(ring.gap_at(100, 0).is_none());
        assert!(ring.gap_at(-100, 0).is_none());
        // the start is at the top, in the middle of the outer lane
        assert_eq!(p.start, (0, -171));
        assert_eq!(p.inner(), 46);
        assert_eq!(turns(-90), turns(270));
    }
}
