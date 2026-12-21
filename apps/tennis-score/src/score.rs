//! A tennis match, best of three sets: points, games and sets for you and for them, a tiebreak at six games all,
//! and the last six scores for the crown to go back to.

/// The saved blob: the magic, then points, games and sets for you and them.
const MAGIC: &[u8; 2] = b"T1";
pub const BLOB_LEN: usize = 8;
/// How many scores back the crown can go.
const UNDO: usize = 6;
/// A tiebreak shows each side's real count; only a tie past this steps both back by one, so no count needs three
/// digits. No tiebreak comes near it.
const TIEBREAK_MAX: u8 = 98;

pub const YOU: usize = 0;
pub const THEM: usize = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub points: [u8; 2],
    pub games: [u8; 2],
    pub sets: [u8; 2],
}

/// What a tap or a turn did, for the motor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buzz {
    None,
    /// A point.
    Tick,
    /// A game.
    Double,
    /// A set.
    Done,
}

impl Score {
    pub fn tiebreak(&self) -> bool {
        self.games == [6, 6]
    }

    /// Two sets won ends the match.
    pub fn over(&self) -> bool {
        self.sets[YOU] == 2 || self.sets[THEM] == 2
    }

    /// The winner once the match is over.
    pub fn winner(&self) -> Option<usize> {
        if self.sets[YOU] == 2 {
            Some(YOU)
        } else if self.sets[THEM] == 2 {
            Some(THEM)
        } else {
            None
        }
    }

    /// What `side` has in the current game: "0", "15", "30", "40", "Ad", or the count in a tiebreak.
    pub fn point_name(&self, side: usize, out: &mut crate::line::Line<4>) {
        let (mine, theirs) = (self.points[side], self.points[1 - side]);
        if self.tiebreak() {
            out.num(u32::from(mine));
        } else if mine >= 3 && theirs >= 3 {
            out.push(if mine > theirs { "Ad" } else { "40" });
        } else {
            out.push(["0", "15", "30", "40"][usize::from(mine.min(3))]);
        }
    }

    /// Points it takes to win the current game, and the most either side's count may stand at.
    fn limits(&self) -> (u8, u8) {
        if self.tiebreak() { (7, TIEBREAK_MAX) } else { (4, 4) }
    }

    /// A point to `side`.
    fn point(&mut self, side: usize) -> Buzz {
        let (need, max) = self.limits();
        self.points[side] += 1;
        let [a, b] = self.points;
        if a.max(b) >= need && a.abs_diff(b) >= 2 {
            return self.game(side);
        }
        // in a game, after deuce only the lead counts, so the numbers stay small; a tiebreak shows its real count
        if a == b && a > max {
            self.points = [a - 1, b - 1];
        }
        Buzz::Tick
    }

    /// Points a game in progress can stand at: no count past the limit, and nobody has won it yet.
    fn sane_points(&self) -> bool {
        let (need, max) = self.limits();
        let [a, b] = self.points;
        a.max(b) <= max + 1 && !(a == b && a > max) && !(a.max(b) >= need && a.abs_diff(b) >= 2)
    }

    fn game(&mut self, side: usize) -> Buzz {
        self.points = [0, 0];
        self.games[side] += 1;
        let [a, b] = self.games;
        let high = a.max(b);
        if high == 7 || (high == 6 && a.abs_diff(b) >= 2) {
            self.sets[side] += 1;
            self.games = [0, 0];
            Buzz::Done
        } else {
            Buzz::Double
        }
    }
}

#[derive(Debug)]
pub struct Model {
    pub score: Score,
    /// The scores before the last changes, newest first; kept while the app is open.
    past: [Option<Score>; UNDO],
}

impl Model {
    pub fn new() -> Model {
        Model { score: Score::default(), past: [None; UNDO] }
    }

    fn remember(&mut self) {
        self.past.copy_within(0..UNDO - 1, 1);
        self.past[0] = Some(self.score);
    }

    /// A point to `side`; nothing once the match is over.
    pub fn point(&mut self, side: usize) -> Buzz {
        if self.score.over() {
            return Buzz::None;
        }
        self.remember();
        self.score.point(side)
    }

    /// Starts again at love all; the crown can still go back to the old score.
    pub fn new_match(&mut self) {
        self.remember();
        self.score = Score::default();
    }

    /// The crown turned back: the score before the last change. `false` if there is none.
    pub fn undo(&mut self) -> bool {
        let Some(s) = self.past[0] else { return false };
        self.score = s;
        self.past.copy_within(1..UNDO, 0);
        self.past[UNDO - 1] = None;
        true
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        let s = &self.score;
        out[..2].copy_from_slice(MAGIC);
        out[2..].copy_from_slice(&[s.points[0], s.points[1], s.games[0], s.games[1], s.sets[0], s.sets[1]]);
        BLOB_LEN
    }

