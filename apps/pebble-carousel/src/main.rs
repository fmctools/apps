#![cfg_attr(
    any(target_os = "none", wp2_sim),
    no_main,
    cfg_attr(target_os = "none", no_std)
)]
#![cfg_attr(
    not(any(target_os = "none", wp2_sim)),
    allow(dead_code, unused_imports)
)]
use cmf_wp2_app::{Api, BUTTON, PAUSE, RESUME, TOUCH_UP, Time};
use face_kit::{AOD, FACE};
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(run);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_features!(FACE, cmf_wp2_app::MODEL_WP2);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();
#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}
const PALETTE: [u16; 6] = [0xf900, 0xe340, 0x0468, 0x125c, 0x893a, 0xd053];
static BAND: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(PALETTE[0]);
fn band_color() -> u16 {
    BAND.load(core::sync::atomic::Ordering::Relaxed)
}
const WHITE: u16 = 0xffde;
const MASK: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 2, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];
fn digit(a: &Api, d: u8, x: i32, y: i32, w: i32, h: i32, b: i32, color: u16) {
    draw_digit(a, d, x, y, w, h, b, color, None);
}
fn background(a: &Api, left: i32, right: i32, top: i32, bottom: i32, half: i32) {
    if left >= right {
        return;
    }
    for (lo, hi, c) in [
        (86, 233 - half, 0),
        (233 - half, 233 + half, band_color()),
        (233 + half, 466, 0),
    ] {
        let y = top.max(lo);
        let end = bottom.min(hi);
        if end > y {
            a.rect(
                left as i16,
                y as i16,
                (right - left) as u16,
                (end - y) as u16,
                c,
            );
        }
    }
}
fn draw_digit(
    a: &Api,
    d: u8,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    b: i32,
    color: u16,
    band: Option<i32>,
) {
    let n = if b == 0 { 10 } else { 20 };
    for i in 0..n {
        let top = (y - h / 2 + i * h / n).max(if w == 56 { 86 } else { 0 });
        let bottom = (y - h / 2 + (i + 1) * h / n).min(466);
        if bottom <= top {
            continue;
        }
        let q = i * 10 / n;
        let mask = if q == 2 && (d == 2 || d == 7) {
            5
        } else {
            MASK[d as usize][(q / 2) as usize]
        };
        let t = 2 * i + 1 - n;
        let width = w - w * b * (n - t) / (n * 4000);
        let left = x - width / 2 + b * (n * n - t * t) / (n * n * 65);
        let mut cursor = x - 40;
        let mut span = |l: i32, r: i32| {
            let start = left + width * l / 100;
            if let Some(half) = band {
                background(a, cursor, start, top, bottom, half);
            }
            cursor = left + width * r / 100;
            a.rect(
                start as i16,
                top as i16,
                (left + width * r / 100 - start) as u16,
                (bottom - top) as u16,
                color,
            );
        };
        if d == 1 {
            match q {
                0 | 1 => span(14, 64),
                8 | 9 => span(4, 96),
                _ => span(36, 64),
            }
        } else {
            match mask {
                7 => span(if d == 3 && q / 2 == 2 { 24 } else { 0 }, 100),
                5 => {
                    span(0, 28);
                    span(72, 100)
                }
                4 => span(0, 28),
                _ => span(72, 100),
            }
        }
        if let Some(half) = band {
            background(a, cursor, x + 40, top, bottom, half);
        }
    }
}
fn date(a: &Api, t: Time, shift: i16, color: u16) {
    label(
        a,
        shift,
        color,
        &[
            &b"SUNMONTUEWEDTHUFRISAT"[(t.weekday % 7 * 3) as usize..][..3],
            &[t.day / 10, t.day % 10],
            &b"JANFEBMARAPRMAYJUNJULAUGSEPOCTNOVDEC"[((t.month.clamp(1, 12) - 1) * 3) as usize..]
                [..3],
        ],
    );
}
fn glyph(c: u8) -> [u8; 5] {
    match c {
        b'A' => [31, 17, 31, 17, 17],
        b'B' => [30, 17, 30, 17, 30],
        b'C' => [31, 16, 16, 16, 31],
        b'D' => [30, 17, 17, 17, 30],
        b'E' => [31, 16, 30, 16, 31],
        b'F' => [31, 16, 30, 16, 16],
        b'G' => [31, 16, 23, 17, 31],
        b'H' => [17, 17, 31, 17, 17],
        b'I' => [31, 4, 4, 4, 31],
        b'J' => [31, 1, 1, 17, 31],
        b'K' => [17, 18, 28, 18, 17],
        b'L' => [16, 16, 16, 16, 31],
        b'M' => [17, 27, 21, 17, 17],
        b'N' => [17, 25, 21, 19, 17],
        b'O' => [31, 17, 17, 17, 31],
        b'P' => [31, 17, 31, 16, 16],
        b'R' => [31, 17, 31, 20, 18],
        b'S' => [31, 16, 31, 1, 31],
        b'T' => [31, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 31],
        b'V' => [17, 17, 17, 10, 4],
        b'W' => [17, 17, 21, 27, 17],
        b'Y' => [17, 17, 14, 4, 4],
        _ => [0; 5],
    }
}

