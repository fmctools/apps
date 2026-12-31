//! The bees. Each one circles the swarm's middle on its own loop; how wide and how fast comes from `level`
//! (0 at the starting pulse, `ONE` at the target, negative above the start). A bee that is told to land eases from
//! its loop to its place in the cluster that hangs under the branch, the top row first.

use cmf_wp2_ui::motion::{cos, ease_in_out, lerp, sin};
use cmf_wp2_ui::ONE;

pub const N: usize = 36;
/// The last bees land one a second while the drop holds; the others follow the drop itself.
pub const HOLD_BEES: usize = 8;

/// A bee's body, and how far a lifted wing reaches above it.
pub const BODY_W: i32 = 12;
pub const BODY_H: i32 = 6;
pub const WING_UP: i32 = 4;

/// How long a bee takes from its loop to the cluster, or back.
const LAND_MS: i32 = 1600;
/// The swarm takes about this long to follow a change of level.
const FOLLOW_MS: i32 = 1200;
/// Wings change every this many ms.
const WING_MS: u32 = 80;

/// The cluster: bees per row, under the branch.
const ROWS: [i32; 8] = [5, 6, 6, 6, 5, 4, 3, 1];
const CLUSTER_X: i32 = 247;
const CLUSTER_Y: i32 = 281;
const PITCH_X: i32 = 14;
const PITCH_Y: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wing {
    Up,
    Down,
    Folded,
}

/// Where a bee is drawn: the middle of its body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub x: i32,
    pub y: i32,
    pub left: bool,
    pub wing: Wing,
}

