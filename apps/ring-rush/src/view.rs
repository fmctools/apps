use crate::game::*;
use cmf_wp2_ui::{
    C, Rgb, Surface,
    draw::{disc, ring, rrect},
    font::centre,
    geom::polar,
    motion::{cos, sin},
    text::{big, big_width, int},
};

const BLACK: Rgb = Rgb(0, 0, 0);
const AQUA: Rgb = Rgb(85, 240, 255);
const PANEL: Rgb = Rgb(16, 38, 58);
const ICE: u16 = AQUA.rgb565();
const GOLD: u16 = 0xfe47;
const WHITE: u16 = 0xffff;
const DIM: u16 = 0x9dba;
const PURPLE: u16 = 0xc45f;
const GREEN: u16 = 0x57ef;
const RED: u16 = 0xf986;

fn title(s: &mut impl Surface, y: i32, t: &str, k: i32, c: u16) {
    big(s, C - big_width(t, k) / 2, y, t, k, c);
}
fn button(s: &mut impl Surface, y: i32, t: &str, primary: bool) {
    rrect(s, 119, y, 228, 56, 28, if primary { AQUA } else { PANEL }, BLACK);
    centre(s, C, y + 16, t, if primary { 0 } else { WHITE });
}
fn stat(s: &mut impl Surface, y: i32, label: &str, n: u32) {
    centre(s, 186, y, label, DIM);
    centre(s, 303, y, int(n as i32, &mut [0; 11]), WHITE);
}
fn stars(s: &mut impl Surface) {
    for i in 1..175i32 {
        let a = i.wrapping_mul(25103) as u16;
        let r = 20 + (i * i * 11 + i * 35) % 209;
        let (x, y) = polar(r, a);
        if (x - C).abs() < 135 {
            continue;
        }
        let k = if i % 4 == 0 { 2 } else { 1 };
        s.rect(x, y, k, k, if i % 7 == 0 { DIM } else { 0x3b71 });
        if i % 17 == 0 {
            s.rect(x - 3, y, 7, 1, DIM);
            s.rect(x, y - 3, 1, 7, DIM);
        }
    }
}

