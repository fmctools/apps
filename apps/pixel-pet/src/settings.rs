// The settings: who the pet is, and when it may call. Rows are tapped; an hour is then turned with the crown.

use crate::alerts::Alerts;
use crate::pet::Pet;
use crate::art::PENCIL;
use crate::view::{INK, PANEL, RED, RIM, TRACK, icon, stage_name};
use cmf_wp2_ui::color::BLACK;
use cmf_wp2_ui::draw::{disc, rrect};
use cmf_wp2_ui::{C, SIZE, Surface, font, text};

const TOP: i32 = 118;
const PITCH: i32 = 62;
const ROW: (i32, i32, i32) = (76, 314, 54);
const LIVES_LEFT: [&str; 10] = ["", "1 life", "2 lives", "3 lives", "4 lives", "5 lives", "6 lives", "7 lives", "8 lives", "9 lives"];
const NAMES: [&str; 4] = ["Alerts", "Quiet at night", "From", "Until"];

/// Whether a touch is on the name.
pub fn name_hit(x: i32, y: i32) -> bool {
    (40..108).contains(&y) && (x - C).abs() < 130
}

/// The row a touch hits.
pub fn hit(x: i32, y: i32) -> Option<usize> {
    let i = (y - TOP).div_euclid(PITCH);
    ((ROW.0..ROW.0 + ROW.1).contains(&x) && (0..4).contains(&i)).then_some(i as usize)
}

/// A tap on row `i`; the row the crown turns from now on.
pub fn tap(a: &mut Alerts, i: usize, focus: Option<usize>) -> Option<usize> {
    match i {
        0 => a.on = !a.on,
        1 if a.on => a.quiet = !a.quiet,
        2 | 3 if a.on && a.quiet && focus != Some(i) => return Some(i),
        _ => {}
    }
    None
}

pub fn turn(a: &mut Alerts, focus: Option<usize>, d: i32) {
    let h = match focus {
        Some(2) => &mut a.from,
        Some(3) => &mut a.until,
        _ => return,
    };
    *h = (*h as i32 + d).rem_euclid(24) as u8;
}

/// `able`: this watch has alarms for apps.
pub fn draw(sf: &mut impl Surface, a: &Alerts, p: &Pet, name: &str, focus: Option<usize>, able: bool, all: bool) {
    if all {
        sf.rect(0, 0, SIZE, SIZE, 0);
        if p.is_egg() {
            text::centre(sf, C, 48, name, INK.rgb565());
        } else {
            // it can be renamed
            let x = C - (text::width(name) + 28) / 2;
            sf.text(x, 48, name, INK.rgb565());
            icon(sf, &PENCIL, x + text::width(name) + 10, 47, 2, RIM);
        }
        let mut b = [0; 11];
        let day = text::int((p.age / 86_400 + 1) as i32, &mut b);
        let lives = if p.is_egg() { "" } else { LIVES_LEFT[p.lives() as usize] };
        let gap = if p.is_egg() { "" } else { ", " };
        let w = [stage_name(p), ", day ", day, gap, lives].into_iter().map(font::width).sum::<i32>();
        let x = font::draw(sf, C - w / 2, 76, stage_name(p), RIM.rgb565());
        let x = font::draw(sf, x, 76, ", day ", RIM.rgb565());
        let x = font::draw(sf, x, 76, day, RIM.rgb565());
        let x = font::draw(sf, x, 76, gap, RIM.rgb565());
        font::draw(sf, x, 76, lives, RIM.rgb565());
    }
    for (i, name) in NAMES.into_iter().enumerate() {
        let live = able && (i == 0 || (a.on && (i == 1 || a.quiet)));
        let (x, y, w, h) = (ROW.0, TOP + i as i32 * PITCH, ROW.1, ROW.2);
        rrect(sf, x, y, w, h, 18, if focus == Some(i) { RED } else { PANEL }, BLACK);
        if focus == Some(i) {
            rrect(sf, x + 2, y + 2, w - 4, h - 4, 16, PANEL, RED);
        }
        let c = if live { INK } else { RIM };
        font::draw(sf, x + 20, y + 16, name, c.rgb565());
        if i < 2 {
            let on = live && if i == 0 { a.on } else { a.quiet };
            let (sx, sy) = (x + w - 66, y + 13);
            let track = if on { RED } else { TRACK };
            rrect(sf, sx, sy, 48, 28, 14, track, PANEL);
            disc(sf, if on { sx + 34 } else { sx + 13 }, sy + 13, 10, c, track);
        } else {
            let v = if i == 2 { a.from } else { a.until };
            let t = [b'0' + v / 10, b'0' + v % 10, b':', b'0', b'0'];
            let t = core::str::from_utf8(&t).unwrap_or("");
            font::draw(sf, x + w - 20 - font::width(t), y + 16, t, if focus == Some(i) { RED } else { c }.rgb565());
        }
    }
    sf.rect(120, 372, 226, 28, 0);
    let hint = match focus {
        _ if !able => "Needs newer firmware",
        Some(_) => "Turn the crown",
        None => "Press the crown: back",
    };
    font::centre(sf, C, 374, hint, RIM.rgb565());
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::Fb;

    #[test]
    fn rows() {
        let mut a = Alerts::new();
        assert_eq!(hit(233, TOP + 5), Some(0));
        assert_eq!(hit(233, TOP + 3 * PITCH + 5), Some(3));
        assert_eq!((hit(233, 60), hit(233, 400), hit(20, 200)), (None, None, None));
        let f = tap(&mut a, 2, None);
        assert_eq!(f, Some(2));
        turn(&mut a, f, 1);
        turn(&mut a, f, 1);
        assert_eq!(a.from, 0, "over midnight");
        assert_eq!(tap(&mut a, 2, f), None, "a second tap lets go");
        assert_eq!(tap(&mut a, 0, None), None);
        assert!(!a.on);
        assert_eq!(tap(&mut a, 3, None), None, "nothing to set while it is off");
    }

    #[test]
    fn partial_is_full_and_inside_the_circle() {
        let (mut p, mut q) = (vec![0; (SIZE * SIZE) as usize], vec![0; (SIZE * SIZE) as usize]);
        let pet = Pet::new(0);
        let mut a = Alerts::new();
        draw(&mut Fb::new(&mut p), &a, &pet, "Pixel", None, true, true);
        for (i, able) in [(0, true), (0, true), (2, true), (3, true), (1, true), (1, false)] {
            let f = tap(&mut a, i, None);
            draw(&mut Fb::new(&mut p), &a, &pet, "Pixel", f, able, false);
            draw(&mut Fb::new(&mut q), &a, &pet, "Pixel", f, able, true);
            assert!(p == q, "row {i}");
        }
        // the longest line under the name
        let old = Pet { age: 999 * 86_400, ..pet };
        draw(&mut Fb::new(&mut p), &a, &old, "Pixel", None, true, true);
        for (i, c) in p.iter().enumerate() {
            let (x, y) = (i as i32 % SIZE - C, i as i32 / SIZE - C);
            assert!(*c == 0 || x * x + y * y < 228 * 228);
        }
    }
}
