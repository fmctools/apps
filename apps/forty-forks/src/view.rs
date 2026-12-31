//! The thread: her lines on the left in copper, the reader's answers on the right in grey, lines from nobody
//! centred. Under the newest line sits whatever is current: her typing, the choices, when she is back, or the end.
//! All of it is one column that the crown scrolls, drawn in the band of the round screen where the column fits whole.

use crate::clock;
use crate::game::{Game, Hit, ITEMS, Item, Kind, Phase};
use crate::line::Line;
use crate::script::ENDINGS;
use cmf_wp2_ui::color::{BLACK, Rgb, WHITE};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

const COPPER: Rgb = Rgb(98, 52, 30);
const HER_INK: Rgb = Rgb(255, 238, 224);
const CHIP: Rgb = Rgb(52, 54, 58);
const DIM: Rgb = Rgb(146, 142, 138);
const ACCENT: Rgb = Rgb(236, 142, 82);

/// The column, and the rows of the screen it is drawn in.
pub const W: i32 = 300;
const X0: i32 = C - W / 2;
pub const TOP: i32 = 56;
pub const BOT: i32 = 410;
/// Where the newest thing ends when the thread is not scrolled.
const BASE: i32 = BOT - 6;
const VIEW: i32 = BASE - TOP;

const PITCH: i32 = 24;
const GAP: i32 = 8;
const PAD_X: i32 = 11;
const PAD_Y: i32 = 8;
/// A bubble's text, and a centred line's.
const BUBBLE_TEXT: i32 = 236;
const WIDE_TEXT: i32 = 284;
const MAX_LINES: usize = 10;
const BUTTON_H: i32 = 46;
/// A choice's text has to fit this, on one line.
pub const BUTTON_TEXT: i32 = W - 28;
/// How far one crown detent moves the thread.
const DETENT: i32 = 72;
/// Erase sits this far above Keep it.
const ERASE_GAP: i32 = 44;

const NO_CLOCK: &str = "The watch has no clock yet, so the story only moves while this is open.";
const CAN_LEAVE: &str = "You can leave. She will be here then.";
const ASK: &str = "Erase this story and start again?";

fn lines_of(text: &str, px: i32) -> i32 {
    let mut out = [""; MAX_LINES];
    font::wrap(text, px, &mut out).max(1) as i32
}

fn item_h(kind: Kind, lines: i32) -> i32 {
    match kind {
        Kind::Her | Kind::Me => lines * PITCH + 2 * PAD_Y - 2 + GAP,
        Kind::Sys | Kind::Back => lines * PITCH + GAP + 4,
    }
}

/// What the view remembers between frames: each line's height and how far the thread is scrolled back.
pub struct View {
    lines: [u8; ITEMS],
    n: usize,
    items_h: i32,
    /// Pixels scrolled back from the newest line.
    pub scroll: i32,
}

/// The current thing under the thread, measured.
struct Dock {
    h: i32,
}

impl View {
    pub const fn new() -> View {
        View { lines: [0; ITEMS], n: 0, items_h: 0, scroll: 0 }
    }

    /// Measures the lines that are new since the last frame.
    pub fn sync(&mut self, g: &Game) {
        let items = g.items();
        if items.len() < self.n {
            *self = View::new();
        }
        for (i, item) in items.iter().enumerate().skip(self.n) {
            let lines = match item.kind {
                Kind::Her | Kind::Me => lines_of(item.text, BUBBLE_TEXT),
                Kind::Sys => lines_of(item.text, WIDE_TEXT),
                Kind::Back => 1,
            };
            self.lines[i] = lines as u8;
            self.items_h += item_h(item.kind, lines);
        }
        self.n = items.len();
    }

    fn max_scroll(&self, dock: &Dock) -> i32 {
        (self.items_h + dock.h - VIEW).max(0)
    }

    /// One crown detent. `true` if the thread moved.
    pub fn crown(&mut self, delta: i32, g: &Game, wall: Option<u32>) -> bool {
        let was = self.scroll;
        self.scroll = (self.scroll - delta.signum() * DETENT).clamp(0, self.max_scroll(&dock(g, wall)));
        self.scroll != was
    }

