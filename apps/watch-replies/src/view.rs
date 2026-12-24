//! Every screen of Watch Replies: the empty screen with the three app icons, the message cards, the keyboard and the
//! short status pages. Everything is drawn with rectangles and `font.rs` text over a black screen.

use crate::font::{Font, poly};
use crate::fonts::{B, B as T}; // one 27 px font for all text: the 32 px one was too big for the watch's memory
use crate::keys::{self, Cell, Key, Page};
use crate::proto::{self, Chat, Model};
use cmf_wp2_ui::color::{BLACK, WHITE};
use cmf_wp2_ui::draw::{disc, line, ring};
use cmf_wp2_ui::{C, Rgb, SIZE, Surface};

const GREY: Rgb = Rgb(150, 150, 160);
const DIM: Rgb = Rgb(84, 86, 96);
const CARD: Rgb = Rgb(38, 46, 66);
const CARD_DOWN: Rgb = Rgb(52, 62, 88);
const KEY_DOWN: Rgb = Rgb(104, 110, 124);
const CHIP: Rgb = Rgb(52, 56, 61);
const KEY_FACE: Rgb = Rgb(52, 56, 61);
const SPACE_FACE: Rgb = Rgb(44, 48, 52);
const KEY_SPECIAL: Rgb = Rgb(52, 56, 61);
const BAR_TRACK: Rgb = Rgb(60, 62, 70);
const BLUE_LIGHT: Rgb = Rgb(138, 180, 248);
const GREEN: Rgb = Rgb(60, 200, 110);
const RED: Rgb = Rgb(235, 80, 70);

// ---- shapes ----

/// A rectangle with round corners of radius `r`, antialiased against black.
fn rounded(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, r: i32, c: Rgb) {
    // the four discs must not overlap each other (their soft edges would show inside the shape)
    let r = r.min(h / 4).min(w / 4);
    disc(s, x + r, y + r, r, c, BLACK);
    disc(s, x + w - 1 - r, y + r, r, c, BLACK);
    disc(s, x + r, y + h - 1 - r, r, c, BLACK);
    disc(s, x + w - 1 - r, y + h - 1 - r, r, c, BLACK);
    let c = c.rgb565();
    s.rect(x + r, y, w - 2 * r, h, c);
    s.rect(x, y + r, w, h - 2 * r, c);
}

fn scaled(cx: i32, cy: i32, r: i32, pts: &[(i32, i32)], out: &mut [(i32, i32); 8]) -> usize {
    // points are in 1/100 of the radius
    for (o, p) in out.iter_mut().zip(pts) {
        *o = (cx + (p.0 * r + 50 * p.0.signum()) / 100, cy + (p.1 * r + 50 * p.1.signum()) / 100);
    }
    pts.len()
}

// ---- the three app icons (drawn, not pictures) ----

/// The sign of an app on a disc of radius `r`; `behind` is the colour round it.
pub fn app_icon(s: &mut impl Surface, app: u8, cx: i32, cy: i32, r: i32, behind: Rgb) {
    let white = WHITE.rgb565();
    let mut p = [(0, 0); 8];
    // the real-looking pictures (64 px, on black); the drawn fallback below is for any other app
    if behind == BLACK && crate::icons::draw(s, app, cx, cy) {
        return;
    }
    match app {
        proto::APP_WHATSAPP => {
            let green = Rgb(37, 211, 102);
            disc(s, cx, cy, r, green, behind);
            let g = green.rgb565();
            // a speech bubble: a ring with a tail at the bottom left, and a handset inside
            let n = scaled(cx, cy, r, &[(-50, 30), (-66, 68), (-14, 56)], &mut p);
            poly(s, &p[..n], g, |_| white);
            ring(s, cx, cy - r / 40, r * 5 / 10, r * 65 / 100, WHITE, green);
            let w = (r * 22 / 100).max(3);
            line(s, cx - r * 16 / 100, cy - r * 18 / 100, cx + r * 18 / 100, cy + r * 16 / 100, w, WHITE, green);
        }
        proto::APP_MESSENGER => {
            let blue = Rgb(0, 132, 255);
            disc(s, cx, cy, r, blue, behind);
            let b = blue.rgb565();
            let n = scaled(cx, cy, r, &[(-34, 40), (-50, 70), (0, 50)], &mut p);
            poly(s, &p[..n], white, |_| white);
            disc(s, cx, cy - r / 25, r * 58 / 100, WHITE, blue);
            let n = scaled(cx, cy - r / 25, r, &[(-38, 14), (6, -36), (6, -8), (38, -8), (-6, 36), (-6, 6)], &mut p);
            poly(s, &p[..n], white, |_| b);
        }
        proto::APP_TELEGRAM => {
            let sky = Rgb(42, 171, 238);
            disc(s, cx, cy, r, sky, behind);
            let n = scaled(cx, cy, r, &[(-46, -2), (46, -38), (24, 42), (0, 20), (-16, 34), (-18, 8)], &mut p);
            poly(s, &p[..n], sky.rgb565(), |_| white);
        }
        _ => {
            let grey = Rgb(110, 112, 124);
            disc(s, cx, cy, r, grey, behind);
            disc(s, cx, cy - r / 25, r * 52 / 100, WHITE, grey);
            let n = scaled(cx, cy, r, &[(-30, 36), (-44, 62), (0, 48)], &mut p);
            poly(s, &p[..n], grey.rgb565(), |_| white);
            disc(s, cx, cy - r / 25, r * 38 / 100, Rgb(110, 112, 124), WHITE);
        }
    }
}

// ---- text ----

fn put(s: &mut impl Surface, f: &Font, x: i32, base: i32, t: &str, fg: Rgb, bg: Rgb) -> i32 {
    f.draw(s, x, base, t, fg.rgb565(), bg.rgb565())
}

fn centred(s: &mut impl Surface, f: &Font, cx: i32, base: i32, t: &str, max: i32, fg: Rgb, bg: Rgb) {
    f.centre(s, cx, base, t, max, fg.rgb565(), bg.rgb565());
}

/// `t` cut into a first line that fits `max` px (at a space if it can) and what is left.
pub fn first_line<'a>(f: &Font, t: &'a str, max: i32) -> (&'a str, &'a str) {
    if f.width(t) <= max {
        return (t, "");
    }
    let (mut w, mut end, mut space) = (0, 0, None);
    for (i, c) in t.char_indices() {
        let next = i + c.len_utf8();
        let measured = f.width(&t[..next]);
        if measured > max { break; }
        w = measured;
        end = next;
        if c == ' ' { space = Some(i); }
    }
    let at = space.filter(|&i| i > 0).unwrap_or(end);
    (t[..at].trim_end(), t[at..].trim_start())
}

// ---- the empty screen and the status pages ----

pub fn idle(s: &mut impl Surface, heard: bool) {
    s.rect(0, 0, SIZE, SIZE, 0);
    centred(s, &T, C, 232, "No messages", 340, WHITE, BLACK);
    let sub = if heard { "New ones show up here" } else { "Waiting for the phone…" };
    centred(s, &B, C, 274, sub, 340, GREY, BLACK);
}

/// A page with one line of big text, a smaller line under it and a sign above: `kind` 0 none, 1 tick, 2 cross.
pub fn status(s: &mut impl Surface, kind: u8, title: &str, sub: &str) {
    s.rect(0, 0, SIZE, SIZE, 0);
    match kind {
        1 => {
            disc(s, C, 170, 40, GREEN, BLACK);
            line(s, C - 18, 172, C - 5, 186, 7, WHITE, GREEN);
            line(s, C - 6, 186, C + 20, 156, 7, WHITE, GREEN);
        }
        2 => {
            disc(s, C, 170, 40, RED, BLACK);
            line(s, C - 15, 155, C + 15, 185, 7, WHITE, RED);
            line(s, C + 15, 155, C - 15, 185, 7, WHITE, RED);
        }
        _ => {}
    }
    centred(s, &T, C, 262, title, 320, WHITE, BLACK);
    if !sub.is_empty() {
        centred(s, &B, C, 300, sub, 320, GREY, BLACK);
    }
}

// ---- one message on a page ----

pub const PAGE_X: i32 = 56;
pub const PAGE_Y: i32 = 98;
pub const PAGE_W: i32 = 354;
pub const PAGE_H: i32 = 276;
const BODY_LINES: usize = 5;
const BODY_W: i32 = 296;

