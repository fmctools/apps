//! The bill, the tip and the people, in whole cents so nothing is lost to rounding. Tap zones and crown steps are
//! those of the screen in `view`.

/// What the crown turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The bill's digit worth this many cents.
    Digit(u32),
    Tip,
    People,
}

/// The digits of the bill, left to right, by what each is worth in cents.
pub const PLACES: [u32; 5] = [10_000, 1_000, 100, 10, 1];

pub const TIP_MAX: u32 = 50;
pub const PEOPLE_MAX: u32 = 20;

/// The saved blob: magic, tip, people.
const MAGIC: &[u8; 2] = b"T1";
pub const BLOB_LEN: usize = 4;

pub struct Split {
    pub bill: u32,
    /// Percent, 0 to 50; kept across restarts.
    pub tip: u32,
    /// 1 to 20; kept across restarts.
    pub people: u32,
    pub field: Field,
}

impl Split {
    pub fn new() -> Split {
        Split { bill: 0, tip: 20, people: 2, field: Field::Digit(1_000) }
    }

    pub fn digit(&self, place: u32) -> u32 {
        self.bill / place % 10
    }

    /// The tip, to the nearest cent, half a cent up.
    pub fn tip_cents(&self) -> u32 {
        (self.bill * self.tip + 50) / 100
    }

    pub fn total(&self) -> u32 {
        self.bill + self.tip_cents()
    }

    /// Each share, rounded up to the cent: together the shares never come to less than the total, and come to less
    /// than a cent per person more.
    pub fn each(&self) -> u32 {
        self.total().div_ceil(self.people)
    }

    /// Picks what the crown turns: a digit along the top, the tip or the people in the middle.
    pub fn tap(&mut self, x: i32, y: i32) {
        if y < 180 {
            let place = if x < 133 {
                10_000
            } else if x < 193 {
                1_000
            } else if x < 258 {
                100
            } else if x < 323 {
                10
            } else {
                1
            };
            self.field = Field::Digit(place);
        } else if y < 275 {
            self.field = if x < 233 { Field::Tip } else { Field::People };
        }
    }

    /// Turns the picked value; `true` when something that is kept across restarts changed.
    pub fn crown(&mut self, steps: i32) -> bool {
        match self.field {
            Field::Tip => {
                self.tip = (self.tip as i32 + steps).clamp(0, TIP_MAX as i32) as u32;
                true
            }
            Field::People => {
                self.people = (self.people as i32 + steps).clamp(1, PEOPLE_MAX as i32) as u32;
                true
            }
            Field::Digit(place) => {
                // a digit goes around from 9 to 0 without touching its neighbors
                let now = self.digit(place) as i32;
                let next = (now + steps).rem_euclid(10);
                self.bill = (self.bill as i32 + (next - now) * place as i32) as u32;
                false
            }
        }
    }

    pub fn save(&self) -> [u8; BLOB_LEN] {
        [MAGIC[0], MAGIC[1], self.tip as u8, self.people as u8]
    }

