#![cfg_attr(target_os = "none", no_std, no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

#[cfg(not(target_os = "none"))]
fn main() {
    eprintln!("CMF GBC requires the Watch Pro 2 display and memory services.");
}

mod storage;
mod transfer;
mod ui;
use cmf_wp2_app::{
    Api, BUTTON, CROWN, Display, DisplayError, PAUSE, RESUME, TOUCH_DOWN, TOUCH_UP, memory::Memory,
};
use storage::{MAX_ROM, Record, valid};

#[cfg(target_os = "none")]
cmf_wp2_app::entry!(run);
#[cfg(target_os = "none")]
cmf_wp2_app::app_icon!();

unsafe extern "C" {
    fn speaker(state: *mut u8, enabled: i32);
    fn take_audio(state: *mut u8, out: *mut u8, capacity: usize, extra: usize) -> usize;
    fn battery_size(state: *mut u8) -> usize;
    fn battery(state: *mut u8) -> *mut u8;
    fn snapshot_size() -> usize;
    fn snapshot(state: *mut u8, data: *mut u8, restore: i32) -> i32;
    fn machine_size() -> usize;
    fn bank_failed(state: *const u8) -> i32;
    fn boot(state: *mut u8, rom: *mut u8, length: usize, capacity: usize, name: *const u8) -> i32;
    fn advance(state: *mut u8, buttons: u8, render: i32);
    fn renew_input_boost();
    fn blit(state: *const u8, frame: *mut u16);
}

// Called synchronously on the app thread for a cache miss.
#[unsafe(no_mangle)]
unsafe extern "C" fn read_bank(name: *const u8, bank: usize, dest: *mut u8) -> i32 {
    let Some(api) = cmf_wp2_app::api() else {
        return -1;
    };
    let Ok(key) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(name, 11) }) else {
        return -1;
    };
    api.file_read(key, bank * 16384, unsafe {
        core::slice::from_raw_parts_mut(dest, 16384)
    })
}

fn draw(display: &mut Display, paint: impl FnOnce(&mut [u16])) {
    if let Ok(mut frame) = display.acquire() {
        paint(frame.pixels());
        let _ = frame.present();
    }
}

fn choose(
    api: &Api,
    display: &mut Display,
    items: [&str; 4],
    pause: bool,
    note: &str,
    rom: &mut [u8],
) -> Option<usize> {
    let mut selected = 0;
    let mut dirty = true;
    let mut transfer = transfer::Transfer::new();
    let mut progress = 0;
    let mut drawn = None;
    let mut showing_qr = false;
    let mut last = api.now();
    loop {
        if dirty {
            draw(display, |px| {
                if showing_qr {
                    return ui::install_qr(px);
                }
                ui::menu(px, pause, items, selected, note)
            });
            dirty = false;
        }
        if !pause {
            if let Some(result) = transfer.poll(api, rom) {
                api.keep_screen_on(false);
                return Some(match result {
                    "ROM saved" => 4,
                    "Removed" => 6,
                    _ => 5,
                });
            }
            if transfer.size > 0 {
                if drawn.is_none() {
                    api.keep_screen_on(true)
                }
                if transfer.received != progress {
                    progress = transfer.received;
                    last = api.now();
                }
                if api.now().wrapping_sub(last) > 30000 {
                    transfer.cancel(api);
                    api.keep_screen_on(false);
                    return Some(5);
                }
                let step = transfer.received * 20 / transfer.size;
                if drawn != Some(step) {
                    draw(display, |px| {
                        ui::progress(px, transfer.received, transfer.size)
                    });
                    drawn = Some(step);
                }
            } else {
                last = api.now();
            }
        }
        let Some(event) = api.event(if transfer.size > 0 { 5 } else { 100 }) else {
            continue;
        };
        if showing_qr && transfer.size == 0 && matches!(event.kind, BUTTON | TOUCH_DOWN) {
            showing_qr = false;
            dirty = true;
            continue;
        }
        if event.kind == BUTTON {
            if transfer.size > 0 {
                transfer.cancel(api);
                api.keep_screen_on(false);
                return Some(5);
            }
            return if pause { Some(0) } else { None };
        }
        if transfer.size > 0 {
            continue;
        }
        match event.kind {
            RESUME => dirty = true,
            TOUCH_DOWN
                if !pause && (50..113).contains(&event.y) && (114..352).contains(&event.x) =>
            {
                showing_qr = true;
                dirty = true;
            }
            CROWN if !showing_qr => {
                selected = (selected + if event.delta > 0 { 1 } else { 3 }) % 4;
                dirty = true;
            }
            TOUCH_DOWN if (113..377).contains(&event.y) && (60..406).contains(&event.x) => {
                return Some((event.y - 113) as usize / 66);
            }
            TOUCH_DOWN if event.y >= 377 => return Some(selected),
            _ => {}
        }
    }
}