const HUES: [Rgb; 10] = [
    Rgb(40, 138, 255),
    Rgb(255, 82, 69),
    Rgb(255, 144, 31),
    Rgb(255, 213, 44),
    Rgb(145, 224, 49),
    Rgb(23, 206, 127),
    Rgb(19, 203, 231),
    Rgb(147, 94, 255),
    Rgb(255, 78, 177),
    Rgb(180, 199, 221),
];
// Each profile runs from top to bottom: height, left edge, two ridges, right edge.
// The ridges break the rock into sunlit facets and a dark, uneven limb.
fn asteroid(s: &mut impl Surface, cy: i32, long: bool, shade: impl Fn(i32) -> Rgb) {
    let profile: &[[i32; 5]] = if long {
        &[
            [-44, 17, 19, 22, 24],
            [-39, 2, 12, 29, 39],
            [-30, -5, 4, 32, 48],
            [-26, -21, -8, 24, 46],
            [-15, -30, -13, 27, 56],
            [-6, -49, -24, 12, 52],
            [6, -56, -31, 6, 40],
            [14, -50, -33, -2, 21],
            [23, -51, -19, 1, 16],
            [34, -36, -24, -10, 3],
            [37, -28, -22, -18, -12],
            [43, -23, -22, -21, -20],
        ]
    } else {
        &[
            [-49, -21, -20, -17, -14],
            [-43, -31, -24, -8, 1],
            [-41, -36, -21, 4, 22],
            [-31, -38, -13, 19, 38],
            [-20, -50, -22, 26, 35],
            [-9, -46, -25, 23, 47],
            [5, -49, -30, 30, 51],
            [14, -42, -17, 22, 43],
            [22, -31, -16, 11, 45],
            [35, -26, -5, 17, 32],
            [42, -9, 1, 9, 21],
            [47, 8, 9, 10, 12],
        ]
    };
    let colors = [54, 30, 7, -14, -29, -49, -66, -78].map(|v| shade(v).rgb565());
    for (i, pair) in profile.windows(2).enumerate() {
        let a = pair[0];
        let b = pair[1];
        let tone = usize::from(i % 3 == 1) + usize::from(a[0] > 4);
        for y in a[0]..b[0] {
            let edge = |j: usize| a[j] + (b[j] - a[j]) * (y - a[0]) / (b[0] - a[0]);
            let (l, m, n, r) = (edge(1), edge(2), edge(3), edge(4));
            s.rect(C + l, cy + y, r - l + 1, 1, colors[5 + tone]);
            s.rect(C + l, cy + y, n - l + 1, 1, colors[2 + tone]);
            s.rect(C + l, cy + y, m - l + 1, 1, colors[tone]);
        }
    }
    let craters: [(i32, i32, i32); 6] = if long {
        [
            (17, -21, 12),
            (-28, 11, 10),
            (-6, -9, 5),
            (31, -6, 5),
            (-11, 19, 4),
            (-35, -3, 3),
        ]
    } else {
        [
            (-14, -14, 16),
            (12, 19, 12),
            (18, -23, 7),
            (-27, 9, 6),
            (29, -6, 4),
            (-11, 25, 4),
        ]
    };
    // A bright lower lip and a recessed, shadowed upper wall.
    for (x, y, r) in craters {
        for dy in -r..=r {
            let w = (r * r - dy * dy).isqrt();
            s.rect(
                C + x - w,
                cy + y + dy,
                2 * w + 1,
                1,
                if dy > 0 { colors[0] } else { colors[3] },
            );
            if w > 1 && dy < r - 1 {
                s.rect(
                    C + x - w + 1,
                    cy + y + dy,
                    2 * w - 2,
                    1,
                    if dy < -r / 3 { colors[7] } else { colors[5] },
                );
            }
        }
    }
}
fn planet(s: &mut impl Surface, cy: i32, phase: u16, variant: u8) {
    let shape = variant / 10;
    let hue = HUES[(variant % 10) as usize];
    let shade = |level: i32| {
        hue.mix(
            if level < 0 { BLACK } else { Rgb(255, 255, 255) },
            level.abs() * cmf_wp2_ui::ONE / 100,
        )
    };
    if shape >= 3 {
        return asteroid(s, cy, shape == 3, shade);
    }
    let light = shade(65).rgb565();
    let bands = [53, 23, 38, 4, -9, 8, -19, -7, -34].map(|v| shade(v).rgb565());
    let twilight = bands.map(|c| cmf_wp2_ui::color::blend565(c, 0, cmf_wp2_ui::ONE * 2 / 5));
    let night = shade(-70).rgb565();
    if shape <= 1 {
        disc(s, C, cy, 54, shade(-90), BLACK);
        disc(s, C, cy, 50, shade(-64), shade(-90));
    }
    if shape == 1 {
        for (dx, dy, r) in [(-69, 21, 9), (69, -22, 13)] {
            disc(s, C + dx, cy + dy, r, shade(-40), BLACK);
            disc(s, C + dx - 2, cy + dy - 2, r - 3, shade(56), shade(-40));
        }
    }
    for front in [false, true] {
        if shape == 0 {
            for i in 0..=170 {
                let a = (i * 32768 / 170) as u16;
                let dx = cos(a) * 88 / 16384;
                let dy = sin(a) * 14 / 16384;
                s.rect(
                    C + dx,
                    cy - dx / 3 + if front { dy } else { -dy },
                    2,
                    3,
                    if front { light } else { bands[6] },
                );
            }
        }
        if front {
            break;
        }
        for y in -46i32..=46 {
            let w = (46 * 46 - y * y).isqrt();
            let band = match y {
                -46..=-34 => 0,
                -33..=-27 => 1,
                -26..=-22 => 2,
                -21..=-8 => 3,
                -7..=0 => 4,
                1..=5 => 5,
                6..=22 => 6,
                23..=27 => 7,
                _ => 8,
            };
            // Carve an offset circular bite out of the crescent.
            let width = if shape == 2 {
                (w + 31 - (43 * 43 - (y + 3).pow(2)).max(0).isqrt()).min(2 * w + 1)
            } else {
                2 * w + 1
            };
            let x = C - w + if shape == 2 { 9 } else { 0 };
            // Curve the dusk line toward the darker limb, keeping some detail
            // on the night side even on the small in-game planet.
            let lit = (width * (95 - y) / 140).clamp(1, width);
            let dusk = (lit + width / 6).min(width);
            s.rect(x, cy + y, width, 1, night);
            s.rect(x, cy + y, dusk, 1, twilight[band]);
            s.rect(x, cy + y, lit, 1, bands[band]);
            // Sunlit cloud bands drift at different speeds.
            if matches!(y,-32..=-30|-18..=-16|-12..=-11|6..=8|15..=16|26..=27) {
                let row = (y + 46) / 5;
                let a = phase
                    .wrapping_mul(1 + (row % 3) as u16)
                    .wrapping_add((row * 16301) as u16);
                let offset = ((sin(a) + 16384) * (lit - 14).max(0)) >> 15;
                s.rect(x + offset, cy + y, 14.min(lit), 1, if y < 0 { light } else { bands[3] });
            }
            s.rect(x, cy + y, 2, 1, if y < 8 { light } else { bands[5] });
        }
    }
}
fn intro(s: &mut impl Surface, g: &Game) {
    // Elliptical flight path with the ship's nose tangent to the orbit.
    let t = if g.save.effects { g.intro } else { 0 };
    let a = (t * 9).wrapping_sub(4300) as u16;
    let point = |a: u16| {
        let dx = cos(a) * 128 / 16384;
        (C + dx, 202 + sin(a) * 36 / 16384 - dx / 6)
    };
    s.rect(68, 135, 330, 134, 0);
    for i in 0..76 {
        let (x, y) = point((i * 862) as u16);
        s.rect(x, y, 2, 2, 0x21ef);
    }
    for i in 0..42 {
        let x = 73 + i * 89 % 316;
        let y = 140 + i * 71 % 121;
        s.rect(
            x,
            y,
            2,
            2,
            if ((t / 180 + i as u32) % 11) < 2 {
                0x9fff
            } else {
                0x3311
            },
        );
    }
    planet(s, 202, a, g.planet);
    for offset in [21000u16, 43000] {
        let (x, y) = point(offset);
        star(s, x, y);
    }
    for i in 1..=14 {
        let (x, y) = point(a.wrapping_sub(i * 390));
        let k = if i < 7 { 3 } else { 2 };
        s.rect(x, y, k, k, if i < 7 { ICE } else { 0x24bf });
    }
    let (x, y) = point(a);
    // Flatten the tangent near the long sides of the ellipse.
    let heading = a
        .wrapping_add((sin(a.wrapping_mul(2)) * 5 / 16) as u16)
        .wrapping_sub(1400);
    ship(s, x, y, heading, 1, false, g.save.ship);
}
fn star(s: &mut impl Surface, x: i32, y: i32) {
    for (w, h, c) in [
        (7, 7, 0x82c0),
        (2, 11, GOLD),
        (10, 2, GOLD),
        (5, 5, GOLD),
        (2, 3, WHITE),
    ] {
        s.rect(x - w, y - h, w * 2 + 1, h * 2 + 1, c);
    }
}
fn ship(s: &mut impl Surface, x: i32, y: i32, a: u16, d: i32, trail: bool, skin: usize) {
    let accent = [
        ICE, 0xfba8, PURPLE, GOLD, GREEN, 0xfa4c, 0x1ef9, 0xfafb, 0xbfa4, 0x7bff, 0xfd64, 0x87fb, 0xc31f, 0xfc63,
        0xb71f,
    ][skin];
    let (u, v) = (-sin(a) * d, cos(a) * d);
    let mut dot = |i: i32, j: i32, k: i32, c: u16| {
        s.rect(
            x + (u * i - v * j) / 16384 - k / 2,
            y + (v * i + u * j) / 16384 - k / 2,
            k,
            k,
            c,
        );
    };
    if trail {
        for (i, k, c) in [(-27, 2, 0x2af4), (-22, 3, accent), (-17, 4, accent), (-12, 6, WHITE)] {
            dot(i, 0, k, c)
        }
    }
    for i in -11i32..=14 {
        let w = match skin {
            1 => {
                if (-8..=1).contains(&i) {
                    10 - (i + 8) / 2
                } else {
                    (14 - i).min(4)
                }
            }
            2 => (13 - i.abs()).max(0) * 4 / 5,
            3 => {
                if (-9..=6).contains(&i) {
                    10
                } else {
                    (14 - i).min(4)
                }
            }
            4 => {
                if i < 0 {
                    11
                } else {
                    (14 - i) * 3 / 5
                }
            }
            5 => (14 - i).min(if i < -3 { 9 } else { 3 }), // swept tail
            6 => (12 - (i + 3).abs() * 2 / 3).min(14 - i), // manta wings
            7 => (14 - i).min(if i.abs() < 3 { 12 } else { 4 }),
            8 => {
                if i < 10 {
                    11 - (i + 1).abs() / 3
                } else {
                    14 - i
                }
            }
            9 => (14 - i).min(if (3..=7).contains(&i) { 9 } else { (12 - i) / 3 + 1 }),
            10 => {
                if i <= 6 {
                    10
                } else {
                    (14 - i).min(5)
                }
            }
            11 => (12 - (i - 2).abs() / 2).min(14 - i),
            12 => (14 - i).min(11 - (i.abs() - 6).abs()),
            13 => (14 - i).min(12 - (i + 7).abs() / 2),
            14 => (14 - i).min(12 - i.abs() * 2 / 3),
            _ => (14 - i) * 5 / 12,
        };
        for j in -w..=w {
            let edge = j.abs();
            if (i < -5 && edge < -i - 4 && skin != 2)
                || (skin == 3 && (4..=6).contains(&edge))
                || (skin == 4 && i < 0 && edge < 8 && edge > 3)
                || (skin == 5 && i < -5 && (4..7).contains(&edge))
                || (skin == 8 && i > 0 && edge > 2 && edge < w - 1)
                || (skin == 10 && i.abs() > 2 && (5..8).contains(&edge))
                || (skin == 11 && i < 5 && edge > 2 && edge < w - 1)
                || (skin == 13 && i < 0 && (edge == 6 || edge == 9))
                || (skin == 14 && (i.abs() + edge - 7).abs() <= 1 && edge > 2)
            {
                continue;
            }
            dot(
                i,
                j,
                2,
                if edge >= w - 1 || (skin != 0 && edge == 3) {
                    accent
                } else if j.abs() <= 2 && (-3..=6).contains(&i) {
                    0x1191
                } else {
                    WHITE
                },
            );
        }
    }
}
fn rock(s: &mut impl Surface, r: Rock, t: u32) {
    let radius = RADII[r.lane];
    let (x, y) = polar(radius, r.angle);
    if t < r.live {
        ring(s, x, y, 10, 12, Rgb(255, 116, 44), BLACK);
        s.rect(x - 1, y - 6, 3, 8, 0xfba5);
        s.rect(x - 1, y + 4, 3, 3, WHITE);
        if r.mine {
            return;
        }
        for i in 1..=3 {
            let (x, y) = polar(
                radius,
                r.angle.wrapping_add((r.speed.signum() * (850 + i * 420)) as u16),
            );
            s.rect(x - 1, y - 1, 3, 3, 0xfc25);
        }
    } else if r.mine {
        for i in 0..8 {
            let a = (i * 8192) as u16;
            s.rect(x + cos(a) * 10 / 16384 - 2, y + sin(a) * 10 / 16384 - 2, 5, 5, RED);
        }
        s.rect(x - 7, y - 7, 15, 15, RED);
        s.rect(x - 5, y - 5, 11, 11, 0x4807);
        s.rect(x - 2, y - 2, 5, 5, WHITE);
    } else {
        for (dx, dy, w, h, c) in [
            (-10, -7, 19, 15, 0xfb05),
            (-6, -11, 12, 21, 0xfb05),
            (-12, -3, 22, 8, 0xfd46),
            (-8, -8, 14, 15, 0xfd46),
            (-6, -9, 10, 3, 0xff10),
            (-5, -4, 6, 6, 0xc186),
            (3, 3, 4, 4, 0xc186),
        ] {
            s.rect(x + dx, y + dy, w, h, c);
        }
    }
}
fn lane(s: &mut impl Surface, old: Option<&Game>, g: &Game, l: usize) {
    let wave = g.wave();
    let color = |g: &Game| match g.wave() {
        Some(w) if w.danger(l) => {
            if w.elapsed < w.strike {
                RED
            } else {
                0x6905
            }
        }
        Some(_) => GREEN,
        None if l == g.lane => 0x4579,
        None => 0x222b,
    };
    let ink = color(g);
    let old = old.filter(|o| color(o) == ink && o.flare == g.flare);
    for i in 0..256 {
        let a = (i * 256) as u16;
        // Only restore the part of the dotted track cleared by moving sprites.
        if let Some(o) = old {
            let near = |b| (a.wrapping_sub(b) as i16).unsigned_abs() < 3400;
            // The corners of the old ship's erase box can reach a neighbouring ring.
            // Flare dots overlap; restore their entire arc in drawing order.
            if !g
                .flare
                .is_some_and(|f| f.contains(a) || f.contains(a.wrapping_add(256)) || f.contains(a.wrapping_sub(256)))
                && !near(o.angle)
                && !o.wake.iter().flatten().any(|p| p.lane == l && near(p.angle))
                && !o.burst.is_some_and(|b| near(b.spot.angle))
                && !o.rocks.iter().any(|r| r.end != 0 && r.lane == l && near(r.angle))
                && ![o.sparkle, o.core, o.repair, o.vortex]
                    .into_iter()
                    .flatten()
                    .any(|p| p.lane == l && near(p.angle))
                && !(o.stars[l] != g.stars[l] && near(o.stars[l]))
            {
                continue;
            }
        }
        let (x, y) = polar(RADII[l], a);
        if g.flare.is_some_and(|f| f.contains(a)) {
            s.rect(x - 2, y - 2, 5, 5, if i % 4 == 0 { 0xfd47 } else { RED });
            continue;
        }
        s.rect(
            x - 1,
            y - 1,
            2,
            2,
            if wave.is_none() && l == g.lane && i % 8 == 0 {
                ICE
            } else {
                ink
            },
        );
    }
}
fn career(s: &mut impl Surface, g: &Game) {
    let p = g.save.stats;
    title(s, 48, "CAREER", 4, WHITE);
    for (i, (label, value)) in [
        ("Best score", g.save.best),
        ("Runs", p.runs),
        ("Longest (s)", p.seconds),
        ("Stars", p.stars),
        ("Best streak", p.streak),
        ("Dodged", p.dodges),
        ("Bosses", p.bosses),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 90 + i as i32 * 26;
        cmf_wp2_ui::font::draw(s, 123, y, label, DIM);
        let mut buf = [0; 11];
        let n = int(value.min(i32::MAX as u32) as i32, &mut buf);
        cmf_wp2_ui::font::draw(s, 343 - cmf_wp2_ui::font::width(n), y, n, WHITE);
    }
    for (x, label) in [(151, "Badges"), (315, "Hangar")] {
        rrect(s, x - 76, 287, 152, 54, 27, PANEL, BLACK);
        centre(s, x, 295, label, ICE);
        let n = if x == 151 { BADGES } else { SHIPS.len() };
        for i in 0..n {
            let earned = if x == 151 {
                g.save.badge(i).earned()
            } else {
                g.save.unlocked(i)
            };
            s.rect(
                x + (2 * i as i32 - n as i32 + 1) * 3 - 2,
                324,
                4,
                4,
                if earned { GOLD } else { 0x434e },
            );
        }
    }
    button(s, 363, "Back", true);
}
// Render the actual flight sprite at three times its normal size.
struct Preview<'a, S>(&'a mut S);
impl<S: Surface> Surface for Preview<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        self.0.rect(C + x * 3, 153 + y * 3, w * 3, h * 3, c)
    }
    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}
