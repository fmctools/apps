use cmf_wp2_ui::{Fb, Surface};

const MINT: u16 = 0x6fd7;
const INK: u16 = 0x0884;
const SLATE: u16 = 0x19ab;
const WHITE: u16 = 0xf7df;

fn label(f: &mut Fb, x: i32, y: i32, s: &str, color: u16) {
    f.text(x - 8 * s.len() as i32, y - 8, s, color);
}

fn pill(f: &mut Fb, x: i32, y: i32, width: i32, height: i32, color: u16) {
    let r = height / 2;
    for dy in -r..r {
        let mut edge = 0;
        while edge * edge + dy * dy < r * r {
            edge += 1
        }
        f.rect(
            x - width / 2 + r - edge,
            y + dy,
            width - 2 * r + edge * 2,
            1,
            color,
        );
    }
}

pub fn menu(px: &mut [u16], pause: bool, items: [&str; 4], selected: usize, note: &str) {
    px.fill(INK);
    let mut f = Fb::new(px);
    label(
        &mut f,
        233,
        36,
        if !pause {
            "CMF GBC"
        } else if note == "Tap to choose" {
            "PAUSED"
        } else {
            note
        },
        MINT,
    );
    pill(&mut f, 233, 81, 218, 46, SLATE);
    label(
        &mut f,
        233,
        81,
        if pause { "Settings" } else { "Install QR" },
        WHITE,
    );
    for (i, item) in items.iter().enumerate() {
        let y = 146 + i as i32 * 66;
        let active = i == selected;
        pill(&mut f, 233, y, 330, 54, if active { MINT } else { SLATE });
        label(&mut f, 233, y, item, if active { INK } else { WHITE });
    }
    if pause {
        pill(&mut f, 233, 401, 212, 44, SLATE);
        label(&mut f, 233, 401, "Controls", WHITE);
    } else {
        label(&mut f, 233, 400, note, WHITE);
    }
}

pub fn modes(px: &mut [u16], touch: bool) {
    px.fill(INK);
    let mut f = Fb::new(px);
    label(&mut f, 233, 56, "CONTROLS", MINT);
    for (y, title, on) in [(130, "Crown Controls", !touch), (224, "Touch Only", touch)] {
        pill(&mut f, 233, y, 322, 74, if on { MINT } else { SLATE });
        label(&mut f, 233, y, title, if on { INK } else { WHITE });
    }
    label(&mut f, 233, 296, "Touch Only menu", MINT);
    label(&mut f, 233, 326, "Swipe down from top", WHITE);
    pill(&mut f, 233, 389, 192, 54, SLATE);
    label(&mut f, 233, 389, "Back", WHITE);
}

pub fn settings(px: &mut [u16], volume: u8, scale: u8, metrics: bool) {
    px.fill(INK);
    let mut f = Fb::new(px);
    let levels = [
        "Fast mute", "10%", "20%", "30%", "40%", "50%", "60%", "70%", "80%", "90%", "100%",
    ];
    label(&mut f, 233, 48, "SETTINGS", MINT);
    label(&mut f, 174, 95, "Volume", WHITE);
    label(&mut f, 310, 95, levels[volume as usize], MINT);
    for (x, symbol) in [(82, "-"), (384, "+")] {
        pill(&mut f, x, 145, 64, 64, SLATE);
        label(&mut f, x, 145, symbol, WHITE);
    }
    for step in 0..10 {
        let color = if step < volume { MINT } else { SLATE };
        f.rect(125 + step as i32 * 22, 134, 18, 22, color);
    }
    label(&mut f, 233, 198, "Graphics", WHITE);
    for (x, width, option, title) in [(151, 208, 1, "Scanline 2x"), (344, 150, 2, "Full 2x")] {
        let (bg, fg) = if scale == option {
            (MINT, INK)
        } else {
            (SLATE, WHITE)
        };
        pill(&mut f, x, 247, width, 54, bg);
        label(&mut f, x, 247, title, fg);
    }
    pill(&mut f, 233, 317, 300, 54, SLATE);
    label(&mut f, 177, 317, "Metrics", WHITE);
    let (bg, fg, state) = if metrics {
        (MINT, INK, "ON")
    } else {
        (INK, WHITE, "OFF")
    };
    pill(&mut f, 321, 317, 94, 40, bg);
    label(&mut f, 321, 317, state, fg);
    pill(&mut f, 233, 388, 202, 58, MINT);
    label(&mut f, 233, 388, "Done", INK);
}

pub fn preparing(px: &mut [u16], done: usize, total: usize) {
    px.fill(INK);
    let mut f = Fb::new(px);
    label(&mut f, 233, 156, "CMF GBC", MINT);
    label(&mut f, 233, 217, "Preparing ROM", WHITE);
    f.rect(83, 260, 300, 10, SLATE);
    f.rect(83, 260, (done * 300 / total) as i32, 10, MINT);
    label(&mut f, 233, 338, "Please wait", WHITE);
}