fn caption(a: &Api, cx: i16, cy: i16, word: &[u8]) {
    let mut x = cx - word.len() as i16 * 12 + 2;
    for &c in word {
        if c.is_ascii_digit() {
            digit(
                a,
                c - b'0',
                i32::from(x + 10),
                i32::from(cy),
                18,
                25,
                0,
                WHITE,
            );
        } else {
            for (i, row) in glyph(c).iter().enumerate() {
                for j in 0..5 {
                    if row & (16 >> j) != 0 {
                        a.rect(x + j * 4, cy - 10 + i as i16 * 4, 4, 4, WHITE);
                    }
                }
            }
        }
        x += 24;
    }
}

fn settings(a: &Api, fps: u32, animate: bool) {
    a.rect(0, 0, 466, 466, 0);
    caption(a, 233, 53, b"FRAME RATE");
    caption(a, 233, 160, b"RETURN ANIM");
    for (x, right) in [(151, false), (315, true)] {
        let color = |selected| if selected { band_color() } else { 0x2104 };
        a.rect(x - 74, 76, 148, 60, color((fps == 60) == right));
        caption(a, x, 106, if right { b"60 FPS" } else { b"24 FPS" });
        a.rect(x - 74, 182, 148, 60, color(animate == right));
        caption(a, x, 212, if right { b"ON" } else { b"OFF" });
    }
    caption(a, 233, 266, b"BAND COLOR");
    for (index, &color) in PALETTE.iter().enumerate() {
        let x = 83 + index as i16 * 60;
        if color == band_color() {
            a.rect(x - 28, 288, 56, 56, WHITE);
        }
        a.rect(x - 24, 292, 48, 48, color);
    }
    a.rect(142, 363, 182, 58, 0x4208);
    caption(a, 233, 392, b"DONE");
    a.show();
}

fn label(a: &Api, shift: i16, color: u16, groups: &[&[u8]]) {
    let mut x = if groups.len() == 1 {
        158
    } else {
        137 + i32::from(shift)
    };
    for &group in groups {
        for &c in group {
            if c < 10 {
                digit(a, c, x + 9, 51 + i32::from(shift), 18, 25, 0, color)
            } else {
                for (i, row) in glyph(c).iter().enumerate() {
                    for j in 0..5 {
                        if row & (16 >> j) != 0 {
                            a.rect(
                                (x + j * 7 / 2) as i16,
                                39 + shift + i as i16 * 5,
                                5,
                                5,
                                color,
                            )
                        }
                    }
                }
            }
            x += 22;
        }
        x += 8;
    }
}
// Leading and trailing edge positions in thousandths of one reel pitch.
const EDGES: [(i32, i32); 10] = [
    (0, 0),
    (-85, 35),
    (180, -90),
    (730, 290),
    (1140, 850),
    (1060, 1190),
    (955, 985),
    (1025, 978),
    (995, 1012),
    (1000, 1000),
];
fn sample(values: &[i32], phase: usize) -> i32 {
    let i = (phase / 1000).min(values.len() - 1);
    let next = (i + 1).min(values.len() - 1);
    values[i] + (values[next] - values[i]) * (phase % 1000) as i32 / 1000
}
const BREAK: i32 = 40;
const GAP: i32 = 420;
const ODDS: u32 = 8;
const WIN: i32 = 2250 + 3 * GAP;
#[derive(Default)]
struct Crown {
    clicks: i32,
    from: i32,
    turned: u32,
    origin: [u8; 4],
}

impl Crown {
    fn spinning(&self) -> bool {
        self.clicks.abs() == BREAK
    }

    fn turn(&mut self, now: u32, delta: i16, digits: [u8; 4]) {
        if self.clicks == 0 {
            self.origin = digits;
        }
        self.from = self
            .offset(0, now.wrapping_sub(self.turned).min(600) as i32)
            .0;
        let decay = now.wrapping_sub(self.turned).saturating_sub(160) / 10;
        self.clicks =
            self.clicks.signum() * (self.clicks.abs() - decay.min(BREAK as u32) as i32).max(0);
        self.clicks = (self.clicks + i32::from(delta)).clamp(-BREAK, BREAK);
        self.turned = now;
    }