/// The last page the list can show.
pub fn max_top(n: usize) -> usize {
    n.saturating_sub(1)
}

/// A touch is on the message's page.
pub fn page_at(x: i32, y: i32) -> bool {
    x >= PAGE_X && x < PAGE_X + PAGE_W && y >= PAGE_Y - 34 && y < PAGE_Y + PAGE_H
}

/// One chat on its own page, like a phone's notification: the app's sign in the middle at the top, then who wrote, when,
/// and the message in big letters. `n` chats in all, this is number `i`; `down`: a finger is on the page.
/// The pin sign (26 x 36, 4 levels: 0 none .. 3 white), blended over `behind`, centred on (cx, cy).
const PIN_W: i32 = 26;
const PIN_H: i32 = 36;
const PIN: [u8; 234] = [0, 0, 0, 4, 0, 0, 0, 0, 0, 3, 228, 0, 0, 0, 0, 0, 191, 224, 0, 0, 0, 0, 31, 255, 208, 0, 0, 0, 2, 255, 255, 144, 0, 0, 0, 47, 255, 255, 128, 0, 0, 1, 255, 255, 255, 64, 0, 0, 7, 255, 255, 253, 0, 0, 0, 127, 255, 255, 224, 0, 0, 15, 255, 255, 253, 0, 0, 2, 255, 255, 255, 128, 0, 0, 127, 255, 255, 240, 0, 0, 31, 255, 253, 104, 0, 0, 3, 255, 255, 128, 0, 2, 253, 191, 255, 244, 0, 0, 191, 255, 255, 254, 0, 0, 31, 255, 255, 255, 208, 0, 3, 255, 255, 255, 248, 0, 0, 127, 255, 255, 255, 64, 0, 2, 255, 255, 255, 224, 0, 0, 6, 255, 255, 255, 128, 0, 0, 7, 255, 255, 254, 0, 0, 0, 27, 255, 255, 240, 0, 0, 0, 31, 255, 255, 64, 0, 0, 10, 47, 255, 240, 0, 0, 1, 240, 111, 254, 0, 0, 0, 61, 0, 127, 192, 0, 0, 7, 128, 1, 164, 0, 0, 0, 240, 0, 0, 0, 0, 0, 45, 0, 0, 0, 0, 0, 7, 128, 0, 0, 0, 0, 0, 244, 0, 0, 0, 0, 0, 46, 0, 0, 0, 0, 0, 7, 192, 0, 0, 0, 0, 0, 180, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0];

/// The pin is drawn about 27% smaller than its 26 x 36 bitmap: 19 x 26, each output pixel averaging the bitmap pixels under it.
const PIN_OUT_W: i32 = 19;
const PIN_OUT_H: i32 = 26;

fn pushpin(s: &mut impl Surface, cx: i32, cy: i32, behind: Rgb) {
    let (x0, y0) = (cx - PIN_OUT_W / 2, cy - PIN_OUT_H / 2);
    let level = |i: usize| ((PIN[i / 4] >> (6 - 2 * (i % 4))) & 3) as i32;
    // common units: a bitmap pixel is PIN_OUT_W wide and PIN_OUT_H tall, an output pixel is PIN_W wide and PIN_H tall
    let overlap = |o: i32, o_len: i32, i: i32, i_len: i32| ((o + 1) * o_len).min((i + 1) * i_len) - (o * o_len).max(i * i_len);
    let total = PIN_W * PIN_H;
    for oy in 0..PIN_OUT_H {
        for ox in 0..PIN_OUT_W {
            let mut sum = 0;
            for y in (oy * PIN_H / PIN_OUT_H)..=(((oy + 1) * PIN_H - 1) / PIN_OUT_H).min(PIN_H - 1) {
                let wy = overlap(oy, PIN_H, y, PIN_OUT_H);
                if wy <= 0 { continue; }
                for x in (ox * PIN_W / PIN_OUT_W)..=(((ox + 1) * PIN_W - 1) / PIN_OUT_W).min(PIN_W - 1) {
                    let wx = overlap(ox, PIN_W, x, PIN_OUT_W);
                    if wx > 0 { sum += wx * wy * level((y * PIN_W + x) as usize); }
                }
            }
            if sum > 0 {
                let mix = |b: u8| (b as i32 + (255 - b as i32) * sum / (3 * total)) as u8;
                s.rect(x0 + ox, y0 + oy, 1, 1, Rgb(mix(behind.0), mix(behind.1), mix(behind.2)).rgb565());
            }
        }
    }
}

pub fn page(s: &mut impl Surface, c: &Chat, i: usize, n: usize, down: bool) {
    s.rect(0, 0, SIZE, SIZE, 0);
    page_card(s, c, down);
    page_dots(s, i, n);
}

fn page_card(s: &mut impl Surface, c: &Chat, down: bool) {
    let body = if down { CARD_DOWN } else { CARD };
    rounded(s, PAGE_X, PAGE_Y, PAGE_W, PAGE_H, 62, body);
    // the sign sits on the card's top edge, half above it, with a thin black gap round it
    if !crate::icons::cutout(s, c.app, C, PAGE_Y, 5) {
        disc(s, C, PAGE_Y, 38, BLACK, BLACK);
    }
    app_icon(s, c.app, C, PAGE_Y, 32, BLACK);
    if c.pinned {
        pushpin(s, PAGE_X + PAGE_W - 35, PAGE_Y + 35, body); // this chat is pinned, tucked into the top right corner
    }
    centred(s, if c.name().is_ascii() { &T } else { &B }, C, PAGE_Y + 76, c.name(), 300, WHITE, body);
    let mut clock = [0u8; 10];
    centred(s, &B, C, PAGE_Y + 108, c.clock(&mut clock), 300, GREY, body);
    // the message, centred, as many lines as fit; the last one ends in "…" if there is more
    let mut rest = c.msg();
    for line in 0..BODY_LINES {
        let base = PAGE_Y + 146 + line as i32 * 29;
        let (l, more) = first_line(&B, rest, BODY_W);
        if line + 1 == BODY_LINES && !more.is_empty() {
            let (cut, _) = B.fit(rest, BODY_W - 20);
            let w = B.width(cut) + B.width("…");
            let x = C - w / 2;
            let end = put(s, &B, x, base, cut, WHITE, body);
            put(s, &B, end, base, "…", WHITE, body);
            break;
        }
        if !l.is_empty() {
            centred(s, &B, C, base, l, BODY_W, WHITE, body);
        }
        rest = more;
        if rest.is_empty() {
            break;
        }
    }
}

fn page_dots(s: &mut impl Surface, i: usize, n: usize) {
    if n > 1 {
        let gap = 18;
        let y0 = C - (n as i32 - 1) * gap / 2;
        for k in 0..n {
            let on = k == i;
            disc(s, 438, y0 + k as i32 * gap, if on { 5 } else { 3 }, if on { WHITE } else { DIM }, BLACK);
        }
    }
}


// ---- the whole message ----

/// One step of the conversation's scrolling, in pixels.
/// The part of the screen the bubbles live in.
const VIEW_TOP: i32 = 78;
const VIEW_BOTTOM: i32 = 354;
const TEXT_W: i32 = 284;
/// Room between a bubble's edge and its text, sideways and above and below.
const NAME_H: i32 = 25;
/// How far the tail of a bubble reaches out past its side, from the bottom row up.
const TAIL: [i32; 10] = [14, 11, 8, 6, 4, 3, 2, 1, 1, 0];

/// A bubble with a pointed tail at its bottom corner (the left one for `left`, else the right one), like a messages app.
fn bubble(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, c: Rgb, left: bool, has_tail: bool) {
    let c = c.rgb565();
    let n = ROUND.len() as i32;
    let row = |s: &mut dyn FnMut(i32, i32, i32, i32), r: i32| {
        let from_bottom = h - 1 - r;
        let (mut l, mut rt) = if r < n { (ROUND[r as usize], ROUND[r as usize]) } else if from_bottom < n { (ROUND[from_bottom as usize], ROUND[from_bottom as usize]) } else { (0, 0) };
        if has_tail && from_bottom < n {
            let out = TAIL.get(from_bottom as usize).copied().unwrap_or(0);
            if left { l = -out } else { rt = -out }
        }
        s(x + l, y + r, w - l - rt, 1);
    };
    let mut fill = |x: i32, y: i32, w: i32, h: i32| s.rect(x, y, w, h, c);
    for r in 0..n {
        row(&mut fill, r);
    }
    fill(x, y + n, w, h - 2 * n);
    for r in h - n..h {
        row(&mut fill, r);
    }
}

