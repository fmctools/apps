//! site-calc: a calculator for the site. Four operations in 4-decimal fixed point, and a Convert mode for the
//! conversions a site coordinator needs (m/ft, mm/in, m2/ft2, m3/L/yd3, kg/lb, L/gal). The crown picks the
//! conversion. Touch only; the crown press or a right swipe exits. The logic is in `calc.rs` (host-tested).
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod calc;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::calc::{self, Calc, Key, Op, PAIRS};
    use cmf_wp2_app::{Api, BUTTON, CROWN, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BG: u16 = 0x0000;
    const WHITE: u16 = 0xFFFF;
    const KEY: u16 = 0x2124;
    const ORANGE: u16 = 0xFD20;
    const MINT: u16 = 0x07E0;
    const RED: u16 = 0xB000;
    const GREY: u16 = 0x8410;

    const KX: i16 = 75;
    const KW: i16 = 76;
    const KGAP: i16 = 4;
    const KY: i16 = 178;
    const KH: i16 = 47;
    const FY: i16 = 134;
    const FH: i16 = 38;
    const FW: i16 = 100;
    const FGAP: i16 = 8;

    // rows of the keypad
    const PAD: [[Key; 4]; 4] = [
        [Key::Digit(7), Key::Digit(8), Key::Digit(9), Key::Op(Op::Div)],
        [Key::Digit(4), Key::Digit(5), Key::Digit(6), Key::Op(Op::Mul)],
        [Key::Digit(1), Key::Digit(2), Key::Digit(3), Key::Op(Op::Sub)],
        [Key::Digit(0), Key::Dot, Key::Eq, Key::Op(Op::Add)],
    ];
    const LABELS: [[&str; 4]; 4] = [["7", "8", "9", "/"], ["4", "5", "6", "x"], ["1", "2", "3", "-"], ["0", ".", "=", "+"]];

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mode { Calc, Convert }

    // seven segments: a b c d e f g
    fn segs(ch: u8) -> u8 {
        match ch {
            b'0' => 0b0111111, b'1' => 0b0000110, b'2' => 0b1011011, b'3' => 0b1001111, b'4' => 0b1100110,
            b'5' => 0b1101101, b'6' => 0b1111101, b'7' => 0b0000111, b'8' => 0b1111111, b'9' => 0b1101111,
            b'-' => 0b1000000, _ => 0,
        }
    }

    fn big_digit(api: &Api, x: i16, y: i16, ch: u8, col: u16) {
        const W: i16 = 22;
        const H: i16 = 40;
        const T: i16 = 4;
        let s = segs(ch);
        let hw = (W - 2 * T) as u16;
        let vh = (H / 2 - T) as u16;
        let t = T as u16;
        if s & 1 != 0 { api.rect(x + T, y, hw, t, col); }
        if s & 2 != 0 { api.rect(x + W - T, y + T, t, vh, col); }
        if s & 4 != 0 { api.rect(x + W - T, y + H / 2, t, vh, col); }
        if s & 8 != 0 { api.rect(x + T, y + H - T, hw, t, col); }
        if s & 16 != 0 { api.rect(x, y + H / 2, t, vh, col); }
        if s & 32 != 0 { api.rect(x, y + T, t, vh, col); }
        if s & 64 != 0 { api.rect(x + T, y + H / 2 - T / 2, hw, t, col); }
    }

    fn big_text(api: &Api, text: &[u8], right: i16, y: i16, col: u16) {
        let width: i16 = text.iter().map(|&c| if c == b'.' { 12 } else { 28 }).sum();
        let mut x = right - width;
        for &c in text {
            if c == b'.' { api.rect(x + 3, y + 35, 5, 5, col); x += 12; } else { big_digit(api, x, y, c, col); x += 28; }
        }
    }

    fn key_box(api: &Api, x: i16, y: i16, w: i16, h: i16, fill: u16, label: &str, fg: u16) {
        api.rect(x, y, w as u16, h as u16, fill);
        let tx = x + (w - label.len() as i16 * 16) / 2;
        api.text(tx, y + (h - 16) / 2, label, fg);
    }

    fn write(buf: &mut [u8; 32], len: &mut usize, s: &[u8]) { for &b in s { if *len < 32 { buf[*len] = b; *len += 1; } } }

    fn draw(api: &Api, c: &Calc, mode: Mode, pair: usize) {
        api.rect(0, 0, api.width, api.height, BG);
        let mut out = [0u8; 12];
        let n = c.display(&mut out);
        let col = if c.error() { RED } else { WHITE };
        big_text(api, &out[..n], 372, 44, col);

        // label line and result line
        match mode {
            Mode::Calc => {
                let sym = match c.pending() { Some(Op::Add) => "+", Some(Op::Sub) => "-", Some(Op::Mul) => "x", Some(Op::Div) => "/", None => "" };
                if !sym.is_empty() { api.text(233 - 8, 92, sym, ORANGE); }
            }
            Mode::Convert => {
                let p = &PAIRS[pair];
                api.text(233 - 8 * p.label.len() as i16, 92, p.label, ORANGE);
                let mut buf = [0u8; 32];
                let mut len = 0;
                write(&mut buf, &mut len, b"= ");
                match calc::convert(c.value(), pair) {
                    Some(v) => {
                        let mut o = [0u8; 12];
                        let m = calc::format(v, &mut o);
                        write(&mut buf, &mut len, &o[..m]);
                    }
                    None => write(&mut buf, &mut len, b"ERR"),
                }
                write(&mut buf, &mut len, b" ");
                write(&mut buf, &mut len, p.unit.as_bytes());
                api.text(233 - 8 * len as i16, 112, core::str::from_utf8(&buf[..len]).unwrap_or(""), MINT);
            }
        }

        // function row: C, back, mode
        key_box(api, KX, FY, FW, FH, RED, "C", WHITE);
        key_box(api, KX + FW + FGAP, FY, FW, FH, KEY, "<-", WHITE);
        let label = if mode == Mode::Calc { "CONV" } else { "CALC" };
        key_box(api, KX + 2 * (FW + FGAP), FY, FW, FH, KEY, label, ORANGE);

        for (r, row) in PAD.iter().enumerate() {
            for (k, key) in row.iter().enumerate() {
                let x = KX + k as i16 * (KW + KGAP);
                let y = KY + r as i16 * (KH + KGAP);
                let (fill, fg) = match key {
                    Key::Op(_) => (ORANGE, BG),
                    Key::Eq => (MINT, BG),
                    _ => (KEY, WHITE),
                };
                // in Convert mode the operators and = do nothing: grey them out
                let dead = mode == Mode::Convert && matches!(key, Key::Op(_) | Key::Eq);
                if dead { key_box(api, x, y, KW, KH, KEY, LABELS[r][k], GREY); } else { key_box(api, x, y, KW, KH, fill, LABELS[r][k], fg); }
            }
        }
        api.show();
    }

    fn inside(x: i16, y: i16, bx: i16, by: i16, w: i16, h: i16) -> bool { x >= bx && x < bx + w && y >= by && y < by + h }

    fn main(api: &'static Api) -> i32 {
        let mut c = Calc::new();
        let mut mode = Mode::Calc;
        let mut pair = 0usize;
        api.own_back(true);
        draw(api, &c, mode, pair);
        loop {
            let Some(e) = api.event(u32::MAX) else { continue };
            let mut changed = false;
            match e.kind {
                BUTTON => { api.own_back(false); return 0; }
                PAUSE => loop {
                    match api.event(u32::MAX).map(|e| e.kind) {
                        Some(RESUME) => { changed = true; break; }
                        Some(BUTTON) => { api.own_back(false); return 0; }
                        _ => {}
                    }
                },
                CROWN if e.delta != 0 && mode == Mode::Convert => {
                    let n = PAIRS.len();
                    pair = if e.delta > 0 { (pair + 1) % n } else { (pair + n - 1) % n };
                    changed = true;
                }
                TOUCH_DOWN => {
                    let (x, y) = (e.x, e.y);
                    if inside(x, y, KX, FY, FW, FH) { c.press(Key::Clear); changed = true; }
                    else if inside(x, y, KX + FW + FGAP, FY, FW, FH) { c.press(Key::Back); changed = true; }
                    else if inside(x, y, KX + 2 * (FW + FGAP), FY, FW, FH) {
                        mode = if mode == Mode::Calc { Mode::Convert } else { Mode::Calc };
                        c.press(Key::Clear);
                        changed = true;
                    } else {
                        'find: for (r, row) in PAD.iter().enumerate() {
                            for (k, key) in row.iter().enumerate() {
                                let bx = KX + k as i16 * (KW + KGAP);
                                let by = KY + r as i16 * (KH + KGAP);
                                if inside(x, y, bx, by, KW, KH) {
                                    let dead = mode == Mode::Convert && matches!(key, Key::Op(_) | Key::Eq);
                                    if !dead { c.press(*key); changed = true; }
                                    break 'find;
                                }
                            }
                        }
                    }
                }
                RESUME => changed = true,
                _ => {}
            }
            if changed { draw(api, &c, mode, pair); }
        }
    }
}
