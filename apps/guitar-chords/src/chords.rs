//! The chords, and what has to be drawn for one.

pub const STRINGS: usize = 6;
/// Frets on the chart.
pub const FRETS: u8 = 4;
/// A string that is not played.
pub const MUTED: u8 = 0xFF;

/// Strings run from the low E to the high one.
pub struct Chord {
    pub name: &'static str,
    /// The fret each string is held at: 0 is open, `MUTED` is not played.
    pub frets: [u8; STRINGS],
    /// The finger on each string, 1 (index) to 4 (little); 0 where none is.
    pub fingers: [u8; STRINGS],
}

const X: u8 = MUTED;

const fn chord(name: &'static str, frets: [u8; STRINGS], fingers: [u8; STRINGS]) -> Chord {
    Chord { name, frets, fingers }
}

pub static CHORDS: [Chord; 20] = [
    chord("C", [X, 3, 2, 0, 1, 0], [0, 3, 2, 0, 1, 0]),
    chord("D", [X, X, 0, 2, 3, 2], [0, 0, 0, 1, 3, 2]),
    chord("E", [0, 2, 2, 1, 0, 0], [0, 2, 3, 1, 0, 0]),
    chord("F", [1, 3, 3, 2, 1, 1], [1, 3, 4, 2, 1, 1]),
    chord("G", [3, 2, 0, 0, 0, 3], [2, 1, 0, 0, 0, 3]),
    chord("A", [X, 0, 2, 2, 2, 0], [0, 0, 1, 2, 3, 0]),
    chord("B", [X, 2, 4, 4, 4, 2], [0, 1, 2, 3, 4, 1]),
    chord("Am", [X, 0, 2, 2, 1, 0], [0, 0, 2, 3, 1, 0]),
    chord("Bm", [X, 2, 4, 4, 3, 2], [0, 1, 3, 4, 2, 1]),
    chord("Dm", [X, X, 0, 2, 3, 1], [0, 0, 0, 2, 3, 1]),
    chord("Em", [0, 2, 2, 0, 0, 0], [0, 2, 3, 0, 0, 0]),
    chord("Fm", [1, 3, 3, 1, 1, 1], [1, 3, 4, 1, 1, 1]),
    chord("F#m", [2, 4, 4, 2, 2, 2], [1, 3, 4, 1, 1, 1]),
    chord("A7", [X, 0, 2, 0, 2, 0], [0, 0, 2, 0, 3, 0]),
    chord("B7", [X, 2, 1, 2, 0, 2], [0, 2, 1, 3, 0, 4]),
    chord("C7", [X, 3, 2, 3, 1, 0], [0, 3, 2, 4, 1, 0]),
    chord("D7", [X, X, 0, 2, 1, 2], [0, 0, 0, 2, 1, 3]),
    chord("E7", [0, 2, 0, 1, 0, 0], [0, 2, 0, 1, 0, 0]),
    chord("F7", [1, 3, 1, 2, 1, 1], [1, 3, 1, 2, 1, 1]),
    chord("G7", [3, 2, 0, 0, 0, 1], [3, 2, 0, 0, 0, 1]),
];

impl Chord {
    /// The index finger laid across several strings: fret, first string, last string.
    pub fn barre(&self) -> Option<(u8, usize, usize)> {
        let first = self.fingers.iter().position(|&f| f == 1)?;
        let last = self.fingers.iter().rposition(|&f| f == 1)?;
        (last > first).then_some((self.frets[first], first, last))
    }
}

/// `pick` moved by `steps`, round the ends.
pub fn turned(pick: usize, steps: i32) -> usize {
    (pick as i32 + steps).rem_euclid(CHORDS.len() as i32) as usize
}

/// A tap on the left half goes back a chord, on the right half forward.
pub fn tap_steps(x: i32) -> i32 {
    if x < 233 { -1 } else { 1 }
}

const SAVE_VERSION: u8 = 1;

pub fn encode(pick: usize) -> [u8; 2] {
    [SAVE_VERSION, pick as u8]
}

