//! The wrist-deck screen: four big touch pads in a 2 x 2 grid inside the round panel, a page title and
//! dots above, a status line below. Canvas drawing through `cmf_wp2_ui` (Inter text, antialiased shapes).

use crate::model::{AckStatus, PAD_RECTS, PADS, Pad, State};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::{Surface, draw, font};

pub const SIZE: i32 = 466;
const C: i32 = SIZE / 2;

const BG: Rgb = Rgb(7, 8, 11);
const PAD: Rgb = Rgb(25, 27, 34);
const PAD_EMPTY: Rgb = Rgb(13, 14, 18);
const BAR_EMPTY: Rgb = Rgb(34, 36, 44);
const WHITE: Rgb = Rgb(245, 245, 250);
const GREY: Rgb = Rgb(143, 148, 158);
const DIM: Rgb = Rgb(96, 100, 110);
const OK: Rgb = Rgb(84, 224, 138);
const FAIL: Rgb = Rgb(255, 106, 90);
const OK_FILL: Rgb = Rgb(18, 84, 52);
const FAIL_FILL: Rgb = Rgb(102, 27, 29);
const OK_BAR: Rgb = Rgb(88, 230, 145);
const FAIL_BAR: Rgb = Rgb(255, 108, 92);

/// Pad accent colours by index (the host sends one per pad).
pub const PALETTE: [Rgb; 8] = [
    Rgb(255, 138, 52),
    Rgb(58, 190, 255),
    Rgb(84, 220, 132),
    Rgb(178, 124, 255),
    Rgb(255, 208, 84),
    Rgb(92, 140, 255),
    Rgb(255, 112, 172),
    Rgb(160, 232, 96),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Dim,
    Accent,
    Ok,
    Fail,
}

pub fn palette(i: u8) -> Rgb {
    PALETTE[(i as usize) % PALETTE.len()]
}

fn centred(s: &mut impl Surface, cx: i32, y: i32, text: &str, px: i32, c: u16) {
    let (shown, cut) = font::clip(text, px);
    if cut {
        let dots = font::advance('\u{2026}');
        let (head, _) = font::clip(shown.trim_end_matches(' '), px - dots);
        let at = cx - (font::width(head) + dots) / 2;
        let end = font::draw(s, at, y, head, c);
        font::draw(s, end, y, "\u{2026}", c);
    } else {
        font::centre(s, cx, y, shown, c);
    }
}

/// Draw the whole screen: no clear first (each area is repainted), so a redraw never flashes.
pub fn draw(
    s: &mut impl Surface,
    state: &State,
    pending: Option<u8>,
    flash: Option<(u8, bool)>,
    status: &str,
    tone: Tone,
) {
    s.rect(0, 0, SIZE, SIZE, BG.rgb565());
    let loaded = state.current_loaded();
    let page = loaded.then(|| state.current_page()).flatten();
    let title = page.map(|p| p.title()).filter(|t| !t.is_empty()).unwrap_or("WRIST DECK");
    centred(s, C, 24, title, 248, WHITE.rgb565());

    let n = state.page_count as i32;
    if n > 1 {
        let step = 15;
        let start = C - (n - 1) * step / 2;
        for i in 0..n {
            let on = i == state.current as i32;
            let r = if on { 5 } else { 4 };
            let col = if on { palette(state.generation % 8) } else { DIM };
            draw::disc(s, start + i * step, 66, r, col, BG);
        }
    }

    for i in 0..PADS {
        let (rx, ry, rw, rh) = PAD_RECTS[i];
        let (x, y, w, h) = (rx as i32, ry as i32, rw as i32, rh as i32);
        let pad = page.map(|p| p.pad(i)).unwrap_or(Pad::EMPTY);
        let label = pad.label();
        let accent = palette(pad.color());
        let empty = pad.is_empty();
        let mut fill = if empty { PAD_EMPTY } else { PAD.mix(accent, 26) };
        let mut bar = if empty { BAR_EMPTY } else { accent };
        if !empty && pending == Some(i as u8) {
            fill = PAD.mix(accent, 230);
        }
        if let Some((f, good)) = flash {
            if f == i as u8 && !empty {
                fill = if good { OK_FILL } else { FAIL_FILL };
                bar = if good { OK_BAR } else { FAIL_BAR };
            }
        }
        draw::rrect(s, x, y, w, h, 34, fill, BG);
        if !empty {
            draw::rrect(s, x + 22, y + 20, w - 44, 8, 4, bar, fill);
            centred(s, x + w / 2, y + 64, label, w - 32, WHITE.rgb565());
            if pending == Some(i as u8) {
                centred(s, x + w / 2, y + 104, "...", w - 32, accent.rgb565());
            }
        }
    }

    if !status.is_empty() {
        let col = match tone {
            Tone::Dim => GREY,
            Tone::Accent => palette(state.generation % 8),
            Tone::Ok => OK,
            Tone::Fail => FAIL,
        };
        centred(s, C, 398, status, 292, col.rgb565());
    }
}

