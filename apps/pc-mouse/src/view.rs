//! What the screen shows: a status line at the top, the pad ring, the LMB / RMB buttons and the scroll arrows, the
//! finger dot. Pure drawing through [`cmf_wp2_ui::Surface`], so `cargo test` renders it on the computer.

use crate::gesture::{Btn, DOT_MAX, LMB, PAD_CX, PAD_CY, PAD_R, RMB, Rect, SCROLL_DOWN, SCROLL_UP};
use crate::phone::Status;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

/// The app's colour, as in `icon.svg`.
const ACCENT: Rgb = Rgb(99, 102, 241);
const DIM: Rgb = Rgb(142, 144, 160);
const TRACK: Rgb = Rgb(52, 54, 66);
const KEY: Rgb = Rgb(36, 38, 48);
const WARN: Rgb = Rgb(251, 146, 60);
const BAD: Rgb = Rgb(248, 113, 113);

/// The status line's top, just under the loader's status bar (time and GPS at y 4..28).
pub const STATUS_Y: i32 = 34;

const DOT_R: i32 = 10;
const DOT_RING_R: i32 = 16;
/// Erases the largest dot (or drag ring) with its antialiased edge.
pub const ERASE_R: i32 = 18;
const IDLE_DOT_R: i32 = 4;

/// Everything the screen shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct State {
    pub status: Status,
    pub gain: u8,
    pub dragging: bool,
    pub touching: bool,
    pub dot: (i32, i32),
    /// In [`Btn::ALL`] order: LMB, RMB, scroll up, scroll down.
    pub pressed: [bool; 4],
}

/// The parts of the screen that only a full redraw gets right.
pub fn frame_key(s: &State) -> (Status, u8, bool, [bool; 4]) {
    (s.status, s.gain, s.dragging, s.pressed)
}

/// The dot: a partial redraw of the dot area when this changes.
pub fn dot_key(s: &State) -> ((i32, i32), bool, bool) {
    (s.dot, s.touching, s.dragging)
}

pub fn pressed_of(st: &[bool; 4], btn: Btn) -> bool {
    match btn {
        Btn::Lmb => st[0],
        Btn::Rmb => st[1],
        Btn::ScrollUp => st[2],
        Btn::ScrollDown => st[3],
    }
}

/// A small text buffer for a status line built at run time ("Ready 2x", "PC error 503").
pub struct Line {
    buf: [u8; 24],
    len: usize,
}

