pub const PROMPTS: [&str; 6] = [
    "Daily summary",
    "Motivation quote",
    "Quantum computing",
    "Science fact",
    "Desk stretches",
    "Recipe ideas",
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AppState {
    SelectPrompt,
    Waiting,
    Viewing,
}

pub struct GeminiLogic {
    pub state: AppState,
    pub selected: usize,
    pub response_len: usize,
    pub response_buf: [u8; 512],
}

impl GeminiLogic {
    pub fn new() -> Self {
        Self {
            state: AppState::SelectPrompt,
            selected: 0,
            response_len: 0,
            response_buf: [0; 512],
        }
    }

    pub fn on_crown(&mut self, delta: i16) -> bool {
        match self.state {
            AppState::SelectPrompt => {
                if delta > 0 && self.selected + 1 < PROMPTS.len() {
                    self.selected += 1;
                    true
                } else if delta < 0 && self.selected > 0 {
                    self.selected -= 1;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub fn on_touch(&mut self, _x: i16, y: i16, _width: u16, _height: u16) -> Option<&'static str> {
        match self.state {
            AppState::SelectPrompt => {
                let start_y = 90;
                let row_h = 45;
                if y >= start_y && y < start_y + (PROMPTS.len() as i16 * row_h) {
                    let idx = ((y - start_y) / row_h) as usize;
                    if idx < PROMPTS.len() {
                        self.selected = idx;
                        self.state = AppState::Waiting;
                        self.response_len = 0;
                        return Some(PROMPTS[idx]);
                    }
                }
                None
            }
            AppState::Viewing => {
                if y >= 350 {
                    self.state = AppState::SelectPrompt;
                }
                None
            }
            AppState::Waiting => None,
        }
    }

    pub fn on_recv(&mut self, chunk: &[u8]) -> bool {
        if chunk == b"[DONE]" {
            self.state = AppState::Viewing;
            return true;
        }

        let space = self.response_buf.len() - self.response_len;
        let to_copy = chunk.len().min(space);
        if to_copy > 0 {
            self.response_buf[self.response_len..self.response_len + to_copy]
                .copy_from_slice(&chunk[..to_copy]);
            self.response_len += to_copy;
            true
        } else {
            false
        }
    }

    pub fn view_text(&self) -> &str {
        core::str::from_utf8(&self.response_buf[..self.response_len]).unwrap_or("Received response")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_logic_navigation() {
        let mut logic = GeminiLogic::new();
        assert_eq!(logic.state, AppState::SelectPrompt);
        assert_eq!(logic.selected, 0);

        assert!(logic.on_crown(1));
        assert_eq!(logic.selected, 1);

        assert!(logic.on_crown(-1));
        assert_eq!(logic.selected, 0);
    }

    #[test]
    fn test_prompt_selection_and_recv() {
        let mut logic = GeminiLogic::new();
        let prompt = logic.on_touch(100, 100, 360, 360);
        assert_eq!(prompt, Some("Daily summary"));
        assert_eq!(logic.state, AppState::Waiting);

        logic.on_recv(b"Hello from Gemini");
        assert_eq!(logic.view_text(), "Hello from Gemini");

        logic.on_recv(b"[DONE]");
        assert_eq!(logic.state, AppState::Viewing);
    }
}