pub fn progress(px: &mut [u16], received: usize, total: usize) {
    px.fill(INK);
    let mut f = Fb::new(px);
    label(&mut f, 233, 156, "BLUETOOTH", MINT);
    label(
        &mut f,
        233,
        217,
        if received == total {
            "Saving ROM"
        } else {
            "Receiving ROM"
        },
        WHITE,
    );
    f.rect(83, 260, 300, 10, SLATE);
    f.rect(83, 260, (received * 300 / total) as i32, 10, MINT);
    label(&mut f, 233, 338, "Crown to cancel", WHITE);
}

pub fn controls(px: &mut [u16], touch: bool) {
    px.fill(INK);
    let mut f = Fb::new(px);
    if touch {
        pill(&mut f, 233, 32, 56, 6, MINT);
        label(&mut f, 171, 50, "SELECT", WHITE);
        label(&mut f, 295, 50, "START", WHITE);
        for (x, dir) in [(174, -1), (292, 1)] {
            pill(&mut f, x, 409, 98, 54, MINT);
            for offset in -14i32..=14 {
                let tip = x + dir * (7 - offset.abs());
                f.rect(tip - 3, 409 + offset, 7, 1, INK);
            }
        }
    } else {
        pill(&mut f, 233, 50, 108, 42, SLATE);
        label(&mut f, 233, 50, "MENU", MINT);
        label(&mut f, 176, 410, "SELECT", WHITE);
        label(&mut f, 296, 410, "START", WHITE);
    }
    for (y, direction) in [(192, -1), (274, 1)] {
        pill(&mut f, 429, y - 8, 56, 56, MINT);
        pill(&mut f, 429, y + 8, 56, 56, MINT);
        f.rect(401, y - 8, 56, 16, MINT);
        // Mirrored chevrons, centred in each vertical touch zone.
        for offset in -14i32..=14 {
            let tip = y + direction * (7 - offset.abs());
            f.rect(429 + offset, tip - 3, 1, 7, INK);
        }
    }
    for (x, y, t, c) in [(39, 192, "A", 0xfda7), (39, 274, "B", 0xfaf0)] {
        pill(&mut f, x, y, 48, 48, c);
        label(&mut f, x, y, t, INK);
    }
}

// Keep diagnostics in the margins above the playfield on the trial build.
pub fn rates(px: &mut [u16], speed: u32, fps: u32, ms: u32) {
    fn digits(dst: &mut [u8], mut value: u32) {
        for digit in dst.iter_mut().rev() {
            *digit = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
    }
    let mut f = Fb::new(px);
    let mut line = *b"   %   FPS   MS";
    digits(&mut line[..3], speed.min(999));
    digits(&mut line[5..7], fps.min(99));
    digits(&mut line[11..13], ms.min(99));
    f.rect(111, 70, 244, 18, INK);
    label(&mut f, 233, 79, core::str::from_utf8(&line).unwrap(), WHITE);
}

pub fn game_button(x: i16, y: i16, touch: bool) -> u8 {
    if touch && y >= 377 {
        return if x < 233 { 32 } else { 16 };
    }
    button(x, y)
}

pub fn button(x: i16, y: i16) -> u8 {
    if y >= 377 {
        return if x < 233 { 4 } else { 8 };
    }
    if x < 233 {
        return if y < 233 { 1 } else { 2 };
    }
    if y < 233 { 64 } else { 128 }
}

// Version 4-M, row-major, least significant bit first.
// https://dugantada.github.io/CMF-Arcade/#pocket-gbc
pub fn install_qr(px: &mut [u16]) {
    const BITS: &[u8; 137] = &[
        127, 186, 255, 252, 131, 248, 199, 10, 118, 165, 216, 211, 237, 218, 142, 174, 219, 117,
        107, 78, 55, 232, 186, 142, 224, 95, 85, 85, 127, 128, 98, 210, 0, 125, 200, 210, 125, 74,
        40, 115, 217, 167, 121, 214, 89, 139, 9, 10, 185, 231, 62, 192, 144, 131, 196, 57, 150,
        249, 63, 29, 138, 33, 152, 174, 252, 51, 196, 99, 74, 27, 71, 25, 60, 217, 24, 103, 206,
        97, 163, 180, 251, 247, 23, 13, 17, 180, 123, 22, 155, 212, 104, 247, 227, 157, 170, 142,
        125, 86, 176, 253, 225, 198, 31, 0, 82, 122, 162, 254, 33, 23, 87, 9, 10, 198, 143, 219,
        85, 198, 244, 171, 235, 115, 119, 122, 87, 148, 232, 155, 32, 163, 54, 56, 127, 101, 130,
        137, 0,
    ];
    px.fill(INK);
    let mut f = Fb::new(px);
    label(&mut f, 233, 40, "Scan to install", MINT);
    // Four white modules around the 33 x 33 symbol.
    f.rect(69, 69, 328, 328, 0xffff);
    for i in 0..33 * 33 {
        if BITS[i / 8] & (1 << (i % 8)) != 0 {
            f.rect(
                101 + (i % 33) as i32 * 8,
                101 + (i / 33) as i32 * 8,
                8,
                8,
                0,
            );
        }
    }
    label(&mut f, 233, 425, "Tap to return", WHITE);
}