    /// A blob that is not ours, or has a value out of range, keeps the defaults.
    pub fn load(&mut self, b: &[u8]) {
        if b.len() == BLOB_LEN && &b[..2] == MAGIC && u32::from(b[2]) <= TIP_MAX && (1..=PEOPLE_MAX).contains(&u32::from(b[3])) {
            self.tip = u32::from(b[2]);
            self.people = u32::from(b[3]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original's arithmetic in doubles, as a script runtime does it.
    fn js_round(x: f64) -> f64 {
        let f = x.floor();
        if x - f >= 0.5 { f + 1.0 } else { f }
    }

    fn reference(bill: u32, tip: u32, people: u32) -> (u32, u32, u32) {
        let tip_cents = js_round(bill as f64 * tip as f64 / 100.0);
        let total = bill as f64 + tip_cents;
        (tip_cents as u32, total as u32, (total / people as f64).ceil() as u32)
    }

    #[test]
    fn matches_the_original_for_every_bill_tip_and_party() {
        for bill in 0..100_000 {
            for (tip, people) in [(0, 1), (15, 2), (18, 3), (20, 7), (22, 11), (50, 20), (bill % 51, bill % 20 + 1)] {
                let s = Split { bill, tip, people, field: Field::Tip };
                assert_eq!((s.tip_cents(), s.total(), s.each()), reference(bill, tip, people), "{bill} {tip} {people}");
            }
        }
        for tip in 0..=TIP_MAX {
            for people in 1..=PEOPLE_MAX {
                for bill in [1, 5, 50, 99, 150, 250, 4_999, 12_345, 99_999] {
                    let s = Split { bill, tip, people, field: Field::Tip };
                    assert_eq!((s.tip_cents(), s.total(), s.each()), reference(bill, tip, people));
                }
            }
        }
    }

    #[test]
    fn known_values() {
        // a $47.30 bill, 20%, three people: tip $9.46, total $56.76, $18.92 each
        let s = Split { bill: 4_730, tip: 20, people: 3, field: Field::Tip };
        assert_eq!((s.tip_cents(), s.total(), s.each()), (946, 5_676, 1_892));
        // half a cent of tip goes up; an uneven share goes up to the cent
        let s = Split { bill: 250, tip: 15, people: 3, field: Field::Tip };
        assert_eq!((s.tip_cents(), s.total(), s.each()), (38, 288, 96));
        let s = Split { bill: 1_000, tip: 0, people: 3, field: Field::Tip };
        assert_eq!(s.each(), 334);
    }

    #[test]
    fn the_shares_cover_the_total_and_go_over_by_under_a_cent_each() {
        for bill in (0..100_000).step_by(7) {
            for tip in [0, 15, 18, 20, 50] {
                for people in 1..=PEOPLE_MAX {
                    let s = Split { bill, tip, people, field: Field::Tip };
                    let over = s.each() * people - s.total();
                    assert!(over < people, "{bill} {tip} {people}");
                }
            }
        }
        // $10.00 between three: $3.34 each, two cents over
        let s = Split { bill: 1_000, tip: 0, people: 3, field: Field::Tip };
        assert_eq!(s.each() * 3 - s.total(), 2);
    }

    #[test]
    fn a_digit_wraps_without_touching_its_neighbors() {
        let mut s = Split::new();
        s.bill = 9_950;
        s.field = Field::Digit(1_000);
        s.crown(1);
        assert_eq!(s.bill, 950);
        s.crown(-1);
        assert_eq!(s.bill, 9_950);
        s.field = Field::Digit(10);
        s.crown(5);
        assert_eq!(s.bill, 9_900);
        s.crown(-13);
        assert_eq!(s.bill, 9_970);
        s.field = Field::Digit(10_000);
        s.crown(-1);
        assert_eq!(s.bill, 99_970);
    }

    #[test]
    fn tip_and_people_stay_in_range() {
        let mut s = Split::new();
        s.field = Field::Tip;
        assert!(s.crown(-30));
        assert_eq!(s.tip, 0);
        s.crown(60);
        assert_eq!(s.tip, 50);
        s.field = Field::People;
        s.crown(-5);
        assert_eq!(s.people, 1);
        s.crown(40);
        assert_eq!(s.people, 20);
    }

    #[test]
    fn taps_pick_what_the_crown_turns() {
        let mut s = Split::new();
        assert_eq!(s.field, Field::Digit(1_000));
        for (x, place) in [(103, 10_000), (163, 1_000), (223, 100), (293, 10), (353, 1)] {
            s.tap(x, 120);
            assert_eq!(s.field, Field::Digit(place));
        }
        s.tap(133, 220);
        assert_eq!(s.field, Field::Tip);
        s.tap(333, 220);
        assert_eq!(s.field, Field::People);
        s.tap(233, 330);
        assert_eq!(s.field, Field::People);
    }

    #[test]
    fn tip_and_people_survive_a_restart() {
        let mut s = Split::new();
        s.tip = 18;
        s.people = 4;
        let blob = s.save();
        let mut t = Split::new();
        t.load(&blob);
        assert_eq!((t.tip, t.people), (18, 4));
        let mut u = Split::new();
        u.load(b"T1\x40\x02");
        u.load(b"T1\x10\x00");
        u.load(b"XX\x10\x02");
        u.load(b"");
        assert_eq!((u.tip, u.people), (20, 2));
    }
}
