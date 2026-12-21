//! A race distance, the finish time you want, and the pace that takes: per mile and per kilometer.

use crate::line::Line;

/// The saved blob: the magic, the race, the goal in seconds.
const MAGIC: &[u8; 2] = b"R1";
pub const BLOB_LEN: usize = 5;
pub const RACES: u8 = 5;
const NAMES: [&str; RACES as usize] = ["1 mile", "5K", "10K", "Half", "Marathon"];
/// Each race in millimeters.
const LENGTH_MM: [u64; RACES as usize] = [1_609_344, 5_000_000, 10_000_000, 21_097_500, 42_195_000];
const MILE_MM: u64 = 1_609_344;
const KM_MM: u64 = 1_000_000;
/// An easy starting goal for each race.
const START: [u16; RACES as usize] = [480, 1800, 3600, 7200, 14_400];
const GOAL_MIN: i32 = 60;
/// 9:59:59.
const GOAL_MAX: i32 = 35_999;

/// What the crown changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Race,
    Hours,
    Minutes,
    Seconds,
}

impl Field {
    fn seconds(self) -> i32 {
        match self {
            Field::Race => 0,
            Field::Hours => 3600,
            Field::Minutes => 60,
            Field::Seconds => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub race: u8,
    /// The finish time in seconds.
    pub goal: u16,
    /// Not saved: the app opens on the minutes.
    pub field: Field,
}

impl Plan {
    pub fn new() -> Plan {
        Plan { race: 1, goal: START[1], field: Field::Minutes }
    }

    pub fn name(&self) -> &'static str {
        NAMES[usize::from(self.race)]
    }

    /// Seconds over `unit_mm`, rounded down: held all the way, the shown pace finishes on the goal or under it.
    pub fn pace(&self, unit_mm: u64) -> u32 {
        let length = LENGTH_MM[usize::from(self.race)];
        (u64::from(self.goal) * unit_mm / length) as u32
    }

    pub fn per_mile(&self) -> u32 {
        self.pace(MILE_MM)
    }

    pub fn per_km(&self) -> u32 {
        self.pace(KM_MM)
    }

    /// The crown: the race (which resets the goal to that race's start) or the chosen part of the goal. At either
    /// end of the goal's range the turn goes only as many whole steps as fit, so the other parts stay as they are.
    pub fn turn(&mut self, steps: i32) {
        if self.field == Field::Race {
            self.race = (i32::from(self.race) + steps).rem_euclid(i32::from(RACES)) as u8;
            self.goal = START[usize::from(self.race)];
        } else {
            let (step, goal) = (self.field.seconds(), i32::from(self.goal));
            let steps = steps.clamp(-((goal - GOAL_MIN) / step), (GOAL_MAX - goal) / step);
            self.goal = (goal + steps * step) as u16;
        }
    }

    pub fn save(&self, out: &mut [u8; BLOB_LEN]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2] = self.race;
        out[3..5].copy_from_slice(&self.goal.to_le_bytes());
        BLOB_LEN
    }

    /// A blob that is not a sane plan is ignored.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() != BLOB_LEN || &b[..2] != MAGIC {
            return;
        }
        let goal = u16::from_le_bytes([b[3], b[4]]);
        if b[2] < RACES && (GOAL_MIN..=GOAL_MAX).contains(&i32::from(goal)) {
            self.race = b[2];
            self.goal = goal;
        }
    }
}

/// "7:43" for seconds; minutes past 59 stay minutes.
pub fn clock(seconds: u32, out: &mut Line<12>) {
    out.num(seconds / 60).push(":").two(seconds % 60);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock_of(s: u32) -> String {
        let mut l = Line::new();
        clock(s, &mut l);
        l.as_str().to_string()
    }

    #[test]
    fn paces_round_down_so_they_finish_on_time() {
        let mut p = Plan::new();
        // 30:00 5K: 6:00 a km, 9:39.4 a mile
        assert_eq!((p.per_km(), p.per_mile()), (360, 579));
        p.race = 4;
        p.goal = 3 * 3600;
        // 3:00 marathon: 4:15.9 a km, 6:51.6 a mile
        assert_eq!((clock_of(p.per_km()), clock_of(p.per_mile())), ("4:15".into(), "6:51".into()));
        // held for every race and goal, the shown pace never finishes late
        for race in 0..RACES {
            p.race = race;
            for goal in (GOAL_MIN..=GOAL_MAX).step_by(13) {
                p.goal = goal as u16;
                let length = LENGTH_MM[usize::from(race)];
                for (pace, unit) in [(p.per_km(), KM_MM), (p.per_mile(), MILE_MM)] {
                    assert!(u64::from(pace) * length <= u64::from(p.goal) * unit, "{race} {goal}");
                    assert!(u64::from(pace + 1) * length > u64::from(p.goal) * unit, "{race} {goal}");
                }
            }
        }
        p.race = 0;
        p.goal = 35_999;
        assert_eq!(p.per_mile(), 35_999);
        assert_eq!(clock_of(p.per_mile()), "599:59");
        assert_eq!(clock_of(p.per_km()), "372:48");
        p.race = 3;
        p.goal = 2 * 3600;
        assert_eq!(clock_of(p.per_km()), "5:41");
    }

    #[test]
    fn crown_changes_the_chosen_part() {
        let mut p = Plan::new();
        p.turn(5);
        assert_eq!(p.goal, 2100);
        p.field = Field::Hours;
        // 0:35:00 has no hour to take off: the minutes stay
        p.turn(-1);
        assert_eq!(p.goal, 2100);
        p.turn(20);
        assert_eq!(p.goal, 9 * 3600 + 2100);
        p.goal = 2 * 3600 + 45 * 60 + 10;
        p.turn(-5);
        assert_eq!(p.goal, 45 * 60 + 10);
        p.field = Field::Minutes;
        p.turn(-50);
        assert_eq!(p.goal, 60 + 10);
        p.turn(-1);
        assert_eq!(p.goal, 70);
        p.goal = 9 * 3600 + 59 * 60 + 30;
        p.turn(1);
        assert_eq!(p.goal, 9 * 3600 + 59 * 60 + 30);
        p.goal = 35_999;
        p.field = Field::Seconds;
        p.turn(1);
        assert_eq!(p.goal, 35_999);
        p.turn(-2);
        assert_eq!(p.goal, 35_997);
        p.field = Field::Race;
        p.turn(1);
        assert_eq!((p.name(), p.goal), ("10K", 3600));
        p.turn(-3);
        assert_eq!((p.name(), p.goal), ("Marathon", 14_400));
        p.turn(1);
        assert_eq!((p.name(), p.goal), ("1 mile", 480));
    }

    #[test]
    fn saves_and_loads() {
        let mut p = Plan::new();
        p.field = Field::Race;
        p.turn(2);
        p.field = Field::Seconds;
        p.turn(7);
        let mut out = [0u8; BLOB_LEN];
        let n = p.save(&mut out);
        let mut back = Plan::new();
        back.load(&out[..n]);
        assert_eq!((back.race, back.goal, back.field), (p.race, p.goal, Field::Minutes));
        let mut bad = out;
        bad[2] = RACES;
        let mut none = Plan::new();
        none.load(&bad);
        assert_eq!(none, Plan::new());
        bad = out;
        bad[3..5].copy_from_slice(&36_000u16.to_le_bytes());
        none.load(&bad);
        assert_eq!(none, Plan::new());
    }
}
