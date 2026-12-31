// The main screen, through cmf-wp2-ui's Surface: the watch draws with `&Api`, the tests with `Fb`. One buffer, so a
// frame repaints only what changed and writes each pixel of the moving scene once.

use crate::art::*;
use crate::input::COOL_STEPS;
use crate::pet::{Action, EGG, FULL, Kind, LOW, Need, Pet, Reply, Stage};
use cmf_wp2_ui::draw::{Band, GRAD, Paint, Run, arc, disc, radial_n, rrect};
use cmf_wp2_ui::color::BLACK;
use cmf_wp2_ui::geom::polar;
use cmf_wp2_ui::{C, Rgb, SIZE, Surface, font, text};

pub const INK: Rgb = Rgb(238, 235, 242);
pub const RED: Rgb = Rgb(255, 38, 58);
pub const PANEL: Rgb = Rgb(18, 18, 21);
pub const TRACK: Rgb = Rgb(52, 52, 58);
pub const RIM: Rgb = Rgb(104, 104, 112);
const GROUND: Rgb = Rgb(120, 118, 128);

/// The scene: cells of 5 px.
const CELL: i32 = 5;
const SCENE: (i32, i32) = (68, 96);
const COLS: i32 = 66;
const ROWS: i32 = 49;
/// The cat in the scene.
const CAT_AT: (i32, i32) = (11, 9);

static DIZZY: [&[u64]; 2] = [&FACE_DIZZY_1, &FACE_DIZZY_2];

struct Look {
    body: &'static [u64],
    tail: [&'static [u64]; 2],
    /// the rows above it bob
    neck: i32,
    face: (i32, i32),
    red: &'static [u64],
    dark: &'static [u64],
}

const ADULT: Look = Look { body: &CAT, tail: [&TAIL_LOW, &TAIL_HIGH], neck: 27, face: (7, 14), red: &[], dark: &[] };

static LOOKS: [Look; 5] = [
    Look { body: &BABY, tail: [&BABY_TAIL_LOW, &BABY_TAIL_HIGH], neck: 32, face: (11, 19), ..ADULT },
    Look { body: &TEEN, tail: [&TEEN_TAIL_LOW, &TEEN_TAIL_HIGH], neck: 22, face: (7, 11), ..ADULT },
    ADULT,
    Look { red: &CHEEKS_AND_BELL, ..ADULT },
    Look { dark: &STRIPES, ..ADULT },
];

fn look(s: Stage) -> &'static Look {
    &LOOKS[match s {
        Stage::Egg | Stage::Baby => 0,
        Stage::Teen => 1,
        Stage::Adult(Kind::Normal) => 2,
        Stage::Adult(Kind::Happy) => 3,
        Stage::Adult(Kind::Grumpy) => 4,
    }]
}

const BUTTONS: [(Action, &str, &[u64]); 4] =
    [(Action::Play, "Play", &ICON_PLAY), (Action::Feed, "Feed", &ICON_FEED), (Action::Care, "Care", &ICON_CARE), (Action::Rest, "Rest", &ICON_REST)];
/// Along the bottom rim, 28 degrees apart.
const BUTTON_AT: [(i32, i32); 4] = [(107, 373), (188, 415), (278, 415), (359, 373)];
/// A button with its glow; nothing else is drawn inside.
const BUTTON_R: i32 = 39;
const LABEL_Y: i32 = 350;

/// The stats round the rim, ten dots each from the icon up: icon, name, the icon's angle from the top in degrees
/// (negative: left).
const GAUGES: [(&[u64], &str, i32); 4] =
    [(&ICON_FEED, "Food", -121), (&ICON_DROP, "Clean", -70), (&ICON_BOLT, "Energy", 70), (&ICON_CARE, "Happy", 121)];
const DOTS: i32 = 10;
const RIM_R: i32 = 218;

/// What the cat is doing on screen, and since how many frames.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Show {
    pub reply: Option<Reply>,
    /// the name of a touched gauge
    pub note: Option<&'static str>,
    pub frame: u32,
}

/// Everything the screen shows.
#[derive(Clone, Copy)]
pub struct Ui<'a> {
    pub pet: &'a Pet,
    pub name: &'a str,
    pub show: Show,
    /// the highlighted button
    pub pick: usize,
    /// what is left of each button's cooldown, 0..=COOL_STEPS
    pub cool: [u8; 4],
}

