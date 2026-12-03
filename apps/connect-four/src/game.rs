// The game around the engine: whose stones are where, who moves, how it ended, the levels and the stored settings.
// Pure, tested on the host.

use crate::engine::{Config, H, Pos, W, bit, fours, has_four};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    You,
    Bot,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Won,
    Lost,
    Draw,
}

impl Outcome {
    /// Index into a level's tally.
    pub fn index(self) -> usize {
        match self {
            Outcome::Won => 0,
            Outcome::Lost => 1,
            Outcome::Draw => 2,
        }
    }
}

pub const LEVELS: usize = 3;
pub const LEVEL_NAMES: [&str; LEVELS] = ["Easy", "Medium", "Hard"];

/// The search per level. Easy looks two plies ahead and picks at random among moves close to its best; Medium looks
/// six plies ahead and breaks exact ties at random; Hard deepens until its time (or node) budget runs out.
pub const CONFIGS: [Config; LEVELS] = [
    Config { depth: 2, nodes: 20_000, margin: 24, exact: true },
    Config { depth: 6, nodes: 300_000, margin: 0, exact: true },
    Config { depth: HARD_DEPTH, nodes: 2_000_000, margin: 0, exact: false },
];

/// Hard's deepest iteration: bounds the recursion. One negamax frame is 160 B on the watch (thumbv7em release build:
/// 36 B of saved registers + 124 B of locals), so 20 plies take ~3.2 KiB of the 8 KiB stack, plus ~0.6 KiB for
/// `main` and ~0.2 KiB for the leaf's heuristic.
pub const HARD_DEPTH: u8 = 20;

/// Wall-clock budget per bot move, ms, on top of the node budget.
pub const THINK_MS: [u32; LEVELS] = [400, 1200, 1500];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Game {
    pub you: u64,
    pub bot: u64,
    pub turn: Side,
    pub outcome: Option<Outcome>,
    /// The stones of the winning line(s), once someone has four.
    pub line: u64,
    /// The last stone dropped: (column, row).
    pub last: Option<(u8, u8)>,
}

impl Game {
    pub fn new(bot_first: bool) -> Game {
        Game { you: 0, bot: 0, turn: if bot_first { Side::Bot } else { Side::You }, outcome: None, line: 0, last: None }
    }

    /// The engine's view: the side to move first.
    pub fn pos(&self) -> Pos {
        match self.turn {
            Side::You => Pos::new(self.you, self.bot),
            Side::Bot => Pos::new(self.bot, self.you),
        }
    }

    pub fn stones(&self) -> u8 {
        (self.you | self.bot).count_ones() as u8
    }

    /// Stones the player dropped.
    pub fn your_moves(&self) -> u8 {
        self.you.count_ones() as u8
    }

    pub fn over(&self) -> bool {
        self.outcome.is_some()
    }

    pub fn can_drop(&self, col: usize) -> bool {
        !self.over() && self.pos().can_play(col)
    }

    /// The row the next stone in `col` lands on.
    pub fn height(&self, col: usize) -> usize {
        self.pos().height(col)
    }

    pub fn at(&self, col: usize, row: usize) -> Option<Side> {
        let b = bit(col, row);
        if self.you & b != 0 {
            Some(Side::You)
        } else if self.bot & b != 0 {
            Some(Side::Bot)
        } else {
            None
        }
    }

    /// Drops a stone of the side to move into `col`; returns its row, or None if it can't go there.
    pub fn drop(&mut self, col: usize) -> Option<usize> {
        if col >= W || !self.can_drop(col) {
            return None;
        }
        let row = self.height(col);
        let b = bit(col, row);
        let mine = match self.turn {
            Side::You => {
                self.you |= b;
                self.you
            }
            Side::Bot => {
                self.bot |= b;
                self.bot
            }
        };
        self.last = Some((col as u8, row as u8));
        if has_four(mine) {
            self.line = fours(mine);
            self.outcome = Some(if self.turn == Side::You { Outcome::Won } else { Outcome::Lost });
        } else if self.stones() as usize == W * H {
            self.outcome = Some(Outcome::Draw);
        }
        self.turn = if self.turn == Side::You { Side::Bot } else { Side::You };
        Some(row)
    }
}

// Stored settings: "C4", version, level, who starts, then wins/losses/draws per level as u16 LE. 23 bytes.

const MAGIC: [u8; 2] = *b"C4";
const VERSION: u8 = 1;
pub const BLOB: usize = 5 + LEVELS * 3 * 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Settings {
    pub level: u8,
    pub bot_first: bool,
    /// Per level: won, lost, drawn.
    pub tally: [[u16; 3]; LEVELS],
}

