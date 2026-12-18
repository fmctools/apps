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
mod symbol;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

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

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::card::{BLOB, Wallet};
    use crate::phone::{State, Step, Sync};
    use crate::symbol::Symbol;
    use crate::view;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// Time to reach the scanner; any touch or turn starts it again.
    const AWAKE_MS: u32 = 60_000;
    /// A finger that moves this far sideways is a swipe, not a tap.
    const SWIPE: i16 = 60;

    static mut SYM: Symbol = Symbol::new();
    static mut SCRATCH: Symbol = Symbol::new();
    static mut BUF: [u8; BLOB] = [0; BLOB];
    static mut SYNC: Sync = Sync::new();
    static mut WALLET: Wallet = Wallet::new();

    // Big things live in statics: the app's stack is 8 KiB, without a guard.
    struct App {
        api: &'static Api,
        wallet: &'static mut Wallet,
        page: usize,
        sym: &'static mut Symbol,
        scratch: &'static mut Symbol,
        sync: &'static mut Sync,
        drawn: u32,
        awake: bool,
    }

    impl App {
        fn pages(&self) -> usize {
            self.wallet.len() + 1
        }

        fn draw(&mut self) {
            let mut s = self.api;
            let pages = self.pages();
            match self.wallet.get(self.page) {
                Some(card) => {
                    let place = crate::encode(card, self.sym, self.scratch);
                    view::card(&mut s, card.title(), self.page, pages, place.map(|p| (&*self.sym, p)));
                    self.awake = true;
                    self.drawn = self.api.now();
                    self.api.keep_screen_on(true);
                }
                None => {
                    view::sync(&mut s, self.wallet.len(), pages, self.sync.state);
                    self.rest();
                }
            }
            self.api.show();
        }

        fn rest(&mut self) {
            self.awake = false;
            self.api.keep_screen_on(false);
        }

        fn turn(&mut self, by: i32) -> bool {
            let to = self.page as i32 + by;
            if to < 0 || to >= self.pages() as i32 {
                return false;
            }
            self.page = to as usize;
            true
        }

        fn synced(&mut self) {
            self.wallet.clone_from(self.sync.wallet());
            let blob = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
            self.api.save(self.wallet.save(blob));
            self.page = self.wallet.len();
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
            page: 0,
            sym: unsafe { &mut *core::ptr::addr_of_mut!(SYM) },
            scratch: unsafe { &mut *core::ptr::addr_of_mut!(SCRATCH) },
            sync: unsafe { &mut *core::ptr::addr_of_mut!(SYNC) },
            drawn: 0,
            awake: false,
        };
        api.own_back(true);
        api.swipe_back(false);
        api.touch_moves(true);
        api.status_bar(false);
        app.draw();
        let mut message = [0u8; MSG_MAX];
        let (mut down, mut last) = (None::<(i16, i16)>, (0i16, 0i16));
        let mut paused = false;
        loop {
            let now = api.now();
            if let Some(q) = app.sync.due(now) {
                api.send(&q);
            }
            let mut wait = app.sync.wait(now);
            if app.awake {
                let left = AWAKE_MS.saturating_sub(now.wrapping_sub(app.drawn));
                if left == 0 {
                    app.rest();
                } else {
                    wait = wait.min(left);
                }
            }
            let event = api.event(wait);
            let mut redraw = false;
            let was = app.sync.state;
            while let Some(m) = api.recv(&mut message) {
                if app.sync.take(m, api.now()) == Step::Done {
                    app.synced();
                }
            }
            redraw |= app.sync.state != was;
            let Some(e) = event else {
                if redraw && !paused {
                    app.draw();
                }
                continue;
            };
            match e.kind {
                BUTTON => {
                    app.rest();
                    api.status_bar(true);
                    return 0;
                }
                PAUSE => {
                    app.rest();
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    redraw = true;
                }
                CROWN => redraw |= app.turn(i32::from(e.delta.signum())),
                TOUCH_DOWN => {
                    down = Some((e.x, e.y));
                    last = (e.x, e.y);
                }
                TOUCH_MOVE => last = (e.x, e.y),
                TOUCH_UP => {
                    if let Some((x0, y0)) = down.take() {
                        let dx = last.0 - x0;
                        if dx <= -SWIPE {
                            redraw |= app.turn(1);
                        } else if dx >= SWIPE {
                            if app.page == 0 {
                                app.rest();
                                api.status_bar(true);
                                return 0;
                            }
                            redraw |= app.turn(-1);
                        } else if app.page == app.wallet.len() && app.sync.state != State::Busy {
                            let (bx, by, bw, bh) = view::BUTTON_BOX;
                            if (bx..bx + bw).contains(&i32::from(x0)) && (by..by + bh).contains(&i32::from(y0)) {
                                app.sync.start(api.now());
                                redraw = true;
                            }
                        } else {
                            app.drawn = api.now();
                            if !app.awake {
                                redraw = true;
                            }
                        }
                    }
                }
                _ => {}
            }
            if redraw && !paused {
                app.draw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            view::card(&mut Fb::new(&mut px), c.title(), 0, 2, Some((&sym, place)));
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
