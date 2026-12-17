#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod card;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod qr;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::card::{self, BLOB, Card};
    use crate::view;
    use cmf_wp2_app::{Api, BUTTON, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Time to find the scanner at the register.
    const AWAKE_MS: u32 = 30_000;
    /// Time to sign in on the phone.
    const WAITING_MS: u32 = 120_000;

    struct App {
        api: &'static Api,
        card: Option<Card>,
        drawn: u32,
        awake: bool,
    }

    impl App {
        // every drawing holds the screen on for a while
        fn draw(&mut self) {
            let mut s = self.api;
            match &self.card {
                None => view::nobody(&mut s),
                Some(card) => view::card(&mut s, card),
            }
            self.api.show();
            self.drawn = self.api.now();
            self.awake = true;
            self.api.keep_screen_on(true);
        }

        fn rest(&mut self) {
            self.awake = false;
            self.api.keep_screen_on(false);
        }

        fn hello(&self) {
            self.api.send(card::hello(self.card.as_ref()));
        }

        fn left(&self) -> u32 {
            let most = if self.card.is_some() { AWAKE_MS } else { WAITING_MS };
            most.saturating_sub(self.api.now().wrapping_sub(self.drawn))
        }

        fn message(&mut self, m: &[u8]) -> bool {
            let before = self.card;
            if let Some(answer) = card::take(&mut self.card, m) {
                self.api.send(answer);
            }
            let changed = self.card != before;
            if changed {
                self.api.save(card::save(self.card.as_ref(), &mut [0; BLOB]));
            }
            changed
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; BLOB];
        let n = api.load(&mut blob);
        let card = usize::try_from(n).ok().and_then(|n| card::load(blob.get(..n)?));
        let mut app = App { api, card, drawn: 0, awake: false };
        let mut message = [0u8; MSG_MAX];
        app.draw();
        app.hello();
        let mut paused = false;
        loop {
            let mut wait = u32::MAX;
            if app.awake {
                wait = app.left();
                if wait == 0 {
                    app.rest();
                    wait = u32::MAX;
                }
            }
            let event = api.event(wait);
            let mut redraw = false;
            while let Some(m) = api.recv(&mut message) {
                redraw |= app.message(m);
            }
            match event.map(|e| e.kind) {
                Some(BUTTON) => {
                    app.rest();
                    return 0;
                }
                Some(PAUSE) => {
                    app.rest();
                    paused = true;
                }
                Some(RESUME) => {
                    paused = false;
                    app.hello();
                    redraw = true;
                }
                _ => {}
            }
            if redraw && !paused {
                app.draw();
            }
        }
    }
}
