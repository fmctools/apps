//! Ringtone: the owner's own call ringtone on the Watch 3 Pro (1.0.1.77). FMC Companion cuts it from a video or a
//! sound, converts it to the watch's sound format and writes it into this package before it sends it.
//!
//! The watch looks for all its sounds in one read-only folder, "/NAND:K/". When it opens, this app copies every
//! sound to the writable storage, with the ringtone in place of the call ring the watch's ring setting picks, reads
//! each copy back, and only then changes where the watch looks: one word in the sound manager's memory. Nothing in
//! the firmware changes; a restart of the watch goes back to its own sounds, and FMC Companion switches it again
//! when it connects, for the package that told it the copies are in place.
//!
//! The Watch 3 Pro loader has no file service, so the app calls the firmware's own file functions, by their
//! 1.0.1.77 addresses (cmf-watch-sdk wp2-core model.rs, WP3). Before any of that it checks the firmware's own
//! sound record and folder text at those addresses, and does nothing on any other build.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod sound;

#[cfg(not(target_os = "none"))]
use cmf_wp2_app as _;
#[cfg(not(target_os = "none"))]
use cmf_wp2_ui as _;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::sound::{
        self, DONE_FILE, Failure, OWN_FOLDER, PART_FILE, Path, SOUNDS, STOCK_FOLDER, SWITCH_OFF, State, checksum, path,
        ring_file, ring_in_use,
    };
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, PAUSE, RESUME, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use cmf_wp2_ui::{C, SIZE, Surface, font};
    use core::mem::transmute;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    // the Watch 3 Pro only: the addresses below are its firmware's
    cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP3);

    const WHITE: u16 = 0xFFFF;
    const ORANGE: u16 = 0xFCA5;
    const GREY: u16 = 0x8C71;

    #[used]
    #[unsafe(link_section = ".data.sound")]
    static mut SOUND: [u8; sound::AREA] = sound::empty_area();

    // Watch 3 Pro 1.0.1.77
    const FILE_OPEN: usize = 0x1011_5F19;
    const FILE_CLOSE: usize = 0x1011_60C9;
    const FILE_READ: usize = 0x1011_6121;
    const FILE_WRITE: usize = 0x1011_617D;
    const FILE_SYNC: usize = 0x1011_62D9;
    const FILE_UNLINK: usize = 0x1011_6639;
    const FILE_RENAME: usize = 0x1011_66F1;
    /// Plays a ring type (1 = a call) `count` times; the stop function takes the type.
    const PLAY_RING: usize = 0x101D_0E17;
    const STOP_RING: usize = 0x100B_5385;
    const CALL_RING: u32 = 1;
    /// The firmware keeps the sound manager's address here; the manager's first word is the folder record in use.
    const SOUND_MANAGER_POINTER: *const u32 = 0x3805_10E8 as *const u32;
    const SOUND_MANAGER: u32 = 0x3801_A578;
    /// The firmware's own record {2, 0x10215290, 0x23, folder text}; its text "/NAND:K/" is at 0x102385F7.
    const STOCK_RECORD: u32 = 0x1021_53A8;
    const STOCK_FOLDER_TEXT: u32 = 0x1023_85F7;
    /// The last 128 bytes of the stub's 4 KiB RAM on the Watch 3 Pro (0x3871ECC0, wp2-core model.rs); its StubRam
    /// takes at most the first 0xE00 (layout.rs). FMC Companion writes the same record here after a restart.
    const OWN_RECORD: u32 = 0x3871_ECC0 + 0xF80;
    const OWN_FOLDER_TEXT: u32 = OWN_RECORD + 0x10;
    /// The call ring setting, 0 to 4 for ring1.act to ring5.act: setting 0x5A of the user block at 0x3800A370
    /// (reader 0x100DBA9C, used at 0x100B4F8A). No menu of the watch changes it; it is kept across restarts.
    const RING_SETTING: *const u8 = 0x3800_A3B2 as *const u8;

    const READ: u8 = 1;
    const WRITE: u8 = 2;
    const CREATE: u8 = 0x10;

    type File = [u32; 11];

    /// How often FMC Companion is told, in milliseconds, while the app is open.
    const TELL_AGAIN: u32 = 5000;
    /// A touch that moves less than this, in pixels, is a tap; more is a swipe.
    const TAP_SLOP: i32 = 24;
    const PIECE: usize = 1024;
    static mut PIECE_BUFFER: [u8; PIECE] = [0; PIECE];

    fn open(file: &mut File, path: &Path, flags: u8) -> bool {
        *file = [0; 11];
        let call: extern "C" fn(*mut File, *const u8, u8) -> i32 = unsafe { transmute(FILE_OPEN) };
        call(file, path.as_ptr(), flags) >= 0
    }

    fn close(file: &mut File) -> bool {
        let call: extern "C" fn(*mut File) -> i32 = unsafe { transmute(FILE_CLOSE) };
        call(file) >= 0
    }

    fn sync(file: &mut File) -> bool {
        let call: extern "C" fn(*mut File) -> i32 = unsafe { transmute(FILE_SYNC) };
        call(file) >= 0
    }

    fn read(file: &mut File, into: &mut [u8]) -> i32 {
        let call: extern "C" fn(*mut File, *mut u8, usize) -> i32 = unsafe { transmute(FILE_READ) };
        call(file, into.as_mut_ptr(), into.len())
    }

    fn write(file: &mut File, from: &[u8]) -> bool {
        let call: extern "C" fn(*mut File, *const u8, usize) -> i32 = unsafe { transmute(FILE_WRITE) };
        call(file, from.as_ptr(), from.len()) == from.len() as i32
    }

    fn unlink(path: &Path) {
        let call: extern "C" fn(*const u8) -> i32 = unsafe { transmute(FILE_UNLINK) };
        call(path.as_ptr());
    }

    fn rename(from: &Path, to: &Path) -> bool {
        let call: extern "C" fn(*const u8, *const u8) -> i32 = unsafe { transmute(FILE_RENAME) };
        call(from.as_ptr(), to.as_ptr()) >= 0
    }

    /// Length and checksum of a stored file; None when it does not open or read.
    fn measure(path: &Path) -> Option<(usize, u32)> {
        let buffer = unsafe { &mut *&raw mut PIECE_BUFFER };
        let mut file = [0; 11];
        if !open(&mut file, path, READ) {
            return None;
        }
        let (mut length, mut sum) = (0, 0);
        let fine = loop {
            let count = read(&mut file, buffer);
            if count <= 0 {
                break count == 0;
            }
            sum = checksum(sum, &buffer[..count as usize]);
            length += count as usize;
        };
        close(&mut file);
        (fine && length > 0).then_some((length, sum))
    }

    /// Writes a file under a working name, reads it back, and only then gives it its real name.
    /// `next` fills the buffer and returns how much; 0 at the end, less than 0 for a failure to read the source.
    fn store(api: &Api, name: &[u8], mut next: impl FnMut(&mut [u8]) -> i32) -> Result<(), Failure> {
        let buffer = unsafe { &mut *&raw mut PIECE_BUFFER };
        let part = path(OWN_FOLDER, PART_FILE);
        unlink(&part);
        let mut file = [0; 11];
        if !open(&mut file, &part, WRITE | CREATE) {
            return Err(Failure::Write);
        }
        let (mut length, mut sum, mut outcome) = (0, 0, Ok(()));
        loop {
            let count = next(buffer);
            if count <= 0 {
                if count < 0 {
                    outcome = Err(Failure::ReadStock);
                }
                break;
            }
            let piece = &buffer[..count as usize];
            sum = checksum(sum, piece);
            length += piece.len();
            if !write(&mut file, piece) {
                outcome = Err(Failure::Write);
                break;
            }
            api.event(0); // the loader stops an app that has not asked for events for 5 seconds
        }
        if !sync(&mut file) | !close(&mut file) && outcome.is_ok() {
            outcome = Err(Failure::Write);
        }
        if outcome.is_ok() && measure(&part) != Some((length, sum)) {
            outcome = Err(Failure::Check);
        }
        if outcome.is_err() {
            unlink(&part);
            return outcome;
        }
        let real = path(OWN_FOLDER, name);
        unlink(&real);
        if rename(&part, &real) { Ok(()) } else { Err(Failure::Write) }
    }

    fn copy_stock(api: &Api, name: &[u8]) -> Result<(), Failure> {
        let from = path(STOCK_FOLDER, name);
        let stock = measure(&from).ok_or(Failure::ReadStock)?;
        if measure(&path(OWN_FOLDER, name)) == Some(stock) {
            return Ok(());
        }
        let mut source = [0; 11];
        if !open(&mut source, &from, READ) {
            return Err(Failure::ReadStock);
        }
        let outcome = store(api, name, |buffer| read(&mut source, buffer));
        close(&mut source);
        outcome?;
        if measure(&path(OWN_FOLDER, name)) == Some(stock) { Ok(()) } else { Err(Failure::Check) }
    }

    /// The ringtone that came with the app, with its checksum.
    fn ringtone() -> Option<(&'static [u8], u32)> {
        // black_box: the area is written into the package after the build, so it must be read, not folded
        let area = unsafe { core::slice::from_raw_parts(core::hint::black_box(&raw const SOUND).cast::<u8>(), sound::AREA) };
        sound::ringtone(area)
    }

    /// Everything this app relies on is where this firmware keeps it.
    fn known_firmware() -> bool {
        unsafe {
            let text = ((STOCK_RECORD + 12) as *const u32).read_volatile();
            if SOUND_MANAGER_POINTER.read_volatile() != SOUND_MANAGER || text != STOCK_FOLDER_TEXT {
                return false;
            }
            let folder = core::slice::from_raw_parts(core::hint::black_box(text as *const u8), STOCK_FOLDER.len());
            let record = (SOUND_MANAGER as *const u32).read_volatile();
            folder == STOCK_FOLDER && (record == STOCK_RECORD || record == OWN_RECORD)
        }
    }

    /// The call ring the watch plays now, 1 to 5.
    fn ring_now() -> u8 {
        ring_in_use(unsafe { RING_SETTING.read_volatile() })
    }

    /// The checksum and the ring of the last complete save.
    fn saved() -> Option<(u32, u8)> {
        let mut file = [0; 11];
        if !open(&mut file, &path(OWN_FOLDER, DONE_FILE), READ) {
            return None;
        }
        let mut bytes = [0; 5];
        let count = read(&mut file, &mut bytes);
        close(&mut file);
        (count == 5).then(|| (u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]), bytes[4]))
    }

    /// The owner's sound in place of `ring`, every other sound as the watch keeps it.
    fn all_there(sound: &[u8], sum: u32, ring: u8) -> bool {
        SOUNDS.iter().all(|&name| {
            let copy = measure(&path(OWN_FOLDER, name));
            if name == ring_file(ring) {
                copy == Some((sound.len(), sum))
            } else {
                let stock = measure(&path(STOCK_FOLDER, name));
                stock.is_some() && stock == copy
            }
        })
    }

    fn save_all(api: &Api, sound: &[u8], sum: u32, ring: u8) -> Result<(), Failure> {
        unlink(&path(OWN_FOLDER, DONE_FILE));
        for name in SOUNDS {
            if name != ring_file(ring) {
                copy_stock(api, name)?;
            }
        }
        let mut rest = sound;
        store(api, ring_file(ring), |buffer| {
            let count = rest.len().min(buffer.len());
            buffer[..count].copy_from_slice(&rest[..count]);
            rest = &rest[count..];
            count as i32
        })?;
        if !all_there(sound, sum, ring) {
            return Err(Failure::Check);
        }
        let mut mark = Some(sum.to_le_bytes());
        store(api, DONE_FILE, |buffer| {
            mark.take().map_or(0, |bytes| {
                buffer[..4].copy_from_slice(&bytes);
                buffer[4] = ring;
                5
            })
        })
    }

    /// Deletes every copy and the mark. The watch must already be back on its own sounds.
    fn remove_all() {
        for name in SOUNDS.iter().chain([&DONE_FILE, &PART_FILE]) {
            unlink(&path(OWN_FOLDER, name));
        }
    }

    /// Points the watch at the saved sounds. The record is complete before the one word that makes it count.
    fn switch_on() {
        unsafe {
            for (index, &byte) in OWN_FOLDER.iter().enumerate() {
                ((OWN_FOLDER_TEXT as usize + index) as *mut u8).write_volatile(byte);
            }
            for word in 0..3 {
                let value = ((STOCK_RECORD + 4 * word) as *const u32).read_volatile();
                ((OWN_RECORD + 4 * word) as *mut u32).write_volatile(value);
            }
            ((OWN_RECORD + 12) as *mut u32).write_volatile(OWN_FOLDER_TEXT);
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
            (SOUND_MANAGER as *mut u32).write_volatile(OWN_RECORD);
        }
    }

    /// The phone can switch back while this app is open.
    fn switched_on() -> bool {
        unsafe { (SOUND_MANAGER as *const u32).read_volatile() == OWN_RECORD }
    }

    fn switch_off() {
        unsafe { (SOUND_MANAGER as *mut u32).write_volatile(STOCK_RECORD) };
    }

    fn play_once() {
        stop();
        let play: extern "C" fn(u32, u32) -> i32 = unsafe { transmute(PLAY_RING) };
        play(CALL_RING, 1);
    }

    fn stop() {
        let stop: extern "C" fn(u32) -> i32 = unsafe { transmute(STOP_RING) };
        stop(CALL_RING);
    }

    /// Draws through it at twice the size: the kit's 20 pixel letters at 40.
    struct Doubled<'a, S: Surface> {
        surface: &'a mut S,
        left: i32,
        top: i32,
    }

    impl<S: Surface> Surface for Doubled<'_, S> {
        fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u16) {
            self.surface.rect(self.left + 2 * x, self.top + 2 * y, 2 * width, 2 * height, color);
        }

        fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
    }

    fn screen(api: &'static Api, title: &[&str], color: u16, lines: &[&str]) {
        let mut surface = api;
        Surface::rect(&mut surface, 0, 0, SIZE, SIZE, 0);
        let title_height = 2 * font::HEIGHT;
        let line_height = font::HEIGHT + 8;
        let mut top = C - (title.len() as i32 * title_height + 16 + lines.len() as i32 * line_height) / 2;
        for line in title {
            let mut doubled = Doubled { left: C - font::width(line), top, surface: &mut surface };
            font::draw(&mut doubled, 0, 0, line, color);
            top += title_height;
        }
        top += 16;
        for line in lines {
            font::centre(&mut surface, C, top, line, GREY);
            top += line_height;
        }
        api.show();
    }

    /// Where the app is, and what FMC Companion hears every few seconds.
    #[derive(Clone, Copy, PartialEq)]
    enum Page {
        /// Nothing to do: the state says why.
        Stopped(State, Failure),
        /// Saved; the state is On or Off.
        Ready(u32, u8),
        /// Asks before it deletes the copies.
        Remove(u32, u8),
        Removed(u32),
    }

    fn report(page: Page) -> [u8; 9] {
        match page {
            Page::Stopped(state, failure) => sound::report(state, failure, 0, ringtone().map_or(0, |(_, sum)| sum)),
            Page::Ready(sum, ring) | Page::Remove(sum, ring) => {
                let on = switched_on() && ring_now() == ring;
                sound::report(if on { State::On } else { State::Off }, Failure::None, ring, sum)
            }
            Page::Removed(sum) => sound::report(State::Removed, Failure::None, 0, sum),
        }
    }

    fn draw(api: &'static Api, page: Page) {
        match page {
            Page::Stopped(State::Unsupported, _) => screen(api, &["Not", "supported"], WHITE, &[
                "Ringtone works only on", "watch software 1.0.1.77.", "Press the button to leave.",
            ]),
            Page::Stopped(State::NotSaved, Failure::ReadStock) => screen(api, &["Not saved"], WHITE, &[
                "The watch's own sounds", "couldn't be read. It kept", "its own ring. Restart the", "watch and open this again.",
            ]),
            Page::Stopped(State::NotSaved, Failure::Write) => screen(api, &["Not saved"], WHITE, &[
                "The storage is full or busy.", "The watch kept its own ring.", "Restart the watch and", "open this again.",
            ]),
            Page::Stopped(State::NotSaved, _) => screen(api, &["Not saved"], WHITE, &[
                "A copy read back wrong.", "The watch kept its own ring.", "Open this again to retry.",
            ]),
            Page::Stopped(..) => screen(api, &["No ringtone", "yet"], WHITE, &[
                "Choose one in FMC Companion:", "Watch, then Ringtone.",
            ]),
            Page::Ready(_, ring) if switched_on() && ring_now() == ring => screen(api, &["Your ringtone", "is on"], ORANGE, &[
                "Tap to hear it.", "Turn the crown to remove it.", "Press the button to leave.",
            ]),
            Page::Ready(..) => screen(api, &["Ringtone", "is off"], WHITE, &[
                "The watch rings with its own", "ring. Tap to turn yours on.", "Turn the crown to remove it.",
            ]),
            Page::Remove(..) => screen(api, &["Remove", "ringtone?"], WHITE, &[
                "Tap to delete the copied", "sounds and go back to the", "watch's own ring. Turn the", "crown to keep it.",
            ]),
            Page::Removed(_) => screen(api, &["Removed"], WHITE, &[
                "The watch rings with its", "own ring. You can delete", "this app now.",
            ]),
        }
    }

    fn set_up(api: &'static Api) -> Page {
        if !known_firmware() {
            return Page::Stopped(State::Unsupported, Failure::None);
        }
        let Some((sound, sum)) = ringtone() else {
            return Page::Stopped(State::NoSound, Failure::None);
        };
        let ring = ring_now();
        if saved() != Some((sum, ring)) || !all_there(sound, sum, ring) {
            screen(api, &["Saving your", "ringtone"], WHITE, &["Keep this open."]);
            // the watch must not look at files that are being replaced
            switch_off();
            if let Err(failure) = save_all(api, sound, sum, ring) {
                return Page::Stopped(State::NotSaved, failure);
            }
        }
        switch_on();
        Page::Ready(sum, ring)
    }

    /// What a tap does on each page.
    fn tapped(page: Page) -> Page {
        match page {
            Page::Ready(sum, ring) => {
                if switched_on() && ring_now() == ring {
                    play_once();
                } else if ring_now() == ring {
                    switch_on();
                } else {
                    // the ring setting changed since the save: the next open saves again
                    return Page::Stopped(State::NotSaved, Failure::Check);
                }
                Page::Ready(sum, ring)
            }
            Page::Remove(sum, _) => {
                stop();
                switch_off();
                remove_all();
                Page::Removed(sum)
            }
            other => other,
        }
    }

    fn main(api: &'static Api) -> i32 {
        api.own_back(true); // the loader must not stop the app while it writes
        let mut page = set_up(api);
        draw(api, page);
        api.send(&report(page));
        // where a touch went down, while it may still be a tap
        let mut touch: Option<(i32, i32)> = None;
        let mut inbox = [0u8; 8];
        // what is on the screen: the page and whether the watch rings with the ringtone
        let mut shown = (page, switched_on());
        // touches made while "Saving your ringtone" was up were not taps on this screen
        let mut waiting = None;
        while let Some(event) = api.event(0) {
            if !matches!(event.kind, TOUCH_DOWN | TOUCH_MOVE | TOUCH_UP) {
                waiting = Some(event);
                break;
            }
        }
        loop {
            match waiting.take().or_else(|| api.event(TELL_AGAIN)) {
                None => {
                    // the phone may have connected only now
                    api.send(&report(page));
                    continue;
                }
                Some(event) => match event.kind {
                    BUTTON => break,
                    TOUCH_DOWN => touch = Some((event.x.into(), event.y.into())),
                    TOUCH_MOVE | TOUCH_UP => {
                        let (x, y): (i32, i32) = (event.x.into(), event.y.into());
                        if let Some((down_x, down_y)) = touch
                            && ((x - down_x).abs() > TAP_SLOP || (y - down_y).abs() > TAP_SLOP)
                        {
                            touch = None;
                        }
                        if event.kind == TOUCH_UP && touch.take().is_some() {
                            page = tapped(page);
                        }
                    }
                    CROWN => {
                        page = match page {
                            Page::Ready(sum, ring) => Page::Remove(sum, ring),
                            Page::Remove(sum, ring) => Page::Ready(sum, ring),
                            other => other,
                        }
                    }
                    MESSAGE => {
                        if api.recv(&mut inbox) == Some(SWITCH_OFF) {
                            stop();
                            switch_off();
                        }
                        api.send(&report(page));
                    }
                    PAUSE => {
                        while !matches!(api.event(u32::MAX).map(|event| event.kind), Some(RESUME | BUTTON)) {}
                        draw(api, page);
                    }
                    _ => {}
                },
            }
            if (page, switched_on()) != shown {
                shown = (page, switched_on());
                draw(api, page);
                api.send(&report(page));
            }
        }
        stop();
        0
    }
}