impl Line {
    pub fn new() -> Line {
        Line { buf: [0; 24], len: 0 }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// The status line and its colour. "Drag" while a drag is held, "Ready 2x" when the PC answers.
pub fn status_text<'a>(status: Status, gain: u8, dragging: bool, line: &'a mut Line) -> (&'a str, Rgb) {
    use core::fmt::Write;
    line.len = 0;
    if dragging {
        return ("Drag", ACCENT);
    }
    match status {
        Status::Reading => ("Connecting", WARN),
        Status::SetUp => ("Set up on phone", WARN),
        Status::BadUrl => ("Bad address", BAD),
        Status::Allow => ("Allow on phone", WARN),
        Status::Denied => ("Denied on phone", BAD),
        Status::Offline => ("Offline", WARN),
        Status::Token => ("Check token", BAD),
        Status::Failed(code) => {
            let _ = write!(line, "PC error {code}");
            (line.as_str(), BAD)
        }
        Status::Ready => {
            let _ = write!(line, "Ready {gain}x");
            (line.as_str(), DIM)
        }
    }
}

fn plain_button(s: &mut impl Surface, r: Rect, label: &str, pressed: bool) {
    let (fill, ink) = if pressed { (ACCENT, BLACK) } else { (KEY, WHITE) };
    draw::rrect(s, r.x, r.y, r.w, r.h, r.h / 2, fill, BLACK);
    font::centre(s, r.x + r.w / 2, r.y + r.h / 2 - 11, label, ink.rgb565());
}

fn scroll_button(s: &mut impl Surface, r: Rect, up: bool, pressed: bool) {
    let (fill, ink) = if pressed { (ACCENT, BLACK) } else { (KEY, WHITE) };
    draw::rrect(s, r.x, r.y, r.w, r.h, r.h / 2, fill, BLACK);
    let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
    let rows = 11;
    for i in 0..rows {
        let w = 4 + 2 * i;
        let y = if up { cy - (rows - 1) / 2 + i } else { cy + (rows - 1) / 2 - i };
        s.rect(cx - w / 2, y, w, 1, ink.rgb565());
    }
}

/// The finger dot at `dot` (relative to the pad's centre), over the black pad inside the ring. Idle: a small grey
/// dot at the centre. Touching: an accent dot. Dragging: an accent dot with a ring.
pub fn draw_dot(s: &mut impl Surface, dot: (i32, i32), touching: bool, dragging: bool) {
    let (x, y) = (PAD_CX + dot.0, PAD_CY + dot.1);
    if dragging {
        draw::ring(s, x, y, DOT_R + 3, DOT_RING_R, ACCENT, BLACK);
        draw::disc(s, x, y, DOT_R, ACCENT, BLACK);
    } else if touching {
        draw::disc(s, x, y, DOT_R, ACCENT, BLACK);
    } else {
        draw::disc(s, x, y, IDLE_DOT_R, TRACK, BLACK);
    }
}

/// Clears the dot area at `dot` (a little larger than any dot), to move it without redrawing the screen.
pub fn erase_dot(s: &mut impl Surface, dot: (i32, i32)) {
    let (dx, dy) = (dot.0.clamp(-DOT_MAX, DOT_MAX), dot.1.clamp(-DOT_MAX, DOT_MAX));
    draw::disc(s, PAD_CX + dx, PAD_CY + dy, ERASE_R, BLACK, BLACK);
}

/// The whole screen.
pub fn frame(s: &mut impl Surface, st: &State) {
    s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
    let mut line = Line::new();
    let (text, colour) = status_text(st.status, st.gain, st.dragging, &mut line);
    font::centre(s, C, STATUS_Y, text, colour.rgb565());
    draw::ring(s, PAD_CX, PAD_CY, PAD_R - 2, PAD_R, TRACK, BLACK);
    plain_button(s, LMB, "LMB", pressed_of(&st.pressed, Btn::Lmb));
    plain_button(s, RMB, "RMB", pressed_of(&st.pressed, Btn::Rmb));
    scroll_button(s, SCROLL_UP, true, pressed_of(&st.pressed, Btn::ScrollUp));
    scroll_button(s, SCROLL_DOWN, false, pressed_of(&st.pressed, Btn::ScrollDown));
    draw_dot(s, st.dot, st.touching, st.dragging);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::geom;
    use cmf_wp2_ui::Fb;

    fn all_statuses() -> [Status; 11] {
        [
            Status::Reading,
            Status::SetUp,
            Status::BadUrl,
            Status::Allow,
            Status::Denied,
            Status::Offline,
            Status::Token,
            Status::Failed(0),
            Status::Failed(503),
            Status::Failed(65535),
            Status::Ready,
        ]
    }

    #[test]
    fn status_lines_fit_under_the_round_top() {
        // the widest band the line can touch: y 34..55
        let (x0, x1) = geom::chord(STATUS_Y, STATUS_Y + 21, 6);
        let room = x1 - x0;
        let mut line = Line::new();
        for status in all_statuses() {
            for gain in 1..=3 {
                for dragging in [false, true] {
                    let (text, _) = status_text(status, gain, dragging, &mut line);
                    assert!(font::width(text) <= room, "{text:?} is {} px, room {room}", font::width(text));
                }
            }
        }
    }

    #[test]
    fn texts_say_what_is_wrong() {
        let mut line = Line::new();
        assert_eq!(status_text(Status::SetUp, 2, false, &mut line).0, "Set up on phone");
        assert_eq!(status_text(Status::Allow, 2, false, &mut line).0, "Allow on phone");
        assert_eq!(status_text(Status::Denied, 2, false, &mut line).0, "Denied on phone");
        assert_eq!(status_text(Status::Ready, 2, false, &mut line).0, "Ready 2x");
        assert_eq!(status_text(Status::Ready, 3, true, &mut line).0, "Drag");
        assert_eq!(status_text(Status::Failed(401), 2, false, &mut line).0, "PC error 401");
        assert_eq!(status_text(Status::Failed(65535), 2, false, &mut line).0, "PC error 65535");
        assert_eq!(status_text(Status::Token, 2, false, &mut line).0, "Check token");
    }

    fn state(status: Status, dot: (i32, i32), touching: bool, dragging: bool) -> State {
        State { status, gain: 2, dragging, touching, dot, pressed: [false; 4] }
    }

    fn render(st: &State) -> Vec<u16> {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, st);
        px
    }