/// What is on the panel, to repaint only the rest.
#[derive(Clone, Copy, PartialEq)]
pub struct Seen {
    pick: usize,
    cool: [u8; 4],
    /// lit dots, and whether the stat is low
    gauges: [(i32, bool); 4],
    words: Option<&'static str>,
    scene: Scene,
}

#[derive(Clone, Copy, PartialEq)]
enum Prop {
    None,
    Zeds(i32),
    Hearts(i32),
    Sparks(i32),
    Fish(i32),
    Ball(i32),
    /// dreaming of food
    Dream,
    /// stars round the head, 16 steps a turn
    Stars(i32),
}

#[derive(Clone, Copy, PartialEq)]
struct Scene {
    stage: Stage,
    /// a life going up, dim
    ghost: bool,
    /// how far the egg is cracked, 0..=2
    cracks: u8,
    /// how far the skinny cat or the egg sways, if it is one
    skinny: Option<i32>,
    face: u8,
    /// how far the head leans
    lean: i32,
    bob: i32,
    hop: i32,
    tail: bool,
    prop: Prop,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Touch {
    Act(Action),
    /// a button, which is then the highlighted one
    Button(usize, Action),
    Note(&'static str),
    /// its name and the gear
    Settings,
}

/// What the highlighted button does.
pub fn action(pick: usize) -> Action {
    BUTTONS[pick].0
}

/// What a touch hits.
pub fn hit(x: i32, y: i32, pick: usize) -> Option<Touch> {
    let far = |(ax, ay): (i32, i32)| (ax - x) * (ax - x) + (ay - y) * (ay - y);
    let i = (0..4).min_by_key(|&i| far(BUTTON_AT[i]))?;
    if far(BUTTON_AT[i]) <= 46 * 46 {
        return Some(Touch::Button(i, BUTTONS[i].0));
    }
    if y < BUBBLE.0 + BUBBLE.1 && (x - C).abs() < 100 {
        return Some(Touch::Settings);
    }
    if far((C, C)) > 180 * 180 {
        let g = if y > 200 { [0, 3] } else { [1, 2] }[(x > C) as usize];
        return (y > 40).then_some(Touch::Note(GAUGES[g].1));
    }
    if y >= LABEL_Y {
        return Some(Touch::Act(BUTTONS[pick].0));
    }
    (y >= SCENE.1).then_some(Touch::Act(Action::Pet))
}

/// Frames of a life going up; then the next one drops in.
const GHOST: u32 = 10;
const DROP: [i32; 6] = [44, 36, 26, 14, 0, 2];

/// Frames of the saving bite; then it pops back into shape.
const BITE: u32 = 5;

pub fn stage_name(p: &Pet) -> &'static str {
    match p.stage() {
        Stage::Egg => "An egg",
        Stage::Baby => "Baby",
        Stage::Teen => "Teen",
        Stage::Adult(Kind::Happy) => "Happy adult",
        Stage::Adult(Kind::Normal) => "Adult",
        Stage::Adult(Kind::Grumpy) => "Grumpy adult",
    }
}

fn scene(ui: &Ui) -> Scene {
    let f = ui.show.frame;
    let step = (f / 2 % 6) as i32;
    let stage = ui.pet.stage();
    let lost = ui.show.reply == Some(Reply::LostLife);
    if lost && f < GHOST {
        // skin and bones, whatever it was before
        let (stage, sway) = (Stage::Adult(Kind::Normal), [0, 1, 0, -1][(f / 2 % 4) as usize]);
        return Scene { stage, ghost: true, cracks: 0, skinny: Some(sway), face: 3, lean: 0, bob: 0, hop: f as i32 * 5, tail: false, prop: Prop::None };
    }
    if stage == Stage::Egg {
        // it rocks now and then, and when touched
        let rock = [0, 1, 0, -1][(f % 4) as usize];
        let sway = if (ui.show.reply == Some(Reply::Warmed) && f < 10) || f % 24 > 19 { rock } else { 0 };
        let cracks = (ui.pet.age * 3 / EGG) as u8;
        return Scene { stage, ghost: false, cracks, skinny: Some(sway), face: 0, lean: 0, bob: 0, hop: 0, tail: false, prop: Prop::None };
    }
    let bob = (f / 6 % 2) as i32;
    if lost {
        let hop = DROP.get((f - GHOST) as usize).copied().unwrap_or(0);
        return Scene { stage, ghost: false, cracks: 0, skinny: None, face: 0, lean: 0, bob: 0, hop, tail: f / 4 % 2 == 1, prop: Prop::Sparks(step / 2) };
    }
    let tail = f / 4 % 2 == 1;
    // the first bite still goes down the thin neck
    let skinny = (ui.pet.skinny() || (ui.show.reply == Some(Reply::Saved) && f < BITE)).then_some((f / 2 % 2) as i32);
    if ui.pet.asleep {
        let prop = if ui.show.reply == Some(Reply::Dreaming) { Prop::Hearts(step) } else { Prop::Zeds((f / 5 % 4) as i32) };
        return Scene { stage, ghost: false, cracks: 0, skinny: skinny.map(|_| 0), face: 3, lean: 0, bob: (f / 10 % 2) as i32, hop: 0, tail: false, prop };
    }
    if ui.show.reply == Some(Reply::Dizzy) {
        let lean = [0, 1, 2, 2, 1, 0, -1, -2, -2, -1][(f % 10) as usize];
        return Scene { stage, ghost: false, cracks: 0, skinny: skinny.map(|_| lean), face: 8 + (f / 3 % 2) as u8, lean, bob: 0, hop: 0, tail, prop: Prop::Stars((f % 16) as i32) };
    }
    let idle = match stage {
        _ if ui.pet.need().is_some() => 4,
        Stage::Adult(Kind::Grumpy) => 7,
        _ => 1,
    };
    let (face, hop, prop) = match ui.show.reply {
        Some(Reply::Playing) => (0, [0, 2, 4, 4, 2, 0][step as usize], Prop::Ball(step)),
        Some(Reply::Eating) => (if f / 2 % 2 == 0 { 5 } else { 0 }, 0, Prop::Fish((f / 4).min(4) as i32)),
        Some(Reply::Washing) => (0, 0, Prop::Sparks(step / 2)),
        Some(Reply::Purring) => (0, 0, Prop::Hearts(step)),
        Some(Reply::Saved) if f < BITE => (5, 0, Prop::Fish(f as i32)),
        Some(Reply::Saved) => (0, [0, 2, 4, 4, 2, 0][step as usize], Prop::Sparks(step / 2)),
        Some(Reply::Grew) => (0, [0, 2, 4, 4, 2, 0][step as usize], Prop::Hearts(step)),
        Some(Reply::Annoyed | Reply::Grumpy) => (6, 0, Prop::None),
        None if skinny.is_some() => (1, 0, Prop::Dream),
        _ => (if f % 28 == 27 { 2 } else { idle }, 0, Prop::None),
    };
    Scene { stage, ghost: false, cracks: 0, skinny, face, lean: 0, bob: if hop > 0 { 0 } else { bob }, hop, tail, prop }
}

const LIVES_LEFT: [&str; 10] = [
    "9 lives, all gone", "1 life left!", "2 lives left", "3 lives left", "4 lives left", "5 lives left", "6 lives left", "7 lives left", "8 lives left", "9 lives left",
];

/// What the bubble says.
fn words(ui: &Ui) -> Option<&'static str> {
    if ui.show.note.is_some() {
        return ui.show.note;
    }
    Some(match ui.show.reply {
        Some(Reply::Playing) => "Wheee!",
        Some(Reply::Eating) => "Yum!",
        Some(Reply::Washing) => "Fresh again!",
        Some(Reply::Asleep) => "Night night...",
        Some(Reply::Awake) => "I'm up!",
        Some(Reply::Purring) => "Purrr...",
        Some(Reply::Annoyed) => "Hey, enough!",
        Some(Reply::Full | Reply::AlreadyClean) if ui.pet.asleep => "No thanks... zzz",
        Some(Reply::Hungry) => "Too hungry...",
        Some(Reply::Dreaming) => "Mrrp...",
        Some(Reply::Stirred) => "5 more minutes...",
        Some(Reply::Grumpy) => "Fine, I'm up!",
        Some(Reply::Warmed) => "It moved!",
        Some(Reply::NotYet) => "Tap to warm it",
        Some(Reply::Grew) => match ui.pet.stage() {
            Stage::Egg | Stage::Baby => "Hello, world!",
            Stage::Teen => "I'm a teen now",
            Stage::Adult(Kind::Happy) => "Best human ever!",
            Stage::Adult(Kind::Normal) => "All grown up!",
            Stage::Adult(Kind::Grumpy) => "Grown up. Hmph.",
        },
        Some(Reply::Saved) => if ui.show.frame < BITE { "FOOD!!!" } else { "I'm back!" },
        Some(Reply::Dizzy) => "Whoa... dizzy!",
        Some(Reply::LostLife) => LIVES_LEFT[ui.pet.lives() as usize],
        Some(Reply::Full) => "I'm full!",
        Some(Reply::Tired) => "Too sleepy...",
        Some(Reply::AlreadyClean) => "All clean already",
        None if ui.pet.waits() => LIVES_LEFT[0],
        None if ui.pet.asleep => return None,
        None if ui.pet.skinny() => "So... hungry...",
        None => match ui.pet.need()? {
            Need::Food => "I'm hungry!",
            Need::Sleep => "I'm sleepy!",
            Need::Wash => "I need a wash",
            Need::Fun => "Play with me?",
        },
    })
}

