#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod physics;
mod settings;
mod shake;

use cmf_wp2_app::{Api, BUTTON, CROWN, MOTION, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP};
use physics::{DieKind, Rng};
use settings::Settings;
use shake::ShakeDetector;

const W: i16 = 466;
const H: i16 = 466;

const BG: u16 = 0x10A2;
const CARD: u16 = 0x2104;
const ACCENT: u16 = 0xFCE3;
const DIM: u16 = 0x8410;
const HINT: u16 = 0x6B4D;

const CHAR_W: i16 = 13;

const MAX_DICE: usize = 8;
const KINDS: [DieKind; 6] = [
    DieKind::D4,
    DieKind::D6,
    DieKind::D8,
    DieKind::D12,
    DieKind::D20,
    DieKind::D100,
];

const CHIP_W: i16 = 100;
const CHIP_GAP: i16 = 16;
const CHIP_X0: i16 = (W - (3 * CHIP_W + 2 * CHIP_GAP)) / 2;
const ROW1_Y: i16 = 70;
const ROW2_Y: i16 = 164;
const ICON_R: i16 = 26;
const CHIP_FILL: u16 = 0x5AEB;
const CHIP_INK: u16 = 0xE71C;

const KIND_COLORS: [u16; 6] = [0xF800, 0xFCE3, 0x07FF, 0x07EA, 0xA1DF, 0xFFFF];

const CRIT: u16 = 0x07E0;
const FAIL: u16 = 0xF800;
const RESULT_TOP: i16 = 254;

// Прокрутка цифр: старт частый, к концу интервал растёт — колесо «останавливается».
// Полутакт: вспышка вибро на смене цифр, затем пауза; интервал растёт на каждом шаге.
const ROLL_STEPS: u16 = 12;
const ROLL_HALF_FIRST: u16 = 16;
const ROLL_HALF_MAX: u16 = 130;

/// Период сэмплов акселерометра из `Api::motion()`: 25 Гц.
const MOTION_SAMPLE_MS: u32 = 40;

fn darken(c: u16) -> u16 {
    let r = (c >> 11) & 0x1F;
    let g = (c >> 5) & 0x3F;
    let b = c & 0x1F;
    (((r * 3) / 4) << 11) | (((g * 3) / 4) << 5) | ((b * 3) / 4)
}

const TAP_MS: u32 = 500;
const LONG_MS: u32 = 1000;

const SEG_A: u8 = 1 << 0;
const SEG_B: u8 = 1 << 1;
const SEG_C: u8 = 1 << 2;
const SEG_D: u8 = 1 << 3;
const SEG_E: u8 = 1 << 4;
const SEG_F: u8 = 1 << 5;
const SEG_G: u8 = 1 << 6;

fn segments(digit: u8) -> u8 {
    match digit {
        0 => SEG_A | SEG_B | SEG_C | SEG_D | SEG_E | SEG_F,
        1 => SEG_B | SEG_C,
        2 => SEG_A | SEG_B | SEG_G | SEG_E | SEG_D,
        3 => SEG_A | SEG_B | SEG_G | SEG_C | SEG_D,
        4 => SEG_F | SEG_G | SEG_B | SEG_C,
        5 => SEG_A | SEG_F | SEG_G | SEG_C | SEG_D,
        6 => SEG_A | SEG_F | SEG_G | SEG_E | SEG_C | SEG_D,
        7 => SEG_A | SEG_B | SEG_C,
        8 => SEG_A | SEG_B | SEG_C | SEG_D | SEG_E | SEG_F | SEG_G,
        9 => SEG_A | SEG_B | SEG_C | SEG_D | SEG_F | SEG_G,
        _ => 0,
    }
}