/// The corner of a bubble: how far in each row from the edge starts.
const ROUND: [i32; 15] = [15, 12, 10, 8, 7, 6, 5, 4, 3, 3, 2, 2, 1, 1, 1];

/// The font and the line height of a bubble's text: the big English font when the text is plain English, else the one that
/// also has the Arabic letters.
fn text_font(_t: &str) -> (&'static Font, i32) {
    // B contains both Latin and Arabic at 27 px. Scale it to 32 px so messages containing
    // Arabic/Unicode are not visibly smaller than ASCII-only messages.
    (&B, (35 * text_pct() + 50) / 100)
}

const BODY_SCALE_DEN: i32 = 27;

fn text_pct() -> i32 { proto::TEXT_PCT.load(core::sync::atomic::Ordering::Relaxed) }
/// The bubble's padding and spacing follow the text size (the phone has one slider), so a bigger text gets a bigger bubble.
fn bubble_pct() -> i32 { text_pct() }
/// The text scale numerator (32 is the normal size; the phone's slider changes it).
fn body_num() -> i32 { ((32 * text_pct() + 50) / 100).max(16) }
fn padx() -> i32 { (17 * bubble_pct() + 50) / 100 }
fn pady() -> i32 { (11 * bubble_pct() + 50) / 100 }
fn gap(n: i32) -> i32 { (n * bubble_pct() + 50) / 100 }

fn first_line_body<'a>(f: &Font, t: &'a str, max: i32) -> (&'a str, &'a str) {
    if f.width_scaled(t, body_num(), BODY_SCALE_DEN) <= max { return (t, ""); }
    let (mut end, mut space) = (0, None);
    for (i, c) in t.char_indices() {
        let next = i + c.len_utf8();
        if f.width_scaled(&t[..next], body_num(), BODY_SCALE_DEN) > max { break; }
        end = next;
        if c == ' ' { space = Some(i); }
    }
    let at = space.filter(|&i| i > 0).unwrap_or(end);
    (t[..at].trim_end(), t[at..].trim_start())
}

/// The font of a name (one font only: the small Latin one was dropped to make room for the Hindi glyphs).
fn name_font(_n: &str) -> &'static Font {
    &B
}
const REPLY_X: i32 = 108;
const REPLY_Y: i32 = 364;
const REPLY_W: i32 = 250;
const REPLY_H: i32 = 58;

/// A touch is on the message box.
pub fn reply_at(x: i32, y: i32) -> bool {
    x >= REPLY_X - 10 && x < REPLY_X + REPLY_W + 10 && y >= REPLY_Y - 10 && y < REPLY_Y + REPLY_H + 14
}

/// How far a thing at height `y` is pulled in from the side to follow the round screen (0 in the middle).
pub fn sag(y: i32) -> i32 {
    (C - circle_half_width(y.clamp(0, SIZE - 1))).max(0)
}

/// Draws only inside the rows `from..to` (a bubble can be half scrolled out of the conversation).
struct Clip<'a, S: Surface> {
    s: &'a mut S,
    from: i32,
    to: i32,
}

// The watch has a round 480 px display. Clip bubble and glyph rectangles to both
// the conversation viewport and the circular panel, not just the rectangular framebuffer.
const fn half_table() -> [i16; SIZE as usize] {
    let mut t = [-1i16; SIZE as usize];
    let radius = SIZE / 2;
    let mut y = 0;
    while y < SIZE {
        let dy = y - C;
        let remaining = radius * radius - dy * dy;
        if remaining >= 0 {
            let (mut low, mut high) = (0, radius);
            while low < high {
                let mid = (low + high + 1) / 2;
                if mid * mid <= remaining { low = mid } else { high = mid - 1 }
            }
            t[y as usize] = low as i16;
        }
        y += 1;
    }
    t
}
/// Worked out when the app is built, so drawing does not search for square roots row by row.
static HALF: [i16; SIZE as usize] = half_table();

fn circle_half_width(y: i32) -> i32 {
    if (0..SIZE).contains(&y) { HALF[y as usize] as i32 } else { -1 }
}

impl<S: Surface> Surface for Clip<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        if w <= 0 || h <= 0 {
            return;
        }
        let y0 = y.max(self.from).max(0);
        let y1 = (y + h).min(self.to).min(SIZE);
        let requested_left = x.max(0);
        let requested_right = (x + w).min(SIZE);
        if y1 <= y0 || requested_right <= requested_left {
            return;
        }
        for row in y0..y1 {
            let half = circle_half_width(row);
            if half < 0 {
                continue;
            }
            let left = requested_left.max(C - half);
            let right = requested_right.min(C + half + 1);
            if right > left {
                self.s.rect(left, row, right - left, 1, c);
            }
        }
    }
    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}

/// The most lines of one message that are laid out.
const MAX_LINES: i32 = 40;
/// A message of more lines than this is folded: only `FOLDED` lines show, then "Show more" (and "Show less" once opened).
const FOLD_AT: i32 = 6;
const FOLDED: i32 = 4;
const MORE: &str = "Show more";
const LESS: &str = "Show less";

/// Lines and widest line of a bubble's text.
fn measure(t: &str) -> (i32, i32) {
    let (mut rest, mut lines, mut w) = (t, 0, 0);
    let font = text_font(t).0;
    while !rest.is_empty() && lines < MAX_LINES {
        let (l, more) = first_line_body(font, rest, TEXT_W);
        if l.is_empty() {
            break;
        }
        w = w.max(font.width_scaled(l, body_num(), BODY_SCALE_DEN));
        lines += 1;
        rest = more;
    }
    (lines.max(1), w)
}

/// One bubble of the conversation, as `bubbles` hands it out.
struct Row<'a> {
    top: i32,
    mine: bool,
    named: bool,
    tail: bool,
    index: usize,
    w: i32,
    h: i32,
    msg: &'a str,
    who: &'a str,
    /// Lines of the text that are drawn (fewer than the text has while it is folded).
    shown: i32,
    /// 0 none, 1 "Show more" under the text, 2 "Show less".
    button: u8,
    /// Which message it is (the same text gives the same key): what is open is remembered by it.
    key: u32,
}

/// A key for a message: what stays the same while the conversation scrolls and older messages fall off.
pub fn key_of(t: &str) -> u32 {
    t.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))
}

/// The row under the last line of a folded or opened message holding "Show more" / "Show less".
fn button_h(pitch: i32) -> i32 {
    pitch + 6
}

/// The bubbles, top to bottom: `f(row)` for each; returns the height of them all.
/// A reply of mine is on the right; the first bubble of a run from the other side carries the name. A long message is
/// folded to a few lines with a "Show more" button, unless it is the one `open` (a message key): then all of it shows.
fn bubbles(c: &Chat, open: Option<u32>, mut f: impl FnMut(&Row)) -> i32 {
    let (mut y, mut prev, mut incoming_index) = (0, None, 0usize);
    let mut prev_who = "";
    for (mine, raw) in c.entries() {
        // group chats: the phone sends "sender\u{2}text"; the sender is shown above the bubble, small
        let (who, msg) = match raw.split_once('\u{2}') {
            Some((w, m)) if !mine => (w, m),
            _ => (c.name(), raw),
        };
        let group_start = prev != Some(mine);
        let named = !mine && (group_start || who != prev_who);
        if !mine { prev_who = who; }
        let (lines, mut w) = measure(msg);
        let key = key_of(raw);
        let (shown, button) = if lines <= FOLD_AT { (lines, 0) } else if open == Some(key) { (lines, 2) } else { (FOLDED, 1) };
        let (font, pitch) = text_font(msg);
        if button != 0 {
            let label = if button == 1 { MORE } else { LESS };
            w = w.max(font.width_scaled(label, body_num(), BODY_SCALE_DEN).min(TEXT_W));
        }
        if named {
            w = w.max(name_font(who).width(who).min(TEXT_W));
        }
        let h = 2 * pady() + shown * pitch + if button != 0 { button_h(pitch) } else { 0 } + if named { NAME_H } else { 0 };
        y += match prev {
            None => 0,
            Some(p) if p == mine => gap(5),
            _ => gap(11),
        };
        f(&Row { top: y, mine, named, tail: group_start || named, index: incoming_index, w: w + 2 * padx(), h, msg, who, shown, button, key });
        if !mine { incoming_index += 1; }
        y += h;
        prev = Some(mine);
    }
    y
}