/// The stars of a dizzy cat, before its head or behind it.
fn stars(s: &Scene, n: i32, x: i32, y: i32, front: bool) -> bool {
    const RING: [(i32, i32); 16] = [
        (20, 0), (18, 2), (14, 3), (8, 4), (0, 4), (-8, 4), (-14, 3), (-18, 2),
        (-20, 0), (-18, -2), (-14, -3), (-8, -4), (0, -4), (8, -4), (14, -3), (18, -2),
    ];
    let (fx, fy) = if s.skinny.is_some() { (7, 7) } else { look(s.stage).face };
    let (cx, cy) = (CAT_AT.0 + fx + 11, (CAT_AT.1 + fy - 13).max(6));
    [0, 5, 11].into_iter().any(|k| {
        let (dx, dy) = RING[((n + k) % 16) as usize];
        (dy >= 0) == front && lit(&SPARK, x - (cx + dx - 2), y - (cy + dy - 2))
    })
}

fn cell(s: &Scene, x: i32, y: i32) -> Rgb {
    // props in front of the cat
    let at = |art: &[u64], px: i32, py: i32| lit(art, x - px, y - py);
    let front = match s.prop {
        Prop::Zeds(n) => {
            ((n > 0 && at(&ZED, 46, 9)) || (n > 1 && at(&ZED, 52, 4)) || (n > 2 && at(&ZED, 58, 0))).then_some(INK)
        }
        Prop::Hearts(n) => (at(&SMALL_HEART, 1, 14 - n) || at(&SMALL_HEART, 50, 10 - n) || at(&SMALL_HEART, 57, 17 - n)).then_some(RED),
        Prop::Sparks(n) => {
            let spots = [[(2, 12), (49, 6), (56, 20)], [(4, 24), (46, 2), (58, 12)], [(1, 5), (52, 14), (57, 3)]];
            spots[n as usize % 3].iter().any(|p| at(&SPARK, p.0, p.1)).then_some(INK)
        }
        // eaten from the head on
        Prop::Fish(n) => (x < 13 - 2 * n && at(&FISH, 1, 41)).then_some(RED),
        Prop::Ball(n) => at(&BALL, 1, 39 - [8, 4, 0, 0, 4, 8][n as usize]).then_some(RED),
        Prop::Dream => (at(&FISH, 47, 5) || [(49, 13), (50, 13), (48, 17)].contains(&(x, y))).then_some(RED),
        Prop::Stars(n) => stars(s, n, x, y, true).then_some(RED),
        Prop::None => None,
    };
    if let Some(c) = front {
        return c;
    }
    let (cx, cy) = (x - CAT_AT.0, y - CAT_AT.1 + s.hop);
    if s.stage == Stage::Egg {
        let cx = if cy < 30 { cx - s.skinny.unwrap_or(0) } else { cx };
        if lit(&EGG_ART, cx, cy) {
            let crack = match s.cracks {
                0 => false,
                1 => lit(&CRACK_1, cx, cy),
                _ => lit(&CRACK_2, cx, cy),
            };
            return if crack { BLACK } else { INK };
        }
    } else if let Some(sway) = s.skinny {
        // only the head sways: the body is a stick
        let hx = if cy < 24 { cx - sway } else { cx };
        if lit(&SKINNY, hx, cy) {
            let face: &[u64] = if s.face >= 8 { DIZZY[s.face as usize & 1] } else if s.face == 3 { &SKINNY_SLEEP } else if s.face == 5 { &SKINNY_BITE } else { &SKINNY_FACE };
            return if lit(face, hx - 7, cy - 7 - (s.face >= 8) as i32) { BLACK } else if s.ghost { RIM } else { INK };
        }
    }
    let head = cy - s.bob;
    if s.skinny.is_none() {
        let k = look(s.stage);
        let hx = cx - s.lean;
        let above = head < k.neck && lit(k.body, hx, head);
        // marks move with the part they are on
        let (mx, my) = if above { (hx, head) } else { (cx, cy) };
        if above || (cy >= k.neck && lit(k.body, cx, cy)) {
            let face: &[u64] = match s.face {
                0 => &FACE_HAPPY,
                1 => &FACE_OPEN,
                2 => &FACE_BLINK,
                3 => &FACE_SLEEP,
                4 => &FACE_SAD,
                5 => &FACE_CHEW,
                6 => &FACE_CROSS,
                7 => &FACE_GRUMP,
                f => DIZZY[f as usize & 1],
            };
            return if (above && lit(face, hx - k.face.0, head - k.face.1)) || lit(k.dark, mx, my) {
                BLACK
            } else if lit(k.red, mx, my) {
                RED
            } else {
                INK
            };
        }
        if cy >= k.neck && lit(k.red, cx, cy) {
            return RED;
        }
        if lit(k.tail[s.tail as usize], cx, cy) {
            return INK;
        }
    }
    if let Prop::Stars(n) = s.prop && stars(s, n, x, y, false) {
        return RED;
    }
    if y == ROWS - 1 && (13..COLS - 13).contains(&x) {
        return GROUND;
    }
    if !matches!(s.prop, Prop::Fish(_) | Prop::Ball(_)) && lit(&GRASS, x - 2, y - (ROWS - 7)) || lit(&GRASS, x - 54, y - (ROWS - 7)) {
        return GROUND;
    }
    if [(8, 4), (3, 17), (61, 22), (40, 2), (6, 30), (58, 34)].contains(&(x, y)) {
        return RIM;
    }
    BLACK
}

