//! Test only: a player who tilts one way, waits for the ball to lie still, then tilts another way. It proves that
//! every maze can be played without timing, in the same physics the watch runs, and it writes the tilt scripts
//! for the emulator runs.

use crate::maze::{Dir, MAZES, Maze, Prep, turns};
use crate::physics::{Ball, step};
use crate::tilt::push;
use std::collections::{HashMap, VecDeque};

/// The tilt a careful player holds, in mg: about ten degrees.
pub const HOLD: i32 = 180;
/// Sixteen ways to tilt.
const WAYS: i32 = 16;
/// The longest a tilt is held, in ticks: eight seconds.
const LONGEST: u32 = 240;

fn tilt(deg: i32, size: i32) -> (i32, i32) {
    let d = Dir::at(turns(deg));
    ((d.x * size) >> 14, (d.y * size) >> 14)
}

/// Holds a tilt until the ball has lain still for half a second. Returns where it ends, and whether it got home.
pub fn hold(p: &Prep, mut b: Ball, deg: i32, size: i32) -> (Ball, bool) {
    let (ax, ay) = push(tilt(deg, size));
    let mut still = 0;
    for _ in 0..LONGEST {
        let was = b.px();
        if step(p, &mut b, ax, ay).home {
            return (b, true);
        }
        still = if b.px() == was { still + 1 } else { 0 };
        if still >= 15 {
            break;
        }
    }
    (Ball { vx: 0, vy: 0, ..b }, false)
}

/// A tilt counts as a move only if a hand that is a little off, in direction or in strength, ends in the same place.
fn steady(p: &Prep, b: Ball, deg: i32) -> Option<(Ball, bool)> {
    let (end, home) = hold(p, b, deg, HOLD);
    for (d, size) in [(deg - 5, HOLD), (deg + 5, HOLD), (deg, HOLD - 40), (deg, HOLD + 60)] {
        let (other, other_home) = hold(p, b, d, size);
        let apart = (other.px().0 - end.px().0).abs().max((other.px().1 - end.px().1).abs());
        // five degrees along the rim is 17 pixels: the same stretch of the same lane, not the same spot
        if other_home != home || (!home && apart > 30) {
            return None;
        }
    }
    Some((end, home))
}

/// The shortest list of tilts, in degrees, that brings the ball from the start to the lamp.
pub fn plan(m: &Maze) -> Option<Vec<i32>> {
    let p = Prep::new(m);
    let key = |b: &Ball| (b.px().0.div_euclid(6), b.px().1.div_euclid(6));
    let start = Ball::at(p.start);
    let mut from: HashMap<(i32, i32), Option<((i32, i32), i32)>> = HashMap::from([(key(&start), None)]);
    let mut queue = VecDeque::from([start]);
    while let Some(b) = queue.pop_front() {
        for way in 0..WAYS {
            let deg = way * 360 / WAYS;
            let Some((end, home)) = steady(&p, b, deg) else { continue };
            if home {
                let mut moves = vec![deg];
                let mut at = key(&b);
                while let Some(Some((before, deg))) = from.get(&at) {
                    moves.push(*deg);
                    at = *before;
                }
                moves.reverse();
                return Some(moves);
            }
            if !from.contains_key(&key(&end)) {
                from.insert(key(&end), Some((key(&b), deg)));
                queue.push_back(end);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::playing;
    use crate::model::{Screen, TICK_MS};

    /// The sensor reading, in the app's axes, that tilts the ball's way `deg` by `HOLD` from lying flat.
    fn reading(deg: i32) -> [i16; 3] {
        let (x, y) = tilt(deg, HOLD);
        // the ball goes to (-x, +y) of the reading
        [-x as i16, y as i16, 983]
    }

    #[test]
    fn every_maze_can_be_played_one_still_tilt_at_a_time() {
        for (i, m) in MAZES.iter().enumerate() {
            let moves = plan(m).unwrap_or_else(|| panic!("{}: no way to the lamp by still tilts", m.name));
            assert!(moves.len() <= 30, "{}: {} tilts", m.name, moves.len());
            println!("{}: {moves:?}", m.name);
            // the same tilts through the whole game, sensor batches and all, each held for five seconds
            let mut g = playing(i, 0);
            let mut now = 2_000;
            'moves: for &deg in &moves {
                for tick in 0..150 {
                    if tick % 6 == 0 {
                        g.samples(&[reading(deg); 5], now);
                    }
                    now += TICK_MS;
                    if g.tick(now).redraw {
                        break 'moves;
                    }
                }
            }
            assert_eq!(g.screen, Screen::Done, "{}: the game did not follow the plan", m.name);
            assert!(g.new_best && g.bests[i] == g.time);
        }
    }

    #[test]
    fn no_tilt_from_the_start_is_already_home() {
        for m in &MAZES {
            let p = Prep::new(m);
            for way in 0..WAYS {
                assert!(!hold(&p, Ball::at(p.start), way * 360 / WAYS, HOLD).1, "{}", m.name);
            }
        }
    }
}