/// How far the conversation can scroll (in steps).
pub fn detail_max(c: &Chat, open: Option<u32>) -> usize {
    let over = bubbles(c, open, |_| {}) + 8 - (VIEW_BOTTOM - VIEW_TOP);
    over.max(0) as usize
}

/// A tap at (`x`, `y`) on the "Show more" / "Show less" of a bubble of the conversation scrolled to `scroll_px`: the
/// message's key.
pub fn more_at(c: &Chat, open: Option<u32>, scroll_px: usize, x: i32, y: i32) -> Option<u32> {
    let off = VIEW_TOP + 4 - scroll_px as i32;
    let mut hit = None;
    bubbles(c, open, |r| {
        if r.button == 0 {
            return;
        }
        let top = off + r.top;
        let wall = circle_half_width(top.clamp(VIEW_TOP, VIEW_BOTTOM - 1)).min(circle_half_width((top + r.h).clamp(VIEW_TOP, VIEW_BOTTOM - 1)));
        let left = if r.mine { C + wall - r.w - 18 } else { C - wall + 20 };
        let row_top = top + r.h - button_h(text_font(r.msg).1) - pady();
        // a generous target: the row of the button and a little around it
        if x >= left - 6 && x < left + r.w + 6 && y >= row_top - 8 && y < top + r.h + 6 && y >= VIEW_TOP && y < VIEW_BOTTOM {
            hit = Some(r.key);
        }
    });
    hit
}

fn lighter(c: Rgb) -> Rgb {
    Rgb((c.0 as u32 * 2 / 5 + 153) as u8, (c.1 as u32 * 2 / 5 + 153) as u8, (c.2 as u32 * 2 / 5 + 153) as u8)
}

/// Is the app one of the three that have a colour of their own.
fn known(app: u8) -> bool {
    matches!(app, proto::APP_WHATSAPP | proto::APP_MESSENGER | proto::APP_TELEGRAM | proto::APP_INSTAGRAM | proto::APP_X | proto::APP_DISCORD | proto::APP_GENERIC)
}

/// The colour of the other side's bubbles: the app's own.
fn bubble_colour(app: u8) -> Rgb {
    match app {
        proto::APP_WHATSAPP => Rgb(24, 140, 76),
        proto::APP_MESSENGER => Rgb(20, 98, 232),
        proto::APP_TELEGRAM => Rgb(52, 160, 222),
        proto::APP_INSTAGRAM => Rgb(193, 53, 132),
        proto::APP_X => Rgb(62, 64, 72),
        proto::APP_DISCORD => Rgb(88, 101, 242),
        proto::APP_GENERIC => Rgb(110, 112, 124),
        _ => Rgb(206, 208, 214),
    }
}

/// The conversation of one chat like a messages app on a watch: their bubbles (green, blue, light blue or dark grey by
/// app) on the left with the name, my replies in light grey on the right, and a box that says "Message" under them; the
/// bubbles scroll by `scroll` steps. A thin bar on the right shows where you are when there is more than fits.
pub fn detail(s: &mut impl Surface, c: &Chat, open: Option<u32>, scroll_px: usize, reply_down: bool) {
    s.rect(0, 0, SIZE, SIZE, 0);
    let theirs = bubble_colour(c.app);
    let mine = Rgb(80, 82, 90);
    let off = VIEW_TOP + 4 - scroll_px as i32;
    // the bubbles that lie under the sign at the top, to blend the edge of its black rim into
    let mut under = [(0, 0, 0, 0, 0u16); 4];
    let mut under_n = 0;
    let total = {
        let mut clip = Clip { s: &mut *s, from: 0, to: SIZE };
        bubbles(c, open, |r| {
            let (top, is_mine, named, has_tail, incoming_index, w, h, msg, who) = (r.top, r.mine, r.named, r.tail, r.index, r.w, r.h, r.msg, r.who);
            let y = off + top;
            if y + h <= 0 || y >= SIZE {
                return;
            }
            // Alternate incoming bubbles between a centered lane and a much farther-left lane.
            // curved list: bubbles stick to the round wall — theirs to the left one, mine to the right one — and follow
            // it as they scroll (the wall is as far in as its tightest row inside the conversation)
            let wall = circle_half_width(y.clamp(VIEW_TOP, VIEW_BOTTOM - 1)).min(circle_half_width((y + h).clamp(VIEW_TOP, VIEW_BOTTOM - 1)));
            let _ = incoming_index;
            let x = if is_mine { C + wall - w - 18 } else { C - wall + 20 };
            let (face, ink) = if is_mine { (mine, WHITE) } else if known(c.app) { (theirs, WHITE) } else { (theirs, Rgb(24, 24, 28)) };
            if y < 70 && y + h > 14 && x < C + 32 && x + w > C - 32 && under_n < under.len() {
                under[under_n] = (x, y, w, h, face.rgb565());
                under_n += 1;
            }
            bubble(&mut clip, x, y, w, h, face, !is_mine, has_tail);
            let (font, pitch) = text_font(msg);
            let scaled_cap = (font.cap * body_num() + BODY_SCALE_DEN / 2) / BODY_SCALE_DEN;
            let mut base = y + pady() + scaled_cap + 1;
            if named {
                let nf = name_font(who);
                let (n, _) = nf.fit(who, TEXT_W);
                let tint = if known(c.app) { lighter(face) } else { Rgb(96, 98, 108) };
                nf.draw(&mut clip, x + padx(), y + pady() + nf.cap + 1, n, tint.rgb565(), face.rgb565());
                base += NAME_H;
            }
            let mut rest = msg;
            for _ in 0..r.shown {
                let (l, more) = first_line_body(font, rest, TEXT_W);
                if l.is_empty() {
                    break;
                }
                font.draw_scaled(&mut clip, x + padx(), base, l, ink.rgb565(), face.rgb565(), body_num(), BODY_SCALE_DEN);
                base += pitch;
                rest = more;
            }
            if r.button != 0 {
                // "Show more" / "Show less", underlined, in the lighter shade of the bubble
                let label = if r.button == 1 { MORE } else { LESS };
                let tint = if is_mine { lighter(face) } else if known(c.app) { lighter(face) } else { Rgb(96, 98, 108) };
                font.draw_scaled(&mut clip, x + padx(), base + 4, label, tint.rgb565(), face.rgb565(), body_num(), BODY_SCALE_DEN);
                let lw = font.width_scaled(label, body_num(), BODY_SCALE_DEN);
                clip.rect(x + padx(), base + 7, lw, 1, tint.rgb565());
            }
        })
    };
    let view = VIEW_BOTTOM - VIEW_TOP;
    if total + 8 > view {
        let (y0, h) = (170, 150);
        s.rect(436, y0, 4, h, BAR_TRACK.rgb565());
        let range = (total + 8 - view).max(1);
        let thumb = (h * view / (total + 8)).max(14);
        let at = y0 + (h - thumb) * (scroll_px as i32).min(range) / range;
        s.rect(436, at, 4, thumb, WHITE.rgb565());
    }
    // the sign and the message box float over the bubbles, each with a black rim round it
    // no circle: a smooth black rim follows the sign's own outline (tail and all)
    let behind = |px: i32, py: i32| {
        under[..under_n].iter().find(|b| px >= b.0 && px < b.0 + b.2 && py >= b.1 && py < b.1 + b.3).map_or(0, |b| b.4)
    };
    if crate::icons::rim_small(s, c.app, C, 42, 5, behind) {
        crate::icons::draw_small(s, c.app, C, 42);
    } else {
        // any other app: its round sign, with the edge of the black circle blended into what lies under it
        disc(s, C, 42, 27, BLACK, Rgb::from565(behind(C, 42)));
        app_icon(s, c.app, C, 42, 22, BLACK);
    }
    let face = if reply_down { KEY_DOWN } else { CHIP };
    pill(s, REPLY_X - 7, REPLY_Y - 7, REPLY_W + 14, REPLY_H + 14, BLACK);
    pill(s, REPLY_X, REPLY_Y, REPLY_W, REPLY_H, face);
    B.draw(s, REPLY_X + 26, REPLY_Y + (REPLY_H + B.cap) / 2, "Message", GREY.rgb565(), face.rgb565());
}

// ---- the keyboard ----

