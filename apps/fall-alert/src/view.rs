//! The three screens: watching, "Are you OK?" with the countdown, and the alert.

use crate::flow::{ASK_MS, Stage, TEST_ASK_MS};
use crate::phone::Note;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font, text};

const ORANGE: Rgb = Rgb(255, 122, 26);
const RED: Rgb = Rgb(230, 40, 40);
const DIM: Rgb = Rgb(150, 150, 150);
const KEY: Rgb = Rgb(60, 60, 60);

/// The button at the bottom: Test, I'm OK, Done.
pub const BUTTON_Y: i32 = 352;
pub const BUTTON_H: i32 = 64;
const BUTTON_W: i32 = 200;

/// A tap on the button.
pub fn on_button(x: i32, y: i32) -> bool {
    (C - BUTTON_W / 2 - 20..=C + BUTTON_W / 2 + 20).contains(&x) && (BUTTON_Y - 20..=BUTTON_Y + BUTTON_H + 30).contains(&y)
}

pub fn note(n: Note) -> &'static str {
    match n {
        Note::Checking => "Checking phone",
        Note::NoLink => "No phone link",
        Note::SetUp => "Set up on phone",
        Note::TooLong => "Address too long",
        Note::BadAddress => "Address needs https://",
        Note::Untested => "Not tested",
        Note::Ready => "Phone ready",
        Note::Allow => "Allow on phone",
        Note::Denied => "Denied on phone",
        Note::Offline => "Phone offline",
        Note::Sending => "Sending",
        Note::Sent => "Sent",
        Note::Failed(0) => "Phone refused",
        Note::Failed(_) => "Service error",
    }
}

fn button(s: &mut impl Surface, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, C - BUTTON_W / 2, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, fill, BLACK);
    font::centre(s, C, BUTTON_Y + BUTTON_H / 2 - 11, label, ink.rgb565());
}

/// The whole screen.
pub fn frame(s: &mut impl Surface, stage: Stage, left_s: u32, phone: Note, alerting: bool) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    match stage {
        Stage::Watch => watch(s, phone),
        Stage::Ask { test, .. } => ask(s, left_s, test),
        Stage::Alerted { test } => alerted(s, phone, alerting, test),
    }
}

fn watch(s: &mut impl Surface, phone: Note) {
    // a request just went through: the path works
    let phone = if phone == Note::Sent { Note::Ready } else { phone };
    font::centre(s, C, 62, "Fall alert", DIM.rgb565());
    draw::ring(s, C, 190, 58, 66, ORANGE, BLACK);
    draw::disc(s, C, 190, 14, ORANGE, BLACK);
    font::centre(s, C, 272, "Watching", WHITE.rgb565());
    let ok = phone == Note::Ready;
    font::centre(s, C, 304, note(phone), if ok { DIM.rgb565() } else { ORANGE.rgb565() });
    button(s, "Test", KEY, WHITE);
}

fn ask(s: &mut impl Surface, left_s: u32, test: bool) {
    let total = if test { TEST_ASK_MS } else { ASK_MS } / 1000;
    let sweep = (65536 * left_s.min(total) / total.max(1)).min(65536);
    draw::arc(s, C, C, 196, 212, 49152, sweep, RED, Some(KEY), BLACK);
    text::dots_centre(s, C, 96, "Are you OK?", 4, 3, WHITE.rgb565());
    let mut buf = [0u8; 11];
    text::dots_centre(s, C, 156, text::int(left_s as i32, &mut buf), 12, 10, WHITE.rgb565());
    if test {
        font::centre(s, C, 272, "Test", DIM.rgb565());
    }
    button(s, "I'm OK", WHITE, BLACK);
}

fn alerted(s: &mut impl Surface, phone: Note, alerting: bool, test: bool) {
    let (head, color) = match (phone, test) {
        (Note::Sent, false) => ("Alert sent", ORANGE),
        (Note::Sent, true) => ("Test sent", WHITE),
        (Note::Sending, false) => ("Sending alert", ORANGE),
        (Note::Sending, true) => ("Sending test", WHITE),
        (n, _) => (note(n), RED),
    };
    font::centre(s, C, 62, if test { "Test" } else { "Fall alert" }, DIM.rgb565());
    draw::disc(s, C, 180, 44, color, BLACK);
    font::centre(s, C, 262, head, WHITE.rgb565());
    if alerting && phone != Note::Sending {
        font::centre(s, C, 294, "Trying again", DIM.rgb565());
    }
    if test {
        button(s, "Done", KEY, WHITE);
    } else {
        button(s, "I'm OK", WHITE, BLACK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Stage;

    /// Counts what was drawn and keeps the text.
    #[derive(Default)]
    struct Probe {
        rects: usize,
        oob: usize,
    }

    impl Surface for Probe {
        fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, _: u16) {
            self.rects += 1;
            if x < 0 || y < 0 || x + w > SIZE || y + h > SIZE {
                self.oob += 1;
            }
        }
        fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
    }

    #[test]
    fn every_screen_stays_on_the_panel() {
        let notes = [Note::Checking, Note::NoLink, Note::SetUp, Note::TooLong, Note::BadAddress, Note::Untested, Note::Ready, Note::Allow, Note::Denied,
                     Note::Offline, Note::Sending, Note::Sent, Note::Failed(0), Note::Failed(503)];
        for n in notes {
            for stage in [Stage::Watch, Stage::Ask { since: 0, test: false }, Stage::Ask { since: 0, test: true },
                          Stage::Alerted { test: false }, Stage::Alerted { test: true }] {
                for left in [0, 9, 30] {
                    let mut p = Probe::default();
                    frame(&mut p, stage, left, n, true);
                    assert!(p.rects > 10);
                    assert_eq!(p.oob, 0, "{stage:?} {n:?} {left}");
                }
            }
        }
    }

    #[test]
    fn labels_fit() {
        for n in [Note::Checking, Note::SetUp, Note::Denied, Note::Failed(503)] {
            assert!(font::width(note(n)) < 300);
        }
        // at y 96 the round panel is 382 px wide
        assert!(text::chars("Are you OK?") as i32 * 8 * 4 < 382);
    }

    #[test]
    fn the_button_is_the_bottom_middle() {
        assert!(on_button(C, BUTTON_Y + 30));
        assert!(!on_button(C, 150));
        assert!(!on_button(40, BUTTON_Y + 30));
    }
}
