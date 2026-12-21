#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod cafe;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod press;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod view;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::cafe::{Answer, BLOB, Cafe, NAP_MS};
    use crate::press::Press;
    use crate::view;
    use cmf_wp2_app::{Api, BUTTON, CROWN, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::haptic::{Motor, Pattern, TICK};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const PURR: Pattern =
        Pattern::new(&[(250, 20), (0, 980), (250, 20), (0, 980), (250, 20), (0, 980), (250, 20), (0, 0)]);
    // falling asleep, the purr slows down
    const DOZE: Pattern = Pattern::new(&[
        (250, 20), (0, 980), (250, 20), (0, 1980), (250, 20), (0, 2980), (250, 20), (0, 3980), (250, 20), (0, 0),
    ]);
    /// The purr is over and the eyes open again.
    const SETTLE_MS: u32 = 4000;
    const AWAKE_MS: u32 = 20_000;
    /// Time to pick someone on the phone.
    const WAITING_MS: u32 = 120_000;

    static mut CAFE: Cafe = Cafe::new();
    static mut SAVED: [u8; BLOB] = [0; BLOB];

    struct App {
        api: &'static Api,
        cafe: &'static mut Cafe,
        saved: &'static mut [u8; BLOB],
        petted: u32,
        /// When they fell asleep: they wake after [`NAP_MS`].
        slept: Option<u32>,
        /// The screen stays on until then.
        awake: Option<u32>,
        unsaved: bool,
    }

    impl App {
        fn draw(&self) {
            view::draw(&mut { self.api }, self.cafe);
            self.api.show();
        }

        fn say(&self) {
            self.api.send(&self.cafe.status());
        }

        fn save(&mut self) {
            if self.unsaved {
                self.cafe.save(self.saved);
                self.api.save(self.saved);
                self.unsaved = false;
            }
        }

        fn hold(&mut self, ms: u32) {
            self.awake = Some(self.api.now().wrapping_add(ms));
            self.api.keep_screen_on(true);
        }

        fn rest(&mut self) {
            self.save();
            self.awake = None;
            self.api.keep_screen_on(false);
        }

        fn open(&mut self) {
            self.wake();
            if self.cafe.guest.is_none() {
                self.hold(WAITING_MS);
            }
            self.draw();
            self.say();
        }

        fn settles_in(&self) -> Option<u32> {
            let since = self.api.now().wrapping_sub(self.petted);
            self.cafe.settles().then(|| SETTLE_MS.saturating_sub(since))
        }

        fn wakes_in(&self) -> Option<u32> {
            self.slept.map(|at| NAP_MS.saturating_sub(self.api.now().wrapping_sub(at)))
        }

        fn wake(&mut self) {
            self.slept = None;
            self.cafe.wake();
        }

        fn rests_in(&self) -> Option<u32> {
            self.awake.map(|until| (until.wrapping_sub(self.api.now()) as i32).max(0) as u32)
        }

        fn tap(&mut self, motor: &mut Motor) -> bool {
            if self.cafe.guest.is_none() {
                return false;
            }
            if self.cafe.asleep {
                motor.play(TICK);
                return false;
            }
            let slept = self.cafe.pet();
            self.petted = self.api.now();
            self.hold(AWAKE_MS);
            motor.play(if slept { DOZE } else { PURR });
            if slept {
                self.slept = Some(self.petted);
                self.unsaved = true;
                self.save();
                self.say();
            }
            true
        }

        fn message(&mut self, m: &[u8]) -> bool {
            let answer = self.cafe.take(m);
            match answer {
                Some(Answer::Got(part)) => {
                    self.api.send(&[b'S', b'C', b'1', b'A', part]);
                }
                Some(Answer::Changed) => {
                    self.unsaved = true;
                    self.save();
                    self.say();
                }
                Some(Answer::Same) => self.say(),
                None => {}
            }
            answer == Some(Answer::Changed)
        }
    }

    fn main(api: &'static Api) -> i32 {
        let (cafe, saved) = unsafe { (&mut *addr_of_mut!(CAFE), &mut *addr_of_mut!(SAVED)) };
        if let Some(blob) = usize::try_from(api.load(saved)).ok().and_then(|n| saved.get(..n)) {
            cafe.load(blob);
        }
        let mut app = App { api, cafe, saved, petted: 0, slept: None, awake: None, unsaved: false };
        // a pet is a tap that lifts where it went down, so the first touch of the back swipe is none
        api.touch_moves(true);
        let mut press = Press::default();
        let mut motor = Motor::new(api);
        let mut message = [0u8; MSG_MAX];
        app.open();
        let mut paused = false;
        loop {
            motor.update();
            if app.settles_in() == Some(0) && app.cafe.settle() && !paused {
                app.draw();
            }
            if app.wakes_in() == Some(0) {
                app.wake();
                if !paused {
                    app.draw();
                }
            }
            if app.rests_in() == Some(0) {
                app.rest();
            }
            let wait = [motor.wait(), app.settles_in(), app.wakes_in(), app.rests_in()].into_iter().flatten().min();
            let event = api.event(wait.unwrap_or(u32::MAX));
            let mut redraw = false;
            while let Some(m) = api.recv(&mut message) {
                redraw |= app.message(m);
            }
            if let Some(e) = event {
                match e.kind {
                    BUTTON => {
                        motor.off();
                        app.rest();
                        return 0;
                    }
                    PAUSE => {
                        press.cancel();
                        motor.off();
                        app.rest();
                        paused = true;
                    }
                    RESUME => {
                        paused = false;
                        app.open();
                    }
                    CROWN if !paused => {
                        let turned = app.cafe.turn_lamp(i32::from(e.delta));
                        app.unsaved |= turned;
                        redraw |= turned;
                    }
                    TOUCH_DOWN if !paused => press.down(e.x.into(), e.y.into()),
                    TOUCH_MOVE => press.moved(e.x.into(), e.y.into()),
                    TOUCH_UP if !paused => {
                        if press.up(e.x.into(), e.y.into()).is_some() {
                            redraw |= app.tap(&mut motor);
                        }
                    }
                    _ => {}
                }
            }
            if redraw && !paused {
                app.draw();
            }
        }
    }
}
