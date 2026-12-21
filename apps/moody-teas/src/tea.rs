//! The teas with a steep time, each with its mood.
//!
//! Names, minutes and water temperature are the Moody Teas steep guide (`https://cafe.moodyteas.co/api/steep`); each
//! tea's mood is its category in the Moody Teas shop. Read on 2026-12-20. Matcha is whisked, so it has no time here.

use cmf_wp2_ui::color::Rgb;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mood {
    Calm,
    Focus,
    Invigorate,
    Refreshed,
    Wellness,
}

#[cfg(test)]
pub const MOODS: [Mood; 5] = [Mood::Calm, Mood::Focus, Mood::Invigorate, Mood::Refreshed, Mood::Wellness];

impl Mood {
    pub fn name(self) -> &'static str {
        match self {
            Mood::Calm => "Calm",
            Mood::Focus => "Focus",
            Mood::Invigorate => "Invigorate",
            Mood::Refreshed => "Refreshed",
            Mood::Wellness => "Wellness",
        }
    }

    /// The mood's color in the Moody Teas brand guide. A fill, never letters.
    pub fn fill(self) -> Rgb {
        match self {
            Mood::Calm => Rgb(0x74, 0xC1, 0xE9),
            Mood::Focus => Rgb(0x8F, 0x00, 0x00),
            Mood::Invigorate => Rgb(0x9F, 0xBA, 0x81),
            Mood::Refreshed => Rgb(0x00, 0xC1, 0xC1),
            Mood::Wellness => Rgb(0x1A, 0x99, 0x83),
        }
    }
}

pub struct Blend {
    pub name: &'static str,
    pub mood: Mood,
    /// The shortest and the longest steep, in minutes.
    pub minutes: (u8, u8),
    /// The water, in degrees Fahrenheit, coolest and hottest.
    pub water: (u16, u16),
}

impl Blend {
    pub fn shortest(&self) -> u32 {
        u32::from(self.minutes.0) * 60
    }

    pub fn longest(&self) -> u32 {
        u32::from(self.minutes.1) * 60
    }
}

const fn blend(name: &'static str, mood: Mood, minutes: (u8, u8), water: (u16, u16)) -> Blend {
    Blend { name, mood, minutes, water }
}

/// A steep in the save blob names its tea by its place here: add new teas at the end.
pub const BLENDS: [Blend; 23] = [
    blend("Blueberry Lemon-Aid", Mood::Calm, (2, 4), (180, 185)),
    blend("Chamomile Sunset", Mood::Calm, (4, 6), (210, 212)),
    blend("Minty Fresh", Mood::Calm, (3, 5), (210, 212)),
    blend("Pineapple Purp", Mood::Calm, (4, 6), (210, 212)),
    blend("Red Moon Rooibos Chai", Mood::Calm, (4, 5), (200, 210)),
    blend("White Peony", Mood::Calm, (2, 4), (180, 185)),
    blend("Berry Focused", Mood::Focus, (5, 7), (200, 210)),
    blend("English Breakfast", Mood::Focus, (3, 5), (200, 210)),
    blend("Kumaon Black", Mood::Focus, (3, 4), (200, 200)),
    blend("Kumaon Let's Go", Mood::Focus, (4, 5), (200, 210)),
    blend("Notffee", Mood::Focus, (4, 5), (200, 210)),
    blend("Piña Guayusa", Mood::Focus, (4, 5), (200, 210)),
    blend("Bright and Earl-y", Mood::Invigorate, (2, 3), (175, 185)),
    blend("John's Big Black Chai", Mood::Invigorate, (4, 5), (200, 210)),
    blend("Killin' It Green", Mood::Invigorate, (2, 3), (175, 185)),
    blend("Rosemary Lemonade", Mood::Invigorate, (2, 3), (175, 185)),
    blend("Spring Green", Mood::Invigorate, (3, 4), (170, 185)),
    blend("Peachy Keen", Mood::Refreshed, (4, 5), (200, 210)),
    blend("AmmuniTea", Mood::Wellness, (2, 3), (150, 160)),
    blend("Cool as a Cucumber", Mood::Wellness, (2, 3), (175, 175)),
    blend("Dream Come Blue", Mood::Wellness, (3, 5), (200, 210)),
    blend("Jaidrate", Mood::Wellness, (4, 5), (200, 210)),
    blend("Passion Peach", Mood::Wellness, (4, 5), (200, 210)),
];

/// The teas as the list shows them: by name, each by its place in [`BLENDS`].
pub const LISTED: [u8; BLENDS.len()] = [18, 6, 0, 12, 1, 19, 20, 7, 21, 13, 14, 8, 9, 2, 10, 22, 17, 11, 3, 4, 15, 16, 5];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_every_tea_once_by_name() {
        let names: Vec<String> = LISTED.iter().map(|&blend| BLENDS[usize::from(blend)].name.to_lowercase().replace('ñ', "n")).collect();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
        assert!(MOODS.iter().all(|&mood| BLENDS.iter().any(|blend| blend.mood == mood)));
    }

    #[test]
    fn times_and_water_make_sense() {
        for blend in &BLENDS {
            assert!(blend.minutes.0 >= 1 && blend.minutes.0 <= blend.minutes.1 && blend.minutes.1 <= 10, "{}", blend.name);
            assert!(blend.water.0 >= 140 && blend.water.0 <= blend.water.1 && blend.water.1 <= 212, "{}", blend.name);
        }
    }
}