/// The first chord when the blob is not one of ours.
pub fn decode(blob: &[u8]) -> usize {
    match *blob {
        [SAVE_VERSION, pick] if usize::from(pick) < CHORDS.len() => pick.into(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Semitones from C of the open strings, low E to high E.
    const OPEN: [u8; STRINGS] = [4, 9, 2, 7, 11, 4];

    fn root(name: &str) -> u8 {
        let natural = match name.as_bytes()[0] {
            b'C' => 0,
            b'D' => 2,
            b'E' => 4,
            b'F' => 5,
            b'G' => 7,
            b'A' => 9,
            b'B' => 11,
            other => panic!("{other}"),
        };
        natural + name.contains('#') as u8
    }

    #[test]
    fn every_shape_sounds_its_name() {
        for c in &CHORDS {
            let third = if c.name.ends_with('m') { 3 } else { 4 };
            let mut heard = [false; 12];
            for (&fret, open) in c.frets.iter().zip(OPEN) {
                if fret != MUTED {
                    heard[usize::from((open + fret + 12 - root(c.name)) % 12)] = true;
                }
            }
            let mut want = [false; 12];
            for step in [0, third, 7] {
                want[step] = true;
            }
            want[10] = c.name.ends_with('7');
            // the open E7 and C7 shapes may leave the fifth out
            if c.name.ends_with('7') && !heard[7] {
                want[7] = false;
            }
            assert_eq!(heard, want, "{}", c.name);
        }
    }

    #[test]
    fn the_lowest_string_played_is_the_root() {
        for c in &CHORDS {
            let s = c.frets.iter().position(|&f| f != MUTED).unwrap();
            assert_eq!((OPEN[s] + c.frets[s]) % 12, root(c.name), "{}", c.name);
        }
    }

    #[test]
    fn a_finger_is_where_a_fret_is_held() {
        for c in &CHORDS {
            for (&fret, &finger) in c.frets.iter().zip(&c.fingers) {
                assert_eq!(finger != 0, fret != 0 && fret != MUTED, "{}", c.name);
                assert!(fret == MUTED || fret <= FRETS, "{}", c.name);
                assert!(finger <= 4, "{}", c.name);
            }
            for finger in 1..=4 {
                let mut held = c.frets.iter().zip(&c.fingers).filter(|(_, f)| **f == finger).map(|(fret, _)| fret);
                if let Some(first) = held.next() {
                    assert!(held.all(|fret| fret == first), "{}: one finger, one fret", c.name);
                }
            }
        }
    }

    #[test]
    fn barres() {
        let of = |name| CHORDS.iter().find(|c| c.name == name).unwrap().barre();
        assert_eq!(of("F"), Some((1, 0, 5)));
        assert_eq!(of("Bm"), Some((2, 1, 5)));
        assert_eq!(of("C"), None);
        for c in &CHORDS {
            if let Some((fret, a, b)) = c.barre() {
                assert!(c.frets[a..=b].iter().all(|&f| f >= fret && f != MUTED), "{}: nothing open under it", c.name);
            }
        }
    }

    #[test]
    fn turning_goes_round() {
        assert_eq!(turned(0, -1), CHORDS.len() - 1);
        assert_eq!(turned(CHORDS.len() - 1, 1), 0);
        assert_eq!(turned(3, 45), 8);
    }

    #[test]
    fn a_bad_save_is_the_first_chord() {
        assert_eq!(decode(&encode(7)), 7);
        for bad in [&[][..], &[1], &[2, 3], &[1, 20], &[1, 2, 3]] {
            assert_eq!(decode(bad), 0);
        }
    }

    #[test]
    fn a_swipe_out_leaves_the_chord_alone() {
        use crate::press::Press;
        // a right swipe that starts on the left half: before, its first touch went back a chord and the exit saved it
        let mut p = Press::default();
        p.down(80, 233);
        p.moved(120, 233);
        assert_eq!(p.up(300, 233).map(|(x, _)| tap_steps(x)), None);
        // a tap still turns
        p.down(80, 233);
        assert_eq!(p.up(82, 235).map(|(x, _)| turned(3, tap_steps(x))), Some(2));
        p.down(400, 233);
        assert_eq!(p.up(400, 233).map(|(x, _)| turned(CHORDS.len() - 1, tap_steps(x))), Some(0));
    }
}
