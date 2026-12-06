#![cfg_attr(
    any(target_os = "none", wp2_sim),
    no_main,
    cfg_attr(target_os = "none", no_std)
)]

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use cmf_wp2_app::{Api, BUTTON, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BLACK: u16 = 0x0000;
    const WHITE: u16 = 0xFFFF;
    const GREY: u16 = 0x7BEF;
    const DARK: u16 = 0x18E3;
    const GREEN: u16 = 0x07E0;
    const BLUE: u16 = 0x039F;

    const ROWS: [[char; 10]; 3] = [
        ['й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з'],
        ['ф', 'ы', 'в', 'а', 'п', 'р', 'о', 'л', 'д', 'ж'],
        ['я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю', ' '],
    ];

    struct TextBuf {
        buf: [u8; 80],
        len: usize,
    }

    impl TextBuf {
        fn new() -> Self {
            Self {
                buf: [0; 80],
                len: 0,
            }
        }

        fn clear(&mut self) {
            self.len = 0;
        }

        fn as_str(&self) -> &str {
            core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
        }

        fn push(&mut self, c: char) {
            let mut temp = [0u8; 4];
            let s = c.encode_utf8(&mut temp);
            if self.len + s.len() <= self.buf.len() {
                self.buf[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
                self.len += s.len();
            }
        }

        fn backspace(&mut self) {
            if self.len == 0 {
                return;
            }
            self.len -= 1;
            while self.len > 0 && (self.buf[self.len] & 0b1100_0000) == 0b1000_0000 {
                self.len -= 1;
            }
        }
    }

    fn background(api: &Api) {
        api.rect(0, 0, api.width, api.height, BLACK);
    }

    fn chat_screen(api: &Api, last: &TextBuf, sent: bool) {
        background(api);

        api.text(30, 35, "LEVISH AI", GREEN);
        api.text(350, 35, "ONLINE", GREEN);
        api.rect(20, 65, 426, 2, GREY);

        api.rect(20, 100, 330, 75, DARK);
        api.text(35, 115, "Привет!", WHITE);
        api.text(35, 140, "Я Levish AI.", WHITE);

        if sent {
            api.rect(100, 205, 346, 65, BLUE);
            api.text(115, 220, last.as_str(), WHITE);

            api.rect(20, 290, 380, 55, DARK);
            api.text(35, 305, "Сообщение сохранено.", WHITE);
            api.text(35, 325, "ИИ подключим дальше.", GREY);
        } else {
            api.text(30, 230, "Здесь будет наш диалог.", GREY);
        }

        api.rect(20, 375, 426, 60, DARK);
        api.text(45, 397, "Написать сообщение", WHITE);

        api.show();
    }

    fn keyboard(api: &Api, draft: &TextBuf) {
        background(api);

        api.text(30, 35, "LEVISH AI", GREEN);
        api.text(30, 75, "ТВОЁ СООБЩЕНИЕ", WHITE);

        api.rect(20, 105, 426, 65, DARK);
        api.text(30, 128, draft.as_str(), WHITE);

        for row in 0..3 {
            let y = 205 + row as i16 * 48;
            let offset = if row == 2 { 35 } else { 13 };

            for col in 0..10 {
                let c = ROWS[row][col];
                if c == ' ' {
                    continue;
                }

                let x = offset + col as i16 * 44;
                api.rect(x, y, 40, 40, DARK);

                let mut temp = [0u8; 4];
                api.text(x + 12, y + 12, c.encode_utf8(&mut temp), WHITE);
            }
        }

        api.rect(20, 355, 220, 48, DARK);
        api.text(100, 370, "ПРОБЕЛ", WHITE);

        api.rect(250, 355, 85, 48, DARK);
        api.text(265, 370, "DEL", WHITE);

        api.rect(345, 355, 101, 48, GREEN);
        api.text(360, 370, "ГОТОВО", BLACK);

        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut draft = TextBuf::new();
        let mut last = TextBuf::new();
        let mut sent = false;
        let mut typing = false;

        chat_screen(api, &last, sent);

        loop {
            let Some(event) = api.event(u32::MAX) else {
                continue;
            };

            match event.kind {
                BUTTON => return 0,

                PAUSE => continue,

                RESUME => {
                    if typing {
                        keyboard(api, &draft);
                    } else {
                        chat_screen(api, &last, sent);
                    }
                }

                TOUCH_DOWN => {
                    let x = event.x;
                    let y = event.y;

                    if !typing {
                        if y >= 355 {
                            if sent {
                                draft.clear();
                            }
                            typing = true;
                            keyboard(api, &draft);
                        }
                    } else if y >= 205 && y < 349 {
                        let row = ((y - 205) / 48) as usize;

                        if row < 3 {
                            let offset = if row == 2 { 35 } else { 13 };
                            let col = (x - offset).div_euclid(44);

                            if col >= 0 && col < 10 {
                                let c = ROWS[row][col as usize];
                                if c != ' ' {
                                    draft.push(c);
                                }
                            }
                        }

                        keyboard(api, &draft);
                    } else if y >= 355 && y < 403 {
                        if x < 245 {
                            draft.push(' ');
                        } else if x < 340 {
                            draft.backspace();
                        } else {
                            last.buf.copy_from_slice(&draft.buf);
                            last.len = draft.len;
                            sent = draft.len > 0;
                            draft.clear();
                            typing = false;
                            chat_screen(api, &last, sent);
                            continue;
                        }

                        keyboard(api, &draft);
                    }
                }

                _ => {}
            }
        }
    }
}
