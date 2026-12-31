//! The screens. The branch is on all of them. In a session only the bees move, so a frame puts back the branch
//! where a bee was and draws the bees again; the whole screen is drawn only when the screen changes.

use crate::art;
use crate::game::{Game, Hit, Screen, Status};
use crate::line::Line;
use crate::swarm::{BODY_H, BODY_W, N, Pose, WING_UP, Wing};
use cmf_wp2_ui::color::{BLACK, Rgb};
use cmf_wp2_ui::{C, SIZE, Surface, draw, font};

/// Bee amber: the bees, and the one button on a screen.
const AMBER: Rgb = Rgb(246, 174, 34);
const STRIPE: u16 = Rgb(58, 36, 12).rgb565();
const WING: u16 = Rgb(214, 226, 236).rgb565();
/// Almond-blossom white for what is read first, a bark grey under it.
const INK: u16 = Rgb(252, 240, 240).rgb565();
const QUIET: u16 = Rgb(168, 150, 138).rgb565();

/// The line under the swarm ("Finding your pulse"); the bees stay above it.
pub const LINE_Y: i32 = 388;
const LINE_H: i32 = font::HEIGHT + 4;

const BUTTON_Y: i32 = 372;
const BUTTON_W: i32 = 176;
const BUTTON_H: i32 = 50;
/// A tap this far outside the button still counts.
const REACH: i32 = 8;

const TITLE_Y: i32 = 52;
const TEXT_Y: i32 = 92;
const TEXT_PITCH: i32 = 27;
const TEXT_W: i32 = 320;

/// The few bees in the air on the screens that are not a session.
const LOOSE: [Pose; 6] = [
    Pose { x: 352, y: 212, left: false, wing: Wing::Up },
    Pose { x: 384, y: 262, left: true, wing: Wing::Down },
    Pose { x: 330, y: 300, left: false, wing: Wing::Down },
    Pose { x: 300, y: 196, left: true, wing: Wing::Up },
    Pose { x: 96, y: 236, left: false, wing: Wing::Up },
    Pose { x: 214, y: 316, left: true, wing: Wing::Down },
];

/// "1:42".
pub fn time_text(seconds: u16, out: &mut Line<40>) {
    out.num(u32::from(seconds / 60)).push(":");
    if seconds % 60 < 10 {
        out.push("0");
    }
    out.num(u32::from(seconds % 60));
}

fn times_text(wins: u16, out: &mut Line<40>) {
    match wins {
        1 => out.push("once"),
        2 => out.push("twice"),
        n => out.num(u32::from(n)).push(" times"),
    };
}

pub fn status_text(status: Status) -> &'static str {
    match status {
        Status::None => "",
        Status::Finding => "Finding your pulse",
        Status::Lost => "Lost your pulse",
    }
}

fn button_label(screen: Screen) -> &'static str {
    match screen {
        Screen::Start => "Start",
        Screen::Won => "Again",
        Screen::StayedUp | Screen::NoPulse => "Try again",
        Screen::Session | Screen::NoLoader => "",
    }
}

/// What a tap at (x, y) lands on.
pub fn hit(x: i32, y: i32, g: &Game) -> Hit {
    let on = (x - C).abs() <= BUTTON_W / 2 + REACH && (BUTTON_Y - REACH..BUTTON_Y + BUTTON_H + REACH).contains(&y);
    if on && g.has_button() { Hit::Button } else { Hit::Nothing }
}

fn bee(s: &mut impl Surface, p: &Pose) {
    let (x, y) = (p.x - BODY_W / 2, p.y - BODY_H / 2);
    let (head, a, b) = if p.left { (0, 4, 8) } else { (BODY_W - 2, 2, 6) };
    s.rect(x, y, BODY_W, BODY_H, AMBER.rgb565());
    s.rect(x + head, y, 2, BODY_H, STRIPE);
    s.rect(x + a, y, 2, BODY_H, STRIPE);
    s.rect(x + b, y, 2, BODY_H, STRIPE);
    match p.wing {
        Wing::Up => s.rect(x + 3, y - WING_UP, 6, WING_UP, WING),
        Wing::Down => s.rect(x + 3, y - 2, 6, 2, WING),
        Wing::Folded => s.rect(x + 3, y, 6, 2, WING),
    }
}