    // A pitch is 1000 units. Friction increases as the reel approaches the break point.
    fn offset(&self, k: usize, elapsed: i32) -> (i32, i32) {
        let dir = self.clicks.signum();
        let target = self.clicks * 940 / (23 + self.clicks.abs());
        let pull = self.from + (target - self.from) * elapsed.min(55) / 55;
        if !self.spinning() {
            let phase = (elapsed - 165 - k as i32 * 10).max(0) as usize * 25;
            let spring = sample(&[100, 85, 48, 9, -17, -11, 3, 4, 0], phase);
            return (pull * spring / 100, pull.abs() * spring / 61);
        }
        let distance = 20000 + (dir * (self.origin[k] as i32 - 7)).rem_euclid(10) * 1000;
        let duration = 2000 + k as i32 * GAP;
        let u = elapsed.min(duration) * 1000 / duration;
        // Launch with a short acceleration ramp and land at zero velocity.
        let ramp = 150;
        let time = elapsed.min(duration);
        let adjusted = if time < ramp {
            time * time / (2 * ramp)
        } else {
            time - ramp / 2
        };
        let span = duration - ramp / 2;
        let left = span - adjusted;
        let travel = distance - pull.abs();
        let forward = travel - (travel * left / span) * left / span;
        let bounce = sample(
            &[0, 95, 65, -38, -18, 10, 0],
            (elapsed - duration).max(0) as usize * 24,
        );
        (
            pull + dir * (forward + bounce),
            dir * ((1000 - u) / 6 - bounce),
        )
    }
}

fn spin_seed(mut n: u32) -> u32 {
    loop {
        n = n.wrapping_add(0x9e3779b9);
        let mut z = n;
        z = (z ^ (z >> 16)).wrapping_mul(0x7feb352d);
        z = (z ^ (z >> 15)).wrapping_mul(0x846ca68b);
        z ^= z >> 16;
        if z < u32::MAX - u32::MAX % ODDS {
            return z;
        }
    }
}
fn result_symbol(k: usize, seed: u32) -> i32 {
    let draw = seed / ODDS;
    let first = draw % 8;
    let mut id = (draw >> (k * 3)) % 8;
    if seed % ODDS == 0 {
        id = first;
    } else if k == 3 && draw % 512 == first * 73 && id == first {
        id = (first + 1) % 8;
    }
    10 + id as i32
}
// Reuse the same stop during the spin, landing and return.
fn reel(k: usize, row: i32, seed: u32) -> i32 {
    let column = (k + (seed as usize % 4)) % 4;
    match row.rem_euclid(10) {
        0 => result_symbol(k, seed),
        9 => [4, 8, 0, 5][column],
        1 => [9, 0, 6, 4][column],
        2 => [5, 6, 8, 0][column],
        4 => 10 + (k as i32 + 1) % 8,
        7 => 10 + (k as i32 + 5) % 8,
        n => (n + 3 * column as i32) % 10,
    }
}
fn symbol(a: &Api, id: i32, x: i32, y: i32, h: i32, color: u16) {
    let rows = match id {
        10 => [
            0x010, 0x010, 0x0fe, 0x082, 0x16d, 0x16d, 0x082, 0x0ba, 0x0fe,
        ],
        11 => [0, 0x0c6, 0x1ef, 0x1ff, 0x1ff, 0xfe, 0x7c, 0x38, 0x10],
        12 => [0x082, 0x044, 0xfe, 0x1ff, 0x155, 0x1ff, 0xba, 0x82, 0x44],
        13 => [0x10, 0x38, 0x38, 0x1ff, 0xfe, 0x7c, 0x6c, 0xc6, 0x82], // star
        14 => [0x7c, 0x82, 0x145, 0x145, 0x101, 0x145, 0x139, 0x82, 0x7c], // smile
        15 => [0x7c, 0xfe, 0x1ff, 0x199, 0x199, 0x1ff, 0x1ff, 0x1bb, 0x111], // ghost
        16 => [0x0fe, 0x129, 0x145, 0x1ff, 0x0c6, 0x06c, 0x038, 0x010, 0], // gem
        _ => [
            0x00e, 0x01c, 0x038, 0x070, 0x0fe, 0x01c, 0x038, 0x030, 0x060,
        ], // lightning
    };
    for (i, bits) in rows.into_iter().enumerate() {
        let top = (y - h / 2 + i as i32 * h / 9).max(86);
        let end = (y - h / 2 + (i as i32 + 1) * h / 9).min(466);
        if end <= top {
            continue;
        }
        let mut cursor = x - 40;
        let mut start = None;
        for col in 0..=9 {
            if bits & (256 >> col) != 0 {
                start.get_or_insert(x - 36 + 8 * col);
            } else if let Some(left) = start.take() {
                background(a, cursor, left, top, end, 54);
                cursor = x - 36 + 8 * col;
                a.rect(
                    left as i16,
                    top as i16,
                    (cursor - left) as u16,
                    (end - top) as u16,
                    color,
                );
            }
        }
        background(a, cursor, x + 40, top, end, 54);
    }
}
// Blend only exposed stroke edges so adjacent filled cells have no seams.
#[inline(always)]
fn float_coverage(d: usize, u: i32, v: i32) -> i32 {
    if !(-128..56 * 256 + 128).contains(&u) || !(-128..76 * 256 + 128).contains(&v) {
        return 0;
    }
    let row = (v.max(0) * 5 / (76 * 256)).min(4) as usize;
    let (bit, left, right) = if u < 16 * 256 {
        (4, 0, 16)
    } else if u < 40 * 256 {
        (2, 16, 40)
    } else {
        (1, 40, 56)
    };
    let mask = MASK[d][row];
    let filled = mask & bit != 0;
    if u - left * 256 >= 128
        && right * 256 - u >= 128
        && v - row as i32 * 76 * 256 / 5 >= 128
        && (row as i32 + 1) * 76 * 256 / 5 - v >= 128
    {
        return if filled { 256 } else { 0 };
    }
    let mut coverage = if filled { 256 } else { 0 };
    let mut edge = |distance: i32, neighbor: bool| {
        if distance < 128 && neighbor != filled {
            coverage = if filled {
                coverage.min(128 + distance)
            } else {
                coverage.max(128 - distance)
            };
        }
    };
    edge(u - left * 256, mask & (bit << 1) != 0);
    edge(right * 256 - u, mask & (bit >> 1) != 0);
    edge(
        v - row as i32 * 76 * 256 / 5,
        row > 0 && MASK[d][row - 1] & bit != 0,
    );
    edge(
        (row as i32 + 1) * 76 * 256 / 5 - v,
        row < 4 && MASK[d][row + 1] & bit != 0,
    );
    coverage.clamp(0, 256)
}
// A span between two stroke edges has constant coverage. Advance directly
// to the first pixel that could intersect a horizontal or vertical edge.
#[inline(always)]
fn stroke_run(u: i32, v: i32, slope: i32, limit: i32) -> i32 {
    if u < -128 {
        return ((-128 - u + 255) / 256).min(limit);
    }
    if u >= 56 * 256 + 128 {
        return limit;
    }
    let edge = if u < 16 * 256 {
        16
    } else if u < 40 * 256 {
        40
    } else {
        56
    };
    if u < 128 || (u - 16 * 256).abs() < 128 || (u - 40 * 256).abs() < 128 || u >= 56 * 256 - 128 {
        return 1;
    }
    let horizontal = ((edge * 256 - 128 - u) / 256 + 1).min(limit);
    if slope == 0 {
        return horizontal;
    }
    let row = (v.max(0) * 5 / (76 * 256 * 64)).min(4);
    let lo = (row * 76 * 256 / 5 + 129) * 64;
    let hi = ((row + 1) * 76 * 256 / 5 - 129) * 64;
    if v < lo || v > hi {
        return 1;
    }
    let distance = if slope > 0 { v - lo } else { hi - v };
    if distance >= slope.abs() * (horizontal - 1) {
        horizontal
    } else {
        1 + distance / slope.abs()
    }
}
// For scanlines wholly inside one glyph band only the vertical edges need blending.
fn solid_line(line: &mut [u16], mask: u8, origin: i32, peak: i32) {
    line.fill(0);
    let color = (peak * 0x841) as u16;
    let spans = match mask {
        7 => [(0, 56), (0, 0)],
        5 => [(0, 16), (40, 56)],
        4 => [(0, 16), (0, 0)],
        2 => [(16, 40), (0, 0)],
        _ => [(40, 56), (0, 0)],
    };
    for (l, r) in spans {
        if l == r {
            break;
        }
        let start = origin + l * 256;
        let end = origin + r * 256;
        let first = (start >> 8) as usize;
        let last = (end >> 8) as usize;
        line[first] = ((peak * (256 - (start & 255)) >> 8) * 0x841) as u16;
        line[first + 1..last].fill(color);
        line[last] = ((peak * (end & 255) >> 8) * 0x841) as u16;
    }
}