fn digit(api: &Api, x: i16, y: i16, w: i16, h: i16, t: i16, value: u8, color: u16) {
    let mask = segments(value);
    let half = h / 2;
    let on = |bit: u8| mask & bit != 0;
    let span = (w - 2 * t + 4) as u16;
    let th = t as u16;
    let vspan = (half - t + 4) as u16;
    if on(SEG_A) {
        api.rect(x + t - 2, y, span, th, color);
    }
    if on(SEG_B) {
        api.rect(x + w - t, y + t - 2, th, vspan, color);
    }
    if on(SEG_C) {
        api.rect(x + w - t, y + half - 2, th, vspan, color);
    }
    if on(SEG_D) {
        api.rect(x + t - 2, y + h - t, span, th, color);
    }
    if on(SEG_E) {
        api.rect(x, y + half - 2, th, vspan, color);
    }
    if on(SEG_F) {
        api.rect(x, y + t - 2, th, vspan, color);
    }
    if on(SEG_G) {
        api.rect(x + t - 2, y + half - t / 2, span, th, color);
    }
}

fn number(api: &Api, cx: i16, cy: i16, value: u32, w: i16, h: i16, t: i16, gap: i16, color: u16) {
    let mut digits = [0u8; 4];
    let mut count = 0;
    let mut n = value;
    if n == 0 {
        digits[0] = 0;
        count = 1;
    }
    while n > 0 && count < 4 {
        digits[count] = (n % 10) as u8;
        n /= 10;
        count += 1;
    }
    let total = count as i16 * w + (count as i16 - 1) * gap;
    let mut x = cx - total / 2;
    let y = cy - h / 2;
    for i in 0..count {
        digit(api, x, y, w, h, t, digits[count - 1 - i], color);
        x += w + gap;
    }
}

