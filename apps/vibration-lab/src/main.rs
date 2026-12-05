#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use cmf_wp2_app::{Api, BUTTON, TOUCH_DOWN};
    use core::fmt::Write;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BLACK: u16 = 0x0000;
    const WHITE: u16 = 0xFFFF;
    const GREEN: u16 = 0x07E0;
    const RED: u16 = 0xF800;
    const YELLOW: u16 = 0xFFE0;
    const GREY: u16 = 0x7BEF;

    struct Line {
        buf: [u8; 32],
        len: usize,
    }

    impl Line {
        fn new() -> Self {
            Self { buf: [0; 32], len: 0 }
        }

        fn as_str(&self) -> &str {
            core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
        }
    }

    impl Write for Line {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let n = s.len().min(32 - self.len);
            self.buf[self.len..self.len + n]
                .copy_from_slice(&s.as_bytes()[..n]);
            self.len += n;
            Ok(())
        }
    }

    fn draw(api: &Api, score: u32, player_y: i16, obstacle_x: i16) {
        let w = api.width as i16;
        let h = api.height as i16;
        let ground = h - 65;
        let player_x = w / 5;

        api.rect(0, 0, api.width, api.height, BLACK);

        let mut line = Line::new();
        let _ = write!(line, "SCORE: {}", score);
        api.text(12, 25, line.as_str(), YELLOW);

        api.text(w / 2 - 45, 55, "TAP TO JUMP", WHITE);
        api.rect(0, ground, api.width, 4, WHITE);

        api.rect(player_x, player_y, 28, 28, GREEN);
        api.rect(player_x + 18, player_y + 5, 6, 6, YELLOW);

        api.rect(obstacle_x, ground - 32, 24, 32, RED);

        api.text(12, h - 35, "JUMP!", GREY);
        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let w = api.width as i16;
        let h = api.height as i16;

        let ground = h - 93;
        let player_x = w / 5;

        let mut score: u32 = 0;
        let mut obstacle_x = w + 20;
        let mut jump_start: Option<u32> = None;
        let mut game_over = false;

        loop {
            let now = api.now();

            if game_over {
                api.rect(0, 0, api.width, api.height, BLACK);
                api.text(w / 2 - 65, h / 2 - 45, "GAME OVER", RED);

                let mut line = Line::new();
                let _ = write!(line, "SCORE: {}", score);
                api.text(w / 2 - 45, h / 2, line.as_str(), YELLOW);

                api.text(w / 2 - 75, h / 2 + 55, "TAP TO RESTART", WHITE);
                api.show();

                if let Some(event) = api.event(100) {
                    if event.kind == BUTTON {
                        return 0;
                    }
                    if event.kind == TOUCH_DOWN {
                        score = 0;
                        obstacle_x = w + 20;
                        jump_start = None;
                        game_over = false;
                    }
                }
                continue;
            }

            if let Some(event) = api.event(40) {
                if event.kind == BUTTON {
                    return 0;
                }

                if event.kind == TOUCH_DOWN {
                    if jump_start.is_none() {
                        jump_start = Some(now);
                    }
                }
            }

            let jumping = match jump_start {
                Some(start) => {
                    let elapsed = now.wrapping_sub(start);
                    if elapsed >= 650 {
                        jump_start = None;
                        false
                    } else {
                        true
                    }
                }
                None => false,
            };

            let player_y = if jumping {
                let elapsed = now.wrapping_sub(jump_start.unwrap());
                let progress = elapsed as i32;
                let height = if progress < 325 {
                    progress * 75 / 325
                } else {
                    (650 - progress) * 75 / 325
                };
                ground - 28 - height as i16
            } else {
                ground - 28
            };

            let speed = (4 + score as i16 / 5).min(12);
            obstacle_x -= speed;

            if obstacle_x < -25 {
                obstacle_x = w + 20;
                score += 1;
            }

            let collision_x =
                obstacle_x < player_x + 28 && obstacle_x + 24 > player_x;

            let collision_y =
                player_y + 28 > ground - 32;

            if collision_x && collision_y {
                game_over = true;
            }

            draw(api, score, player_y, obstacle_x);
        }
    }
}