    /// Back to the newest line.
    pub fn follow(&mut self) {
        self.scroll = 0;
    }

    /// What a tap at (x, y) lands on.
    pub fn hit(&self, g: &Game, wall: Option<u32>, x: i32, y: i32) -> Hit {
        if !(TOP..BOT).contains(&y) || !(X0..X0 + W).contains(&x) {
            return Hit::Nothing;
        }
        let d = dock(g, wall);
        let top = BASE + self.scroll - d.h;
        let bottom_button = BASE + self.scroll - BUTTON_H;
        match g.phase {
            Phase::Choosing { .. } => {
                let i = (y - top).div_euclid(BUTTON_H + GAP);
                let inside = (y - top).rem_euclid(BUTTON_H + GAP) < BUTTON_H;
                if y >= top && inside && (i as usize) < g.options().len() { Hit::Option(i as usize) } else { Hit::Nothing }
            }
            Phase::Ended { asking, .. } => {
                let erase = bottom_button - ERASE_GAP - BUTTON_H;
                if (bottom_button..bottom_button + BUTTON_H).contains(&y) {
                    if asking { Hit::Keep } else { Hit::StartOver }
                } else if asking && (erase..erase + BUTTON_H).contains(&y) {
                    Hit::Erase
                } else {
                    Hit::Nothing
                }
            }
            _ => Hit::Nothing,
        }
    }

    pub fn frame(&self, s: &mut impl Surface, g: &Game, wall: Option<u32>) {
        s.rect(0, 0, SIZE, SIZE, BLACK.rgb565());
        let d = dock(g, wall);
        let mut band = Band { s };
        let mut y = BASE + self.scroll - d.h;
        draw_dock(&mut band, g, wall, &d, y);
        for (item, &lines) in g.items().iter().zip(&self.lines).rev() {
            let h = item_h(item.kind, i32::from(lines));
            y -= h;
            if y + h <= TOP {
                break;
            }
            if y < BOT {
                draw_item(&mut band, g, wall, item, y);
            }
        }
        let max = self.max_scroll(&d);
        draw::scroll_bar(s, max - self.scroll, max, VIEW, BLACK);
    }
}

/// Draws only inside the band's rows.
struct Band<'a, S: Surface> {
    s: &'a mut S,
}

impl<S: Surface> Surface for Band<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        let (y0, y1) = (y.max(TOP), (y + h).min(BOT));
        let (x0, x1) = (x.max(X0), (x + w).min(X0 + W));
        self.s.rect(x0, y0, x1 - x0, y1 - y0, c);
    }

    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}

fn bubble(s: &mut impl Surface, y: i32, text: &str, right: bool, fill: Rgb, ink: Rgb) {
    let mut lines = [""; MAX_LINES];
    let n = font::wrap(text, BUBBLE_TEXT, &mut lines).max(1);
    let widest = lines[..n].iter().map(|l| font::width(l).min(BUBBLE_TEXT)).max().unwrap_or(0);
    let w = widest + 2 * PAD_X;
    let h = n as i32 * PITCH + 2 * PAD_Y - 2;
    let x = if right { X0 + W - w } else { X0 };
    draw::rrect(s, x, y, w, h, 14, fill, BLACK);
    for (i, line) in lines[..n].iter().enumerate() {
        font::fitted(s, x + PAD_X, y + PAD_Y + i as i32 * PITCH, line, BUBBLE_TEXT, ink.rgb565());
    }
}

fn centred(s: &mut impl Surface, y: i32, text: &str, ink: Rgb) -> i32 {
    let mut lines = [""; MAX_LINES];
    let n = font::wrap(text, WIDE_TEXT, &mut lines).max(1);
    for (i, line) in lines[..n].iter().enumerate() {
        font::centre(s, C, y + i as i32 * PITCH, font::clip(line, WIDE_TEXT).0, ink.rgb565());
    }
    n as i32 * PITCH
}

fn button(s: &mut impl Surface, y: i32, label: &str, fill: Rgb, ink: Rgb) {
    draw::rrect(s, X0, y, W, BUTTON_H, BUTTON_H / 2, fill, BLACK);
    font::centre(s, C, y + (BUTTON_H - font::HEIGHT) / 2, font::clip(label, BUTTON_TEXT).0, ink.rgb565());
}