impl Settings {
    pub fn level(&self) -> usize {
        (self.level as usize).min(LEVELS - 1)
    }

    pub fn count(&mut self, outcome: Outcome) {
        let t = &mut self.tally[self.level()][outcome.index()];
        *t = t.saturating_add(1);
    }

    pub fn encode(&self) -> [u8; BLOB] {
        let mut b = [0u8; BLOB];
        b[..2].copy_from_slice(&MAGIC);
        b[2] = VERSION;
        b[3] = self.level;
        b[4] = self.bot_first as u8;
        for (l, t) in self.tally.iter().enumerate() {
            for (k, n) in t.iter().enumerate() {
                let at = 5 + (l * 3 + k) * 2;
                b[at..at + 2].copy_from_slice(&n.to_le_bytes());
            }
        }
        b
    }

    /// None for anything that isn't a blob this version wrote: the app then starts from the defaults.
    pub fn decode(b: &[u8]) -> Option<Settings> {
        if b.len() != BLOB || b[..2] != MAGIC || b[2] != VERSION || b[3] as usize >= LEVELS || b[4] > 1 {
            return None;
        }
        let mut s = Settings { level: b[3], bot_first: b[4] == 1, tally: [[0; 3]; LEVELS] };
        for l in 0..LEVELS {
            for k in 0..3 {
                let at = 5 + (l * 3 + k) * 2;
                s.tally[l][k] = u16::from_le_bytes([b[at], b[at + 1]]);
            }
        }
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Search, Tt};

    #[test]
    fn settings_round_trip() {
        let s = Settings { level: 2, bot_first: true, tally: [[1, 2, 3], [400, 0, 65535], [7, 8, 9]] };
        let b = s.encode();
        assert_eq!(b.len(), BLOB);
        assert_eq!(&b[..3], b"C4\x01");
        assert_eq!(Settings::decode(&b), Some(s));
        assert_eq!(Settings::decode(&Settings::default().encode()), Some(Settings::default()));
    }

    #[test]
    fn bad_blobs_load_as_nothing() {
        let good = Settings { level: 1, ..Settings::default() }.encode();
        assert_eq!(Settings::decode(&[]), None);
        assert_eq!(Settings::decode(&good[..BLOB - 1]), None);
        let mut long = [0u8; BLOB + 1];
        long[..BLOB].copy_from_slice(&good);
        assert_eq!(Settings::decode(&long), None);
        for (i, v) in [(0, b'X'), (2, 2), (3, 3), (4, 2)] {
            let mut b = good;
            b[i] = v;
            assert_eq!(Settings::decode(&b), None, "byte {i}");
        }
    }

    #[test]
    fn tallies_count_per_level_and_saturate() {
        let mut s = Settings { level: 1, ..Settings::default() };
        s.count(Outcome::Won);
        s.count(Outcome::Draw);
        s.level = 2;
        s.count(Outcome::Lost);
        assert_eq!(s.tally, [[0, 0, 0], [1, 0, 1], [0, 1, 0]]);
        s.tally[2][1] = u16::MAX;
        s.count(Outcome::Lost);
        assert_eq!(s.tally[2][1], u16::MAX);
    }

    #[test]
    fn turns_alternate_and_stones_stack() {
        let mut g = Game::new(false);
        assert_eq!(g.turn, Side::You);
        assert_eq!(g.drop(3), Some(0));
        assert_eq!(g.turn, Side::Bot);
        assert_eq!(g.drop(3), Some(1));
        assert_eq!(g.at(3, 0), Some(Side::You));
        assert_eq!(g.at(3, 1), Some(Side::Bot));
        assert_eq!(g.at(3, 2), None);
        assert_eq!(g.last, Some((3, 1)));
        assert_eq!(g.drop(7), None);
        let g = Game::new(true);
        assert_eq!(g.turn, Side::Bot);
    }

    #[test]
    fn a_full_column_takes_no_more() {
        let mut g = Game::new(false);
        for _ in 0..6 {
            assert!(g.drop(0).is_some());
        }
        assert!(!g.can_drop(0));
        assert_eq!(g.drop(0), None);
        assert_eq!(g.stones(), 6);
    }

    #[test]
    fn four_ends_the_game_with_its_line() {
        let mut g = Game::new(false);
        for c in [0, 0, 1, 1, 2, 2] {
            g.drop(c);
        }
        assert!(!g.over());
        g.drop(3);
        assert_eq!(g.outcome, Some(Outcome::Won));
        assert_eq!(g.line, bit(0, 0) | bit(1, 0) | bit(2, 0) | bit(3, 0));
        assert!(!g.can_drop(4));
        assert_eq!(g.drop(4), None);
        let mut g = Game::new(true);
        for c in [0, 6, 0, 6, 0, 6, 0] {
            g.drop(c);
        }
        assert_eq!(g.outcome, Some(Outcome::Lost));
    }