fn celebrate(a: &Api, x: i32, k: usize, age: i32, seed: u32) {
    let mut rng = seed.wrapping_add(k as u32 * 8191);
    let mut random = || {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (rng >> 16) as i32
    };
    for (row, top, bottom) in [(-1i32, 86, 179), (1, 287, 395), (2, 395, 466)] {
        // Keep motion in 1/256 pixels through rotation and edge coverage.
        let wave = |offset: i32| {
            let phase = (age + offset * 3) % 6000;
            let t = phase % 3000;
            let arc = 4 * t * (3000 - t) / 1000;
            if phase < 3000 { arc } else { -arc }
        };
        let t = age.min(800) * 1024 / 800;
        let ease = (t * t / 1024) * (3072 - 2 * t) / 1024;
        let motion = |offset: i32| wave(offset) * ease / 9000;
        let tilt = motion(random()) * 16 / 6;
        let cx = motion(random());
        let cy =
            (233 + row * 108) * 256 + row.signum() * (ease * 5 / 2 + motion(random()) * 25 / 16);
        let d = reel(k, row, seed) as usize;
        let peak = if row == 2 { 6 } else { 18 };
        let first = (cy / 256 - 46).clamp(top, bottom);
        let last = (cy / 256 + 47).clamp(top, bottom);
        if first > top {
            a.rect((x - 40) as i16, top as i16, 80, (first - top) as u16, 0);
        }
        if last < bottom {
            a.rect((x - 40) as i16, last as i16, 80, (bottom - last) as u16, 0);
        }
        // The SDK copies an app-owned bitmap synchronously. Keep it off the 8 KiB stack.
        static mut STRIP: [u16; 80 * 16] = [0; 80 * 16];
        // Only the app thread enters this renderer. Each upload finishes before reuse.
        let strip = unsafe { &mut *core::ptr::addr_of_mut!(STRIP) };
        let mut base = first;
        while base < last {
            let height = (last - base).min(16);
            for i in 0..height {
                let line = &mut strip[i as usize * 80..][..80];
                let dy = (base + i) * 256 + 128 - cy;
                let mut u = 28 * 256 + 128 - 36 * 256 - cx + dy * tilt / 16384;
                let mut v = (38 * 256 + dy) * 64 + (36 * 256 + cx - 128) * tilt / 256;
                let center = 38 * 256 + dy;
                let margin = 128 + tilt.abs() * 40 / 64;
                if center < -margin || center >= 76 * 256 + margin {
                    line.fill(0);
                    continue;
                }
                let band = (center * 5 / (76 * 256)).clamp(0, 4);
                if center - band * 76 * 256 / 5 > margin
                    && (band + 1) * 76 * 256 / 5 - center > margin
                {
                    solid_line(
                        line,
                        MASK[d][band as usize],
                        12 * 256 + cx - dy * tilt / 16384,
                        peak,
                    );
                    continue;
                }
                line[..4].fill(0);
                line[76..].fill(0);
                let mut col = 4;
                while col < 76 {
                    let run = stroke_run(u, v, tilt, 76 - col);
                    let shade = float_coverage(d, u, v / 64) * peak / 256;
                    line[col as usize..(col + run) as usize].fill((shade * 0x841) as u16);
                    col += run;
                    u += 256 * run;
                    v -= tilt * run;
                }
            }
            a.pixels(strip, (x - 40) as i16, base as i16, 80, height as u16);
            base += height;
        }
    }
}