fn draw_item(s: &mut impl Surface, g: &Game, wall: Option<u32>, item: &Item, y: i32) {
    match item.kind {
        Kind::Her => bubble(s, y, item.text, false, COPPER, HER_INK),
        Kind::Me => bubble(s, y, item.text, true, CHIP, WHITE),
        Kind::Sys => {
            centred(s, y + 4, item.text, DIM);
        }
        Kind::Back => {
            let mut l = Line::<40>::new();
            clock::since_text(g.back, wall.unwrap_or(g.back).max(g.back), &mut l);
            centred(s, y + 4, l.as_str(), ACCENT);
        }
    }
}

fn away_note(wall: Option<u32>) -> &'static str {
    if wall.is_some() { CAN_LEAVE } else { NO_CLOCK }
}

fn dock(g: &Game, wall: Option<u32>) -> Dock {
    match g.phase {
        Phase::Typing { .. } => Dock { h: 30 },
        Phase::Choosing { .. } => Dock { h: g.options().len() as i32 * (BUTTON_H + GAP) - GAP },
        Phase::Away => {
            let note_lines = lines_of(away_note(wall), WIDE_TEXT);
            Dock { h: 4 + PITCH + note_lines * PITCH }
        }
        Phase::Ended { asking: false, .. } => Dock { h: 4 + PITCH + 10 + BUTTON_H },
        Phase::Ended { asking: true, .. } => {
            let note_lines = lines_of(ASK, WIDE_TEXT);
            Dock { h: 4 + note_lines * PITCH + 10 + BUTTON_H + ERASE_GAP + BUTTON_H }
        }
        Phase::Idle => Dock { h: 0 },
    }
}

fn draw_dock(s: &mut impl Surface, g: &Game, wall: Option<u32>, d: &Dock, top: i32) {
    match g.phase {
        Phase::Typing { .. } => {
            draw::rrect(s, X0, top, 64, 30, 14, COPPER, BLACK);
            for i in 0..3 {
                draw::disc(s, X0 + 18 + i * 14, top + 15, 3, HER_INK, COPPER);
            }
        }
        Phase::Choosing { .. } => {
            for (i, opt) in g.options().iter().enumerate() {
                button(s, top + i as i32 * (BUTTON_H + GAP), opt.text, ACCENT, BLACK);
            }
        }
        Phase::Away => {
            let mut l = Line::<40>::new();
            clock::away_text(&g.wait, wall, &mut l);
            font::centre(s, C, top + 4, l.as_str(), ACCENT.rgb565());
            centred(s, top + 4 + PITCH, away_note(wall), DIM);
        }
        Phase::Ended { id, asking: false, .. } => {
            font::centre(s, C, top + 4, ENDINGS.get(usize::from(id)).copied().unwrap_or("The end"), ACCENT.rgb565());
            button(s, top + d.h - BUTTON_H, "Start over", CHIP, WHITE);
        }
        Phase::Ended { asking: true, .. } => {
            let y = top + 4 + centred(s, top + 4, ASK, WHITE) + 10;
            button(s, y, "Erase", ACCENT, BLACK);
            button(s, top + d.h - BUTTON_H, "Keep it", CHIP, WHITE);
        }
        Phase::Idle => {}
    }
}

#[cfg(all(test, not(feature = "fast")))]
mod tests {
    use super::*;
    use crate::script::SCRIPT;
    use crate::story::Node;
    use cmf_wp2_ui::{Fb, geom};

    const NOW: Option<u32> = Some(9000 * clock::DAY + 15 * 60);

    fn stays_on_screen(v: &View, g: &Game, wall: Option<u32>, what: &str) -> u32 {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        v.frame(&mut fb, g, wall);
        let mut lit = 0;
        for y in 0..SIZE {
            for x in 0..SIZE {
                assert!(fb.at(x, y) == 0 || geom::inside(x, y), "{what}: outside at {x},{y}");
                assert!(fb.at(x, y) == 0 || y > 32, "{what}: under the status bar at {x},{y}");
                lit += u32::from(fb.at(x, y) != 0 && (X0..X0 + W).contains(&x));
            }
        }
        lit
    }

