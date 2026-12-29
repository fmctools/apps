#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod card;
mod code128;
mod code128_table;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod layout;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod pdf417;
mod pdf417_table;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod phone;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod qr;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod scroll;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod symbol;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

// the kit's canvas pages need no LVGL glyph images
cmf_look::glyph_slots!(0);

/// The code for `card` into `sym`, and where it goes; `None` if it can't be drawn on this screen.
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
fn encode(card: &card::Card, sym: &mut symbol::Symbol, scratch: &mut symbol::Symbol) -> Option<layout::Place> {
    let ok = match card.kind {
        symbol::Kind::Qr => qr::encode(card.data(), sym, scratch),
        symbol::Kind::Code128 => code128::encode(card.data(), sym),
        symbol::Kind::Pdf417 => {
            let (cols, _) = layout::pdf417(card.data().len())?;
            pdf417::encode(card.data(), cols, sym)
        }
    };
    if ok { view::place(sym) } else { None }
}

/// After a sync: a card that can't be drawn on this screen is dropped and reported, not shown as a blank page.
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
fn check(sync: &mut phone::Sync, sym: &mut symbol::Symbol, scratch: &mut symbol::Symbol) {
    for place in 0..card::CARDS {
        if sync.wallet().at(place).is_some_and(|c| encode(c, sym, scratch).is_none()) {
            sync.refuse(place, card::Problem::Draw);
        }
    }
}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::card::{BLOB, Problem, Wallet};
    use crate::layout::Place;
    use crate::phone::{State, Step, Sync};
    use crate::scroll::Scroll;
    use crate::symbol::Symbol;
    use crate::view::{self, Page};
    use cmf_wp2_app::{
        Api, BUTTON, CROWN, Display, DisplayError, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP,
    };
    use cmf_wp2_ui::{Fb, SIZE, Surface};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Time to reach the scanner; any touch or turn starts it again.
    const AWAKE_MS: u32 = 60_000;
    /// The page dots go this long after a scroll: a wide barcode's scanner needs the white they stand on.
    const DOTS_MS: u32 = 1_500;
    /// Without cards the phone is asked again this often: the first card shows up by itself.
    const AGAIN_MS: u32 = 10_000;
    /// Between the frames of a scroll without the direct display, which paces them itself.
    const FRAME_MS: u32 = 16;
    /// After a frame the screen didn't take, and before a code is made ahead.
    const SOON_MS: u32 = 50;
    /// The phone's word that the user saved something on the settings page (the companion's docs/miniapp-rpc.md).
    const CHANGED: &[u8] = b"R1C";

    /// A card's code, made before it is on the screen: encoding takes longer than a frame of the scroll.
    struct Code {
        card: Option<usize>,
        sym: Symbol,
        place: Option<Place>,
    }

    impl Code {
        const EMPTY: Code = Code { card: None, sym: Symbol::new(), place: None };
    }

    static mut CODES: [Code; 3] = [Code::EMPTY; 3];
    static mut SCRATCH: Symbol = Symbol::new();
    static mut BUF: [u8; BLOB] = [0; BLOB];
    static mut SYNC: Sync = Sync::new();
    static mut WALLET: Wallet = Wallet::new();

    /// Where the frames go. The direct display shows whole frames; the plain screen (an older loader, the Watch 3 Pro,
    /// the simulator) is read while it is drawn, so a scroll tears there.
    enum Screen {
        Unopened,
        Direct(Display<'static>),
        Plain,
    }

    // one type for both, or the app would hold its drawing twice
    enum Ground<'a> {
        Frame(Fb<'a>),
        Screen(&'static Api),
    }

    impl Surface for Ground<'_> {
        fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
            match self {
                Ground::Frame(s) => s.rect(x, y, w, h, c),
                Ground::Screen(s) => s.rect(x, y, w, h, c),
            }
        }

        // the kit draws its own letters
        fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
    }

    // Big things live in statics: the app's stack is 8 KiB, without a guard.
    struct App {
        api: &'static Api,
        wallet: &'static mut Wallet,
        scroll: Scroll,
        /// The page shown and the ones next to it: page `i` in `codes[i % 3]`.
        codes: &'static mut [Code; 3],
        scratch: &'static mut Symbol,
        sync: &'static mut Sync,
        /// What the last finished sync couldn't read: the first place, why, how many more.
        problem: Option<(usize, Problem, usize)>,
        /// How the last sync ended, and when; `Busy` until the first has.
        ended: (State, u32),
        /// The last touch, turn or new card.
        used: u32,
        dots: bool,
        awake: bool,
        /// The time and the GPS bars stand over the page.
        bar: bool,
        /// The last frame was one on the move: the page at rest is still to be drawn.
        moved: bool,
    }

    impl App {
        fn pages(&self) -> usize {
            (self.wallet.len() + usize::from(self.problem.is_some())).max(1)
        }

        fn is_card(&self, page: usize) -> bool {
            page < self.wallet.len()
        }

        /// `false`: the screen takes no frame now.
        fn draw(&mut self, screen: &mut Screen) -> bool {
            if let Screen::Unopened = screen {
                *screen = match self.api.display() {
                    Ok(d) => Screen::Direct(d),
                    Err(DisplayError::Paused) => return false,
                    Err(_) => Screen::Plain,
                };
            }
            if let Screen::Direct(display) = screen {
                let Ok(mut frame) = display.acquire() else { return false };
                self.paint(&mut Ground::Frame(Fb::new(frame.pixels())));
                frame.present().is_ok()
            } else {
                self.paint(&mut Ground::Screen(self.api));
                self.api.show();
                true
            }
        }

        fn paint(&mut self, s: &mut Ground) {
            let now = self.api.now();
            self.moved = self.scroll.moving(now);
            let pos = self.scroll.at(now);
            let (top, off) = ((pos / SIZE) as usize, pos % SIZE);
            self.page(s, top, -off);
            if off > 0 {
                self.page(s, top + 1, SIZE - off);
            }
            if self.dots {
                let near = ((pos + SIZE / 2) / SIZE) as usize;
                view::dots(s, near, self.pages(), self.is_card(near));
            }
        }

        fn page(&mut self, s: &mut Ground, i: usize, dy: i32) {
            self.encode(i);
            let page = if let Some(card) = self.wallet.get(i) {
                let code = &self.codes[i % 3];
                Page::Card(card.title(), code.place.map(|p| (&code.sym, p)))
            } else if let Some((place, why, more)) = self.problem {
                Page::Problem(place, why, more)
            } else {
                Page::Empty(self.ended.0)
            };
            view::page(s, &page, dy);
        }

        fn encode(&mut self, i: usize) {
            let code = &mut self.codes[i % 3];
            if let Some(card) = self.wallet.get(i).filter(|_| code.card != Some(i)) {
                code.place = crate::encode(card, &mut code.sym, self.scratch);
                code.card = Some(i);
            }
        }

        /// A page next to the one shown whose code isn't made yet.
        fn missing(&self) -> Option<usize> {
            let at = self.scroll.page;
            [at + 1, at.wrapping_sub(1)].into_iter().find(|&i| self.is_card(i) && self.codes[i % 3].card != Some(i))
        }

        /// The user did something, or the pages are new: the dots show, and a card keeps the screen on again. The time
        /// stands over a black page only: it is white.
        fn wake(&mut self, now: u32) {
            self.used = now;
            self.dots = true;
            let card = self.is_card(self.scroll.page);
            if self.awake != card {
                self.awake = card;
                self.api.keep_screen_on(card);
            }
            if self.bar == card {
                self.bar = !card;
                self.api.status_bar(!card);
            }
        }

        fn rest(&mut self) {
            self.awake = false;
            self.api.keep_screen_on(false);
        }

        /// Takes the new cards; `false` if nothing changed. The page stays where it was: a value that couldn't be read
        /// adds a page after the cards.
        fn synced(&mut self) -> bool {
            // the usual sync brings what is here already: checking every card again would hold up a scroll
            let good = self.sync.problems().iter().all(|p| p.is_none());
            if good && self.problem.is_none() && *self.wallet == *self.sync.wallet() {
                self.api.send(&self.sync.report());
                return false;
            }
            // the check encodes into the first code's place
            crate::check(self.sync, &mut self.codes[0].sym, self.scratch);
            for c in self.codes.iter_mut() {
                c.card = None;
            }
            self.api.send(&self.sync.report());
            if *self.wallet != *self.sync.wallet() {
                self.wallet.clone_from(self.sync.wallet());
                let blob = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
                self.api.save(self.wallet.save(blob));
            }
            let mut bad = self.sync.problems().iter().enumerate().filter_map(|(i, p)| p.map(|p| (i, p)));
            self.problem = bad.next().map(|(i, p)| (i, p, bad.count()));
            if self.scroll.page >= self.pages() {
                self.scroll.jump(self.pages() - 1);
            }
            true
        }
    }

    fn main(api: &'static Api) -> i32 {
        let blob = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        let n = api.load(blob);
        let wallet = unsafe { &mut *core::ptr::addr_of_mut!(WALLET) };
        wallet.load(usize::try_from(n).ok().and_then(|n| blob.get(..n)).unwrap_or(&[]));
        let mut app = App {
            api,
            wallet,
            scroll: Scroll::new(),
            codes: unsafe { &mut *core::ptr::addr_of_mut!(CODES) },
            scratch: unsafe { &mut *core::ptr::addr_of_mut!(SCRATCH) },
            sync: unsafe { &mut *core::ptr::addr_of_mut!(SYNC) },
            problem: None,
            ended: (State::Busy, 0),
            used: 0,
            dots: true,
            awake: false,
            bar: true,
            moved: false,
        };
        let mut screen = Screen::Unopened;
        // an older loader without moves turns the page at the lift
        api.touch_moves(true);
        app.sync.start(api.now());
        app.wake(api.now());
        let mut message = [0u8; MSG_MAX];
        let mut paused = false;
        // a frame the screen didn't take, to draw again
        let mut held = !app.draw(&mut screen);
        loop {
            let now = api.now();
            let mut redraw = false;
            if app.sync.state != State::Busy
                && app.wallet.len() == 0
                && !paused
                && now.wrapping_sub(app.ended.1) >= AGAIN_MS
            {
                app.sync.start(now);
            }
            let was = app.sync.state;
            if let Some(q) = app.sync.due(now) {
                api.send(&q);
            }
            let moving = !paused && (app.scroll.moving(now) || app.moved);
            let mut wait = match screen {
                Screen::Direct(_) if moving => 0,
                _ if moving => FRAME_MS,
                _ => app.sync.wait(now),
            };
            let ahead = if moving || paused { None } else { app.missing() };
            if ahead.is_some() {
                wait = wait.min(SOON_MS);
            }
            if held {
                wait = SOON_MS;
            }
            if app.wallet.len() == 0 && !paused && app.sync.state != State::Busy {
                wait = wait.min(AGAIN_MS);
            }
            let idle = now.wrapping_sub(app.used);
            if app.awake {
                if idle >= AWAKE_MS {
                    app.rest();
                } else {
                    wait = wait.min(AWAKE_MS - idle);
                }
            }
            if app.dots && !moving && app.is_card(app.scroll.page) {
                if idle >= DOTS_MS {
                    app.dots = false;
                    redraw = true;
                } else {
                    wait = wait.min(DOTS_MS - idle);
                }
            }
            // a sync that has just given up, or dots that are due to go, don't wait for the next event
            let mut event = api.event(if redraw || app.sync.state != was { 0 } else { wait });
            if let (Some(i), None, false) = (ahead, event, redraw) {
                app.encode(i);
            }
            let now = api.now();
            while let Some(m) = api.recv(&mut message) {
                if m == CHANGED {
                    app.sync.start(now);
                } else if app.sync.take(m, now) == Step::Done {
                    if app.synced() {
                        if !paused {
                            app.wake(now);
                        }
                        redraw = true;
                    }
                }
            }
            if was == State::Busy && app.sync.state != State::Busy {
                app.ended = (app.sync.state, now);
                redraw = true;
            }
            // all that waits before the next frame, so that the frames don't lag behind the crown
            while let Some(e) = event {
                let pages = app.pages();
                match e.kind {
                    BUTTON => {
                        app.rest();
                        return 0;
                    }
                    PAUSE => {
                        app.rest();
                        app.scroll.jump(app.scroll.page);
                        paused = true;
                    }
                    RESUME => {
                        paused = false;
                        redraw = true;
                        app.wake(now);
                        // the phone's word doesn't reach a paused app
                        if app.sync.state != State::Busy {
                            app.sync.start(now);
                        }
                    }
                    CROWN => {
                        app.scroll.turn(i32::from(e.delta.signum()), pages, now);
                        app.wake(now);
                    }
                    TOUCH_DOWN => app.scroll.down(i32::from(e.y), now),
                    TOUCH_MOVE => {
                        if app.scroll.drag(i32::from(e.y), pages) {
                            app.wake(now);
                            redraw = true;
                        }
                    }
                    TOUCH_UP => {
                        app.scroll.up(i32::from(e.y), pages, now);
                        app.wake(now);
                        redraw = true;
                    }
                    _ => {}
                }
                event = api.event(0);
            }
            // `moving` from before the event too: the frame at rest is drawn after the last one on the move
            held = !paused && (held || redraw || moving || app.scroll.moving(now)) && !app.draw(&mut screen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_that_does_not_draw_is_reported() {
        let (mut sym, mut scratch) = (symbol::Symbol::new(), symbol::Symbol::new());
        let mut sync = phone::Sync::new();
        sync.start(0);
        // a whole sync through the companion's replies is in phone.rs; here only the check after it
        let mut ids = 0u8;
        for place in 0..card::CARDS {
            let q = loop {
                if let Some(q) = sync.due(0) {
                    break q;
                }
                ids += 1;
                assert!(ids < 50);
            };
            let value: &[u8] = match place {
                0 => b"qr|Gym|@K7Q2M9X4T1B8ZP",
                1 => &[b"code128|Long|".as_slice(), &[b'A'; 80]].concat(),
                _ => b"delete",
            };
            let total = 2u8;
            let head = [b'R', b'1', b'A', q[3], 0, 0, total, value.len() as u8, 0];
            sync.take(&head, 0);
            let body = [&[b'R', b'1', b'A', q[3], 0, 1, total][..], value].concat();
            sync.take(&body, 0);
        }
        assert_eq!(sync.state, phone::State::Done);
        check(&mut sync, &mut sym, &mut scratch);
        assert_eq!(sync.wallet().len(), 1);
        assert_eq!(sync.problems()[1], Some(card::Problem::Draw));
    }

    /// The phone checks a Code 128 card with the same limits (FMC Companion's WireKit `WalletTests`).
    #[test]
    fn code128_longest_that_draws() {
        let (mut sym, mut scratch) = (symbol::Symbol::new(), symbol::Symbol::new());
        let mut draws = |b: u8, n: usize| {
            encode(&card::Card::new(symbol::Kind::Code128, b"C", &vec![b; n]).unwrap(), &mut sym, &mut scratch).is_some()
        };
        assert!(draws(b'A', 35) && !draws(b'A', 36));
        assert!(draws(b'7', 68) && !draws(b'7', 69));
    }

    #[test]
    fn every_format_draws_at_the_longest() {
        let (mut sym, mut scratch) = (symbol::Symbol::new(), symbol::Symbol::new());
        let long = [b'7'; card::DATA];
        let qr_max = [b'q'; 425];
        assert!(encode(&card::Card::new(symbol::Kind::Pdf417, b"P", &long).unwrap(), &mut sym, &mut scratch).is_some());
        assert!(encode(&card::Card::new(symbol::Kind::Qr, b"Q", &qr_max[..card::DATA]).unwrap(), &mut sym, &mut scratch).is_some());
        assert!(encode(&card::Card::new(symbol::Kind::Code128, b"C", b"29999012345678").unwrap(), &mut sym, &mut scratch).is_some());
        // 80 letters are too thin for this screen
        assert!(encode(&card::Card::new(symbol::Kind::Code128, b"C", &[b'A'; 80]).unwrap(), &mut sym, &mut scratch).is_none());
    }
}

/// `WALLET_SCREENS=<dir> cargo test screens_for_a_decoder` renders whole card screens as PGM images and a
/// `manifest.tsv` (file, format, payload in hex) for `tools/decode.py`, which reads them with a barcode decoder.
#[cfg(test)]
mod screens {
    use super::*;
    use cmf_wp2_ui::{Fb, SIZE};
    use std::fmt::Write as _;

    fn payloads() -> Vec<(symbol::Kind, Vec<u8>)> {
        use symbol::Kind::*;
        let text = |n: usize| -> Vec<u8> { (0..n).map(|i| b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 /<>abcxyz"[i % 46]).collect() };
        let mut v = vec![];
        // QR: both sides of every version's capacity, and UTF-8
        for n in [1, 14, 15, 17, 18, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 367, 400] {
            v.push((Qr, text(n)));
        }
        v.push((Qr, "Caf\u{e9} \u{41c}\u{43e}\u{441}\u{43a}\u{432}\u{430}".as_bytes().to_vec()));
        v.push((Qr, b"https://example.com/ticket?id=0042&seat=17B".to_vec()));
        for s in ["1", "12", "123", "1234", "12345", "29999012345678", "A1234567B", "AB123456CD", "LIB-0042-7781", "hello world", "x 12 34567 89"] {
            v.push((Code128, s.as_bytes().to_vec()));
        }
        for n in [1, 5, 6, 7, 12, 40, 60, 159, 160, 161, 300, 320, 321, 400] {
            v.push((Pdf417, text(n)));
        }
        v.push((Pdf417, b"M1TESTER/ALEX         EABC123 LHRJFKBA 0117 350Y012A0042 147>5180 B 2BA              2A00000000000000 BA                     N".to_vec()));
        v
    }

    #[test]
    fn screens_for_a_decoder() {
        let Ok(dir) = std::env::var("WALLET_SCREENS") else { return };
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        let mut manifest = String::new();
        let (mut sym, mut scratch) = (symbol::Symbol::new(), symbol::Symbol::new());
        for (i, (kind, data)) in payloads().into_iter().enumerate() {
            let c = card::Card::new(kind, b"Test card", &data).unwrap();
            let place = encode(&c, &mut sym, &mut scratch).unwrap_or_else(|| panic!("{kind:?} {}", data.len()));
            let mut px = vec![0u16; (SIZE * SIZE) as usize];
            let mut fb = Fb::new(&mut px);
            view::page(&mut fb, &view::Page::Card(c.title(), Some((&sym, place))), 0);
            // the worst case: the dots go after a scroll
            view::dots(&mut fb, 0, 8, true);
            let mut pgm = format!("P5 {SIZE} {SIZE} 255\n").into_bytes();
            for (k, &p) in px.iter().enumerate() {
                let (x, y) = ((k as i32) % SIZE, (k as i32) / SIZE);
                // the glass is round: outside it is the black bezel
                let on = (x - 233).pow(2) + (y - 233).pow(2) <= 233 * 233;
                pgm.push(if on { (((p >> 5) & 0x3F) * 255 / 63) as u8 } else { 0 });
            }
            let name = format!("{i:02}-{kind:?}-{}.pgm", data.len());
            std::fs::write(dir.join(&name), pgm).unwrap();
            let hex = data.iter().fold(String::new(), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            });
            let _ = writeln!(manifest, "{name}\t{kind:?}\t{}\t{hex}", place.m);
        }
        std::fs::write(dir.join("manifest.tsv"), manifest).unwrap();
    }
}