fn clear_gaps(a: &Api) {
    for (x, w) in [(0, 56), (136, 11), (227, 11), (318, 11), (409, 57)] {
        a.rect(x, 86, w, 93, 0);
        a.rect(x, 287, w, 179, 0);
    }
}

fn firework(a: &Api, age: i32, seed: u32) {
    if age >= 1300 {
        return;
    }
    let t = age / 5;
    let spread = t * (520 - t) / 260;
    for i in 0..96 {
        let hash = seed.wrapping_add(i).wrapping_mul(0x9e3779b9);
        let angle = (i % 48) as i32 - 24;
        let speed = 55 + ((hash >> 24) % 46) as i32;
        let vx = angle * speed / 24;
        let vy = (100 - angle * angle / 9) * speed / 100;
        let x = 233 + vx * spread / 100;
        let y = 233 + (if i < 48 { -vy } else { vy }) * spread / 100 + t * t / 410;
        let size = if t < 150 { 5 } else { 3 };
        if x < 0 || x > 460 || !((86..=174).contains(&y) || (287..=460).contains(&y)) {
            continue;
        }
        let color = [0xff26, 0x47ff, WHITE, 0xfbbf, 0x87f2][(hash % 5) as usize];
        a.rect(
            x as i16,
            y as i16,
            size,
            if (i + t as u32) % 8 < 4 { 2 } else { 5 },
            color,
        );
    }
}