pub const SEND_X: i32 = 332;
pub const BAR_Y: i32 = 87;
pub const BAR_H: i32 = 46;
const CHIPS_FROM: i32 = 78;
const CHIPS_TO: i32 = 326;

/// The send button is on a touch.
/// While recording the red button spans the whole bar, and a tap anywhere on it stops the recording.
pub fn send_at(x: i32, y: i32, listening: bool) -> bool {
    x >= if listening { WIDE_X - 6 } else { SEND_X - 8 } && y >= BAR_Y - 10 && y < BAR_Y + BAR_H + 8
}

/// Where the recording pill starts: it reaches from here to the right end of the usual button.
const WIDE_X: i32 = 70;

/// A capsule: round ends, `h` high, one fill per row (two discs side by side would show their soft edges inside).
fn pill(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
    let c = c.rgb565();
    let r2 = h * h / 4;
    for i in 0..h {
        let dy2 = (2 * i + 1 - h) * (2 * i + 1 - h) / 4;
        let mut d = 0;
        while (d + 1) * (d + 1) + dy2 <= r2 {
            d += 1;
        }
        let inset = h / 2 - d;
        s.rect(x + inset, y + i, w - 2 * inset, 1, c);
    }
}

/// The quick replies' left edges and widths, from the left; the ones that do not fit are left out.
pub fn chips(items: &[&str]) -> ([(i32, i32); proto::QUICK_MAX], usize) {
    let mut w = [(0, 0); proto::QUICK_MAX];
    let mut n = 0;
    let mut x = CHIPS_FROM;
    for t in items {
        let cw = (B.width(t) + 22).min(200);
        if x + cw > CHIPS_TO {
            break;
        }
        w[n] = (x, cw);
        x += cw + 6;
        n += 1;
    }
    (w, n)
}

/// The quick reply under a touch.
pub fn chip_at(items: &[&str], x: i32, y: i32) -> Option<usize> {
    let (w, n) = chips(items);
    (0..n).find(|&i| x >= w[i].0 - 4 && x < w[i].0 + w[i].1 + 4 && y >= BAR_Y - 8 && y < BAR_Y + BAR_H + 8)
}

const FX: i32 = 98;
const FW: i32 = 262;

/// One copy of the measuring, shared (inlined everywhere it would take a lot of the watch's tiny memory).
#[inline(never)]
fn wd(t: &str) -> i32 {
    B.width(t)
}

/// Where the visible part of the text starts, so the caret stays in view (`vs` is where it started before).
#[inline(never)]
pub fn window(t: &str, cur: usize, vs: usize) -> usize {
    let cur = cur.min(t.len());
    if wd(t) <= FW { return 0; }
    let lim = if cur >= t.len() { FW } else { FW - 50 };
    let mut v = vs.min(cur);
    if vs > cur {
        while v > 0 && wd(&t[v..cur]) < 60 {
            v -= 1;
            while !t.is_char_boundary(v) { v -= 1; }
        }
    }
    while v < cur && wd(&t[v..cur]) > lim {
        v += 1;
        while !t.is_char_boundary(v) { v += 1; }
    }
    v
}

/// The x of the caret when it stands before byte `cur` of the text, whose visible part starts at `vs`.
#[inline(never)]
pub fn caret_x(t: &str, cur: usize, vs: usize) -> i32 {
    let w = wd(&t[vs.min(cur)..cur]);
    if crate::arabic::contains_rtl(t) { (FX + FW - w - 4).max(FX - 4) } else { FX + w + 3 }
}

/// The caret place (a byte of the text) nearest to a touch at `x`.
#[inline(never)]
pub fn cursor_at(t: &str, vs: usize, x: i32) -> usize {
    let (mut best, mut gap) = (vs.min(t.len()), i32::MAX);
    for i in vs.min(t.len())..=t.len() {
        if !t.is_char_boundary(i) { continue; }
        let g = (caret_x(t, i, vs) - x).abs();
        if g < gap { (best, gap) = (i, g); }
    }
    best
}

/// The text so far, as in a messaging app: a line at the top, left aligned, its end in view.
pub fn field(s: &mut impl Surface, to: &str, text: &[u8]) {
    let t = core::str::from_utf8(text).unwrap_or("");
    field_cur(s, to, text, text.len(), window(t, text.len(), 0));
}

/// The same with the caret at byte `cur` and the visible part starting at `vs`.
#[inline(never)]
pub fn field_cur(s: &mut impl Surface, to: &str, text: &[u8], cur: usize, vs: usize) {
    let (x, base) = (FX, 72);
    let t = core::str::from_utf8(text).unwrap_or("");
    let cur = cur.min(t.len());
    let vs = vs.min(cur);
    if t.is_empty() {
        s.rect(x - 5, 48, 3, 28, BLUE_LIGHT.rgb565());
        let mut head = [0u8; 48];
        let pre = b"Reply to ";
        head[..pre.len()].copy_from_slice(pre);
        let name = to.as_bytes();
        let n = name.len().min(head.len() - pre.len());
        let n = (0..=n).rev().find(|&i| to.is_char_boundary(i)).unwrap_or(0);
        head[pre.len()..pre.len() + n].copy_from_slice(&name[..n]);
        let label = core::str::from_utf8(&head[..pre.len() + n]).unwrap_or("");
        let (label, cut) = B.fit(label, 260);
        let end = put(s, &B, x, base, label, DIM, BLACK);
        if cut { put(s, &B, end, base, "…", DIM, BLACK); }
        return;
    }
    let before = &t[vs..cur];
    let wb = wd(before);
    let (after, _) = B.fit(&t[cur..], (FW - wb - 6).max(0));
    if crate::arabic::contains_rtl(t) {
        // Arabic reads from right to left: what comes before the caret is on its right.
        let shown = &t[vs..cur + after.len()];
        let left = x + FW - wd(shown).min(FW);
        put(s, &B, left, base, shown, BLUE_LIGHT, BLACK);
        s.rect((x + FW - wb - 5).max(x - 5), 48, 3, 28, BLUE_LIGHT.rgb565());
    } else {
        let split = before.rfind(' ').map_or(0, |i| i + 1);
        let end = put(s, &B, x, base, &before[..split], WHITE, BLACK);
        let end = put(s, &B, end, base, &before[split..], BLUE_LIGHT, BLACK);
        s.rect(end + 2, 48, 3, 28, BLUE_LIGHT.rgb565());
        put(s, &B, end + 6, base, after, WHITE, BLACK);
    }
}

/// The quick replies (while there is no text yet) and the send button.
pub fn bar(s: &mut impl Surface, m: &Model, text: &[u8], listening: bool, voice_error: bool) {
    bar_cur(s, m, text, text.len(), listening, voice_error);
}

/// The same when the caret is at `cur`: the suggestions go with the word before it.
pub fn bar_cur(s: &mut impl Surface, m: &Model, text: &[u8], cur: usize, listening: bool, voice_error: bool) {
    s.rect(60, BAR_Y - 2, SIZE - 120, BAR_H + 4, 0);
    let wide = listening; // recording: the red button stretches over the quick replies (and the suggestions)
    // The unused arrow tile is removed; suggestions use the reclaimed horizontal space.
    if !wide {
        let (items, k) = m.items(&text[..cur.min(text.len())]);
        let (w, n) = chips(&items[..k]);
        for (i, &(x, cw)) in w[..n].iter().enumerate() {
            tile(s, x, BAR_Y, cw, BAR_H, CHIP);
            centred(s, &B, x + cw / 2, BAR_Y + 31, items[i], cw - 16, WHITE, CHIP);
        }
    }
    // One action slot inside the keyboard: microphone while empty, blue send arrow once text exists.
    let on = !text.is_empty() && !listening;
    let face = if listening { RED } else if on { BLUE_LIGHT } else { CHIP };
    if wide {
        pill(s, WIDE_X, BAR_Y - 5, SEND_X + 84 - WIDE_X, BAR_H + 10, face);
        centred(s, &B, (WIDE_X + SEND_X) / 2, BAR_Y + 31, "Recording", SEND_X - WIDE_X - 20, WHITE, face);
    } else {
        pill(s, SEND_X, BAR_Y - 5, 84, BAR_H + 10, face);
    }
    let (cx, cy) = (SEND_X + 42, BAR_Y + BAR_H / 2);
    if on {
        let ink = Rgb(28, 40, 76);
        // outlined paper plane
        let (a, b, c, d) = ((cx - 17, cy - 18), (cx + 20, cy), (cx - 17, cy + 18), (cx - 8, cy));
        for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
            line(s, p.0, p.1, q.0, q.1, 3, ink, face);
        }
    } else {
        let ink = if listening { WHITE } else if voice_error { RED } else { Rgb(218, 222, 230) };
        // A normal microphone: solid capsule, a round U-shaped holder under it, a stem and a base.
        let y = cy - 2;
        ring(s, cx, y + 2, 12, 15, ink, face);                  // the holder: a ring ...
        s.rect(cx - 16, y - 14, 33, 16, face.rgb565());         // ... with its top half wiped away, leaving a U
        line(s, cx, y + 17, cx, y + 22, 3, ink, face);          // stem
        line(s, cx - 8, y + 22, cx + 8, y + 22, 3, ink, face); // base
        disc(s, cx, y - 12, 7, ink, face);                      // capsule: two round ends and a filled middle
        s.rect(cx - 7, y - 12, 14, 12, ink.rgb565());
        disc(s, cx, y, 7, ink, face);
    }
}