    /// Plays on, always the first option, checking every screen on the way, scrolled and not.
    fn walk(wall: Option<u32>) -> (Box<Game>, View) {
        let mut g = Box::new(Game::new(SCRIPT));
        let mut v = View::new();
        let mut ms = 0;
        g.open(ms, wall);
        let mut seen = [false; 5];
        for _ in 0..2000 {
            v.sync(&g);
            v.follow();
            let phase = g.phase;
            let kind = match phase {
                Phase::Typing { .. } => 0,
                Phase::Choosing { .. } => 1,
                Phase::Away => 2,
                Phase::Ended { .. } => 3,
                Phase::Idle => 4,
            };
            if !seen[kind] || g.items().len() % 9 == 0 {
                seen[kind] = true;
                assert!(stays_on_screen(&v, &g, wall, "newest") > 500);
                while v.crown(-1, &g, wall) {}
                stays_on_screen(&v, &g, wall, "oldest");
                v.crown(1, &g, wall);
                stays_on_screen(&v, &g, wall, "one detent down");
            }
            ms += 2100;
            match phase {
                Phase::Typing { .. } => {
                    g.tick(ms, wall);
                }
                Phase::Choosing { .. } => {
                    g.tap(Hit::Option(0), ms, wall);
                }
                Phase::Away => {
                    ms += g.wait.left_ms;
                    g.tick(ms, wall.map(|w| w + 2 * clock::DAY));
                }
                _ => break,
            }
        }
        assert!(matches!(g.phase, Phase::Ended { .. }));
        (g, v)
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        let (mut g, mut v) = walk(NOW);
        // the question, and the thread scrolled under it
        g.tap(Hit::StartOver, 10_000_000, NOW);
        assert!(matches!(g.phase, Phase::Ended { asking: true, .. }));
        v.sync(&g);
        stays_on_screen(&v, &g, NOW, "asking");
        v.crown(-1, &g, NOW);
        stays_on_screen(&v, &g, NOW, "asking, scrolled");
        walk(None);
    }

    #[test]
    fn every_line_and_choice_of_the_script_fits_and_has_its_glyphs() {
        for node in SCRIPT {
            match *node {
                Node::Her(t) => {
                    assert!(t.chars().count() <= 160, "{} chars: {t}", t.chars().count());
                    assert!(lines_of(t, BUBBLE_TEXT) < MAX_LINES as i32, "{t}");
                }
                Node::Sys(t) => assert!(lines_of(t, WIDE_TEXT) <= 2, "{t}"),
                Node::Choice(opts) => {
                    assert!((2..=3).contains(&opts.len()));
                    for o in opts {
                        assert!(o.text.chars().count() <= 28, "{} chars: {}", o.text.chars().count(), o.text);
                        assert!(font::width(o.text) <= BUTTON_TEXT, "{} px: {}", font::width(o.text), o.text);
                    }
                }
                _ => {}
            }
            let text = match *node {
                Node::Her(t) | Node::Sys(t) => t,
                _ => "",
            };
            let texts = match *node {
                Node::Choice(opts) => opts,
                _ => &[],
            };
            for t in texts.iter().map(|o| o.text).chain([text]) {
                for ch in t.chars() {
                    assert!(ch.is_ascii_graphic() || ch == ' ' || "ñáéíóúü".contains(ch), "{ch:?} in: {t}");
                }
                assert!(!t.contains("--") && !t.contains("  ") && t.trim() == t, "{t}");
            }
        }
        for t in ENDINGS.iter().copied().chain([NO_CLOCK, CAN_LEAVE, ASK, "Start over", "Erase", "Keep it"]) {
            assert!(t.is_ascii());
        }
        for e in ENDINGS {
            assert!(font::width(e) <= WIDE_TEXT);
        }
        // the accented letters the names use are in the font: each has its own width entry, not the '?' fallback's
        assert_ne!(font::advance('ñ'), 0);
        assert_eq!(font::advance('\u{0D85}'), font::advance('?'));
    }

