use crate::game::{Game, State};
use cmf_wp2_ui::Surface;

const BG: u16 = 0x10A3;
const WALL: u16 = 0x7BEF;
const GREEN: u16 = 0x07E0;
const DARK_GREEN: u16 = 0x03A0;
const PINK: u16 = 0xF9B8;
const WHITE: u16 = 0xFFFF;
const BLACK: u16 = 0x0000;
const GREY: u16 = 0x8410;
const RED: u16 = 0xF800;
const YELLOW: u16 = 0xFFE0;

fn number(s: &mut impl Surface, x: i32, y: i32, value: u32, color: u16) {
    let mut buf = [0u8; 10];
    let mut n = value;
    let mut i = 10;
    if n == 0 {
        i -= 1;
        buf[i] = b'0';
    } else {
        while n > 0 && i > 0 {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
    }
    let text = core::str::from_utf8(&buf[i..]).unwrap_or("0");
    s.text(x, y, text, color);
}

fn pig(s: &mut impl Surface, x: i32, y: i32) {
    // Уши и тело
    s.rect(x - 12, y - 12, 8, 10, DARK_GREEN);
    s.rect(x + 5, y - 12, 8, 10, DARK_GREEN);
    s.rect(x - 14, y - 5, 28, 23, GREEN);
    s.rect(x - 17, y + 1, 34, 11, GREEN);

    // Пятачок
    s.rect(x - 7, y + 5, 14, 9, PINK);
    s.rect(x - 3, y + 8, 2, 3, BLACK);
    s.rect(x + 3, y + 8, 2, 3, BLACK);

    // Глаза
    s.rect(x - 9, y - 5, 6, 7, WHITE);
    s.rect(x + 4, y - 5, 6, 7, WHITE);
    s.rect(x - 6, y - 3, 3, 4, BLACK);
    s.rect(x + 6, y - 3, 3, 4, BLACK);

    // Строительная каска
    s.rect(x - 16, y - 14, 32, 7, GREY);
    s.rect(x - 11, y - 20, 22, 7, YELLOW);
    s.rect(x - 18, y - 9, 36, 3, GREY);
}

fn hazard(s: &mut impl Surface, y: i32, left: bool) {
    let x = if left { 28 } else { 374 };
    s.rect(x, y, 64, 25, RED);
    s.rect(x + 7, y + 5, 50, 5, 0xFCA0);
    s.rect(x + 10, y + 25, 8, 5, RED);
    s.rect(x + 43, y + 25, 8, 5, RED);
}

pub fn frame(s: &mut impl Surface, g: &Game, best: u32) {
    s.rect(0, 0, 466, 466, BG);

    // Декоративные точки
    for i in 0..8 {
        let x = 70 + (i * 47) % 330;
        let y = (i * 71 + 25) % 440;
        s.rect(x, y, 3, 3, 0x39E7);
    }

    // Стены
    s.rect(17, 0, 13, 466, WALL);
    s.rect(436, 0, 13, 466, WALL);
    s.rect(30, 0, 3, 466, 0x39E7);
    s.rect(433, 0, 3, 466, 0x39E7);

    // Препятствия, которые появляются по мере подъёма
    let first = g.camera / 360 - 1;
    let last = (g.camera + 466) / 360 + 1;
    for level in first..=last {
        let world_y = level * 360 + 180;
        let screen_y = world_y - g.camera;
        if screen_y > -35 && screen_y < 466 {
            hazard(s, screen_y, level % 2 == 0);
        }
    }

    // Игрок
    pig(s, g.x / 256, g.y / 256);

    // Счёт
    s.text(34, 22, "LEVISH WALL JUMP", WHITE);
    s.text(34, 48, "HEIGHT", 0xBDF7);
    number(s, 112, 48, g.score, YELLOW);
    s.text(340, 22, "BEST", 0xBDF7);
    number(s, 340, 44, best, WHITE);

    if g.state == State::Ready {
        s.rect(52, 150, 362, 130, 0x2127);
        s.text(112, 175, "WALL JUMP!", YELLOW);
        s.text(92, 210, "TAP TO START", WHITE);
        s.text(77, 245, "TAP AGAIN IN AIR", 0xBDF7);
    } else if g.state == State::Over {
        s.rect(52, 145, 362, 165, 0x2127);
        s.rect(53, 146, 360, 3, RED);
        s.text(155, 172, "GAME OVER", RED);
        s.text(125, 210, "YOUR HEIGHT:", WHITE);
        number(s, 270, 210, g.score, YELLOW);
        s.text(130, 250, "TAP TO RETRY", WHITE);
    }
}