fn draw_scene(sf: &mut impl Surface, s: &Scene) {
    for y in 0..ROWS {
        let mut row = [0u16; COLS as usize];
        for (x, c) in row.iter_mut().enumerate() {
            *c = cell(s, x as i32, y).rgb565();
        }
        // the corners belong to the rim's dots and the outer buttons
        let trim = match y {
            0 | 1 => 3,
            47.. => 13,
            _ => 0,
        };
        let (mut from, end, py) = (trim, row.len() - trim, SCENE.1 + y * CELL);
        for x in from + 1..=end {
            if x == end || row[x] != row[from] {
                sf.rect(SCENE.0 + from as i32 * CELL, py, (x - from) as i32 * CELL, CELL, row[from]);
                from = x;
            }
        }
    }
}

/// `art` in cells of `px` pixels, one rect per run.
pub fn icon(sf: &mut impl Surface, art: &[u64], x: i32, y: i32, px: i32, c: Rgb) {
    for (r, _) in art.iter().enumerate() {
        for k in 0..px {
            let mut run = Run::new(sf, y + r as i32 * px + k, false);
            for i in (0..64).filter(|&i| lit(art, i, r as i32)) {
                run.put(x + i * px, px, c.rgb565());
            }
        }
    }
}

fn button(sf: &mut impl Surface, i: usize, on: bool, hot: bool) {
    let (x, y) = BUTTON_AT[i];
    // off, the glow's band is painted black: it also wipes the glow
    let c = if on { [Rgb(34, 6, 10), RED, RED.scale(560)] } else { [PANEL, RIM, BLACK] };
    let bands = [
        Band { r: 30, paint: Paint::Solid(c[0]), soft: 1 },
        Band { r: 32, paint: Paint::Solid(c[1]), soft: 1 },
        Band { r: 34, paint: Paint::Solid(c[2]), soft: 1 },
        Band { r: BUTTON_R - 1, paint: Paint::Solid(BLACK), soft: GRAD },
    ];
    radial_n::<4>(sf, x, y, &bands, None, |_, _| BLACK);
    let art = BUTTONS[i].2;
    icon(sf, art, x - 14, y - art.len() as i32, 2, match (on, hot) {
        (true, false) => RED,
        (false, false) => INK,
        (true, true) => RED.scale(450),
        (false, true) => RIM,
    });
}