    #[test]
    fn a_full_board_without_four_is_a_draw() {
        // columns filled in this order make no four (rows alternate in pairs)
        let rows = ["1121122", "2212211", "1121122", "2212211", "1121122", "2212211"];
        let mut g = Game::new(false);
        // drop row by row; the owner of each cell must be the side to move, so drop in an order that alternates
        let mut cells: Vec<(usize, usize, Side)> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                cells.push((c, r, if ch == b'1' { Side::You } else { Side::Bot }));
            }
        }
        // play greedily: the lowest open cell owned by the side to move
        for _ in 0..42 {
            let pick = cells.iter().position(|&(c, r, s)| s == g.turn && g.height(c) == r).expect("a legal order");
            let (c, _, _) = cells.remove(pick);
            assert!(!g.over());
            g.drop(c);
        }
        assert_eq!(g.outcome, Some(Outcome::Draw));
        assert_eq!(g.line, 0);
    }

    /// Plays one game between two levels; returns the first level's result.
    fn duel(a: usize, b: usize, a_first: bool, seed: u32) -> Outcome {
        let mut tt = Box::new(Tt::new());
        let mut rng = seed;
        let mut g = Game::new(!a_first); // "You" is level a
        while !g.over() {
            let level = if g.turn == Side::You { a } else { b };
            let mut cfg = CONFIGS[level];
            let cap: u32 = std::env::var("C4_NODES").ok().and_then(|v| v.parse().ok()).unwrap_or(40_000);
            cfg.nodes = cfg.nodes.min(cap); // keep the debug test quick
            let c = Search::new(&mut tt, || false).choose(&g.pos(), cfg, &mut rng);
            assert!(g.drop(c.col as usize).is_some());
        }
        g.outcome.unwrap()
    }

    /// Nodes and depth per level over a few positions (`C4_FULL=1 cargo test --release -- --nocapture levels_cost`
    /// for Hard's full node budget; the default caps it to keep the debug run short).
    #[test]
    fn levels_cost() {
        let mut tt = Box::new(Tt::new());
        let full = std::env::var("C4_FULL").is_ok();
        for (level, cfg) in CONFIGS.iter().enumerate() {
            let mut cfg = *cfg;
            if !full {
                cfg.nodes = cfg.nodes.min(100_000);
            }
            let cfg = &cfg;
            let (mut max_nodes, mut min_depth, mut max_depth) = (0, u8::MAX, 0);
            for seed in 1..=12u32 {
                let mut g = Game::new(false);
                let mut rng = seed.wrapping_mul(2_654_435_761);
                // a few random opening moves, then a position to think about
                for _ in 0..(seed % 9 + 2) {
                    let cols: Vec<usize> = (0..W).filter(|&c| g.can_drop(c)).collect();
                    g.drop(cols[crate::engine::rand(&mut rng) as usize % cols.len()]);
                    if g.over() {
                        break;
                    }
                }
                if g.over() {
                    continue;
                }
                tt.clear();
                let c = Search::new(&mut tt, || false).choose(&g.pos(), *cfg, &mut rng);
                if c.depth > 0 {
                    max_nodes = max_nodes.max(c.nodes);
                    min_depth = min_depth.min(c.depth);
                    max_depth = max_depth.max(c.depth);
                }
            }
            println!("{}: up to {max_nodes} nodes, depth {min_depth}..{max_depth}", LEVEL_NAMES[level]);
            assert!(max_nodes <= cfg.nodes + crate::engine::POLL_NODES);
        }
    }

    #[test]
    fn harder_levels_beat_easier_ones() {
        let (mut hard, mut medium, mut top) = ([0; 3], [0; 3], [0; 3]);
        let games: u32 = std::env::var("C4_GAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
        for seed in 1..=games {
            hard[duel(2, 0, seed % 2 == 0, seed * 7919).index()] += 1;
            medium[duel(1, 0, seed % 2 == 1, seed * 104_729).index()] += 1;
            top[duel(2, 1, seed % 2 == 1, seed * 15_485_863).index()] += 1;
        }
        println!("won/lost/drawn: hard-easy {hard:?} medium-easy {medium:?} hard-medium {top:?}");
        assert!(hard[0] >= 5, "hard vs easy: {hard:?}");
        assert!(medium[0] >= 4, "medium vs easy: {medium:?}");
        assert!(top[0] > top[1], "hard vs medium: {top:?}");
    }
}