    /// A blob that is not a sane score is ignored.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() != BLOB_LEN || &b[..2] != MAGIC {
            return;
        }
        let s = Score { points: [b[2], b[3]], games: [b[4], b[5]], sets: [b[6], b[7]] };
        if s.games.iter().all(|&g| g <= 6) && s.sets.iter().all(|&n| n <= 2) && s.sane_points() {
            self.score = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::Line;

    fn names(m: &Model) -> (String, String) {
        let name = |side| {
            let mut l = Line::new();
            m.score.point_name(side, &mut l);
            l.as_str().to_string()
        };
        (name(YOU), name(THEM))
    }

    fn game(m: &mut Model, side: usize) -> Buzz {
        let mut last = Buzz::None;
        for _ in 0..4 {
            last = m.point(side);
        }
        last
    }

    #[test]
    fn points_count_like_tennis() {
        let mut m = Model::new();
        assert_eq!(names(&m), ("0".into(), "0".into()));
        assert_eq!(m.point(YOU), Buzz::Tick);
        assert_eq!(names(&m), ("15".into(), "0".into()));
        m.point(YOU);
        m.point(THEM);
        assert_eq!(names(&m), ("30".into(), "15".into()));
        m.point(YOU);
        m.point(THEM);
        m.point(THEM);
        assert_eq!(names(&m), ("40".into(), "40".into()));
        m.point(THEM);
        assert_eq!(names(&m), ("40".into(), "Ad".into()));
        m.point(YOU);
        assert_eq!(names(&m), ("40".into(), "40".into()));
        // deuce many times over: the counts stay small
        for _ in 0..20 {
            m.point(YOU);
            m.point(THEM);
        }
        assert!(m.score.points[YOU] <= 5);
        m.point(YOU);
        assert_eq!(names(&m), ("Ad".into(), "40".into()));
        assert_eq!(m.point(YOU), Buzz::Double);
        assert_eq!(m.score.games, [1, 0]);
        assert_eq!(m.score.points, [0, 0]);
    }

    #[test]
    fn sets_tiebreak_and_match() {
        let mut m = Model::new();
        for _ in 0..5 {
            game(&mut m, YOU);
        }
        assert_eq!(game(&mut m, YOU), Buzz::Done);
        assert_eq!((m.score.sets, m.score.games), ([1, 0], [0, 0]));
        // 6-5 is not a set yet, 7-5 is
        for _ in 0..5 {
            game(&mut m, YOU);
            game(&mut m, THEM);
        }
        assert_eq!(game(&mut m, THEM), Buzz::Double);
        assert_eq!(m.score.games, [5, 6]);
        game(&mut m, YOU);
        assert!(m.score.tiebreak());
        // tiebreak to seven by two, shown as counts
        for _ in 0..6 {
            m.point(YOU);
            m.point(THEM);
        }
        assert_eq!(names(&m), ("6".into(), "6".into()));
        m.point(THEM);
        assert_eq!(names(&m), ("6".into(), "7".into()));
        // past seven all the tiebreak shows the real count
        m.point(YOU);
        m.point(YOU);
        assert_eq!(names(&m), ("8".into(), "7".into()));
        m.point(THEM);
        assert_eq!(names(&m), ("8".into(), "8".into()));
        for _ in 0..3 {
            m.point(YOU);
            m.point(THEM);
        }
        assert_eq!(names(&m), ("11".into(), "11".into()));
        m.point(THEM);
        assert_eq!(names(&m), ("11".into(), "12".into()));
        assert_eq!(m.point(THEM), Buzz::Done);
        assert_eq!(m.score.sets, [1, 1]);
        for _ in 0..6 {
            game(&mut m, THEM);
        }
        assert!(m.score.over());
        assert_eq!(m.score.winner(), Some(THEM));
        let before = m.score;
        assert_eq!(m.point(YOU), Buzz::None);
        assert_eq!(m.score, before);
    }

    #[test]
    fn crown_goes_back_six_scores() {
        let mut m = Model::new();
        assert!(!m.undo());
        for _ in 0..8 {
            m.point(YOU);
        }
        assert_eq!(m.score.games, [2, 0]);
        for _ in 0..6 {
            assert!(m.undo());
        }
        assert_eq!((m.score.games, m.score.points), ([0, 0], [2, 0]));
        assert!(!m.undo());
        // a new match can be taken back too
        m.point(THEM);
        m.new_match();
        assert_eq!(m.score, Score::default());
        assert!(m.undo());
        assert_eq!(m.score.points, [2, 1]);
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        for _ in 0..6 {
            game(&mut m, YOU);
        }
        game(&mut m, THEM);
        m.point(YOU);
        let mut out = [0u8; BLOB_LEN];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.score, m.score);
        let mut bad = out;
        bad[6] = 3;
        let mut none = Model::new();
        none.load(&bad);
        assert_eq!(none.score, Score::default());
        none.load(&out[..4]);
        assert_eq!(none.score, Score::default());
        // a tiebreak at 12-12 loads; a won game or a deuce count past the limit does not
        let blob = |p: [u8; 2], g: [u8; 2]| [b'T', b'1', p[0], p[1], g[0], g[1], 0, 1];
        none.load(&blob([12, 12], [6, 6]));
        assert_eq!(none.score.points, [12, 12]);
        let mut none = Model::new();
        for bad in [blob([12, 12], [5, 6]), blob([9, 7], [6, 6]), blob([4, 2], [1, 1]), blob([5, 5], [1, 1])] {
            none.load(&bad);
            assert_eq!(none.score, Score::default(), "{bad:?}");
        }
        none.load(&blob([5, 4], [1, 1]));
        assert_eq!(none.score.points, [5, 4]);
    }
}
