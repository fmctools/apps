#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod card;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod kept;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod line;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod market;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod qr;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod steep;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod tea;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod tile;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::card::{self, Offer};
    use crate::kept::{BLOB, Kept};
    use crate::market::Today;
    use crate::qr;
    use crate::screen::{self, CARD, CLICKED, CODE_PIXELS, PRESSED, Screen, TIMER, Tap};
    use crate::steep::{self, Phase, Steep};
    use crate::tile::{self, Kind, TITLE, Tile};
    use cmf_wp2_app::lv::{Batch, Lv, LvError};
    use cmf_wp2_app::{Api, BUTTON, Column, LV, MSG_MAX, PAGE, PAUSE, RESUME, WIDGET, stock};
    use cmf_wp2_ui::haptic::{ALERT, DOUBLE, Motor};
    use companion_rpc::clock::{Fetch, Hours};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::bitmaps!();
    /// The widget is a card of its own, the full size, on a watch that has one (the SDK's `WIDGET_FULL`, newer than
    /// the SDK this repository pins).
    const WIDGET_FULL: u8 = 4;
    cmf_wp2_app::app_features!(WIDGET | PAGE | WIDGET_FULL);

    /// Time to find the scanner at the register, or to pick a tea.
    const AWAKE_MS: u32 = 30_000;
    /// Time to add the card from the phone.
    const WAITING_MS: u32 = 120_000;
    /// How often a going steep looks at the clock.
    const LOOK_MS: u32 = 200;
    /// A finished steep says so this many times, this far apart.
    const ALERTS: u8 = 3;
    const ALERT_EVERY_MS: u32 = 8_000;

    /// The picture of the member code that the card shows. The watch draws from these pixels in place.
    static mut CODE: [u16; CODE_PIXELS] = [0; CODE_PIXELS];

    struct App {
        api: &'static Api,
        lv: Lv,
        batch: Batch,
        kept: Kept,
        /// What the watch shows: three pages to swipe through, or one part on the page next to the watch face.
        screen: Screen,
        /// One part at a time: on the page next to the watch face, and on a loader without pages.
        single: bool,
        motor: Motor,
        /// When the screen was last drawn or touched.
        touched: u32,
        awake: bool,
        /// The phase of the going steep that was last drawn and buzzed.
        said: Option<Phase>,
        /// The watch was asked this run whether it draws the member card left of the face.
        asked: bool,
        /// The seconds left that the timer last drew.
        shown: u32,
        alerts: u8,
        alerted: u32,
        /// Off the screen: nothing is drawn until the app is back.
        paused: bool,
        /// The card's page is behind what it should show: the card or the question changed while it could not be
        /// drawn.
        stale: bool,
        /// Another member's card from the phone, until "Switch" or "Keep this one" is touched.
        offer: Offer,
        /// The part the finger went down on, until it lifts or something comes between.
        pressed: Option<i16>,
        /// 12 or 24 hours for the market hours, from the app's settings in FMC Companion. The Moody Teas phone app's
        /// own messages (`MT1`) are a separate stream on the same channel.
        clock: Fetch,
        ids: u8,
    }

    impl App {
        /// Seconds on the watch's clock; since the start when it has none.
        fn clock(&self) -> u32 {
            self.api.time().map_or(self.api.now() / 1000, |time| steep::seconds(&time))
        }

        fn save(&self) {
            self.api.save(self.kept.save(&mut [0; BLOB]));
        }

        /// Holds the screen on for a while longer.
        fn wake(&mut self) {
            self.touched = self.api.now();
            self.awake = true;
            self.api.keep_screen_on(true);
        }

        fn rest(&mut self) {
            self.awake = false;
            self.api.keep_screen_on(false);
        }

        // A part the watch refused leaves what it took: the next drawing of that part starts it over.

        /// The card's page: the card, or the question whether another member's card takes its place.
        fn draw_card(&mut self) {
            if self.offer.card.is_some() {
                let _ = self.screen.ask(&mut self.batch).and_then(|()| self.batch.submit(&self.lv));
                return self.wake();
            }
            // SAFETY: one thread, and the watch reads the pixels only when it draws after the submit below
            let pixels = self.kept.card.as_ref().and_then(|card| qr::encode(&card.code)).map(|grid| unsafe {
                let pixels = &mut *core::ptr::addr_of_mut!(CODE);
                screen::code(&grid, pixels);
                &pixels[..]
            });
            let mark = Some((bitmaps::MARK.px, bitmaps::MARK.w));
            let drawn = self.screen.card(&mut self.batch, self.kept.card.as_ref(), pixels, mark);
            let _ = drawn.and_then(|()| self.batch.submit(&self.lv));
            self.wake();
        }

        /// The timer's page: the going steep, else the teas. On the page next to the watch face there is no list:
        /// the member card shows there when no tea is steeping.
        fn draw_timer(&mut self) {
            let (b, lv) = (&mut self.batch, self.lv);
            let drawn: Result<(), LvError> = match self.kept.steep {
                Some(steep) => {
                    let now = self.api.time().map_or(self.api.now() / 1000, |time| steep::seconds(&time));
                    self.shown = steep.left(now);
                    self.screen.going(b, steep.tea(), steep.phase(now), self.shown)
                }
                None if self.single => return self.draw_card(),
                None => self.screen.teas(b, self.kept.picked, &mut |b: &mut Batch| b.submit(&lv)),
            };
            let _ = drawn.and_then(|()| self.batch.submit(&self.lv));
            self.wake();
        }

        fn draw_market(&mut self) {
            if self.single {
                return;
            }
            let today = self.kept.markets.as_ref().map_or(Today::Unknown, |markets| markets.today(self.clock() / 86_400));
            let clock = self.kept.clock.unwrap_or(Hours::Twelve);
            let _ = self.screen.market(&mut self.batch, today, clock).and_then(|()| self.batch.submit(&self.lv));
        }

        /// Everything, as the app opens: the card first, or the timer when a tea is steeping.
        fn draw(&mut self) {
            if self.single {
                return self.draw_timer();
            }
            self.draw_card();
            self.draw_timer();
            self.draw_market();
            if self.kept.steep.is_some() {
                self.turn(TIMER, false);
            }
        }

        fn turn(&mut self, page: usize, glide: bool) {
            let _ = self.screen.show(&mut self.batch, page, glide).and_then(|()| self.batch.submit(&self.lv));
        }

        fn hello(&self) {
            self.api.send(card::hello(self.kept.card.as_ref()));
        }

        /// The screen stays on through a steep, so its buzz is not missed.
        fn left(&self) -> u32 {
            if self.kept.steep.is_some_and(|steep| steep.phase(self.clock()) != Phase::Done) {
                return u32::MAX;
            }
            let most = if self.kept.card.is_some() { AWAKE_MS } else { WAITING_MS };
            most.saturating_sub(self.api.now().wrapping_sub(self.touched))
        }

        /// Writes the card left of the face when what it says has changed.
        fn tile(&mut self) {
            let tile = Tile::new(self.kept.card.as_ref());
            let card = tile::code(self.kept.card.as_ref());
            let best = if card.is_some() { Kind::Code } else { Kind::Text };
            if tile.mark(best) == self.kept.tile {
                return;
            }
            // the same card, written before as this watch could draw it: a newer stub is asked once a run
            let same = [Kind::Columns, Kind::Text].iter().any(|&kind| tile.mark(kind) == self.kept.tile);
            if same && self.asked {
                return;
            }
            self.asked = true;
            if card.is_some_and(|record| self.api.widget_v2(&record) == 0) {
                self.kept.tile = tile.mark(Kind::Code);
                return self.save();
            }
            if same {
                return;
            }
            let mut columns = [Column { caption: "", icon: None, value: "" }; 3];
            let mut count = 0;
            for column in tile.columns() {
                columns[count] = Column { caption: column.caption, icon: Some(column.icon), value: column.value.as_str() };
                count += 1;
            }
            // no column, or a watch that draws text cards only; one without cards answers the same and is left alone
            let kind = if count > 0 && self.api.widget_columns(&columns[..count]) == 0 {
                Kind::Columns
            } else {
                self.api.widget(TITLE, tile.text.as_str());
                Kind::Text
            };
            self.kept.tile = tile.mark(kind);
            self.save();
        }

        /// A message from the phone: a card or market days that changed are kept and drawn. Another member's card
        /// is asked about on the card's page, which comes up for it.
        fn message(&mut self, m: &[u8]) {
            if m.starts_with(b"R1A") {
                return self.clock_answer(m);
            }
            let (card, markets, waiting) = (self.kept.card, self.kept.markets, self.offer.card);
            if let Some(answer) = card::take(&mut self.kept.card, &mut self.kept.markets, &mut self.offer, m) {
                self.api.send(answer);
            }
            let asked = self.offer.card.is_some() != waiting.is_some();
            if self.kept.card != card || self.kept.markets != markets {
                self.save();
            }
            if self.kept.card != card {
                self.tile();
            }
            self.stale |= self.kept.card != card || asked;
            // off the screen, all of it waits for `back`
            if !self.paused {
                if self.kept.markets != markets {
                    self.draw_market();
                }
                self.fresh();
            }
        }

        /// FMC Companion's answer about the clock: a change is kept and the market hours drawn again.
        fn clock_answer(&mut self, m: &[u8]) {
            let Some(choice) = self.clock.take(m) else { return };
            if core::mem::replace(&mut self.kept.clock, choice) == choice {
                return;
            }
            self.save();
            if !self.paused {
                self.draw_market();
            }
        }

        /// Asks FMC Companion for the clock when due.
        fn poll(&mut self) {
            if let Some(req) = self.clock.due(self.api.now(), &mut self.ids) {
                self.api.send(req.as_bytes());
            }
        }

        /// "Switch": the card that waited is the member card. The phone hears that a card is here and sends it once
        /// more, which is when it starts to keep it current.
        fn switch(&mut self) {
            if self.offer.switch(&mut self.kept.card) {
                self.save();
                self.tile();
                self.hello();
            }
            self.draw_card();
        }

        /// Draws the card if it changed since it was drawn. On the page next to the watch face a going steep keeps
        /// the screen, and the card is drawn when that steep ends.
        fn fresh(&mut self) {
            if self.single && self.kept.steep.is_some() {
                return;
            }
            if core::mem::take(&mut self.stale) {
                self.draw_card();
                if self.offer.card.is_some() {
                    self.turn(CARD, true);
                }
            }
        }

        /// On the screen again: the card may have changed, and the day may have turned.
        fn back(&mut self) {
            self.paused = false;
            self.clock.start(self.api.now());
            self.hello();
            self.fresh();
            self.draw_market();
            self.wake();
        }

        fn start(&mut self, blend: u8) {
            self.kept.steep = Steep::start(blend, self.clock());
            self.kept.picked = Some(blend);
            self.said = Some(Phase::Steeping);
            self.alerts = 0;
            self.save();
            self.draw_timer();
        }

        fn stop(&mut self) {
            self.kept.steep = None;
            self.said = None;
            self.motor.off();
            self.save();
            self.draw_timer();
            // on the page next to the watch face the card waited for the steep to end
            self.stale = false;
        }

        /// A going steep: buzzes when it turns ready and when it is done, and moves the timer's digits.
        fn steeping(&mut self) {
            let Some(steep) = self.kept.steep else { return };
            let now = self.clock();
            if !steep.current(now) {
                return self.stop();
            }
            let phase = steep.phase(now);
            if self.said != Some(phase) {
                if self.said.is_some_and(|said| said < phase) || phase == Phase::Done {
                    self.motor.play(if phase == Phase::Done { ALERT } else { DOUBLE });
                    self.alerts = 1;
                    self.alerted = self.api.now();
                }
                self.said = Some(phase);
                self.draw_timer();
                return self.turn(TIMER, true);
            }
            if phase == Phase::Done && self.alerts < ALERTS && self.api.now().wrapping_sub(self.alerted) >= ALERT_EVERY_MS {
                self.motor.play(ALERT);
                self.alerts += 1;
                self.alerted = self.api.now();
            }
            if steep.left(now) != self.shown {
                self.shown = steep.left(now);
                let second = self.screen.second(&mut self.batch, steep.tea(), phase, self.shown);
                let _ = second.and_then(|()| self.batch.submit(&self.lv));
            }
        }

        /// A click on the part with this handle. It counts when the finger went down on that same part and nothing
        /// came between: no page that settled, no leaving the screen. A swipe that starts on a row or a button
        /// sends no click at all (the watch keeps it back once the page or the list moves).
        fn click(&mut self, handle: i16) {
            if self.pressed.take() != Some(handle) {
                return;
            }
            match (self.screen.tap(handle), self.kept.steep, self.kept.picked) {
                (Some(Tap::Switch), ..) => self.switch(),
                (Some(Tap::Keep), ..) => {
                    self.offer.keep();
                    self.draw_card();
                }
                (Some(Tap::Tea(blend)), None, _) | (Some(Tap::Button), None, Some(blend)) => self.start(blend),
                (Some(Tap::Button), Some(_), _) => self.stop(),
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut blob = [0u8; BLOB];
        let n = api.load(&mut blob);
        let kept = usize::try_from(n).ok().and_then(|n| blob.get(..n)).map_or(Kept::default(), Kept::load);
        let Some(lv) = api.lv() else { return -95 }; // a loader older than ABI 1.2
        let Some(mut batch) = Batch::new() else { return -1 };
        for (slot, font) in screen::FONTS {
            if batch.font(slot, font).and_then(|()| batch.submit(&lv)).is_err() {
                return 1;
            }
        }
        if stock::theme(&mut batch).and_then(|()| batch.submit(&lv)).is_err() {
            return 2;
        }
        // pages need the loader of 2026-11-16: an older one shows the parts one at a time, as the page does
        let paged = if api.on_page() { None } else { Screen::pages(&mut batch).and_then(|screen| batch.submit(&lv).map(|()| screen)).ok() };
        if paged.is_none() {
            batch.clear();
        }
        let single = paged.is_none();
        let screen = paged.unwrap_or_else(Screen::single);
        let mut app = App { api, lv, batch, kept, screen, single, motor: Motor::new(api), touched: 0, awake: false, said: None, asked: false, shown: 0, alerts: 0, alerted: 0, paused: false, stale: false, offer: Offer::default(), pressed: None, clock: Fetch::new(), ids: 0 };
        app.clock.start(api.now());
        // a steep that finished while the app was away is shown, not buzzed again
        app.said = app.kept.steep.map(|steep| steep.phase(app.clock()));
        app.alerts = ALERTS;
        let mut message = [0u8; MSG_MAX];
        app.draw();
        app.steeping();
        app.tile();
        app.hello();
        loop {
            let mut wait = u32::MAX;
            if app.awake {
                wait = app.left();
                if wait == 0 {
                    app.rest();
                    wait = u32::MAX;
                }
            }
            if app.kept.steep.is_some() && !app.paused {
                wait = wait.min(LOOK_MS);
            }
            if let Some(motor) = app.motor.wait() {
                wait = wait.min(motor);
            }
            if !app.paused {
                app.poll();
                wait = wait.min(app.clock.wait(api.now()));
            }
            let event = api.event(wait);
            app.motor.update();
            while let Some(m) = api.recv(&mut message) {
                app.message(m);
            }
            match event {
                // the crown, or the swipe back where there are no pages to swipe through
                Some(e) if e.kind == BUTTON => {
                    app.motor.off();
                    app.rest();
                    return 0;
                }
                Some(e) if e.kind == PAUSE => {
                    app.motor.off();
                    app.rest();
                    app.paused = true;
                    app.pressed = None;
                }
                Some(e) if e.kind == RESUME => {
                    app.pressed = None;
                    app.back();
                }
                Some(e) if e.kind == LV && !app.paused => {
                    if app.screen.settled(&e).is_some() {
                        app.pressed = None;
                        app.wake();
                    } else if e.y == PRESSED {
                        app.pressed = Some(e.x);
                    } else if e.y == CLICKED {
                        app.click(e.x);
                    }
                }
                _ => {}
            }
            if !app.paused {
                app.steeping();
            }
        }
    }
}