/// A thin closed outline through `pts`.
fn outline(s: &mut impl Surface, pts: &[(i32, i32)], ink: Rgb, bg: Rgb) {
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        line(s, a.0, a.1, b.0, b.1, 2, ink, bg);
    }
}

/// A rounded tile (radius about 12): thirteen fills, cheap to draw.
fn tile(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
    tile_with(s, x, y, w, h, c, &[9, 5, 3, 2, 1, 1]);
}

/// A tile whose corners are cut by `steps` (how far in each row from the edge starts).
fn tile_with(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, c: Rgb, steps: &[i32]) {
    let c = c.rgb565();
    for (i, &inset) in steps.iter().enumerate() {
        s.rect(x + inset, y + i as i32, w - 2 * inset, 1, c);
        s.rect(x + inset, y + h - 1 - i as i32, w - 2 * inset, 1, c);
    }
    let n = steps.len() as i32;
    s.rect(x, y + n, w, h - 2 * n, c);
}

/// One key: a dark rounded tile (like a phone keyboard on a watch), a small gap round it. `down`: a finger is on it;
/// `shift`: the letters are capitals.
pub fn key(s: &mut impl Surface, c: &Cell, page: Page, shift: bool, down: bool) {
    s.rect(c.x, c.y, c.w, c.h, 0);
    let (cx, cy) = (c.x + c.w / 2, c.y + c.h / 2);
    let special = !matches!(c.key, Key::Ch(_) | Key::Hi(_));
    let under = if down { KEY_DOWN } else if c.key == Key::Space { SPACE_FACE } else if special { KEY_SPECIAL } else { KEY_FACE };
    let (ix, iy) = if matches!(c.key, Key::Space | Key::Page) || c.w > 60 { (4, 5) } else { (3, 5) };
    if c.key == Key::Space {
        // a big soft bar reaching down along the edge of the screen
        tile_with(s, c.x + ix, c.y + iy, c.w - 2 * ix, c.h - iy - 2, under, &[14, 9, 6, 4, 3, 2, 2, 1, 1, 1]);
    } else {
        tile(s, c.x + ix, c.y + iy, c.w - 2 * ix, c.h - 2 * iy, under);
    }
    match c.key {
        Key::Ch(code) => {
            // Internal Arabic key codes are converted to real Unicode for their key labels too.
            let code = if page == Page::Letters && shift { code.to_ascii_uppercase() } else { code };
            let ch = keys::character(code);
            let mut buf = [0u8; 4];
            let t = ch.encode_utf8(&mut buf);
            // Latin letters in the bigger font; the wide Arabic shapes keep the smaller one so they stay inside their keys
            let f = if ch.is_ascii() { &T } else { &B };
            put(s, f, cx - f.width(t) / 2, cy + f.cap / 2, t, Rgb(232, 234, 237), under);
        }
        Key::Hi(i) => {
            let mut buf = [0u8; 4];
            let ch = keys::hindi(i);
            let t = ch.encode_utf8(&mut buf);
            // a sign that sits on a letter has no width of its own: centre its ink on the key instead
            match B.ink(ch) {
                Some((0, x, y, w, h)) => { put(s, &B, cx - x - w / 2, cy - y - h / 2, t, Rgb(232, 234, 237), under); }
                _ => { put(s, &B, cx - B.width(t) / 2, cy + B.cap / 2, t, Rgb(232, 234, 237), under); }
            }
        }
        Key::Shift if page.is_hindi() => {
            // the first letter of the page Shift goes to
            let t = match page.next_hindi() { Page::HindiMore => "ल", Page::HindiVowels => "अ", _ => "क" };
            put(s, &B, cx - B.width(t) / 2, cy + B.cap / 2, t, BLUE_LIGHT, under);
        }
        Key::Shift => {
            // an outlined up arrow
            let ink = if shift { BLUE_LIGHT } else { Rgb(232, 234, 237) };
            let mut p = [(0, 0); 8];
            let n = scaled(cx, cy, 42, &[(0, -34), (34, 2), (15, 2), (15, 34), (-15, 34), (-15, 2), (-34, 2)], &mut p);
            outline(s, &p[..n], ink, under);
        }
        Key::Back => {
            // an outlined delete sign (a tag pointing left) with a cross in it
            let ink = Rgb(232, 234, 237);
            let mut p = [(0, 0); 8];
            let n = scaled(cx, cy, 56, &[(-40, 0), (-14, -32), (40, -32), (40, 32), (-14, 32)], &mut p);
            outline(s, &p[..n], ink, under);
            let x = cx + 5;
            line(s, x - 6, cy - 6, x + 6, cy + 6, 3, ink, under);
            line(s, x + 6, cy - 6, x - 6, cy + 6, 3, ink, under);
        }
        Key::Space => {
            // Show the active language in that language: English, العربية or हिंदी.
            let t = match page.lang() { 1 => "العربية", 2 => "हिंदी", _ => "English" };
            // Dark gray, rather than white, keeps the language hint understated.
            put(s, &B, cx - B.width(t) / 2, cy + B.cap / 2, t, Rgb(105, 109, 114), under);
        }
        Key::Page => {
            let t = match page {
                Page::Letters => "?123",
                Page::Numbers => "abc",
                Page::ArabicLetters => "١٢٣",
                Page::ArabicNumbers => "أبج",
                Page::HindiNumbers => "कखग",
                _ => "123",
            };
            put(s, &B, cx - B.width(t) / 2, cy + B.cap / 2, t, WHITE, under);
        }
    }
}

/// Every key of a page (a new page, or the letters changed case).
pub fn all_keys(s: &mut impl Surface, page: Page, shift: bool) {
    let (cells, n) = keys::layout(page);
    for c in &cells[..n] {
        key(s, c, page, shift, false);
    }
}

/// The keyboard: the text line, the quick replies and send button, and the keys over the rest of the screen.
pub fn keyboard(s: &mut impl Surface, m: &Model, to: &str, text: &[u8], page: Page, shift: bool) {
    keyboard_voice(s, m, to, text, page, shift, false, false);
}

/// Keyboard renderer with the dictation button state. The six-argument wrapper above
/// remains for the existing framebuffer tests and older internal callers.
pub fn keyboard_voice(s: &mut impl Surface, m: &Model, to: &str, text: &[u8], page: Page, shift: bool, listening: bool, voice_error: bool) {
    s.rect(0, 0, SIZE, SIZE, 0);
    field(s, to, text);
    bar(s, m, text, listening, voice_error);
    all_keys(s, page, shift);
}

/// Only the top part (the text changed).
/// The keyboard screen with the caret at `cur` (`vs`: where the visible text starts), the drop shown when `drop`.
pub fn keyboard_cur(s: &mut impl Surface, m: &Model, to: &str, text: &[u8], cur: usize, vs: usize, drop: bool, page: Page, shift: bool, listening: bool, voice_error: bool) {
    s.rect(0, 0, SIZE, SIZE, 0);
    field_cur(s, to, text, cur, vs);
    bar_cur(s, m, text, cur, listening, voice_error);
    all_keys(s, page, shift);
}

/// Only the top part, with the caret at `cur`.
pub fn text_changed_cur(s: &mut impl Surface, m: &Model, to: &str, text: &[u8], cur: usize, vs: usize, drop: bool, listening: bool, voice_error: bool) {
    s.rect(40, 30, SIZE - 80, keys::TOP - 34, 0);
    field_cur(s, to, text, cur, vs);
    bar_cur(s, m, text, cur, listening, voice_error);
}