fn run(api: &'static Api) -> i32 {
    if api.width != 466 || api.height != 466 {
        return -95;
    }
    // The display and ROM arena share PSRAM. Reserve both framebuffers first.
    let mut display = match api.display() {
        Ok(display) => display,
        Err(DisplayError::OutOfMemory) => return -12,
        Err(DisplayError::Busy) => return -16,
        Err(DisplayError::Paused) => return -3,
        Err(DisplayError::Loader(code)) => return code,
        Err(DisplayError::Unsupported) => return -95,
    };
    let Ok(memory) = Memory::open(api) else {
        return -95;
    };
    let state_size = unsafe { machine_size() }.next_multiple_of(64);
    let snap_size = unsafe { snapshot_size() };
    let overhead = (state_size + snap_size).next_multiple_of(64);
    // Only whole cartridge sizes are usable. Leave surplus memory with the loader.
    let mut capacity = MAX_ROM;
    let mut arena = loop {
        let bytes = overhead + capacity;
        if let Ok(block) = memory.take(bytes..=bytes) {
            break block;
        }
        if capacity == 65536 {
            return -12;
        }
        capacity /= 2;
    };
    let size = arena.len();
    let (machine, rest) = arena.as_mut_slice().split_at_mut(state_size);
    let (snap, buffer) = rest.split_at_mut(snap_size);
    let rom = &mut buffer[..capacity];
    let state = machine.as_mut_ptr();
    api.own_back(true);
    let mut note = "BLE ready";
    loop {
        let mut titles = [[0u8; 15]; 4];
        let mut labels = [
            "Empty slot 1",
            "Empty slot 2",
            "Empty slot 3",
            "Empty slot 4",
        ];
        for (i, title) in titles.iter_mut().enumerate() {
            if Record::new(b'r', i as u32 + 1).title(api, title) {
                let name = core::str::from_utf8(title).unwrap().trim();
                labels[i] = if name.is_empty() { "Untitled" } else { name };
            }
        }
        let choice = choose(api, &mut display, labels, false, note, rom);
        let (length, id, key) = match choice {
            None => return 0,
            Some(4) => {
                note = "ROM saved";
                continue;
            }
            Some(6) => {
                note = "ROM removed";
                continue;
            }
            Some(5) => {
                note = "Upload failed";
                continue;
            }
            Some(slot) => {
                let mut record = Record::new(b'r', slot as u32 + 1);
                let (length, id, key) = record.cartridge(api);
                if length == 0 {
                    note = "Upload via BLE";
                    continue;
                }
                let loaded = if length <= capacity {
                    record.read(api, rom) == Ok(length)
                } else {
                    api.file_read(core::str::from_utf8(&key).unwrap(), 0, &mut rom[..16384])
                        == 16384
                };
                if !loaded {
                    note = "Read failed";
                    continue;
                }
                (length, id, key)
            }
        };
        if !valid(rom, length)
            || unsafe { boot(state, rom.as_mut_ptr(), length, capacity, key.as_ptr()) } == 0
        {
            note = "Bad cartridge";
            continue;
        }
        let mut save = Record::new(b'b', id);
        let mut point = Record::new(b's', id);
        let len = unsafe { battery_size(state) };
        if len > 0 {
            let data = unsafe { core::slice::from_raw_parts_mut(battery(state), len) };
            if !matches!(save.read(api,data),Ok(n) if n==0 || n==len) {
                note = "Bad save";
                continue;
            }
        }
        let mut message = "Tap to choose";
        let mut running = true;
        note = "BLE ready";
        loop {
            if running {
                api.keep_screen_on(true);
                let audio = api.audio_open(8) == 0;
                unsafe { speaker(state, audio as i32) };
                play(api, &mut display, state, size, &memory, audio);
                api.audio_close();
                api.keep_screen_on(false);
                running = false;
            }
            if unsafe { bank_failed(state) } != 0 {
                note = "Read failed";
                break;
            }
            let saved = len == 0
                || save.write(api, unsafe {
                    core::slice::from_raw_parts(battery(state), len)
                });
            if !saved {
                message = "Save failed"
            }
            match choose(
                api,
                &mut display,
                ["Resume", "Save state", "Load state", "Library"],
                true,
                message,
                &mut [],
            ) {
                Some(1) => {
                    let ok = unsafe { snapshot(state, snap.as_mut_ptr(), 0) } != 0
                        && point.write(api, snap);
                    message = if ok { "State saved" } else { "Save failed" };
                }
                Some(2) => {
                    if point.read(api, snap) == Ok(snap.len())
                        && unsafe { snapshot(state, snap.as_mut_ptr(), 1) } != 0
                    {
                        running = true;
                        message = "Tap to choose";
                    } else {
                        message = "No valid state"
                    }
                }
                Some(3) if saved => break,
                Some(3) => message = "Save failed",
                _ => {
                    running = true;
                    message = "Tap to choose"
                }
            }
        }
    }
}