impl Pose {
    /// Everything the bee can cover, `[x0, y0, x1, y1)`.
    pub fn bounds(&self) -> [i32; 4] {
        let (x, y) = (self.x - BODY_W / 2, self.y - BODY_H / 2);
        [x, y - WING_UP, x + BODY_W, y + BODY_H]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bee {
    /// Where on its loop, in 1/256 of the u16 turn.
    turn: u32,
    /// The slow in-and-out of its loop, same unit.
    sway: u32,
    /// 0 on its loop, `ONE` in the cluster.
    land: i32,
}

/// What makes bee `i` its own: loop size (of `ONE`), turn speed, direction, sway speed.
fn nature(i: usize) -> (i32, u32, bool, u32) {
    let h = (i as u32 + 1).wrapping_mul(2_654_435_761);
    let size = 440 + (h >> 8 & 0x1FF) as i32 * 584 / 512;
    let speed = 2400 + (h >> 17 & 0xFF) * 9;
    let sway = 900 + (h >> 3 & 0x7F) * 14;
    (size, speed, h >> 30 & 1 == 1, sway)
}

/// The place of bee `i` in the cluster.
pub fn slot(i: usize) -> (i32, i32) {
    let mut first = 0;
    for (row, &count) in ROWS.iter().enumerate() {
        if (i as i32) < first + count {
            let column = i as i32 - first;
            // a pixel or two off the grid, so the cluster reads as bees and not as a block
            let h = (i as u32 + 7).wrapping_mul(2_246_822_519);
            let (jx, jy) = ((h >> 9 & 3) as i32 - 1, (h >> 20 & 1) as i32);
            return (CLUSTER_X + (2 * column - (count - 1)) * PITCH_X / 2 + jx, CLUSTER_Y + row as i32 * PITCH_Y + jy);
        }
        first += count;
    }
    (CLUSTER_X, CLUSTER_Y)
}

/// The loop for a level: middle x, middle y, half width, half height, and the speed (of `ONE`).
pub fn field(k: i32) -> [i32; 5] {
    if k >= 0 {
        [lerp(245, 247, k), lerp(206, 296, k), lerp(150, 58, k), lerp(122, 40, k), lerp(ONE, 380, k)]
    } else {
        [245, 206, lerp(150, 186, -k), lerp(122, 148, -k), lerp(ONE, 1500, -k)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swarm {
    bees: [Bee; N],
    /// The level the swarm shows now; it follows the level it is given.
    pub k: i32,
    clock: u32,
}

impl Swarm {
    pub fn new(seed: u32) -> Self {
        let mut bees = [Bee::default(); N];
        let mut r = seed | 1;
        for b in &mut bees {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            b.turn = r & 0xFF_FFFF;
            b.sway = r.rotate_left(11) & 0xFF_FFFF;
        }
        Swarm { bees, k: 0, clock: 0 }
    }

    /// `dt` ms later. `settled`: how many bees belong in the cluster now.
    pub fn advance(&mut self, dt: u32, level: i32, settled: usize) {
        let dt = dt.min(250) as i32;
        self.clock = self.clock.wrapping_add(dt as u32);
        let gap = level.clamp(-ONE, ONE) - self.k;
        let step = gap * dt / FOLLOW_MS;
        self.k += if step != 0 { step } else { gap.signum() };
        let speed = field(self.k)[4];
        for (i, b) in self.bees.iter_mut().enumerate() {
            let (_, turn, back, sway) = nature(i);
            let d = turn * speed as u32 / ONE as u32 * dt as u32;
            b.turn = if back { b.turn.wrapping_sub(d) } else { b.turn.wrapping_add(d) } & 0xFF_FFFF;
            b.sway = b.sway.wrapping_add(sway * dt as u32) & 0xFF_FFFF;
            let step = (ONE * dt / LAND_MS).max(1);
            b.land = if i < settled { (b.land + step).min(ONE) } else { (b.land - step).max(0) };
        }
    }

    pub fn pose(&self, i: usize) -> Pose {
        let b = &self.bees[i];
        let (size, _, back, _) = nature(i);
        let (sx, sy) = slot(i);
        if b.land >= ONE {
            return Pose { x: sx, y: sy, left: i % 2 == 1, wing: Wing::Folded };
        }
        let [cx, cy, rx, ry, _] = field(self.k);
        let a = (b.turn >> 8) as u16;
        // the loop breathes in and out by a fifth, and the bee bobs a pixel or two
        let reach = size * (820 + 204 * sin((b.sway >> 8) as u16) / 16384) / ONE;
        let bob = 2 * sin((self.clock.wrapping_mul(53).wrapping_add(i as u32 * 9000)) as u16) / 16384;
        let fx = cx + ((rx * reach / ONE * cos(a) + 8192) >> 14);
        let fy = cy + ((ry * reach / ONE * sin(a) + 8192) >> 14) + bob;
        let e = ease_in_out(b.land);
        let flap = (self.clock / WING_MS + i as u32) & 1 == 0;
        Pose {
            x: lerp(fx, sx, e),
            y: lerp(fy, sy, e),
            left: (sin(a) > 0) != back,
            wing: if flap { Wing::Up } else { Wing::Down },
        }
    }

    /// Bees in the cluster and at rest.
    pub fn landed(&self) -> usize {
        self.bees.iter().filter(|b| b.land >= ONE).count()
    }

    /// Every bee at rest in the cluster at once, as the result screen shows them.
    pub fn settle_all(&mut self) {
        for b in &mut self.bees {
            b.land = ONE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::geom;

    fn run(s: &mut Swarm, ms: u32, level: i32, settled: usize) {
        for _ in 0..ms / 40 {
            s.advance(40, level, settled);
        }
    }

    fn spread(s: &Swarm) -> i32 {
        let [cx, cy, ..] = field(s.k);
        (0..N).map(|i| s.pose(i)).map(|p| (p.x - cx).abs() + (p.y - cy).abs()).sum::<i32>() / N as i32
    }

    fn travel(s: &mut Swarm, level: i32) -> i32 {
        run(s, 4000, level, 0);
        let mut total = 0;
        for _ in 0..50 {
            let before: Vec<Pose> = (0..N).map(|i| s.pose(i)).collect();
            s.advance(40, level, 0);
            total += (0..N).map(|i| (s.pose(i).x - before[i].x).abs() + (s.pose(i).y - before[i].y).abs()).sum::<i32>();
        }
        total
    }

    #[test]
    fn the_cluster_has_a_place_for_every_bee_and_no_two_share_one() {
        assert_eq!(ROWS.iter().sum::<i32>(), N as i32);
        for i in 0..N {
            for j in 0..i {
                let (a, b) = (slot(i), slot(j));
                assert!((a.0 - b.0).abs() >= PITCH_X - 3 || (a.1 - b.1).abs() >= PITCH_Y - 1, "{i} {j}");
            }
        }
        // the top row comes first, so the cluster grows down from the branch
        assert!(slot(0).1 < slot(N - 1).1);
    }

    #[test]
    fn a_lower_pulse_draws_the_swarm_in_and_slows_it_and_a_higher_one_spreads_it() {
        let mut s = Swarm::new(7);
        let wide = spread(&s);
        let fast = travel(&mut s.clone(), 0);
        run(&mut s, 6000, ONE, 0);
        assert!(spread(&s) * 2 < wide, "{} {wide}", spread(&s));
        assert!(travel(&mut s.clone(), ONE) * 3 < fast);
        let mut up = Swarm::new(7);
        run(&mut up, 6000, -ONE, 0);
        assert!(up.k == -ONE && spread(&up) > wide);
        assert!(travel(&mut up.clone(), -ONE) > fast);
        // a level out of range is clamped
        let mut over = Swarm::new(7);
        run(&mut over, 6000, -5 * ONE, 0);
        assert_eq!(over.k, -ONE);
    }

    #[test]
    fn bees_land_one_by_one_in_order_and_lift_off_again() {
        let mut s = Swarm::new(3);
        run(&mut s, 3000, ONE / 2, 14);
        assert_eq!(s.landed(), 14);
        for i in 0..N {
            let p = s.pose(i);
            assert_eq!(p.wing == Wing::Folded, i < 14, "{i}");
            if i < 14 {
                assert_eq!((p.x, p.y), slot(i));
            }
        }
        run(&mut s, 3000, 0, 0);
        assert_eq!(s.landed(), 0);
        run(&mut s, 3000, ONE, N);
        assert_eq!(s.landed(), N);
        // a landed swarm is still
        let before: Vec<Pose> = (0..N).map(|i| s.pose(i)).collect();
        run(&mut s, 2000, ONE, N);
        assert_eq!(before, (0..N).map(|i| s.pose(i)).collect::<Vec<_>>());
    }

    #[test]
    fn a_landing_bee_moves_a_little_each_frame() {
        let mut s = Swarm::new(5);
        run(&mut s, 2000, ONE, 0);
        let mut last = s.pose(0);
        for _ in 0..60 {
            s.advance(40, ONE, 1);
            let p = s.pose(0);
            assert!((p.x - last.x).abs() <= 24 && (p.y - last.y).abs() <= 24, "{last:?} {p:?}");
            last = p;
        }
        assert_eq!((last.x, last.y), slot(0));
    }

    #[test]
    fn every_bee_stays_on_the_round_screen_clear_of_the_top_and_the_line_under_the_swarm() {
        for (seed, level) in [(1, 0), (2, -ONE), (3, ONE), (4, ONE / 2), (5, -ONE / 2)] {
            let mut s = Swarm::new(seed);
            for step in 0..1500 {
                s.advance(40, level, if step > 700 { step % N } else { 0 });
                for i in 0..N {
                    let [x0, y0, x1, y1] = s.pose(i).bounds();
                    assert!(geom::inside(x0, y0) && geom::inside(x1 - 1, y0), "{level} {i}");
                    assert!(geom::inside(x0, y1 - 1) && geom::inside(x1 - 1, y1 - 1), "{level} {i}");
                    assert!(y0 > 32 && y1 <= crate::view::LINE_Y, "{level} {i}: {y0}..{y1}");
                }
            }
        }
    }
}
