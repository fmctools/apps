// Unlocks are derived from permanent records, so there is only one source of truth.
pub const SHIPS: [&str; 15] = [
    "Comet", "Kestrel", "Prism", "Nova", "Eclipse", "Viper", "Manta", "Pulsar", "Talon", "Mirage", "Titan", "Specter",
    "Quasar", "Phoenix", "Zenith",
];
pub const BADGES: usize = 20;
pub const PLATINUM: usize = BADGES - 1;
pub const SAVE_LEN: usize = 37;

pub struct Badge {
    pub title: &'static str,
    pub goal: &'static str,
    pub current: u32,
    pub target: u32,
    pub ship: Option<usize>,
}
impl Badge {
    pub fn earned(&self) -> bool {
        self.current >= self.target
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub runs: u32,
    pub stars: u32,
    pub seconds: u32,
    pub dodges: u32,
    pub bosses: u32,
    pub streak: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Save {
    pub best: u32,
    pub sensitivity: usize,
    pub haptics: bool,
    pub effects: bool,
    pub stats: Stats,
    pub ship: usize,
}

fn checksum(bytes: &[u8]) -> [u8; 2] {
    bytes
        .iter()
        .fold(0u16, |a, &v| a.rotate_left(3) ^ v as u16)
        .to_le_bytes()
}
impl Save {
    pub fn badge(&self, index: usize) -> Badge {
        if index == PLATINUM {
            return Badge {
                title: "Platinum",
                goal: "Earn all 19 other badges",
                current: (0..PLATINUM).filter(|&i| self.challenge(i).earned()).count() as u32,
                target: PLATINUM as u32,
                ship: Some(14),
            };
        }
        self.challenge(index)
    }
    fn challenge(&self, index: usize) -> Badge {
        let s = self.stats;
        let (title, goal, current, target, ship) = match index {
            0 => ("Liftoff", "Complete a run", s.runs, 1, None),
            1 => ("Stargazer", "Collect 5 stars in total", s.stars, 5, Some(1)),
            2 => ("In Orbit", "Survive 60 seconds", s.seconds, 60, None),
            3 => ("Slipstream", "Dodge 20 hazards in total", s.dodges, 20, Some(2)),
            4 => ("Giant Slayer", "Survive a boss battle", s.bosses, 1, Some(3)),
            5 => ("On Fire", "Get 10 stars without a hit", s.streak, 10, Some(4)),
            6 => ("Veteran", "Complete 10 runs", s.runs, 10, None),
            7 => ("Star Atlas", "Collect 100 stars in total", s.stars, 100, None),
            8 => ("Ace", "Score 1000 in one run", self.best, 1000, None),
            9 => ("Deep Space", "Survive 180 seconds", s.seconds, 180, None),
            10 => (
                "Thread the Needle",
                "Dodge 500 hazards in total",
                s.dodges,
                500,
                Some(5),
            ),
            11 => ("Star Catcher", "Collect 500 stars in total", s.stars, 500, Some(6)),
            12 => ("High Voltage", "Score 2500 in one run", self.best, 2500, Some(7)),
            13 => ("Untouchable", "Get 30 stars without a hit", s.streak, 30, Some(8)),
            14 => ("Long Haul", "Survive 240 seconds", s.seconds, 240, Some(9)),
            15 => ("Boss Hunter", "Beat 30 bosses in total", s.bosses, 30, Some(10)),
            16 => ("Ghost Flight", "Get 50 stars without a hit", s.streak, 50, Some(11)),
            17 => ("Supernova", "Score 5000 in one run", self.best, 5000, Some(12)),
            18 => ("Beyond Time", "Survive 360 seconds", s.seconds, 360, Some(13)),
            _ => unreachable!(),
        };
        Badge {
            title,
            goal,
            current,
            target,
            ship,
        }
    }
    pub fn earned_mask(&self) -> u32 {
        (0..BADGES).fold(0, |mask, i| mask | ((self.badge(i).earned() as u32) << i))
    }
    pub fn requirement(&self, ship: usize) -> Option<Badge> {
        (0..BADGES).map(|i| self.badge(i)).find(|b| b.ship == Some(ship))
    }
    pub fn unlocked(&self, ship: usize) -> bool {
        ship == 0 || self.requirement(ship).is_some_and(|b| b.earned())
    }
    pub fn bytes(self) -> [u8; SAVE_LEN] {
        let mut b = [0; SAVE_LEN];
        b[..6].copy_from_slice(&[
            b'O',
            b'R',
            2,
            self.sensitivity as u8,
            self.haptics as u8,
            self.effects as u8,
        ]);
        let s = self.stats;
        for (chunk, n) in b[6..34]
            .chunks_exact_mut(4)
            .zip([self.best, s.runs, s.stars, s.seconds, s.dodges, s.bosses, s.streak])
        {
            chunk.copy_from_slice(&n.to_le_bytes());
        }
        b[34] = self.ship as u8;
        let sum = checksum(&b[..35]);
        b[35..].copy_from_slice(&sum);
        b
    }
    pub fn load(b: &[u8]) -> Self {
        let mut save = Self {
            best: 0,
            sensitivity: 1,
            haptics: true,
            effects: true,
            stats: Stats::default(),
            ship: 0,
        };
        // Version 1 was the 12-byte record used through Ring Rush 0.2.
        if !matches!((b.get(2), b.len()), (Some(1), 12) | (Some(2), SAVE_LEN))
            || &b[..2] != b"OR"
            || b[3] > 2
            || b[4] > 1
            || b[5] > 1
            || checksum(&b[..b.len() - 2]) != b[b.len() - 2..]
        {
            return save;
        }
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        save.best = word(6);
        save.sensitivity = b[3] as usize;
        save.haptics = b[4] != 0;
        save.effects = b[5] != 0;
        if b[2] == 2 {
            save.stats = Stats {
                runs: word(10),
                stars: word(14),
                seconds: word(18),
                dodges: word(22),
                bosses: word(26),
                streak: word(30),
            };
            if save.unlocked(b[34] as usize) {
                save.ship = b[34] as usize
            }
        }
        save
    }
}
