//! The messages and which one is shown.

/// Each message in up to three lines, as it is shown.
pub const MESSAGES: [&[&str]; 12] = [
    &["I can't", "hear you"],
    &["I can't talk", "right now"],
    &["Please", "speak slowly"],
    &["Please", "write it down"],
    &["Yes"],
    &["No"],
    &["Thank you"],
    &["One moment,", "please"],
    &["Check,", "please"],
    &["Where is", "the restroom?"],
    &["Please", "call me", "a taxi"],
    &["I need help"],
];

/// The saved blob: magic, then the message shown.
const MAGIC: &[u8; 2] = b"S1";
pub const BLOB_MAX: usize = 3;

pub struct Model {
    pub pick: usize,
}

impl Model {
    pub const fn new() -> Model {
        Model { pick: 0 }
    }

    pub fn lines(&self) -> &'static [&'static str] {
        MESSAGES[self.pick]
    }

    /// Steps through the messages, round at either end.
    pub fn step(&mut self, steps: i32) {
        self.pick = (self.pick as i32 + steps).rem_euclid(MESSAGES.len() as i32) as usize;
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2] = self.pick as u8;
        BLOB_MAX
    }

    /// A saved blob; anything else leaves the first message.
    pub fn load(&mut self, blob: &[u8]) {
        if let Some(&[pick]) = blob.strip_prefix(MAGIC.as_slice()) {
            if usize::from(pick) < MESSAGES.len() {
                self.pick = usize::from(pick);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_wrap_both_ways() {
        let mut m = Model::new();
        m.step(-1);
        assert_eq!(m.lines(), ["I need help"]);
        m.step(1);
        assert_eq!(m.pick, 0);
        m.step(26);
        assert_eq!(m.lines(), ["Please", "speak slowly"]);
    }

    #[test]
    fn every_message_has_one_to_three_lines() {
        for lines in MESSAGES {
            assert!((1..=3).contains(&lines.len()));
            assert!(lines.iter().all(|l| !l.is_empty()));
        }
    }

    #[test]
    fn saves_and_loads() {
        let mut m = Model::new();
        m.step(10);
        let mut out = [0u8; BLOB_MAX];
        let n = m.save(&mut out);
        let mut back = Model::new();
        back.load(&out[..n]);
        assert_eq!(back.pick, 10);
        let mut bad = Model::new();
        bad.load(b"S1\x0c");
        bad.load(b"XX\x02");
        bad.load(b"");
        assert_eq!(bad.pick, 0);
    }
}