/// A one-line status label for the current state, used by the device loop.
pub fn default_status(state: &State, online: bool) -> (&'static str, Tone) {
    if !state.initialized && state.page_count == 0 {
        ("WAIT PC", Tone::Dim)
    } else if state.initialized && state.page_count == 0 {
        ("NO PAGES", Tone::Dim)
    } else if !online {
        ("WAIT PC", Tone::Dim)
    } else if state.page_count > 0 && !state.current_loaded() {
        ("SYNC...", Tone::Accent)
    } else {
        ("READY", Tone::Dim)
    }
}

/// Map an ACK outcome to the text, tone and flash shown on the watch (`None` for RUNNING).
pub fn ack_look(status: AckStatus, text: &str) -> Option<(&'static str, &str, Tone, bool)> {
    match status {
        AckStatus::Running => None,
        AckStatus::Ok => Some(("OK", if text.is_empty() { "OK" } else { text }, Tone::Ok, true)),
        AckStatus::Fail => Some(("FAILED", if text.is_empty() { "FAILED" } else { text }, Tone::Fail, false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Outcome, State};
    use cmf_wp2_ui::Fb;
    use std::vec;

    fn built() -> State {
        let mut s = State::new();
        assert_eq!(s.apply(&[b'd', b'1', b'M', 1, 3, 2]), Outcome::Meta);
        let mut p = vec![b'd', b'1', b'P', 2, 3, 0, 5];
        p.extend(b"MEDIA");
        for (label, color) in [("PLAY", 0), ("NEXT", 1), ("", 0), ("MUTE", 3)] {
            p.push(color);
            p.push(label.len() as u8);
            p.extend(label.bytes());
        }
        assert_eq!(s.apply(&p), Outcome::Page(0));
        s
    }

    #[test]
    fn draws_title_pads_and_status_inside_the_round_panel() {
        let state = built();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        draw(&mut fb, &state, None, None, "READY", Tone::Dim);
        let bg = BG.rgb565();
        // background, a pad's accent bar near the top, and text pixels somewhere in the first pad
        assert_eq!(fb.at(0, 0), bg);
        assert_eq!(fb.at(233, 66), bg); // no dot at the centre for one page
        let bar_px = (80..232).flat_map(|x| (100..112).map(move |y| (x, y)))
            .filter(|&(x, y)| fb.at(x, y) != PAD.mix(palette(0), 26).rgb565()).count();
        assert!(bar_px > 400, "accent bar is drawn ({bar_px} px)");
        let text_px = (100..220).flat_map(|x| (130..180).map(move |y| (x, y)))
            .filter(|&(x, y)| fb.at(x, y) == WHITE.rgb565()).count();
        assert!(text_px > 40, "label text is drawn ({text_px} px)");
        // empty third pad stays flat
        let empty_px = (90..220).flat_map(|x| (300..380).map(move |y| (x, y)))
            .filter(|&(x, y)| fb.at(x, y) != PAD_EMPTY.rgb565()).count();
        assert_eq!(empty_px, 0);
    }

    #[test]
    fn pressed_and_result_states_change_the_pad() {
        let state = built();
        let mut base = vec![0u16; (SIZE * SIZE) as usize];
        draw(&mut Fb::new(&mut base), &state, None, None, "", Tone::Dim);
        let mut hit = vec![0u16; (SIZE * SIZE) as usize];
        draw(&mut Fb::new(&mut hit), &state, Some(0), Some((0, true)), "OK", Tone::Ok);
        assert_ne!(base[130 * SIZE as usize + 150], hit[130 * SIZE as usize + 150]);
        assert_eq!(hit[150 * SIZE as usize + 150], OK_FILL.rgb565());
        // ack_look picks a fallback when the daemon sends no text
        assert_eq!(ack_look(AckStatus::Ok, ""), Some(("OK", "OK", Tone::Ok, true)));
        assert_eq!(ack_look(AckStatus::Fail, "exit 3"), Some(("FAILED", "exit 3", Tone::Fail, false)));
        assert_eq!(ack_look(AckStatus::Running, "RUNNING..."), None);
    }
}