    #[test]
    fn choices_are_hit_where_they_are_drawn_and_nowhere_else() {
        let mut g = Box::new(Game::new(SCRIPT));
        let mut v = View::new();
        g.open(0, NOW);
        let mut ms = 0;
        while !matches!(g.phase, Phase::Choosing { .. }) {
            ms += 2100;
            g.tick(ms, NOW);
        }
        v.sync(&g);
        let n = g.options().len() as i32;
        assert_eq!(n, 3);
        let top = BASE - (n * (BUTTON_H + GAP) - GAP);
        for i in 0..n {
            let y = top + i * (BUTTON_H + GAP);
            assert_eq!(v.hit(&g, NOW, C, y), Hit::Option(i as usize));
            assert_eq!(v.hit(&g, NOW, X0, y + BUTTON_H - 1), Hit::Option(i as usize));
            assert_eq!(v.hit(&g, NOW, X0 + W - 1, y + 20), Hit::Option(i as usize));
            assert_eq!(v.hit(&g, NOW, X0 - 1, y + 20), Hit::Nothing, "left of the button");
            assert_eq!(v.hit(&g, NOW, X0 + W, y + 20), Hit::Nothing);
            if i + 1 < n {
                assert_eq!(v.hit(&g, NOW, C, y + BUTTON_H + GAP / 2), Hit::Nothing, "between two buttons");
            }
        }
        assert_eq!(v.hit(&g, NOW, C, top - 1), Hit::Nothing, "on her last line");
        assert_eq!(v.hit(&g, NOW, C, BOT + 20), Hit::Nothing);
        assert_eq!(v.hit(&g, NOW, C, 20), Hit::Nothing);
        // scrolled back, the buttons move with the thread, and so do the taps
        assert!(v.crown(-1, &g, NOW));
        assert_eq!(v.hit(&g, NOW, C, top + 10 + DETENT), Hit::Option(0));
        assert_eq!(v.hit(&g, NOW, C, top + 10), Hit::Nothing);
        // the crown stops at both ends
        assert!(v.crown(1, &g, NOW) && !v.crown(1, &g, NOW));
        assert_eq!(v.scroll, 0);
        let mut turns = 0;
        while v.crown(-1, &g, NOW) {
            turns += 1;
        }
        assert!(turns >= 1 && !v.crown(-1, &g, NOW));
    }

    #[test]
    fn erase_is_far_from_start_over_and_keep_is_where_start_over_was() {
        let (mut g, mut v) = walk(NOW);
        v.sync(&g);
        v.follow();
        let start = (C, BASE - BUTTON_H / 2);
        assert_eq!(v.hit(&g, NOW, start.0, start.1), Hit::StartOver);
        assert_eq!(v.hit(&g, NOW, C, BASE - BUTTON_H - ERASE_GAP - BUTTON_H / 2), Hit::Nothing);
        g.tap(Hit::StartOver, 20_000_000, NOW);
        v.sync(&g);
        assert_eq!(v.hit(&g, NOW, start.0, start.1), Hit::Keep, "a second tap in place keeps the story");
        let erase = BASE - BUTTON_H - ERASE_GAP - BUTTON_H / 2;
        assert_eq!(v.hit(&g, NOW, C, erase), Hit::Erase);
        assert!(start.1 - erase >= 80);
        assert_eq!(v.hit(&g, NOW, C, erase + BUTTON_H / 2 + ERASE_GAP / 2), Hit::Nothing);
    }

    #[test]
    fn the_away_line_says_when_and_a_missing_clock_is_said_plainly() {
        let mut g = Box::new(Game::new(SCRIPT));
        let mut ms = 0;
        g.open(ms, None);
        while g.phase != Phase::Away {
            ms += 2100;
            g.tick(ms, None);
            g.tap(Hit::Option(0), ms, None);
        }
        let mut v = View::new();
        v.sync(&g);
        let with = stays_on_screen(&v, &g, None, "away, no clock");
        assert_eq!(lines_of(NO_CLOCK, WIDE_TEXT), 3);
        assert_eq!(lines_of(CAN_LEAVE, WIDE_TEXT), 2);
        assert!(with > 0);
    }
}