fn push_u32(buf: &mut [u8], pos: &mut usize, mut n: u32) {
    let mut tmp = [0u8; 10];
    let mut i = 0;
    if n == 0 {
        tmp[0] = b'0';
        i = 1;
    }
    while n > 0 {
        tmp[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        buf[*pos] = tmp[i];
        *pos += 1;
    }
}

fn text_centered(api: &Api, y: i16, s: &str, color: u16) {
    let w = s.len() as i16 * CHAR_W;
    api.text((W - w) / 2, y, s, color);
}

fn circle_half(dy: i16, r: i16) -> i16 {
    let mut h = r;
    while h > 0 && h * h + dy * dy > r * r {
        h -= 1;
    }
    h
}

fn shape_half(kind: usize, dy: i16, r: i16) -> i16 {
    if dy.abs() > r {
        return 0;
    }
    match kind {
        0 => (dy + r) / 2,
        1 => r - 2,
        2 => r - dy.abs(),
        3 => {
            if dy < -r / 2 {
                (dy + r) * r / (r / 2)
            } else {
                r - (dy + r / 2) * 10 / (3 * r / 2)
            }
        }
        4 => {
            if dy < -r / 2 {
                (dy + r) * 2
            } else if dy > r / 2 {
                (r - dy) * 2
            } else {
                r
            }
        }
        _ => circle_half(dy, r),
    }
}

fn count_of(pool: &[DieKind], kind: DieKind) -> u32 {
    let mut n = 0;
    for k in pool {
        if *k == kind {
            n += 1;
        }
    }
    n
}

fn draw_chips(api: &Api, pool: &[DieKind], active: usize) {
    for (i, kind) in KINDS.iter().enumerate() {
        let col = (i % 3) as i16;
        let row = (i / 3) as i16;
        let top = if row == 0 { ROW1_Y } else { ROW2_Y };
        let cx = CHIP_X0 + col * (CHIP_W + CHIP_GAP) + CHIP_W / 2;
        let icon_cy = top + ICON_R;
        let is_active = i == active;
        let base = KIND_COLORS[i];
        let fill = if is_active { base } else { darken(base) };

        let mut dy = -ICON_R;
        while dy <= ICON_R {
            let h = shape_half(i, dy, ICON_R);
            if h > 0 {
                api.rect(cx - h, icon_cy + dy, (2 * h) as u16, 2, fill);
            }
            dy += 2;
        }

        let label = kind.label();
        api.text(
            cx - label.len() as i16 * CHAR_W / 2,
            icon_cy + ICON_R + 7,
            label,
            base,
        );

        let n = count_of(pool, *kind).min(6) as i16;
        if n > 0 {
            let total = n * 10 - 4;
            let mut x = cx - total / 2;
            for _ in 0..n {
                api.rect(x, icon_cy + ICON_R + 29, 7, 7, ACCENT);
                x += 10;
            }
        }
    }
}

fn draw_result(
    api: &Api,
    pool: &[DieKind],
    results: &[u32],
    sum: u32,
    rolling: bool,
    shake: i16,
    hints: bool,
) {
    api.rect(0, RESULT_TOP, W as u16, (H - RESULT_TOP) as u16, BG);

    let mut crit = false;
    let mut fumble = false;
    for (i, v) in results.iter().enumerate() {
        if pool.get(i).map(|k| k.sides()) == Some(*v) {
            crit = true;
        }
        if *v == 1 {
            fumble = true;
        }
    }

    let color = if rolling {
        DIM
    } else if crit {
        CRIT
    } else if fumble {
        FAIL
    } else {
        ACCENT
    };
    number(api, W / 2 + shake, 302, sum, 52, 88, 10, 12, color);

    if !results.is_empty() {
        let mut buf = [0u8; 64];
        let mut pos = 0;
        if results.len() == 1 {
            let label = pool[0].label().as_bytes();
            buf[..label.len()].copy_from_slice(label);
            pos = label.len();
            buf[pos] = b' ';
            pos += 1;
            push_u32(&mut buf, &mut pos, results[0]);
        } else {
            for (i, v) in results.iter().enumerate() {
                if i > 0 {
                    buf[pos] = b'+';
                    pos += 1;
                }
                push_u32(&mut buf, &mut pos, *v);
            }
            buf[pos] = b'=';
            pos += 1;
            push_u32(&mut buf, &mut pos, sum);
        }
        let s = core::str::from_utf8(&buf[..pos]).unwrap_or("?");
        text_centered(api, 356, s, if rolling { DIM } else { ACCENT });
    }

    if hints {
        text_centered(api, 372, "tap / shake / crown", HINT);
        text_centered(api, 390, "hold chip: remove", HINT);
        text_centered(api, 408, "hold: settings", HINT);
    } else if !rolling {
        let mut y = 372;
        if crit {
            text_centered(api, y, "CRIT SUCCESS", CRIT);
            y += 20;
        }
        if fumble {
            text_centered(api, y, "CRIT FAIL", FAIL);
        }
    }

    api.show();
}

fn draw(
    api: &Api,
    pool: &[DieKind],
    active: usize,
    results: &[u32],
    sum: u32,
    rolling: bool,
    shake: i16,
    hints: bool,
) {
    api.rect(0, 0, W as u16, H as u16, BG);
    draw_chips(api, pool, active);
    draw_result(api, pool, results, sum, rolling, shake, hints);
}

fn chip_at(x: i16, y: i16) -> i32 {
    let mut chip = -1i32;
    for i in 0..KINDS.len() {
        let col = (i % 3) as i16;
        let row = (i / 3) as i16;
        let top = if row == 0 { ROW1_Y } else { ROW2_Y };
        let x0 = CHIP_X0 + col * (CHIP_W + CHIP_GAP);
        if x >= x0 && x <= x0 + CHIP_W && y >= top - 10 && y <= top + ICON_R * 2 + 36 {
            chip = i as i32;
        }
    }
    chip
}

// ---- Экран настроек ----
const SROW_X: i16 = 83;
const SROW_W: i16 = 300;
const SROW_H: i16 = 42;
const SROW_Y0: i16 = 108;
const SROW_STEP: i16 = 54;
const SLIDER_Y: i16 = 326;
const SLIDER_H: i16 = 8;
const BACK_X: i16 = 168;
const BACK_Y: i16 = 378;
const BACK_W: i16 = 130;
const BACK_H: i16 = 40;
const OFF_FILL: u16 = 0x18C3;

fn settings_row_at(x: i16, y: i16) -> i32 {
    if x < SROW_X || x > SROW_X + SROW_W {
        return -1;
    }
    for i in 0..4i16 {
        let top = SROW_Y0 + i * SROW_STEP;
        if y >= top && y <= top + SROW_H {
            return i as i32;
        }
    }
    -1
}

fn slider_hit(x: i16, y: i16) -> bool {
    let track_x = SROW_X + 10;
    let track_w = SROW_W - 20;
    x >= track_x && x <= track_x + track_w && y >= SLIDER_Y - 12 && y <= SLIDER_Y + SLIDER_H + 12
}

fn back_hit(x: i16, y: i16) -> bool {
    x >= BACK_X && x <= BACK_X + BACK_W && y >= BACK_Y && y <= BACK_Y + BACK_H
}

fn draw_toggle_row(api: &Api, idx: i16, label: &str, on: bool, available: bool) {
    let top = SROW_Y0 + idx * SROW_STEP;
    api.rect(SROW_X, top, SROW_W as u16, SROW_H as u16, if on { CARD } else { OFF_FILL });
    api.text(
        SROW_X + 18,
        top + 13,
        label,
        if available && on { 0xFFFF } else { DIM },
    );
    let val = if !available {
        "N/A"
    } else if on {
        "ON"
    } else {
        "OFF"
    };
    let vw = val.len() as i16 * CHAR_W;
    let vcol = if !available {
        HINT
    } else if on {
        ACCENT
    } else {
        DIM
    };
    api.text(SROW_X + SROW_W - 18 - vw, top + 13, val, vcol);
}

fn draw_settings(api: &Api, s: &Settings, motion_ok: bool) {
    api.rect(0, 0, W as u16, H as u16, BG);
    text_centered(api, 62, "SETTINGS", ACCENT);
    draw_toggle_row(api, 0, "TAP", s.tap, true);
    draw_toggle_row(api, 1, "CROWN", s.crown, true);
    draw_toggle_row(api, 2, "SHAKE", s.shake, motion_ok);

    let top = SROW_Y0 + 3 * SROW_STEP;
    api.rect(SROW_X, top, SROW_W as u16, SROW_H as u16, CARD);
    api.text(SROW_X + 18, top + 13, "THRESHOLD", 0xFFFF);
    let mut vbuf = [0u8; 12];
    let mut pos = 0;
    push_u32(&mut vbuf, &mut pos, s.threshold_mg as u32);
    vbuf[pos] = b' ';
    pos += 1;
    vbuf[pos] = b'm';
    pos += 1;
    vbuf[pos] = b'g';
    pos += 1;
    let vs = core::str::from_utf8(&vbuf[..pos]).unwrap_or("?");
    let vw = vs.len() as i16 * CHAR_W;
    api.text(SROW_X + SROW_W - 18 - vw, top + 13, vs, ACCENT);

    let track_x = SROW_X + 10;
    let track_w = SROW_W - 20;
    api.rect(track_x, SLIDER_Y, track_w as u16, SLIDER_H as u16, OFF_FILL);
    let span = settings::MAX_THRESHOLD_MG - settings::MIN_THRESHOLD_MG;
    let off = (s.threshold_mg - settings::MIN_THRESHOLD_MG).clamp(0, span);
    let fill = (track_w as i32 * off / span) as i16;
    if fill > 0 {
        api.rect(track_x, SLIDER_Y, fill as u16, SLIDER_H as u16, ACCENT);
    }

    text_centered(api, 344, "crown / slider: threshold", HINT);
    api.rect(BACK_X, BACK_Y, BACK_W as u16, BACK_H as u16, CARD);
    text_centered(api, BACK_Y + 12, "BACK", 0xFFFF);
    api.show();
}

fn save_state(api: &Api, pool: &[DieKind], s: &Settings) {
    let n = pool.len().min(MAX_DICE);
    let mut buf = [0u8; MAX_DICE + 4];
    buf[0] = n as u8;
    for i in 0..n {
        buf[i + 1] = pool[i] as u8;
    }
    buf[n + 1] = s.flags();
    let thr = s.threshold_mg as u16;
    buf[n + 2..n + 4].copy_from_slice(&thr.to_le_bytes());
    let _ = api.save(&buf[..n + 4]);
}

#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::entry!(app_main);
#[cfg(any(target_os = "none", wp2_sim))]
cmf_wp2_app::app_icon!();

fn app_main(api: &cmf_wp2_app::Api) -> i32 {
    api.keep_screen_on(true);
    api.own_back(true);
    let motion_ok = api.accelerometer(true) == 0;

    let mut settings = Settings::defaults(shake::SHAKE_MG);

    let mut pool = [DieKind::D20; MAX_DICE];
    let mut len = 1usize;
    let mut active = 4usize;

    let mut stored = [0u8; MAX_DICE + 4];
    let got = api.load(&mut stored) as usize;
    if got >= 2 {
        let n = stored[0] as usize;
        if n >= 1 && n <= MAX_DICE && got >= n + 1 {
            for i in 0..n {
                pool[i] = DieKind::from_u8(stored[i + 1]);
            }
            len = n;
            if got >= n + 4 {
                settings.apply_flags(stored[n + 1]);
                let thr = u16::from_le_bytes([stored[n + 2], stored[n + 3]]) as i32;
                settings.set_threshold(thr);
            }
        }
    }
    if motion_ok && !settings.shake {
        let _ = api.accelerometer(false);
    }
    let mut shaken = ShakeDetector::new(settings.threshold_mg);

    let mut rng = Rng::new(0x5EED_D1CE);
    let mut results = [0u32; MAX_DICE];
    let mut sum = 0u32;
    for i in 0..len {
        results[i] = rng.roll(pool[i]);
        sum += results[i];
    }

    let mut rolling = false;
    let mut roll_step: u16 = 0;
    let mut roll_half: u16 = ROLL_HALF_FIRST;
    let mut roll_pulse: bool = true;
    let mut shake: i16 = 0;
    let mut hints = true;
    let mut setup = false;

    let mut down_at: u32 = 0;
    let mut down_x: i16 = 0;
    let mut down_y: i16 = 0;
    let mut down_chip: i32 = -1;
    let mut hold_fired = false;
    let mut holding = false;

    draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);

    loop {
        let timeout: u32 = if setup {
            250
        } else if rolling {
            roll_half as u32
        } else if holding {
            50
        } else {
            250
        };
        match api.event(timeout) {
            None => {
                if !setup && holding && !hold_fired && !rolling {
                    if api.now().wrapping_sub(down_at) >= LONG_MS {
                        if down_chip >= 0 {
                            hold_fired = true;
                            let idx = down_chip as usize;
                            active = idx;
                            let kind = KINDS[idx];
                            if let Some(pos) = pool[..len].iter().position(|k| *k == kind) {
                                for i in pos..len - 1 {
                                    pool[i] = pool[i + 1];
                                }
                                len -= 1;
                                let _ = api.vibrate(140, 50);
                                let _ = api.vibrate(0, 0);
                            }
                            let mut total = 0u32;
                            for i in 0..len {
                                results[i] = rng.roll(pool[i]);
                                total += results[i];
                            }
                            sum = total;
                            draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);
                        } else {
                            hold_fired = true;
                            holding = false;
                            setup = true;
                            shaken.reset();
                            draw_settings(api, &settings, motion_ok);
                        }
                    }
                }
                if rolling && !setup {
                    if !roll_pulse {
                        // пауза между вспышками: тишина, чтобы к концу вибро шло отдельными толчками
                        let _ = api.vibrate(0, 0);
                        roll_pulse = true;
                    } else if roll_step < ROLL_STEPS {
                        roll_step += 1;
                        let mut total = 0;
                        for i in 0..len {
                            results[i] = rng.roll(pool[i]);
                            total += results[i];
                        }
                        sum = total;
                        shake = if roll_step % 2 == 0 { 4 } else { -4 };
                        draw_result(api, &pool[..len], &results[..len], sum, true, shake, hints);
                        // вибро в такт смене цифр: к концу реже и мягче
                        // вибро в такт смене цифр: к концу тише и ниже
                        // отдача как у стартового толчка: сила не затухает, меняется только ритм
                        let _ = api.vibrate(320, 90);
                        // интервал между цифрами растёт, но не больше ROLL_HALF_MAX
                        roll_half = ((roll_half as u32 * 125 / 100).min(ROLL_HALF_MAX as u32)) as u16;
                        roll_pulse = false;
                    } else {
                        rolling = false;
                        roll_step = 0;
                        roll_half = ROLL_HALF_FIRST;
                        roll_pulse = true;
                        shake = 0;
                        let mut total = 0;
                        for i in 0..len {
                            results[i] = rng.roll(pool[i]);
                            total += results[i];
                        }
                        sum = total;
                        let crit = (0..len).any(|i| results[i] == pool[i].sides());
                        let fumble = (0..len).any(|i| results[i] == 1);
                        if crit {
                            let _ = api.vibrate(520, 150);
                        } else if fumble {
                            let _ = api.vibrate(620, 45);
                        }
                        let _ = api.vibrate(0, 0);
                        draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);
                    }
                }
            }
            Some(e) => match e.kind {
                BUTTON => {
                    if setup {
                        setup = false;
                        save_state(api, &pool[..len], &settings);
                        draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);
                    } else {
                        save_state(api, &pool[..len], &settings);
                        let _ = api.accelerometer(false);
                        return 0;
                    }
                }
                PAUSE => {
                    let _ = api.vibrate(0, 0);
                    if rolling {
                        rolling = false;
                        roll_step = 0;
                        roll_half = ROLL_HALF_FIRST;
                        roll_pulse = true;
                        shake = 0;
                        let mut total = 0u32;
                        for i in 0..len {
                            results[i] = rng.roll(pool[i]);
                            total += results[i];
                        }
                        sum = total;
                    }
                    shaken.reset();
                    loop {
                        match api.event(u32::MAX).map(|e| e.kind) {
                            Some(RESUME) => break,
                            Some(BUTTON) => {
                                save_state(api, &pool[..len], &settings);
                                let _ = api.accelerometer(false);
                                return 0;
                            }
                            _ => {}
                        }
                    }
                    if setup {
                        draw_settings(api, &settings, motion_ok);
                    } else {
                        draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);
                    }
                }
                CROWN => {
                    if setup {
                        if e.delta != 0 {
                            settings.adjust_threshold(e.delta as i32);
                            shaken.set_threshold_mg(settings.threshold_mg);
                            save_state(api, &pool[..len], &settings);
                            let _ = api.vibrate(120, 70);
                            let _ = api.vibrate(0, 0);
                            draw_settings(api, &settings, motion_ok);
                        }
                    } else if settings.crown && !rolling && e.delta != 0 {
                        rolling = true;
                        roll_step = 0;
                        roll_half = ROLL_HALF_FIRST;
                        roll_pulse = true;
                        shake = 0;
                        hints = false;
                        shaken.reset();
                        let _ = api.vibrate(320, 90);
                    }
                }
                MOTION => {
                    if !setup && motion_ok && settings.shake && !rolling && !holding {
                        if let Some(m) = api.motion() {
                            let n = m.samples().len();
                            for (i, s) in m.samples().iter().enumerate() {
                                let ms = m
                                    .ms
                                    .wrapping_sub((n - 1 - i) as u32 * MOTION_SAMPLE_MS);
                                if shaken.feed(ms, s.accel[0], s.accel[1], s.accel[2]) {
                                    rolling = true;
                                    roll_step = 0;
                                    roll_half = ROLL_HALF_FIRST;
                                    roll_pulse = true;
                                    shake = 0;
                                    hints = false;
                                    let _ = api.vibrate(320, 90);
                                    break;
                                }
                            }
                        }
                    }
                }
                TOUCH_DOWN => {
                    if !holding {
                        down_at = api.now();
                        down_x = e.x;
                        down_y = e.y;
                        down_chip = if setup { -1 } else { chip_at(e.x, e.y) };
                        hold_fired = false;
                        holding = true;
                    }
                }
                TOUCH_UP => {
                    if !holding {
                        continue;
                    }
                    holding = false;
                    if hold_fired {
                        hold_fired = false;
                        continue;
                    }
                    let dt = api.now().wrapping_sub(down_at);

                    if setup {
                        if back_hit(down_x, down_y) {
                            setup = false;
                            save_state(api, &pool[..len], &settings);
                            draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);
                            continue;
                        }
                        if slider_hit(down_x, down_y) {
                            let track_x = SROW_X + 10;
                            let track_w = SROW_W - 20;
                            let span = settings::MAX_THRESHOLD_MG - settings::MIN_THRESHOLD_MG;
                            let off = (down_x - track_x).clamp(0, track_w) as i32;
                            let raw = settings::MIN_THRESHOLD_MG + off * span / track_w as i32;
                            let step = settings::THRESHOLD_STEP_MG;
                            let stepped = (raw + step / 2) / step * step;
                            settings.set_threshold(stepped);
                            shaken.set_threshold_mg(settings.threshold_mg);
                            save_state(api, &pool[..len], &settings);
                            draw_settings(api, &settings, motion_ok);
                            continue;
                        }
                        let row = settings_row_at(down_x, down_y);
                        if row >= 0 {
                            match row {
                                0 => settings.tap = !settings.tap,
                                1 => settings.crown = !settings.crown,
                                2 => {
                                    if motion_ok {
                                        settings.shake = !settings.shake;
                                        let _ = api.accelerometer(settings.shake);
                                        shaken.reset();
                                    }
                                }
                                _ => continue,
                            }
                            save_state(api, &pool[..len], &settings);
                            let _ = api.vibrate(160, 70);
                            let _ = api.vibrate(0, 0);
                            draw_settings(api, &settings, motion_ok);
                        }
                        continue;
                    }

                    if down_chip >= 0 {
                        let idx = down_chip as usize;
                        active = idx;
                        let kind = KINDS[idx];
                        if dt >= TAP_MS {
                            if let Some(pos) = pool[..len].iter().position(|k| *k == kind) {
                                for i in pos..len - 1 {
                                    pool[i] = pool[i + 1];
                                }
                                len -= 1;
                                let _ = api.vibrate(140, 50);
                                let _ = api.vibrate(0, 0);
                            }
                        } else if len < MAX_DICE {
                            pool[len] = kind;
                            len += 1;
                            let _ = api.vibrate(220, 70);
                            let _ = api.vibrate(0, 0);
                        }
                        let mut total = 0u32;
                        for i in 0..len {
                            results[i] = rng.roll(pool[i]);
                            total += results[i];
                        }
                        sum = total;
                        draw(api, &pool[..len], active, &results[..len], sum, false, 0, hints);
                    } else if settings.tap && dt < TAP_MS && !rolling && down_y >= RESULT_TOP {
                        rolling = true;
                        roll_step = 0;
                        roll_half = ROLL_HALF_FIRST;
                        roll_pulse = true;
                        shake = 0;
                        hints = false;
                        shaken.reset();
                        let _ = api.vibrate(320, 90);
                    }
                }
                _ => {}
            },
        }
    }
}

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}