fn play(
    api: &Api,
    display: &mut Display,
    state: *mut u8,
    size: usize,
    memory: &Memory,
    mut audio: bool,
) {
    let mut pending = 0usize;
    let mut retry_at = api.now().wrapping_add(150);
    let mut priming = true;
    let mut slow_us = 0u32;
    let mut began = api.now();
    // One video period in microseconds, rounded from 70224 / 4194304 s.
    const PERIOD: i32 = 16743;
    let mut last = began;
    let mut boost_at = began;
    let mut suspended = false;
    let mut paused = false;
    let mut debt = 0i32;
    let mut shown = 0u32;
    let mut skipped = 0u8;
    let mut skip_limit = 1;
    let mut rates = None;
    let mut core_time = 0u32;
    let mut buffers = [0usize; 2];
    let mut count = 0u32;
    let mut work = 0u32;
    let mut buttons = 0;
    let mut crown = 0;
    let mut crown_until = 0u32;
    let mut wait = 0;
    loop {
        // Keep crown and idle polling on the same deadline, even if the loader
        // wakes early. A suspended display still uses the longer sleep.
        let event = api.event(if paused { wait } else { wait.min(4) });
        if let Some(event) = &event {
            match event.kind {
                BUTTON => return,
                TOUCH_DOWN if event.y < 89 => return,
                TOUCH_DOWN => buttons = ui::button(event.x, event.y),
                TOUCH_UP => buttons = 0,
                CROWN => {
                    crown = if event.delta > 0 { 16 } else { 32 };
                    crown_until = api.now().wrapping_add(110);
                }
                PAUSE => {
                    suspended = true;
                    pending = 0;
                    priming = true;
                    buttons = 0;
                    crown = 0;
                }
                RESUME => {
                    suspended = false;
                    boost_at = api.now();
                    api.keep_screen_on(true);
                    buffers = [0; 2];
                }
                _ => {}
            }
        }
        let start = api.now();
        if !suspended && !paused && start.wrapping_sub(boost_at) >= 450 {
            unsafe { renew_input_boost() };
            boost_at = start;
        }
        if paused {
            last = start;
            began = start;
            paused = false;
        }
        if debt + (start.wrapping_sub(last).min(50) as i32 * 1000) < -1000 {
            wait = (-debt as u32 / 1000).saturating_sub(start.wrapping_sub(last));
            continue;
        }
        if start.wrapping_sub(crown_until) as i32 >= 0 {
            crown = 0;
        }
        let input = buttons | crown;
        // Account for actual CPU time after every emulated frame. Recheck
        // the crown and feed the speaker between catch-up frames as well.
        let elapsed_us = start.wrapping_sub(last).min(80) as i32 * 1000;
        last = start;
        let due = debt + elapsed_us;
        debt = due.min(3 * PERIOD - 1);
        let lost = (due - debt) as u32;
        slow_us = (slow_us * 3 + lost) / 4;

        // Even a small sustained deficit can keep debt above one period.
        // Target every other frame under load. If sustained time loss puts
        // game speed below ~90%, allow a third frame before drawing again.
        // Use separate thresholds to avoid toggling on small timing jitter.
        if slow_us > 2000 {
            skip_limit = 2;
        } else if slow_us < 600 {
            skip_limit = 1;
        }
        let lease = if debt >= PERIOD && skipped < skip_limit {
            Ok(None)
        } else {
            display.try_acquire()
        };
        let render = matches!(&lease, Ok(Some(_)));
        skipped = if render { 0 } else { skipped.saturating_add(1) };
        unsafe { advance(state, input, render as i32) };
        debt -= PERIOD;
        if unsafe { bank_failed(state) } != 0 {
            return;
        }
        if !audio && start.wrapping_sub(retry_at) as i32 >= 0 {
            api.audio_close();
            audio = api.audio_open(8) == 0;
            unsafe { speaker(state, audio as i32) };
            retry_at = start.wrapping_add(250);
            priming = true;
        }
        if audio {
            // Only app-image memory is accepted by the loader's speaker queue.
            static mut PCM: [u8; 3072] = [0; 3072];
            let pcm = unsafe { &mut *core::ptr::addr_of_mut!(PCM) };
            pending += unsafe {
                take_audio(
                    state,
                    pcm[pending..].as_mut_ptr(),
                    pcm.len() - pending,
                    (slow_us / 125) as usize,
                )
            };
            if pending >= 768 || (!priming && pending > 0) {
                priming = false;
                let written = api.audio_write(&pcm[..pending]);
                if written < 0 {
                    audio = false;
                    pending = 0;
                    retry_at = start.wrapping_add(150);
                    unsafe { speaker(state, 0) };
                } else {
                    let n = (written as usize).min(pending);
                    pcm.copy_within(n..pending, 0);
                    pending -= n;
                }
            }
        }
        core_time += api.now().wrapping_sub(start);
        let result = lease.and_then(|frame| {
            let Some(mut frame) = frame else {
                return Ok(());
            };
            let pixels = frame.pixels();
            let address = pixels.as_ptr() as usize;
            if !buffers.contains(&address) {
                ui::controls(pixels);
                buffers.rotate_right(1);
                buffers[0] = address;
            }
            unsafe { blit(state, pixels.as_mut_ptr()) };
            if let Some((speed, fps, ms)) = rates {
                ui::rates(pixels, speed, fps, ms);
            }
            frame.present()
        });
        wait = match result {
            Ok(()) => {
                let now = api.now();
                let cost = now.wrapping_sub(start);
                work = work.wrapping_add(cost);
                count += 1;
                shown += render as u32;
                let elapsed = now.wrapping_sub(began);
                if elapsed >= 1000 {
                    rates = Some((
                        (count * PERIOD as u32 + elapsed * 5) / (elapsed * 10),
                        (shown * 1000 + elapsed / 2) / elapsed,
                        (core_time + count / 2) / count,
                    ));
                    // The loader reads message bytes from the app image.
                    static mut REPORT: [u8; 32] = [0; 32];
                    let report = unsafe { &mut *core::ptr::addr_of_mut!(REPORT) };
                    report[..4].copy_from_slice(b"GBC4");
                    let free = memory.stats().map_or(0, |stats| stats.free_bytes);
                    for (chunk, value) in report[4..].chunks_exact_mut(4).zip([
                        count,
                        elapsed,
                        work,
                        size as u32,
                        free as u32,
                        shown,
                        core_time,
                    ]) {
                        chunk.copy_from_slice(&value.to_le_bytes());
                    }
                    api.send(report);
                    began = now;
                    count = 0;
                    shown = 0;
                    core_time = 0;
                    work = 0;
                }
                ((-debt).max(0) as u32 / 1000).saturating_sub(cost)
            }
            Err(DisplayError::Paused) => {
                pending = 0;
                priming = true;
                buffers = [0; 2];
                buttons = 0;
                skipped = 0;
                slow_us = 0;
                rates = None;
                paused = true;
                debt = 0;
                count = 0;
                shown = 0;
                core_time = 0;
                work = 0;
                50
            }
            Err(_) => return,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::{storage, ui};

    #[test]
    fn layout_matches_the_controls() {
        assert_eq!(ui::button(39, 192), 1);
        assert_eq!(ui::button(39, 274), 2);
        assert_eq!(ui::button(429, 192), 64);
        assert_eq!(ui::button(429, 274), 128);
        assert_eq!(ui::button(176, 410), 4);
        assert_eq!(ui::button(296, 410), 8);
    }

    #[test]
    fn cartridge_size_matches_the_header_even_when_banked() {
        let mut header = [0u8; 0x150];
        header[0x147] = 0x19;
        header[0x148] = 8;
        header[0x14d] = 0xc6;
        assert!(storage::valid(&header, 8 * 1024 * 1024));
        assert!(!storage::valid(&header, 2 * 1024 * 1024));
        assert!(!storage::valid(&header[..0x100], storage::MAX_ROM));
        header[0x134] ^= 1;
        assert!(!storage::valid(&header, storage::MAX_ROM));
    }

    #[test]
    fn upload_crc_is_independent_of_chunk_boundaries() {
        let state = storage::crc(b"1234");
        assert_eq!(storage::extend_crc(state, b"56789"), 0xcbf43926);
    }
}
