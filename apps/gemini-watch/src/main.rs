#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod logic;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::logic::{AppState, GeminiLogic, PROMPTS};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BG: u16 = 0x0000;
    const WHITE: u16 = 0xFFFF;
    const GREY: u16 = 0x39E7;
    const DARK: u16 = 0x2124;
    const ACCENT: u16 = 0xFD20;
    const BLUE: u16 = 0x4E82;

    fn draw(api: &Api, logic: &GeminiLogic) {
        api.rect(0, 0, api.width, api.height, BG);
        match logic.state {
            AppState::SelectPrompt => {
                api.text(api.width as i16 / 2 - 40, 40, "Gemini AI", ACCENT);
                for (i, prompt) in PROMPTS.iter().enumerate() {
                    let y = 90 + (i as i16 * 45);
                    let is_sel = i == logic.selected;
                    let color = if is_sel { ACCENT } else { WHITE };
                    let bg_color = if is_sel { DARK } else { BG };
                    api.rect(20, y - 4, api.width - 40, 38, bg_color);
                    api.text(30, y + 4, prompt, color);
                }
            }
            AppState::Waiting => {
                api.text(api.width as i16 / 2 - 60, 160, "Querying Gemini...", BLUE);
                api.text(api.width as i16 / 2 - 80, 210, "Waiting for BLE bridge", GREY);
            }
            AppState::Viewing => {
                api.rect(0, 0, api.width, 50, DARK);
                api.text(api.width as i16 / 2 - 30, 16, "Answer", ACCENT);
                let text = logic.view_text();
                api.text(30, 80, text, WHITE);
                api.rect(30, 360, api.width - 60, 40, DARK);
                api.text(api.width as i16 / 2 - 20, 372, "BACK", ACCENT);
            }
        }
        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut logic = GeminiLogic::new();
        draw(api, &logic);

        loop {
            let Some(event) = api.event(u32::MAX) else { continue };
            match event.kind {
                BUTTON => return 0,
                CROWN => {
                    if logic.on_crown(event.delta) {
                        draw(api, &logic);
                    }
                }
                TOUCH_DOWN => {
                    if let Some(to_send) = logic.on_touch(event.x, event.y, api.width, api.height) {
                        let _ = api.send(to_send.as_bytes());
                    }
                    draw(api, &logic);
                }
                MESSAGE => {
                    let mut rx = [0u8; MSG_MAX];
                    while let Some(msg) = api.recv(&mut rx) {
                        if logic.on_recv(msg) {
                            draw(api, &logic);
                        }
                    }
                }
                RESUME => draw(api, &logic),
                PAUSE => {}
                _ => {}
            }
        }
    }
}