fn collection(s: &mut impl Surface, g: &Game) {
    let hangar = g.mode == Mode::Hangar;
    title(s, 44, if hangar { "HANGAR" } else { "BADGES" }, 4, WHITE);
    let count = if hangar { SHIPS.len() } else { BADGES };
    let i = g.selection;
    for j in 0..count {
        let earned = if hangar {
            g.save.unlocked(j)
        } else {
            g.save.badge(j).earned()
        };
        s.rect(
            C + (2 * j as i32 - count as i32 + 1) * 7 - 5,
            88,
            10,
            4,
            if i == j {
                ICE
            } else if earned {
                GOLD
            } else {
                0x39ca
            },
        );
    }
    for d in [-1, 1] {
        let x = C + d * 137;
        disc(s, x, 153, 27, PANEL, BLACK);
        for dy in -9i32..=9 {
            s.rect(x + d * (5 - dy.abs()) - 2, 153 + dy, 4, 2, ICE);
        }
    }
    if hangar {
        ship(&mut Preview(s), 0, 0, 32768, 1, false, i);
        title(s, 208, SHIPS[i], 3, WHITE);
        if g.save.unlocked(i) {
            let equipped = g.save.ship == i;
            centre(s, C, 246, if equipped { "Current ship" } else { "Unlocked" }, GREEN);
            button(s, 286, if equipped { "Equipped" } else { "Equip" }, !equipped);
        } else if let Some(b) = g.save.requirement(i) {
            centre(s, C, 246, b.goal, DIM);
            button(s, 286, "Locked", false);
        }
    } else {
        let b = g.save.badge(i);
        let earned = b.earned();
        let platinum = i == crate::career::PLATINUM;
        let metal = if platinum {
            Rgb(204, 232, 255)
        } else {
            Rgb(255, 201, 62)
        };
        let c = if earned { metal.rgb565() } else { DIM };
        ring(s, C, 153, 39, 42, if earned { metal } else { PANEL }, BLACK);
        if platinum {
            // Faceted platinum diamond. The outline remains visible while locked.
            for y in -30i32..=30 {
                let w = (30 - y.abs()) * 4 / 5;
                s.rect(C - w, 153 + y, 2 * w + 1, 1, c);
                if w > 3 {
                    s.rect(
                        C - w + 2,
                        153 + y,
                        w - 2,
                        1,
                        if earned { if y < 0 { WHITE } else { ICE } } else { 0 },
                    );
                    s.rect(
                        C + 1,
                        153 + y,
                        w - 2,
                        1,
                        if earned { if y < 0 { 0x859f } else { 0x539a } } else { 0 },
                    );
                }
            }
        } else if earned {
            star(&mut Preview(s), 0, 0)
        } else {
            let mut buf = [0; 11];
            title(s, 142, int(i as i32 + 1, &mut buf), 3, c);
        }
        title(s, 209, b.title, 3, WHITE);
        centre(s, C, 240, b.goal, DIM);
        let n = b.current.min(b.target);
        s.rect(C - 115, 273, 230, 6, PANEL.rgb565());
        s.rect(
            C - 115,
            273,
            (230 * n / b.target) as i32,
            6,
            if earned { c } else { ICE },
        );
        if earned {
            centre(
                s,
                C,
                289,
                if g.new_badges & (1 << i) != 0 {
                    "New badge!"
                } else {
                    "Earned"
                },
                c,
            );
        } else {
            centre(s, C - 41, 289, int(n as i32, &mut [0; 11]), WHITE);
            centre(s, C, 289, "/", DIM);
            centre(s, C + 41, 289, int(b.target as i32, &mut [0; 11]), WHITE);
        }
        if let Some(j) = b.ship {
            centre(s, C - 48, 319, if earned { "Unlocked:" } else { "Unlocks:" }, DIM);
            centre(s, C + 48, 319, SHIPS[j], ICE);
        }
    }
    button(s, 363, "Back", true);
}
fn menu(s: &mut impl Surface, g: &Game) {
    match g.mode {
        Mode::Ready => {
            big(s, C - 132, 66, "RING", 4, WHITE);
            big(s, C + 8, 66, "RUSH", 4, ICE);
            stat(s, 112, "BEST", g.save.best);
            intro(s, g);
            centre(s, C, 270, "Turn to steer  /  Click to switch", WHITE);
            button(s, 307, "Launch", true);
        }
        Mode::Pause => {
            title(s, 74, "PAUSED", 5, WHITE);
            stat(s, 135, "Score", g.score);
            button(s, 190, "Resume", true);
            rrect(s, 75, 285, 150, 56, 28, PANEL, BLACK);
            centre(s, 150, 301, "Restart", WHITE);
            rrect(s, 241, 285, 150, 56, 28, Rgb(61, 24, 29), BLACK);
            centre(s, 316, 301, "End game", 0xfbee);
            centre(s, 178, 392, "Guide", ICE);
            centre(s, 286, 392, "Settings", ICE);
            return;
        }
        Mode::ConfirmEnd => {
            title(s, 81, "END GAME?", 4, WHITE);
            centre(s, C, 143, "Save this run to your career?", DIM);
            button(s, 212, "Save and end", true);
            button(s, 302, "Cancel", false);
            return;
        }
        Mode::Career => return career(s, g),
        Mode::Hangar | Mode::Badges => return collection(s, g),
        Mode::Guide => {
            title(s, 55, "FLIGHT GUIDE", 3, WHITE);
            for (y, label, c) in [
                (93, "Turn the crown to steer", WHITE),
                (121, "Click crown or tap a ring", ICE),
                (149, "Tap the planet to pause", DIM),
                (181, "Blue diamond: invincible", ICE),
                (209, "Green cross: repair", GREEN),
                (237, "Purple spiral: gravity pull", PURPLE),
                (265, "Dodge rocks and spiked mines", 0xfc85),
                (293, "Flare: steer out of red arcs", 0xfbee),
                (321, "Boss: reach the green ring", GREEN),
            ] {
                centre(s, C, y, label, c)
            }
            button(s, 363, "Back", true);
            return;
        }
        Mode::Settings => {
            title(s, 53, "SETTINGS", 4, WHITE);
            button(
                s,
                115,
                ["Crown: Low", "Crown: Normal", "Crown: High"][g.save.sensitivity],
                false,
            );
            button(
                s,
                193,
                if g.save.haptics { "Haptics: On" } else { "Haptics: Off" },
                false,
            );
            button(
                s,
                271,
                if g.save.effects {
                    "Motion: Full"
                } else {
                    "Motion: Reduced"
                },
                false,
            );
            button(s, 363, "Done", true);
            return;
        }
        Mode::Over => {
            centre(s, C, 43, if g.record { "NEW BEST" } else { "GAME OVER" }, GOLD);
            title(s, 80, int(g.score as i32, &mut [0; 11]), 5, WHITE);
            stat(s, 130, "Best", g.save.best);
            stat(s, 161, "Seconds", g.ms / 1000);
            stat(s, 192, "Stars", g.collected);
            stat(s, 223, "Dodged", g.dodged);
            if let Some(i) = g.featured() {
                let b = g.save.badge(i);
                if b.earned() {
                    let (label, name) = if let Some(ship) = b.ship {
                        ("New ship:", SHIPS[ship])
                    } else {
                        ("New badge:", b.title)
                    };
                    centre(s, 156, 263, label, GOLD);
                    centre(s, 294, 263, name, WHITE);
                } else {
                    centre(s, C, 263, b.goal, ICE)
                }
            } else {
                centre(s, C, 263, "All badges earned", GOLD)
            }
            button(s, 307, "Play again", true);
        }
        Mode::Play => return,
    }
    centre(s, 144, 390, "Guide", ICE);
    centre(s, 230, 390, "Career", if g.new_badges != 0 { GOLD } else { ICE });
    centre(s, 326, 390, "Settings", ICE);
}
fn cooldown(g: &Game, i: usize) -> u32 {
    g.ready[i].saturating_sub(g.ms).div_ceil(1000)
}
// Reuse the title's planet in the smaller space inside the innermost ring.
struct Small<'a, S>(&'a mut S);
impl<S: Surface> Surface for Small<'_, S> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        self.0.rect(
            C + (x - C) * 3 / 5,
            224 + (y - C) * 3 / 5,
            (w * 3 / 5).max(1),
            (h * 3 / 5).max(1),
            c,
        )
    }
    fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
}
fn boss(s: &mut impl Surface, w: Wave) {
    for side in [-1, 1] {
        for i in 0..6 {
            s.rect(
                C + side * (31 + 4 * i) - 2,
                207 - i * 2,
                5,
                32 - i * 3,
                if i % 2 == 0 { 0xd949 } else { 0x8847 },
            );
        }
    }
    s.rect(C - 27, 203, 54, 36, 0x9849);
    s.rect(C - 23, 199, 46, 45, RED);
    s.rect(C - 20, 205, 40, 34, 0x2006);
    if w.elapsed < w.strike {
        title(
            s,
            212,
            int((w.strike - w.elapsed).div_ceil(1000) as i32, &mut [0; 11]),
            3,
            WHITE,
        );
    } else {
        s.rect(C - 16, 218, 32, 7, RED);
        s.rect(C - 8, 220, 16, 3, WHITE);
    }
    for i in 0..WAVES as i32 {
        s.rect(
            C - 26 + i * 14,
            249,
            11,
            5,
            if i >= w.number as i32 { RED } else { 0x4807 },
        );
    }
}
// Small, bounded effects in the arena, outside the central instruments.
fn sky(s: &mut impl Surface, g: &Game, erase: bool) {
    let t = if g.save.effects { g.ms / 90 } else { 0 };
    if !erase {
        for i in 0..106u32 {
            let a = (i * 25033) as u16;
            let radius = [119, 150, 180, 213, 222][i as usize % 5] + (i * 47 % 9) as i32 - 4;
            let (x, y) = polar(radius, a);
            if y < 30 {
                continue;
            }
            let color = match (t + i * 13) % 38 {
                0..=2 => 0x95ff,
                3..=7 => 0x449d,
                _ => 0x21ed,
            };
            let k = if i % 4 == 0 { 2 } else { 1 };
            s.rect(x, y, k, k, color);
        }
    }
    // Opposing shooting stars skim the bezel, away from the playable lanes.
    if g.save.effects {
        for (phase, color) in [
            ((g.ms / 60 * 285) as u16, ICE),
            ((g.ms / 60 * 170 + 32000) as u16, PURPLE),
        ] {
            for j in 0..16 {
                let (x, y) = polar(218, phase.wrapping_sub(j * 160));
                if y < 31 {
                    continue;
                }
                let k = if j < 3 { 3 } else { 2 };
                s.rect(
                    x - 1,
                    y - 1,
                    k,
                    k,
                    if erase {
                        0
                    } else if j < 3 {
                        color
                    } else if j < 9 {
                        0x249f
                    } else {
                        0x21ee
                    },
                );
            }
        }
    }
}
fn debris(s: &mut impl Surface, p: Item, r: i32, color: u16) {
    let (x, y) = polar(RADII[p.lane], p.angle);
    for i in 0..10 {
        let a = (i * 6554 + r * 115) as u16;
        let len = if i % 2 == 0 { r } else { r * 2 / 3 };
        let k = if r > 18 { 2 } else { 3 };
        s.rect(
            x + len * cos(a) / 16384 - 1,
            y + len * sin(a) / 16384 - 1,
            k,
            k,
            if color != 0 && i % 3 == 0 { WHITE } else { color },
        );
    }
}
fn objects(s: &mut impl Surface, g: &Game) {
    if let Some(p) = g.core {
        let (x, y) = polar(RADII[p.lane], p.angle);
        for i in -12i32..=12 {
            let w = 12 - i.abs();
            s.rect(x - w, y + i, w * 2 + 1, 1, if w >= 4 { 0x19de } else { ICE });
        }
        s.rect(x - 3, y - 5, 7, 11, ICE);
        s.rect(x - 1, y - 3, 3, 7, WHITE);
    }
    if let Some(p) = g.repair {
        let (x, y) = polar(RADII[p.lane], p.angle);
        s.rect(x - 9, y - 9, 19, 19, 0x02a9);
        s.rect(x - 3, y - 12, 7, 25, GREEN);
        s.rect(x - 12, y - 3, 25, 7, GREEN);
        s.rect(x - 2, y - 2, 5, 5, WHITE);
    }
    if let Some(p) = g.vortex {
        let (x, y) = polar(RADII[p.lane], p.angle);
        for i in 0..34 {
            let phase = if g.save.effects { (g.ms / 90 * 2600) as u16 } else { 0 };
            let a = phase.wrapping_add((i * 2700) as u16);
            let r = 13 - i / 3;
            s.rect(x + r * cos(a) / 16384 - 1, y + r * sin(a) / 16384 - 1, 3, 3, PURPLE);
        }
        s.rect(x - 2, y - 2, 5, 5, WHITE);
    }
}
fn hud(s: &mut impl Surface, g: &Game, old: Option<&Game>) {
    let phase = |g: &Game| {
        g.wave()
            .map(|w| (w.number, w.strike.saturating_sub(w.elapsed).div_ceil(1000)))
    };
    let clouds = |g: &Game| {
        if g.save.effects && g.planet < 30 && g.wave().is_none() {
            g.ms / 240
        } else {
            0
        }
    };
    if old.is_none_or(|o| phase(o) != phase(g) || clouds(g) != clouds(o)) {
        s.rect(C - 57, 189, 114, 70, 0);
        if let Some(w) = g.wave() {
            boss(s, w)
        } else {
            planet(&mut Small(s), C, (clouds(g) * 1100) as u16, g.planet);
            disc(s, C + 43, 245, 12, Rgb(73, 106, 130), BLACK);
            disc(s, C + 43, 245, 11, PANEL, Rgb(73, 106, 130));
            for x in [C + 38, C + 45] {
                s.rect(x, 240, 3, 10, WHITE)
            }
        }
    }
    if old.is_none_or(|o| o.score != g.score) {
        let mut buf = [0; 11];
        let score = int(g.score as i32, &mut buf);
        s.rect(C - 60, 141, 120, 24, 0);
        title(s, 142, score, if score.len() <= 5 { 3 } else { 2 }, WHITE);
    }
    let status = |g: &Game| {
        (
            g.invincible.saturating_sub(g.ms).div_ceil(1000),
            g.vortex.is_some_and(|p| p.lane == g.lane),
        )
    };
    let flare = |g: &Game| {
        g.flare
            .map(|f| (f.contains(g.angle), f.strike.saturating_sub(g.ms).div_ceil(100)))
    };
    if old.is_none_or(|o| {
        o.ms / 1000 != g.ms / 1000
            || o.multiplier() != g.multiplier()
            || status(g) != status(o)
            || flare(o) != flare(g)
            || o.wave().map(|w| w.number) != g.wave().map(|w| w.number)
    }) {
        s.rect(155, 165, 156, 24, 0);
        if let Some(w) = g.wave() {
            centre(s, C, 165, ["Go inner", "Go middle", "Go outer"][w.safe_lane], GREEN);
        } else if let Some((danger, ticks)) = flare(g) {
            let color = if danger { 0xfbee } else { GREEN };
            centre(s, 211, 165, if danger { "Steer!" } else { "Clear" }, color);
            let timer = [b'0' + (ticks / 10) as u8, b'.', b'0' + (ticks % 10) as u8];
            centre(s, 277, 165, core::str::from_utf8(&timer).unwrap_or(""), color);
        } else {
            let seconds = g.ms / 1000;
            let pair = |n: u32| [b'0' + (n / 10 % 10) as u8, b'0' + (n % 10) as u8];
            let [a, b] = pair(seconds / 60);
            let [c, d] = pair(seconds % 60);
            centre(
                s,
                201,
                165,
                core::str::from_utf8(&[a, b, b':', c, d]).unwrap_or(""),
                DIM,
            );
            let (power, gravity) = status(g);
            if power != 0 {
                centre(
                    s,
                    269,
                    165,
                    ["", "Core 1", "Core 2", "Core 3", "Core 4", "Core 5"][power as usize],
                    ICE,
                );
            } else if gravity {
                centre(s, 270, 165, "Gravity", PURPLE);
            } else {
                centre(s, 270, 165, g.multiplier(), GOLD);
            }
        }
    }
    if old.is_none_or(|o| o.lives != g.lives) {
        for i in 0..3 {
            rrect(
                s,
                185 + 34 * i,
                263,
                29,
                7,
                3,
                if i < g.lives { AQUA } else { PANEL },
                BLACK,
            );
        }
    }
    for i in 0..2 {
        let left = cooldown(g, i);
        if old.is_some_and(|o| cooldown(o, i) == left) {
            continue;
        }
        let x = [194, 272][i];
        rrect(
            s,
            x - 37,
            278,
            74,
            35,
            17,
            if left == 0 { PANEL } else { Rgb(14, 20, 30) },
            BLACK,
        );
        if left == 0 {
            centre(s, x, 284, ["Shield", "Boost"][i], ICE)
        } else {
            centre(s, x, 284, int(left as i32, &mut [0; 11]), DIM)
        }
    }
}
pub fn frame(s: &mut impl Surface, g: &Game, last: Option<&Game>) {
    if g.mode == Mode::Ready && last.is_some_and(|o| o.mode == Mode::Ready) {
        intro(s, g);
        return;
    }
    let old = last.filter(|o| g.mode == Mode::Play && o.mode == Mode::Play);
    if old.is_none() {
        s.rect(0, 0, 466, 466, 0);
        if g.mode != Mode::Play {
            stars(s);
            menu(s, g);
            return;
        }
    }
    hud(s, g, old);
    if let Some(o) = old {
        if o.angle == g.angle
            && (!g.save.effects
                || (o.ms / 60 == g.ms / 60
                    && o.ms / 90 == g.ms / 90
                    && o.wake == g.wake
                    && o.burst.is_none()
                    && g.burst.is_none()))
            && o.lane == g.lane
            && o.core == g.core
            && o.repair == g.repair
            && o.vortex == g.vortex
            && !(g.vortex.is_some() && g.save.effects && o.ms / 90 != g.ms / 90)
            && (o.invincible > o.ms) == (g.invincible > g.ms)
            && o.flare == g.flare
            && o.wave().map(|w| (w.number, w.elapsed >= w.strike))
                == g.wave().map(|w| (w.number, w.elapsed >= w.strike))
            && o.velocity == g.velocity
            && o.stars == g.stars
            && o.sparkle.is_none()
            && o.rocks.iter().chain(&g.rocks).all(|r| r.end == 0)
            && (o.safe > o.ms) == (g.safe > g.ms)
            && (o.shield > o.ms) == (g.shield > g.ms)
        {
            return;
        }
        sky(s, o, true);
        if let Some(f) = o.flare.filter(|_| o.flare != g.flare) {
            for i in 0..256 {
                let a = (i * 256) as u16;
                if f.contains(a) {
                    for r in RADII {
                        let (x, y) = polar(r, a);
                        s.rect(x - 2, y - 2, 5, 5, 0);
                    }
                }
            }
        }
        let mut erase = |l: usize, a, k: i32| {
            let (x, y) = polar(RADII[l], a);
            s.rect(x - k, y - k, k * 2 + 1, k * 2 + 1, 0);
        };
        if o.angle != g.angle
            || o.lane != g.lane
            || (o.invincible > o.ms) != (g.invincible > g.ms)
            || o.velocity != g.velocity
            || (o.safe > o.ms) != (g.safe > g.ms)
            || (o.shield > o.ms) != (g.shield > g.ms)
        {
            erase(o.lane, o.angle, 20);
            erase(
                o.lane,
                o.angle.wrapping_sub((o.direction * 240000 / RADII[o.lane]) as u16),
                9,
            );
        }
        for (i, a) in o.stars.into_iter().enumerate() {
            if g.stars[i] != a {
                erase(i, a, 11)
            }
        }
        for r in o.rocks {
            if r.end != 0 {
                erase(r.lane, r.angle, 13);
                if r.live > o.ms {
                    erase(r.lane, r.angle.wrapping_add((r.speed.signum() * 1680) as u16), 10);
                }
            }
        }
        for p in [o.sparkle, o.core, o.repair, o.vortex].into_iter().flatten() {
            erase(p.lane, p.angle, 17)
        }
        if o.save.effects {
            for p in o.wake.iter().flatten() {
                erase(p.lane, p.angle, 4)
            }
            if let Some(b) = o.burst {
                // Clear particles individually to stay clear of the HUD.
                debris(s, b.spot, 8 + (420 - (b.spot.end - o.ms)) as i32 / 25, 0);
            }
        }
    }
    sky(s, g, false);
    for (l, a) in g.stars.into_iter().enumerate() {
        lane(s, old, g, l);
        if g.save.effects {
            for (j, p) in g.wake.iter().enumerate() {
                if let Some(p) = p.filter(|p| p.lane == l) {
                    let (x, y) = polar(RADII[l], p.angle);
                    let k = 7 - j as i32;
                    s.rect(
                        x - k / 2,
                        y - k / 2,
                        k,
                        k,
                        if g.boost > g.ms {
                            PURPLE
                        } else {
                            [ICE, 0x3e7f, 0x2d7f, 0x34ff, 0x335c, 0x2a99, 0x19b3][j]
                        },
                    );
                }
            }
        }
        let (x, y) = polar(RADII[l], a);
        star(s, x, y);
        if g.save.effects {
            let light = [0xffcd, WHITE, 0xfe47, 0xffcd][(g.ms / 180 + l as u32) as usize % 4];
            s.rect(x - 3, y - 3, 7, 7, light);
        }
    }
    objects(s, g);
    for r in g.rocks {
        if r.end != 0 {
            rock(s, r, g.ms)
        }
    }
    if g.save.effects {
        if let Some(p) = g.sparkle {
            let k = 16 - (p.end - g.ms) as i32 / 22;
            debris(s, p, k, GOLD);
        }
        if let Some(b) = g.burst {
            let color = match b.cue {
                Cue::Hit => RED,
                Cue::Core => GREEN,
                Cue::Block => ICE,
                _ => GOLD,
            };
            debris(s, b.spot, 8 + (420 - (b.spot.end - g.ms)) as i32 / 25, color);
        }
    }
    let (x, y) = polar(RADII[g.lane], g.angle);
    if g.shield > g.ms || g.safe > g.ms || g.invincible > g.ms {
        ring(
            s,
            x,
            y,
            17,
            19,
            if g.invincible > g.ms {
                Rgb(90, 160, 255)
            } else if g.safe > g.ms {
                Rgb(255, 95, 56)
            } else {
                AQUA
            },
            BLACK,
        );
    }
    ship(
        s,
        x,
        y,
        g.angle,
        g.direction,
        g.save.effects && g.velocity != 0,
        g.save.ship,
    );
}
