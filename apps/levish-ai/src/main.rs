#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

mod game;
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::game::{Game, State};
    use crate::view::frame;
    use cmf_wp2_app::{Api, BUTTON, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const FRAME_MS: u32 = 33;

    fn due(now: u32, at: u32) -> bool {
        (now.wrapping_sub(at) as i32) >= 0
    }

    fn main(api: &'static Api) -> i32 {
        let mut screen = api;

        let mut blob = [0u8; 4];
        let n = api.load(&mut blob);
        let mut best = if n >= 4 {
            u32::from_le_bytes(blob)
        } else {
            0
        };

        let mut game = Game::new();
        frame(&mut screen, &game, best);
        api.show();

        let mut next = api.now().wrapping_add(FRAME_MS);

        loop {
            if let Some(event) = api.event(FRAME_MS) {
                match event.kind {
                    BUTTON => {
                        api.keep_screen_on(false);
                        return 0;
                    }
                    PAUSE => loop {
                        match api.event(u32::MAX).map(|e| e.kind) {
                            Some(RESUME) => break,
                            Some(BUTTON) => return 0,
                            _ => {}
                        }
                    },
                    TOUCH_DOWN => {
                        if game.state == State::Over {
                            game.restart();
                        }
                        game.tap();
                        next = api.now().wrapping_add(FRAME_MS);
                        frame(&mut screen, &game, best);
                        api.show();
                    }
                    _ => {}
                }
            }

            let now = api.now();
            if due(now, next) {
                game.step();
                next = now.wrapping_add(FRAME_MS);

                if game.state == State::Over && game.score > best {
                    best = game.score;
                    api.save(&best.to_le_bytes());
                }

                frame(&mut screen, &game, best);
                api.show();
                api.keep_screen_on(game.state == State::Playing);
            }
        }
    }
}