    #[test]
    fn a_moved_dot_partially_redrawn_matches_a_full_frame() {
        // These steps keep the rest of the screen (status, buttons) the same: only the dot area changes, so the app
        // redraws just the dot. A drag starting changes the status line too and is a full redraw (view::frame_key).
        let steps = [
            (state(Status::Ready, (0, 0), false, false), state(Status::Ready, (0, 0), true, false)),
            (state(Status::Ready, (0, 0), true, false), state(Status::Ready, (23, -41), true, false)),
            (state(Status::Ready, (23, -41), true, false), state(Status::Ready, (-96, 20), true, false)),
            (state(Status::Ready, (-96, 20), true, false), state(Status::Ready, (0, 0), false, false)),
            (state(Status::Ready, (0, 0), true, true), state(Status::Ready, (23, -41), true, true)),
            (state(Status::Ready, (23, -41), true, true), state(Status::Ready, (-67, -67), true, true)),
        ];
        for (from, to) in steps {
            assert_eq!(frame_key(&from), frame_key(&to), "only dot changes in this step");
            let mut px = render(&from);
            let mut fb = Fb::new(&mut px);
            erase_dot(&mut fb, from.dot);
            draw_dot(&mut fb, to.dot, to.touching, to.dragging);
            assert_eq!(px, render(&to), "partial redraw differs for {from:?} -> {to:?}");
        }
    }

    #[test]
    fn the_dot_never_touches_the_pad_ring() {
        // points on the disc of radius DOT_MAX, where clamp_disc keeps the dot
        for dot in [(DOT_MAX, 0), (-DOT_MAX, 0), (0, DOT_MAX), (0, -DOT_MAX), (67, 67)] {
            let st = state(Status::Ready, dot, true, true);
            let mut px = render(&st);
            // the erase disc and the drag ring keep clear of the ring at PAD_R - 2
            let (dx, dy) = dot;
            let d = cmf_wp2_ui::motion::isqrt(dx * dx + dy * dy);
            assert!(d + ERASE_R + 4 <= PAD_R - 2, "dot {dot:?} comes within {ERASE_R} px of the ring");
            let _ = &mut px;
        }
    }

    #[test]
    fn pressed_buttons_change_the_look() {
        let idle = state(Status::Ready, (0, 0), false, false);
        let mut all = idle;
        all.pressed = [true, true, true, true];
        let idle_px = render(&idle);
        let mut px = idle_px.clone();
        let mut fb = Fb::new(&mut px);
        frame(&mut fb, &all);
        assert_ne!(px, idle_px);
        assert!(px.iter().any(|&p| p == ACCENT.rgb565()), "accent fill shows");
    }

    #[test]
    fn the_frame_is_drawn_quickly() {
        // a full redraw on the watch: keep it to a few thousand rects
        let st = state(Status::Ready, (10, -20), true, true);
        let mut fbbuf = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut fbbuf);
        frame(&mut fb, &st);
        assert!(fb.rects < 4000, "frame used {} rects", fb.rects);
        let mut c = cmf_wp2_ui::Count::default();
        erase_dot(&mut c, (10, -20));
        draw_dot(&mut c, (40, 30), true, true);
        assert!(c.rects < 500, "a dot move used {} rects", c.rects);
    }
}