/// The ring fills up clockwise from the top while the button cools down.
fn timer(sf: &mut impl Surface, i: usize, on: bool, left: u8) {
    let (x, y) = BUTTON_AT[i];
    let sweep = (COOL_STEPS - left) as u32 * 65536 / COOL_STEPS as u32;
    arc(sf, x, y, 30, 33, 49152, sweep, if on { RED } else { INK }, Some(TRACK), BLACK);
}

/// The point at `deg` from the top, clockwise, `r` from the centre.
fn rim(deg: i32, r: i32) -> (i32, i32) {
    polar(r, ((deg - 90) * 65536 / 360) as u16)
}

fn gauge(sf: &mut impl Surface, i: usize, (n, low): (i32, bool)) {
    let (art, _, deg) = GAUGES[i];
    let (x, y) = rim(deg, RIM_R - 7);
    icon(sf, art, x - 14, y - art.len() as i32, 2, if low { RED } else { INK });
    for d in 0..DOTS {
        let up = 9 + d * 7 / 2;
        let (x, y) = rim(deg - up * deg.signum(), RIM_R);
        disc(sf, x, y, 4, if d < n { RED } else { TRACK }, BLACK);
    }
}

/// The bubble's top, height and widest.
const BUBBLE: (i32, i32, i32) = (56, 36, 196);