fn run(a: &'static Api) -> i32 {
    a.status_bar(false);
    let (mut ambient, mut paused, mut seconds) = (false, false, false);
    let mut ambient_refresh: Option<u32> = None;
    let mut last = [255; 4];
    let mut start = a.now();
    let mut moving = [true; 4];
    let mut entering = true;
    let mut previous_day = 0;
    let mut switch_from = None;
    let mut crown = Crown::default();
    let mut pulse: Option<(u32, u32)> = None;
    let mut landed = 0;
    let mut jackpot = false;
    let mut seed = 0u32;
    let mut last_shake = None;
    let mut returning = false;
    let mut prefs = [0; 3];
    let loaded = a.load(&mut prefs);
    let mut selected = if loaded == 3 && (prefs[2] as usize) < PALETTE.len() {
        prefs[2]
    } else {
        0
    };
    BAND.store(
        PALETTE[selected as usize],
        core::sync::atomic::Ordering::Relaxed,
    );
    let mut animate = loaded < 2 || prefs[1] != 0;
    let mut fps = if loaded > 0 && matches!(prefs[0], 24 | 60) {
        prefs[0] as u32
    } else {
        24
    };
    let mut menu = false;
    let mut held = None;
    const HOLD: u32 = 650;
    let mut cadence: Option<(u32, u32)> = None;
    let mut last_tick = a.now().wrapping_sub(80);
    loop {
        let mut delay = 60000;
        if !menu && held.is_some_and(|at| a.now().wrapping_sub(at) >= HOLD) {
            held = None;
            menu = true;
            cadence = None;
            settings(a, fps, animate);
        }
        // Input can arrive between frames. Process it immediately and draw on the next deadline.
        let remaining = cadence.map_or(0, |(_, deadline)| deadline.wrapping_sub(a.now()) as i32);
        if !paused && !menu && remaining > 0 {
            delay = remaining as u32;
        } else if !paused && !menu {
            if let Some(t) = a.time() {
                let sec = seconds && !ambient;
                let (l, r) = if sec {
                    (t.minute, t.second)
                } else {
                    (t.hour, t.minute)
                };
                let live = [l / 10, l % 10, r / 10, r % 10];
                // Finish the mode change before applying a tick that arrived mid-roll.
                let digits = if switch_from.is_some() && last != [255; 4] {
                    last
                } else {
                    live
                };
                let l = digits[0] * 10 + digits[1];
                let now = a.now();
                let elapsed = now.wrapping_sub(crown.turned).min(2_000_000_000) as i32;
                if crown.clicks != 0 && !crown.spinning() && elapsed >= 540 {
                    moving = [true; 4];
                    crown.clicks = 0;
                }
                if crown.spinning() && elapsed >= WIN + 1050 && seed % ODDS != 0 {
                    crown.clicks = 0;
                    returning = true;
                    switch_from = Some([7; 4]);
                    last = [255; 4];
                }
                if crown.spinning() && elapsed >= WIN && seed % ODDS == 0 {
                    jackpot = true;
                }
                let won = jackpot && !ambient;
                let pulling = crown.clicks != 0 || won;
                if digits != last {
                    for k in 0..4 {
                        moving[k] =
                            digits[k] != last[k] || (moving[k] && now.wrapping_sub(start) < 500)
                    }
                    if !entering || last == [255; 4] {
                        start = now;
                    }
                    last = digits;
                }
                // A static return still needs the complete first-frame repaint.
                let instant = entering && !animate;
                if instant {
                    start = now.wrapping_sub(500);
                }
                let ms = now.wrapping_sub(start).min(1000) as usize;
                let animating = !ambient && (pulling || ms < 500);
                let first_frame = instant || ms == 0;
                let half = if entering {
                    sample(&[2, 5, 16, 39, 60, 65, 57, 51, 53, 54], ms * 24) as i16
                } else {
                    54
                };
                let shift = (t.minute % 5) as i16 * 2 - 4;
                if ambient {
                    a.rect(0, 0, 466, 466, 0);
                    date(a, t, shift, 0x8c51);
                } else {
                    if won {
                        if previous_day != 0 {
                            last_shake = None;
                            a.rect(0, 0, 466, 86, 0);
                            label(a, 0, 0xff26, &[b"JACKPOT"]);
                            previous_day = 0;
                            a.rect(0, 179, 466, 108, band_color());
                        }
                    } else if (entering && first_frame) || previous_day != t.day {
                        a.rect(0, 0, 466, 86, 0);
                        date(a, t, 0, WHITE);
                        previous_day = t.day;
                    }
                    if entering {
                        // Clear only the gaps here. Each reel paints its own column.
                        for (left, width) in [(0, 56), (136, 11), (227, 11), (318, 11), (409, 57)] {
                            let top = if first_frame { 86 } else { 168 };
                            let bottom = if first_frame { 466 } else { 298 };
                            a.rect(left, top, width, (233 - half - top) as u16, 0);
                            a.rect(left, 233 - half, width, (half * 2) as u16, band_color());
                            a.rect(left, 233 + half, width, (bottom - 233 - half) as u16, 0);
                        }
                    }
                }
                for k in 0..4 {
                    let x = 96 + k as i32 * 91;
                    if ambient {
                        digit(
                            a,
                            digits[k],
                            x + shift as i32,
                            233 + shift as i32,
                            56,
                            76,
                            0,
                            0xb596,
                        );
                        continue;
                    }
                    if won {
                        let age = (elapsed - WIN).max(0);
                        celebrate(a, x, k, age, seed);
                        let shake = sample(&[4, -3, 2, -1, 0], age.min(200) as usize * 28);
                        if last_shake == Some(shake) {
                            continue;
                        }
                        if k == 3 {
                            last_shake = Some(shake);
                        }
                        background(a, x - 40, x + 40, 179, 195 + shake, 54);
                        symbol(a, result_symbol(k, seed), x, 233 + shake, 76, 0xff26);
                        background(a, x - 40, x + 40, 271 + shake, 287, 54);
                        continue;
                    }
                    if crown.spinning() && k < landed as usize {
                        continue;
                    }
                    if !moving[k] && !entering && !pulling {
                        continue;
                    }
                    let phase = (ms * 24).saturating_sub((3 - k) * 1000).min(9000);
                    let step = phase.div_ceil(1000);
                    if switch_from.is_some() && step == 0 {
                        continue;
                    }
                    // Paint only the gaps between strokes, never erase a whole live reel.
                    let mut cursor = 86;
                    let index = if moving[k] { phase / 1000 } else { 9 };
                    let (f0, g0) = EDGES[index];
                    let (f1, g1) = EDGES[(index + 1).min(9)];
                    let frac = (phase % 1000) as i32;
                    let (f, g) = (f0 + (f1 - f0) * frac / 1000, g0 + (g1 - g0) * frac / 1000);
                    // Take the shorter route around a decimal reel, preserving the spring at either end.
                    let travel = if returning {
                        3
                    } else {
                        switch_from.map_or(1, |old: [u8; 4]| {
                            (digits[k] as i32 - old[k] as i32 + 4).rem_euclid(10) - 4
                        })
                    };
                    let progress = if switch_from.is_some() {
                        sample(&[0, -25, 80, 300, 620, 890, 1030, 1010, 995, 1000], phase)
                    } else {
                        (f + g) / 2
                    };
                    let (remaining, stretch) = if pulling {
                        crown.offset(k, elapsed)
                    } else {
                        (travel * (1000 - progress), (f - g) * 118 / 100)
                    };
                    let nearest = (-remaining + 500).div_euclid(1000);
                    for j in nearest - 3..=nearest + 3 {
                        let off = j * 1000 + remaining;
                        let tension = if pulling && !crown.spinning() {
                            stretch.max(0)
                        } else {
                            0
                        };
                        let y = 233 + 108 * off / 1000 + j.signum() * tension * 47 / 1000;
                        if y < 10 || y > 545 {
                            continue;
                        }
                        let radix = match k {
                            0 if !sec => 3,
                            0 | 2 => 6,
                            _ => 10,
                        };
                        let d = if crown.spinning() && j.abs() > 3 {
                            reel(k, crown.origin[k] as i32 + j - 7, seed)
                        } else if returning && j < 0 && step < 9 {
                            reel(k, j + 3, seed)
                        } else if crown.spinning() {
                            (crown.origin[k] as i32 + j).rem_euclid(10)
                        } else if switch_from.is_some() && step < 9 && j * travel < 0 {
                            (digits[k] as i32 + j).rem_euclid(10)
                        } else if k == 1 && !sec {
                            (l as i32 + j + 24) % 24 % 10
                        } else {
                            (digits[k] as i32 + j).rem_euclid(radix)
                        };
                        let b = if tension > 0 {
                            if j == 0 { tension } else { 0 }
                        } else {
                            stretch.clamp(-340, 380) * (2000 - off.abs()).clamp(0, 1000) / 1000
                        };
                        let v = (255 - off.abs() * 105 / 1000).clamp(12, 255) as u16;
                        let color =
                            if crown.spinning() && elapsed >= 2250 + k as i32 * GAP && off == 0 {
                                0xff26
                            } else if off == 0 {
                                WHITE
                            } else {
                                (v >> 3) << 11 | (v >> 2) << 5 | (v >> 3)
                            };
                        let reveal = if entering {
                            sample(&[0, 22, 55, 84, 105, 109, 98, 100], phase)
                        } else {
                            100
                        };
                        if reveal > 0 {
                            let height = (76 + 76 * b / 1000) * reveal / 100;
                            background(a, x - 40, x + 40, cursor, y - height / 2, i32::from(half));
                            cursor = y - height / 2 + height;
                            if d >= 10 {
                                symbol(a, d, x, y, height, if d == 10 { 0xff26 } else { color });
                                continue;
                            }
                            draw_digit(
                                a,
                                d as u8,
                                x,
                                y,
                                56,
                                height,
                                b,
                                color,
                                Some(i32::from(half)),
                            );
                        }
                    }
                    background(a, x - 40, x + 40, cursor, 466, i32::from(half));
                }
                if won {
                    clear_gaps(a);
                    firework(a, (elapsed - WIN).max(0), seed);
                }
                if ms >= 500 || ambient {
                    returning = false;
                    entering = false;
                    switch_from = None;
                }
                a.show();
                if ambient && ambient_refresh.is_some_and(|at| a.now().wrapping_sub(at) >= 400) {
                    ambient_refresh = None;
                }
                if crown.spinning() && landed < 4 && elapsed >= 2250 + landed * GAP {
                    let duty = [180, 280, 400, 550][landed as usize];
                    landed += 1;
                    if a.vibrate(duty, 31) == 0 {
                        pulse = Some((a.now(), 26));
                    }
                }
                delay = if animating {
                    // Anchor all animation phases to one clock, including successive crown events.
                    let origin = cadence.map_or(now, |(origin, _)| origin);
                    let elapsed_ms = now.wrapping_sub(origin);
                    let clock = elapsed_ms % 1000;
                    let interval = ((clock * fps / 1000 + 1) * 1000).div_ceil(fps) - clock;
                    let deadline = now.wrapping_add(interval);
                    cadence = Some((origin, deadline));
                    interval.saturating_sub(a.now().wrapping_sub(now)).max(1)
                } else {
                    cadence = None;
                    let period = if digits != live {
                        1
                    } else if sec {
                        1000
                    } else {
                        60000 - u32::from(t.second.min(59)) * 1000
                    };
                    period
                        .saturating_sub(t.millis as u32)
                        .saturating_sub(a.now().wrapping_sub(now))
                        .max(1)
                };
            } else {
                delay = 1000
            }
        }
        // Re-publish the dim frame after the panel changes mode. Stop on wake.
        if ambient && !paused {
            if let Some(at) = ambient_refresh {
                let age = a.now().wrapping_sub(at);
                delay = delay.min(400u32.saturating_sub(age).max(80));
            }
        }
        // A motor deadline can fall between frames. Wait only until the earlier deadline.
        let waiting = a.now();
        if !menu {
            if let Some(at) = held {
                delay = delay.min(HOLD.saturating_sub(waiting.wrapping_sub(at)));
            }
        }
        let event = loop {
            let now = a.now();
            let wait = delay.saturating_sub(now.wrapping_sub(waiting));
            let mut timeout = wait;
            if let Some((at, length)) = pulse {
                let left = length.saturating_sub(now.wrapping_sub(at));
                if left == 0 {
                    a.vibrate(0, 31);
                    pulse = None;
                } else {
                    timeout = timeout.min(left);
                }
            }
            if wait == 0 {
                break None;
            }
            if let Some(e) = a.event(timeout) {
                break Some(e);
            }
        };
        if let Some(e) = event {
            if matches!(e.kind, PAUSE | RESUME | AOD | BUTTON) && pulse.take().is_some() {
                a.vibrate(0, 31);
            }
            if matches!(e.kind, PAUSE | RESUME | AOD) {
                cadence = None;
                returning = false;
                if jackpot {
                    previous_day = 1;
                }
                crown.clicks = 0;
            }
            if matches!(e.kind, PAUSE | RESUME | AOD) {
                menu = false;
                held = None;
            }
            if e.kind == cmf_wp2_app::TOUCH_DOWN && !ambient && !paused && crown.clicks == 0 {
                held = Some(a.now());
                continue;
            }
            if menu {
                if e.kind == TOUCH_UP && held.take().is_some() {
                    let old = (fps, animate, selected);
                    match (e.x, e.y) {
                        (73..=228, 76..=135) => fps = 24,
                        (237..=392, 76..=135) => fps = 60,
                        (73..=228, 182..=241) => animate = false,
                        (237..=392, 182..=241) => animate = true,
                        (53..=412, 286..=348) => selected = ((e.x - 53) / 60) as u8,
                        (142..=323, 363..=420) => {
                            menu = false;
                            entering = true;
                            returning = false;
                            previous_day = 0;
                            switch_from = None;
                            last = [255; 4];
                            continue;
                        }
                        _ => continue,
                    }
                    if old != (fps, animate, selected) {
                        a.save(&[fps as u8, animate as u8, selected]);
                        BAND.store(
                            PALETTE[selected as usize],
                            core::sync::atomic::Ordering::Relaxed,
                        );
                        settings(a, fps, animate);
                    }
                }
                if e.kind != BUTTON {
                    continue;
                }
            }
            if matches!(e.kind, TOUCH_UP | cmf_wp2_app::CROWN) {
                held = None;
            }
            match e.kind {
                cmf_wp2_app::CROWN
                    if !ambient
                        && !paused
                        && !entering
                        && !jackpot
                        && !crown.spinning()
                        && last != [255; 4] =>
                {
                    let now = a.now();
                    switch_from = None;
                    returning = false;
                    moving = [true; 4];
                    crown.turn(now, e.delta, last);
                    if crown.spinning() {
                        seed = spin_seed(now ^ seed.rotate_left(13));
                    }
                    landed = 0;
                    let strength = 180 + 320 * crown.clicks.unsigned_abs() as u16 / BREAK as u16;
                    if now.wrapping_sub(last_tick) >= 60 && a.vibrate(strength, 31) == 0 {
                        pulse = Some((now, 14));
                        last_tick = now;
                    }
                }
                BUTTON => return 0,
                PAUSE => paused = true,
                RESUME => {
                    ambient_refresh = ambient.then(|| a.now());
                    switch_from = None;
                    entering = true;
                    paused = false;
                    last = [255; 4]
                }
                AOD => {
                    switch_from = None;
                    ambient = e.delta != 0;
                    ambient_refresh = ambient.then(|| a.now());
                    entering = !ambient;
                    paused = false;
                    last = [255; 4]
                }
                TOUCH_UP if jackpot && !ambient && !paused => {
                    clear_gaps(a);
                    jackpot = false;
                    crown.clicks = 0;
                    returning = true;
                    entering = false;
                    previous_day = 0;
                    switch_from = Some([7; 4]);
                    last = [255; 4];
                }
                TOUCH_UP if !ambient && !paused && crown.clicks == 0 => {
                    returning = false;
                    switch_from = Some(last);
                    entering = false;
                    seconds = !seconds;
                    last = [255; 4]
                }
                _ => {}
            }
        }
    }
}