pub fn text_changed(s: &mut impl Surface, m: &Model, to: &str, text: &[u8]) {
    text_changed_voice(s, m, to, text, false, false);
}

/// Redraw the text field and dictation/send control while keeping the legacy test API.
pub fn text_changed_voice(s: &mut impl Surface, m: &Model, to: &str, text: &[u8], listening: bool, voice_error: bool) {
    s.rect(40, 30, SIZE - 80, keys::TOP - 34, 0);
    field(s, to, text);
    bar(s, m, text, listening, voice_error);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::layout;
    use cmf_wp2_ui::Fb;
    use std::vec;

    fn model() -> Model {
        let mut m = Model::new();
        for (i, (app, name, msg)) in [
            (1u8, "Jane Appleseed", "I'm on my way! Can you pick up some milk on the way home, please? Thanks a lot, see you very soon at the house."),
            (2, "Bob", "ok"),
            (3, "A very long contact name", "Hello there"),
            (0, "Mum", "Call me when you can, it is not urgent but I would like to hear from you soon"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut v = vec![b'r', b'1', b'L', i as u8, app, 9, 5 + i as u8, name.len() as u8];
            v.extend_from_slice(name.as_bytes());
            v.extend_from_slice(msg.as_bytes());
            m.apply(&v);
        }
        m.apply(b"r1Q\x03\x02Ok\x03Yes\x07Thanks!");
        m
    }

    fn lit_outside(fb: &Fb) -> Option<(i32, i32)> {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (dx, dy) = (x - C, y - C);
                if dx * dx + dy * dy > (SIZE / 2) * (SIZE / 2) && fb.at(x, y) != 0 {
                    return Some((x, y));
                }
            }
        }
        None
    }

    fn lit(fb: &Fb, x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                if fb.at(x, y) != 0 {
                    n += 1;
                }
            }
        }
        n
    }

    /// With WP2_SHOTS=dir set, the tests leave pictures there.
    fn shot(name: &str, fb: &Fb) {
        let Ok(dir) = std::env::var("WP2_SHOTS") else { return };
        let mut out = std::format!("P6\n{SIZE} {SIZE}\n255\n").into_bytes();
        for y in 0..SIZE {
            for x in 0..SIZE {
                let c = fb.at(x, y);
                let (r, g, b) = (((c >> 11) & 31) as u32, ((c >> 5) & 63) as u32, (c & 31) as u32);
                out.extend_from_slice(&[(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8]);
            }
        }
        std::fs::write(std::format!("{dir}/{name}.ppm"), out).unwrap();
    }

    #[test]
    fn fonts_have_what_the_screens_need() {
        assert!(T.covers("Jane Appleseed qwertyuiop QWERTY 1234567890 .,?!'\"-/:;()$&@#+ No messages"));
        assert!(B.covers("Reply to Type a message 12:05 a.m. p.m. Waiting for the phone… 123 abc ·"));
        assert!(B.covers("مرحبا"));
        assert!(B.covers("أهلاً، كيف حالك؟ 123"));
    }

    #[test]
    fn nothing_is_drawn_outside_the_round_screen() {
        let m = model();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        idle(&mut fb, true);
        assert_eq!(lit_outside(&fb), None, "idle");
        shot("idle", &fb);
        for i in 0..m.n {
            page(&mut fb, &m.chats[i], i, m.n, i == 1);
            assert_eq!(lit_outside(&fb), None, "page {i}");
            shot(&std::format!("page{i}"), &fb);
        }
        page(&mut fb, &m.chats[0], 0, 1, false);
        assert_eq!(lit_outside(&fb), None, "single");
        let mut pinned = m.chats[1];
        pinned.pinned = true;
        for (k, c) in [(0, &m.chats[1]), (1, &pinned)] {
            page(&mut fb, c, 1, m.n, false);
            assert_eq!(lit_outside(&fb), None, "pinned {k}");
            shot(&std::format!("pin{k}"), &fb);
        }
        for (p, shift) in [(Page::Letters, false), (Page::Letters, true), (Page::Numbers, false)] {
            keyboard(&mut fb, &m, "Jane Appleseed", b"", p, shift);
            assert_eq!(lit_outside(&fb), None, "{p:?}");
            shot(&std::format!("kb_{p:?}_{shift}"), &fb);
        }
        keyboard_voice(&mut fb, &m, "Jane Appleseed", b"", Page::Letters, false, true, false);
        assert_eq!(lit_outside(&fb), None, "recording");
        shot("recording", &fb);
        keyboard(&mut fb, &m, "A very long contact name", b"Hello how are you doing today my friend?", Page::Letters, false);
        assert_eq!(lit_outside(&fb), None, "typed");
        shot("typed", &fb);
        keyboard(&mut fb, &m, "أحمد", "مرحبا".as_bytes(), Page::ArabicLetters, false);
        assert_eq!(lit_outside(&fb), None, "Arabic keyboard");
        shot("typed_arabic", &fb);
        for (p, name) in [(Page::HindiLetters, "hi_a"), (Page::HindiMore, "hi_b"), (Page::HindiVowels, "hi_c"), (Page::HindiNumbers, "hi_num")] {
            keyboard(&mut fb, &m, "राहुल शर्मा", "नमस्ते, आप कैसे हैं? मैं ठीक हूँ".as_bytes(), p, false);
            assert_eq!(lit_outside(&fb), None, "{p:?}");
            shot(name, &fb);
        }
        for (k, t, sub) in [(0, "Sending…", ""), (1, "Sent", "Jane"), (2, "Not sent", "Is Watch Menu open?")] {
            status(&mut fb, k, t, sub);
            assert_eq!(lit_outside(&fb), None, "status {k}");
            shot(&std::format!("status{k}"), &fb);
        }
    }

    #[test]
    fn a_page_keeps_to_its_card_and_the_message_fits() {
        let m = model();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        page(&mut fb, &m.chats[3], 3, m.n, false); // chat 3 is the long first message
        assert_eq!(lit(&fb, 0, 0, SIZE, PAGE_Y - 34), 0);
        assert_eq!(lit(&fb, 0, 0, PAGE_X, SIZE), 0);
        assert_eq!(lit(&fb, 0, PAGE_Y + PAGE_H, SIZE, SIZE), 0);
        // five lines at most
        let mut rest = m.chats[3].msg();
        for _ in 0..BODY_LINES {
            let (l, more) = first_line(&B, rest, BODY_W);
            assert!(B.width(l) <= BODY_W);
            rest = more;
        }
        let _ = rest;
    }

    #[test]
    fn a_long_message_folds_and_the_button_opens_and_closes_it() {
        let mut m = Model::new();
        let full: std::string::String = (0..32).map(|i| std::format!("word{i} ")).collect::<std::string::String>().trim().into();
        let mut v = vec![b'r', b'1', b'L', 5, 1, 9, 5, 3];
        v.extend_from_slice(b"Sam");
        v.extend_from_slice(&full.as_bytes()[..96]);
        m.apply(&v);
        for (i, part) in full.as_bytes().chunks(proto::CHUNK).enumerate() {
            let last = (i + 1) * proto::CHUNK >= full.len();
            let mut p = vec![b'r', b'1', b'M', 5, i as u8 | if last { 0x80 } else { 0 }];
            p.extend_from_slice(part);
            m.apply(&p);
        }
        let c = &m.chats[0];
        let key = key_of(c.entries().next().unwrap().1);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        // folded: the button is on screen, below the fourth line, and finds the message
        let max = detail_max(c, None);
        detail(&mut fb, c, None, max, false);
        assert_eq!(lit_outside(&fb), None);
        shot("long_folded", &fb);
        let mut found = None;
        for y in (VIEW_TOP..VIEW_BOTTOM).step_by(4) {
            for x in (30..440).step_by(20) {
                if let Some(k) = more_at(c, None, max, x, y) { found = Some((x, y, k)); }
            }
        }
        let (x, y, k) = found.expect("the folded message has a Show more button on screen");
        assert_eq!(k, key);
        // opened: taller, and its button (Show less) is found again
        let open_max = detail_max(c, Some(key));
        assert!(open_max > max, "{open_max} > {max}");
        detail(&mut fb, c, Some(key), open_max, false);
        assert_eq!(lit_outside(&fb), None);
        shot("long_open", &fb);
        let _ = (x, y);
        let mut again = false;
        for y in (VIEW_TOP..VIEW_BOTTOM).step_by(4) {
            for x in (30..440).step_by(20) {
                if more_at(c, Some(key), open_max, x, y) == Some(key) { again = true; }
            }
        }
        assert!(again, "the opened message has a Show less button on screen");
        // a short message has no button anywhere
        let mut short = Model::new();
        let mut v = vec![b'r', b'1', b'L', 6, 1, 9, 5, 3];
        v.extend_from_slice(b"Sam");
        v.extend_from_slice(b"hello there");
        short.apply(&v);
        for y in VIEW_TOP..VIEW_BOTTOM {
            assert_eq!(more_at(&short.chats[0], None, 0, C, y), None);
        }
    }

    #[test]
    fn the_whole_message_scrolls_and_stays_on_the_screen() {
        let m = model();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        for i in 0..m.n {
            let max = detail_max(&m.chats[i], None);
            for sc in [0, max] {
                detail(&mut fb, &m.chats[i], None, sc, false);
                assert_eq!(lit_outside(&fb), None, "chat {i} scroll {sc}");
            }
        }
        detail(&mut fb, &m.chats[0], None, 0, false);
        shot("detail", &fb);
        detail(&mut fb, &m.chats[0], None, detail_max(&m.chats[0], None), true);
        shot("detail_end", &fb);
        assert_eq!(detail_max(&m.chats[1], None), 0);
        // 96 bytes of the widest letters is more than six lines: folded to four with "Show more"; opened, all of it
        // shows and scrolls
        let mut wide = Model::new();
        let mut v = vec![b'r', b'1', b'L', 9, 1, 9, 5, 3];
        v.extend_from_slice(b"Ann");
        v.extend_from_slice(&[b'W'; 96]);
        wide.apply(&v);
        let key = key_of(wide.chats[0].entries().next().unwrap().1);
        detail(&mut fb, &wide.chats[0], None, 0, false);
        assert_eq!(lit_outside(&fb), None, "wide folded");
        shot("detail_folded", &fb);
        let max = detail_max(&wide.chats[0], Some(key));
        assert!(max > 0, "{max}");
        for sc in [0, 1, max] {
            detail(&mut fb, &wide.chats[0], Some(key), sc, false);
            assert_eq!(lit_outside(&fb), None, "wide {sc}");
        }
        shot("detail_scroll", &fb);
        // a conversation: their messages, my replies, long and short
        let mut conv = Model::new();
        for (i, t) in ["Hey, are you coming tonight?", "Bring the charger please", "Also milk"].iter().enumerate() {
            let mut v = vec![b'r', b'1', b'L', 4, 1, 9, 5 + i as u8, 14];
            v.extend_from_slice(b"Jane Appleseed");
            v.extend_from_slice(t.as_bytes());
            conv.apply(&v);
            if i == 1 {
                conv.sent(4, b"Yes, I'll be there soon.");
            }
        }
        conv.sent(4, b"ok");
        let max = detail_max(&conv.chats[0], None);
        for sc in 0..=max {
            detail(&mut fb, &conv.chats[0], None, sc, false);
            assert_eq!(lit_outside(&fb), None, "conv {sc}");
            if sc == max { shot("conv_end", &fb); }
            if sc == 0 { shot("conv_top", &fb); }
        }
        assert!(reply_at(233, 390) && !reply_at(233, 200) && !reply_at(40, 390));
    }

    #[test]
    fn a_touch_finds_the_place_in_the_text_and_the_caret_is_there() {
        let t = "hello brave new world";
        for i in 0..=t.len() {
            assert_eq!(cursor_at(t, 0, caret_x(t, i, 0)), i);
        }
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        keyboard_cur(&mut fb, &model(), "Sam", t.as_bytes(), 5, 0, true, Page::Letters, false, false, false);
        text_changed_cur(&mut fb, &model(), "Sam", t.as_bytes(), 11, 0, true, false, false);
        let long = "word ".repeat(30);
        let vs = window(&long, 20, 0);
        assert!(vs <= 20 && caret_x(&long, 20, vs) < FX + FW);
    }

    #[test]
    fn lines_break_at_spaces() {
        assert_eq!(first_line(&B, "hello", 500), ("hello", ""));
        let (a, b) = first_line(&B, "one two three four five six seven", 100);
        assert!(B.width(a) <= 100 && a.ends_with(|c: char| c.is_alphabetic()) && !a.contains("  "), "{a}");
        assert!(!b.is_empty() && !b.starts_with(' '));
        let (a, b) = first_line(&B, "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz", 100);
        assert!(B.width(a) <= 100 && !a.is_empty() && !b.is_empty());
    }

    #[test]
    fn touches_find_the_page_chips_and_the_send_button() {
        let m = model();
        assert!(page_at(C, C) && !page_at(10, C) && !page_at(C, 20));
        let (items, k) = m.items(b"");
        let (w, n) = chips(&items[..k]);
        assert!(n >= 2, "{n}");
        assert_eq!(chip_at(&items[..k], w[1].0 + 5, BAR_Y + 10), Some(1));
        assert_eq!(chip_at(&items[..k], 5, BAR_Y + 10), None);
        assert!(send_at(SEND_X + 30, BAR_Y + 20, false) && !send_at(C, BAR_Y + 20, false));
        assert!(send_at(C, BAR_Y + 20, true), "while recording the whole bar stops it");
        for i in 1..n {
            assert!(w[i].0 >= w[i - 1].0 + w[i - 1].1, "chips overlap");
        }
        assert!(w[n - 1].0 + w[n - 1].1 <= SEND_X, "chips run into the send button");
        assert_eq!((max_top(0), max_top(1), max_top(4)), (0, 0, 3));
    }

    #[test]
    fn a_key_press_changes_only_that_key() {
        let m = model();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        keyboard(&mut fb, &m, "Jane", b"", Page::Letters, false);
        let (cells, n) = layout(Page::Letters);
        for k in [Key::Ch(b'g'), Key::Space, Key::Back, Key::Shift] {
            let g = cells[..n].iter().find(|c| c.key == k).unwrap();
            let before: std::vec::Vec<u16> = (0..SIZE * SIZE).map(|i| fb.at(i % SIZE, i / SIZE)).collect();
            key(&mut fb, g, Page::Letters, false, true);
            let mut changed = 0;
            for i in 0..SIZE * SIZE {
                let (x, y) = (i % SIZE, i / SIZE);
                if fb.at(x, y) != before[i as usize] {
                    changed += 1;
                    assert!(x >= g.x && x < g.x + g.w && y >= g.y && y < g.y + g.h, "{k:?} {x},{y}");
                }
            }
            assert!(changed > 100, "{k:?} {changed}");
            key(&mut fb, g, Page::Letters, false, false);
            let after: std::vec::Vec<u16> = (0..SIZE * SIZE).map(|i| fb.at(i % SIZE, i / SIZE)).collect();
            assert!(before == after, "{k:?} is not drawn back as it was");
        }
    }

    #[test]
    fn typing_updates_the_top_and_nothing_below_it() {
        let m = model();
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut fb = Fb::new(&mut px);
        keyboard(&mut fb, &m, "Jane", b"", Page::Letters, false);
        let before: std::vec::Vec<u16> = (0..SIZE * SIZE).map(|i| fb.at(i % SIZE, i / SIZE)).collect();
        text_changed(&mut fb, &m, "Jane", b"Hi");
        for i in 0..SIZE * SIZE {
            let (x, y) = (i % SIZE, i / SIZE);
            if fb.at(x, y) != before[i as usize] {
                assert!(y < keys::TOP, "{x},{y}");
            }
        }
        // "Hi" offers words like "hill"... or nothing; either way the chips are what `items` says
        let (items, k) = m.items(b"Hi");
        assert!(chips(&items[..k]).1 <= k);
        // words that continue "Hi" are drawn in the row; after "Hi " (a space) there are none
        assert!(lit(&fb, CHIPS_FROM, BAR_Y, CHIPS_TO, BAR_Y + BAR_H) > 0);
        text_changed(&mut fb, &m, "Jane", b"Hi ");
        assert_eq!(lit(&fb, CHIPS_FROM, BAR_Y, CHIPS_TO, BAR_Y + BAR_H), 0);
    }
}