fn bubble(sf: &mut impl Surface, words: Option<&str>) {
    let (y, h, widest) = BUBBLE;
    sf.rect(C - widest / 2, y, widest, h, 0);
    let Some(t) = words else { return };
    let w = font::width(t) + 28;
    rrect(sf, C - w / 2, y, w, h, 16, RIM, BLACK);
    rrect(sf, C - w / 2 + 2, y + 2, w - 4, h - 4, 14, PANEL, RIM);
    font::centre(sf, C, y + 7, t, INK.rgb565());
}

/// Draws the screen, all of it without `seen`; the answer is the next frame's `seen`.
pub fn frame(sf: &mut impl Surface, ui: &Ui, seen: Option<Seen>) -> Seen {
    let p = ui.pet;
    // rounded up: no dot at all is an empty stat
    let dots = |v: i32| ((v / 100 * DOTS + FULL / 100 - 1) / (FULL / 100), v < LOW);
    let gauges = if p.stage() == Stage::Egg { [(0, false); 4] } else { [p.hunger, p.clean, p.energy, p.joy].map(dots) };
    let now = Seen { pick: ui.pick, cool: ui.cool, gauges, words: words(ui), scene: scene(ui) };
    let all = seen.is_none();
    let was = seen.unwrap_or(now);
    if all {
        // the time is on the loader's status bar, above the name
        sf.rect(0, 0, SIZE, SIZE, 0);
        let x = C - (text::width(ui.name) + 28) / 2;
        sf.text(x, 34, ui.name, INK.rgb565());
        icon(sf, &GEAR, x + text::width(ui.name) + 10, 33, 2, RIM);
    }
    for i in 0..4 {
        if all || was.gauges[i] != now.gauges[i] {
            gauge(sf, i, now.gauges[i]);
        }
    }
    if all || was.scene != now.scene {
        draw_scene(sf, &now.scene);
    }
    if all || was.words != now.words {
        bubble(sf, now.words);
    }
    if all || was.pick != now.pick {
        sf.rect(C - 25, LABEL_Y, 50, 26, 0);
        font::centre(sf, C, LABEL_Y, BUTTONS[now.pick].1, RED.rgb565());
    }
    for i in 0..4 {
        let (on, left) = (i == now.pick, now.cool[i]);
        // the whole button only when it changes state: its icon would flicker with every step of the ring
        let whole = all || (i == was.pick) != on || (was.cool[i] > 0) != (left > 0);
        if whole {
            button(sf, i, on, left > 0);
        }
        if left > 0 && (whole || was.cool[i] != left) {
            timer(sf, i, on, left);
        }
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::GROWN;
    use cmf_wp2_ui::Fb;

    fn cat(now: u32) -> Pet {
        Pet { age: GROWN, ..Pet::new(now) }
    }

    const REPLIES: [Option<Reply>; 21] = [
        None,
        Some(Reply::Playing),
        Some(Reply::Eating),
        Some(Reply::Washing),
        Some(Reply::Asleep),
        Some(Reply::Awake),
        Some(Reply::Purring),
        Some(Reply::Annoyed),
        Some(Reply::Full),
        Some(Reply::Tired),
        Some(Reply::AlreadyClean),
        Some(Reply::Hungry),
        Some(Reply::Dreaming),
        Some(Reply::Stirred),
        Some(Reply::Grumpy),
        Some(Reply::Saved),
        Some(Reply::Warmed),
        Some(Reply::NotYet),
        Some(Reply::Grew),
        Some(Reply::Dizzy),
        Some(Reply::LostLife),
    ];

    fn ui(pet: &Pet, reply: Option<Reply>, frame: u32, pick: usize) -> Ui<'_> {
        Ui { pet, name: "Pixel", show: Show { reply, note: None, frame }, pick, cool: [(frame % 9) as u8, 0, 40 - (frame % 40) as u8, 0] }
    }

    /// A partial repaint ends up as the same picture as a full one.
    #[test]
    fn partial_is_full() {
        let (mut a, mut b) = (vec![0; (SIZE * SIZE) as usize], vec![0; (SIZE * SIZE) as usize]);
        let mut pet = cat(0);
        let mut seen = None;
        for (i, reply) in REPLIES.into_iter().enumerate() {
            for f in 0..30 {
                pet.live(i as u32 * 3600 + f * 60);
                pet.asleep = matches!(reply, Some(Reply::Asleep | Reply::Dreaming | Reply::Stirred));
                (pet.age, pet.good) = [(100, 0), (500, 0), (EGG, 0), (GROWN - 1, 0), (GROWN, 0), (GROWN, GROWN), (GROWN, GROWN / 2)][f as usize % 7];
                pet.starving = if i % 2 == 0 { 0 } else { 90_000 };
                let u = ui(&pet, reply, f, (i + f as usize / 7) % 4);
                seen = Some(frame(&mut Fb::new(&mut a), &u, seen));
                frame(&mut Fb::new(&mut b), &u, None);
                assert!(a == b, "{reply:?} frame {f}");
            }
        }
    }

    /// Nothing is cut by the round panel (a cell may touch the rim).
    #[test]
    fn inside_the_circle() {
        let mut px = vec![0; (SIZE * SIZE) as usize];
        let pet = cat(0);
        for pick in 0..4 {
            frame(&mut Fb::new(&mut px), &ui(&pet, Some(Reply::AlreadyClean), 0, pick), None);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let (dx, dy) = (x - 233, y - 233);
                    assert!(px[(y * SIZE + x) as usize] == 0 || dx * dx + dy * dy <= 232 * 232, "({x},{y})");
                }
            }
        }
    }

    #[test]
    fn words_fit_the_bubble() {
        let hungry = Pet { hunger: 0, ..cat(0) };
        let sleepy = Pet { energy: 0, ..cat(0) };
        let dirty = Pet { clean: 0, ..cat(0) };
        let bored = Pet { joy: 0, ..cat(0) };
        let thin = Pet { starving: 90_000, ..hungry };
        let asleep = Pet { asleep: true, ..cat(0) };
        let (egg, happy, teen) = (Pet::new(0), Pet { good: GROWN, ..cat(0) }, Pet { age: GROWN - 1, ..cat(0) });
        assert!(LIVES_LEFT.iter().all(|t| font::width(t) + 28 <= BUBBLE.2));
        for p in [&hungry, &sleepy, &dirty, &bored, &thin, &asleep, &egg, &happy, &teen] {
            for r in REPLIES {
                let Some(t) = words(&ui(p, r, 0, 0)) else { continue };
                assert!(font::width(t) + 28 <= BUBBLE.2, "{t}");
            }
        }
    }

    #[test]
    fn touches() {
        assert_eq!(hit(230, 230, 2), Some(Touch::Act(Action::Pet)));
        assert_eq!(hit(107, 373, 2), Some(Touch::Button(0, Action::Play)));
        assert_eq!(hit(359, 373, 2), Some(Touch::Button(3, Action::Rest)));
        assert_eq!(hit(233, 362, 1), Some(Touch::Act(Action::Feed)));
        assert_eq!(hit(233, 40, 1), Some(Touch::Settings));
        assert_eq!(hit(20, 280, 1), Some(Touch::Note("Food")));
        assert_eq!(hit(440, 150, 1), Some(Touch::Note("Energy")));
    }
}