fn paragraph(s: &mut impl Surface, y: i32, text: &str, c: u16) -> i32 {
    let mut lines = [""; 4];
    let n = font::wrap(text, TEXT_W, &mut lines);
    for (i, line) in lines[..n].iter().enumerate() {
        font::centre(s, C, y + i as i32 * TEXT_PITCH, line, c);
    }
    y + n as i32 * TEXT_PITCH
}

fn button(s: &mut impl Surface, label: &str) {
    draw::rrect(s, C - BUTTON_W / 2, BUTTON_Y, BUTTON_W, BUTTON_H, BUTTON_H / 2, AMBER, BLACK);
    font::centre(s, C, BUTTON_Y + (BUTTON_H - font::HEIGHT) / 2, label, 0);
}

fn status_line(s: &mut impl Surface, status: Status) {
    s.rect(0, LINE_Y, SIZE, LINE_H, 0);
    font::centre(s, C, LINE_Y + 2, status_text(status), QUIET);
}

/// What a session has on screen: where each bee was drawn, and the line under them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    bees: [Pose; N],
    status: Status,
}

fn poses(g: &Game) -> [Pose; N] {
    core::array::from_fn(|i| g.swarm.pose(i))
}

/// The whole screen. In a session, returns what the next `update` starts from.
pub fn frame(s: &mut impl Surface, g: &Game) -> Option<Seen> {
    s.rect(0, 0, SIZE, SIZE, 0);
    art::draw(s);
    let mut line = Line::<40>::new();
    match g.screen {
        Screen::Session => {
            let seen = Seen { bees: poses(g), status: g.status() };
            seen.bees.iter().for_each(|p| bee(s, p));
            status_line(s, seen.status);
            return Some(seen);
        }
        Screen::Start => {
            font::centre(s, C, TITLE_Y, "Quiet Swarm", INK);
            paragraph(s, TEXT_Y, "A swarm of bees copies your pulse: slow it down and they land on the branch.", QUIET);
            if g.record.wins > 0 {
                time_text(g.record.best_s, line.push("Best "));
                times_text(g.record.wins, line.push(", settled "));
                font::centre(s, C, BUTTON_Y - 32, line.as_str(), QUIET);
            }
            LOOSE.iter().for_each(|p| bee(s, p));
        }
        Screen::Won => {
            time_text(g.last_s, line.push("Settled in "));
            font::centre(s, C, TITLE_Y, line.as_str(), INK);
            let mut best = Line::<40>::new();
            time_text(g.record.best_s, best.push("Best "));
            times_text(g.record.wins, best.push(", settled "));
            font::centre(s, C, TEXT_Y, best.as_str(), QUIET);
            poses(g).iter().for_each(|p| bee(s, p));
        }
        Screen::StayedUp => {
            font::centre(s, C, TITLE_Y, "Still flying", INK);
            paragraph(s, TEXT_Y, "The swarm stayed up this time.", QUIET);
            LOOSE.iter().for_each(|p| bee(s, p));
        }
        Screen::NoPulse => {
            font::centre(s, C, TITLE_Y, "No pulse found", INK);
            paragraph(s, TEXT_Y, "The watch has to sit snug on your wrist to read it.", QUIET);
        }
        Screen::NoLoader => {
            font::centre(s, C, TITLE_Y, "Quiet Swarm", INK);
            paragraph(s, TEXT_Y, "This game needs an App Loader with heart rate. Update the App Loader, then open the game again.", QUIET);
        }
    }
    if g.has_button() {
        button(s, button_label(g.screen));
    }
    None
}

fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// A session's next frame: the bees that moved, and the line under them if it changed. The screen ends up the same
/// as after `frame`.
pub fn update(s: &mut impl Surface, g: &Game, seen: &mut Seen) {
    let now = poses(g);
    // a bee is drawn again if it changed, and so is every bee that touches a box that gets repainted
    let mut again: [bool; N] = core::array::from_fn(|i| now[i] != seen.bees[i]);
    let moved = again;
    loop {
        let mut grew = false;
        for i in 0..N {
            if again[i] {
                continue;
            }
            let b = now[i].bounds();
            if (0..N).any(|j| again[j] && (overlap(b, now[j].bounds()) || (moved[j] && overlap(b, seen.bees[j].bounds())))) {
                (again[i], grew) = (true, true);
            }
        }
        if !grew {
            break;
        }
    }
    for i in 0..N {
        if moved[i] {
            art::restore(s, seen.bees[i].bounds());
        }
    }
    for i in 0..N {
        if again[i] {
            bee(s, &now[i]);
        }
    }
    seen.bees = now;
    if g.status() != seen.status {
        seen.status = g.status();
        status_line(s, seen.status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Record, Step, Tap};
    use cmf_wp2_ui::{Count, Fb, geom};

    fn game(record: Record) -> Game {
        Game::new(record, 11, 0)
    }

    /// A session at t, fed one reading a second.
    fn session(readings: &[i32]) -> (Game, u32) {
        let mut g = game(Record::default());
        g.begin(true, 1000);
        let mut t = 1000;
        for &bpm in readings {
            run(&mut g, &mut t, 1000);
            g.heart(bpm >= 0, bpm);
        }
        (g, t)
    }

    fn run(g: &mut Game, t: &mut u32, ms: u32) -> Step {
        let mut out = Step::Nothing;
        for _ in 0..ms / 40 {
            *t += 40;
            match g.tick(*t) {
                Step::Frame | Step::Nothing => {}
                other => out = other,
            }
        }
        out
    }

    fn pixels(g: &Game) -> Vec<u16> {
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        frame(&mut Fb::new(&mut px), g);
        px
    }

    fn stays_on_screen(g: &Game) {
        let px = pixels(g);
        let mut lit = 0;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let on = px[(y * SIZE + x) as usize] != 0;
                lit += on as u32;
                assert!(!on || geom::inside(x, y), "{:?} outside at {x},{y}", g.screen);
                assert!(!on || y > 32, "{:?} under the status bar at {x},{y}", g.screen);
            }
        }
        assert!(lit > 3000, "{:?} is empty", g.screen);
    }

    /// One of each screen.
    fn screens() -> Vec<Game> {
        let mut out = vec![game(Record::default()), game(Record { wins: 65535, best_s: 239 })];
        let mut no_loader = game(Record::default());
        no_loader.begin(false, 0);
        out.push(no_loader);
        out.push(session(&[]).0);
        out.push(session(&[0, 0, 0]).0);
        out.push(session(&[80, 80, 80, 80, -1]).0);
        out.push(session(&[[80; 9], [74; 9]].concat()).0);
        out.push(session(&[[80; 9], [95; 9]].concat()).0);
        let (mut won, mut t) = session(&[[80; 9].as_slice(), &[70; 12]].concat());
        assert_eq!(run(&mut won, &mut t, 3000), Step::Screen(true));
        out.push(won);
        out.push(session(&[0; 26]).0);
        out.push(session(&[[80; 9].as_slice(), &[79; 241]].concat()).0);
        let seen: Vec<Screen> = out.iter().map(|g| g.screen).collect();
        for s in [Screen::Start, Screen::NoLoader, Screen::Session, Screen::Won, Screen::NoPulse, Screen::StayedUp] {
            assert!(seen.contains(&s), "{s:?}");
        }
        out
    }

    #[test]
    fn every_screen_stays_on_the_round_screen() {
        for g in screens() {
            stays_on_screen(&g);
        }
    }

    #[test]
    fn every_line_of_text_fits_its_width() {
        let mut lines = [""; 4];
        for text in [
            "A swarm of bees copies your pulse: slow it down and they land on the branch.",
            "The swarm stayed up this time.",
            "The watch has to sit snug on your wrist to read it.",
            "This game needs an App Loader with heart rate. Update the App Loader, then open the game again.",
        ] {
            let n = font::wrap(text, TEXT_W, &mut lines);
            assert!(n <= 4 && lines[..n].iter().all(|l| font::width(l) <= TEXT_W), "{text}");
            assert!(TEXT_Y + n as i32 * TEXT_PITCH <= 200, "{text}: runs into the branch");
        }
        for status in [Status::Finding, Status::Lost] {
            let half = font::width(status_text(status)) / 2 + 4;
            assert!(geom::inside(C - half, LINE_Y) && geom::inside(C + half, LINE_Y + LINE_H), "{status:?}");
        }
        let mut longest = Line::<40>::new();
        time_text(239, longest.push("Best "));
        times_text(65535, longest.push(", settled "));
        assert_eq!(longest.as_str(), "Best 3:59, settled 65535 times");
        assert!(font::width(longest.as_str()) <= TEXT_W);
    }

    #[test]
    fn times_read_as_minutes_and_seconds() {
        let t = |s| {
            let mut l = Line::new();
            time_text(s, &mut l);
            l.as_str().to_string()
        };
        assert_eq!(t(8), "0:08");
        assert_eq!(t(59), "0:59");
        assert_eq!(t(60), "1:00");
        assert_eq!(t(102), "1:42");
        assert_eq!(t(239), "3:59");
        let n = |w| {
            let mut l = Line::new();
            times_text(w, &mut l);
            l.as_str().to_string()
        };
        assert_eq!((n(1), n(2), n(3)), ("once".to_string(), "twice".to_string(), "3 times".to_string()));
    }

    #[test]
    fn no_screen_ever_shows_a_digit_except_times_and_the_count() {
        // a session, the place a rate could leak, draws no text but its line, and the line has no digit
        for status in [Status::None, Status::Finding, Status::Lost] {
            assert!(!status_text(status).bytes().any(|b| b.is_ascii_digit()));
        }
        // the session's pixels do not depend on the readings beyond where the bees are: two sessions with
        // different rates and the same relative drop draw the same frame
        let (a, _) = session(&[[96; 9].as_slice(), &[92; 6]].concat());
        let (b, _) = session(&[[176; 9].as_slice(), &[172; 6]].concat());
        assert!(pixels(&a) == pixels(&b));
    }

    #[test]
    fn the_button_is_hit_where_it_is_drawn_and_nowhere_else() {
        let g = game(Record::default());
        let mid = BUTTON_Y + BUTTON_H / 2;
        assert_eq!(hit(C, mid, &g), Hit::Button);
        assert_eq!(hit(C - BUTTON_W / 2, BUTTON_Y, &g), Hit::Button);
        assert_eq!(hit(C + BUTTON_W / 2 + REACH, BUTTON_Y + BUTTON_H + REACH - 1, &g), Hit::Button);
        assert_eq!(hit(C + BUTTON_W / 2 + REACH + 1, mid, &g), Hit::Nothing);
        assert_eq!(hit(C, BUTTON_Y - REACH - 1, &g), Hit::Nothing);
        assert_eq!(hit(C, C, &g), Hit::Nothing);
        assert_eq!(hit(C, TITLE_Y, &g), Hit::Nothing);
        // the button's corners are on the panel
        assert!(geom::inside(C - BUTTON_W / 2, BUTTON_Y + BUTTON_H) && geom::inside(C + BUTTON_W / 2, BUTTON_Y + BUTTON_H));
        // the back swipe's first contact is nowhere near it
        assert_eq!(hit(20, 150, &g), Hit::Nothing);
        // a session and the loader screen have nothing to tap
        let (s, _) = session(&[80; 3]);
        assert_eq!(hit(C, mid, &s), Hit::Nothing);
        let mut n = game(Record::default());
        n.begin(false, 0);
        assert_eq!(hit(C, mid, &n), Hit::Nothing);
        // every end screen's button starts a session
        for mut g in screens() {
            let expect = if g.has_button() { Tap::Begin } else { Tap::Nothing };
            assert_eq!(g.tap(hit(C, mid, &g), 10_000_000), expect, "{:?}", g.screen);
        }
    }

    #[test]
    fn a_session_frame_by_frame_is_the_same_picture_as_drawing_it_whole() {
        let readings = [[82; 9].as_slice(), &[79; 6], &[76; 5], &[-1; 4], &[76; 3], &[90; 6], &[74; 18]].concat();
        let mut g = game(Record::default());
        g.begin(true, 1000);
        let mut t = 1000;
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        let mut seen = frame(&mut Fb::new(&mut px), &g).unwrap();
        let mut frames = 0;
        'session: for &bpm in &readings {
            for _ in 0..25 {
                t += 40;
                if g.tick(t) == Step::Screen(true) {
                    break 'session;
                }
                update(&mut Fb::new(&mut px), &g, &mut seen);
                frames += 1;
                if frames % 7 == 0 {
                    assert!(px == pixels(&g), "frame {frames}");
                }
            }
            g.heart(bpm >= 0, bpm);
        }
        assert_eq!(g.screen, Screen::Won);
        assert!(frames > 1000);
    }

    // `mk test APP=quiet-swarm -- --nocapture rect_counts`
    #[test]
    fn rect_counts() {
        let count = |g: &Game, seen: Option<&mut Seen>| {
            let mut c = Count::default();
            match seen {
                Some(seen) => update(&mut c, g, seen),
                None => {
                    frame(&mut c, g);
                }
            }
            (c.rects, c.px)
        };
        let (mut g, mut t) = session(&[80; 9]);
        let whole = count(&g, None);
        let mut seen = frame(&mut Count::default(), &g).unwrap();
        // flying wide: every bee moves every frame
        let (mut most, mut total) = ((0, 0), 0);
        for i in 0..250 {
            t += 40;
            g.tick(t);
            if i % 25 == 0 {
                g.heart(true, 80);
            }
            let c = count(&g, Some(&mut seen));
            total += c.0;
            most = most.max(c);
        }
        println!("whole session screen: {} rects, {} px", whole.0, whole.1);
        println!("frame, all {N} bees flying: {} rects on average, at most {} rects and {} px", total / 250, most.0, most.1);
        assert!(whole.1 >= (SIZE * SIZE) as u64);
        assert!(most.0 <= 400 && most.1 < 16_000, "{most:?}");
        // a pulse that is lost: the swarm stands still and a frame draws nothing
        g.heart(false, 0);
        t += 40;
        g.tick(t);
        let c = count(&g, Some(&mut seen));
        println!("the frame the pulse is lost: {} rects", c.0);
        t += 40;
        g.tick(t);
        assert_eq!(count(&g, Some(&mut seen)), (0, 0));
        // half settled: the landed bees are not drawn again unless a flying one crosses them
        let (mut g, mut t) = session(&[[80; 9].as_slice(), &[77; 8]].concat());
        let mut seen = frame(&mut Count::default(), &g).unwrap();
        let mut total = 0;
        for i in 0..250 {
            t += 40;
            g.tick(t);
            if i % 25 == 0 {
                g.heart(true, 77);
            }
            total += count(&g, Some(&mut seen)).0;
        }
        println!("frame, half settled: {} rects on average", total / 250);
        assert!(total / 250 < most.0);
    }
}
