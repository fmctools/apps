#![cfg_attr(
    any(target_os = "none", wp2_sim),
    no_main,
    cfg_attr(target_os = "none", no_std)
)]

//! Dictate: hold the round button, speak, and release. The watch streams 8 kHz ADPCM to FMC Companion's
//! `audio.transcribe`, then saves the transcript into the package's document folder.

cmf_look::glyph_slots!(0);

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod browser;
#[cfg(any(target_os = "none", wp2_sim))]
mod capture;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod screen;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::browser::Action;
    use crate::capture::{Mic, Svc};
    use crate::model::{META_LEN, Model, SLOT_NAMES, Save, Screen, Wall};
    use crate::screen::{self, Input, Ui};
    use cmf_wp2_app::lv::Batch;
    use companion_rpc as rpc;
    use cmf_wp2_app::{Api, BUTTON, CROWN, FILE_CHUNK, LV, MSG_MAX, PAUSE, RESUME, STORE_MAX};
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    static mut MODEL: Model = Model::new();
    static mut MIC: Mic = Mic::new();
    static mut BLOB: [u8; STORE_MAX] = [0; STORE_MAX];

    fn wall(api: &Api) -> Wall {
        api.time().map(Wall::from_time).unwrap_or(Wall::ZERO)
    }

    fn write_file(api: &Api, name: &str, text: &[u8]) -> bool {
        let mut at = 0;
        let mut append = false;
        while at < text.len() {
            let end = (at + FILE_CHUNK).min(text.len());
            if api.file_write(name, &text[at..end], append) < 0 {
                let _ = api.file_delete(name);
                return false;
            }
            append = true;
            at = end;
        }
        true
    }

    fn load_local(api: &Api, m: &mut Model, slot: u8) -> bool {
        let n = api.file_read(
            SLOT_NAMES[slot as usize],
            0,
            &mut m.text[..rpc::TRANSCRIPT_MAX],
        );
        if n > 0 {
            m.text_len = n as usize;
            true
        } else {
            m.text_len = 0;
            false
        }
    }

    fn apply_cache_update(api: &Api, m: &mut Model, meta: &mut [u8; META_LEN]) -> bool {
        let Some(update) = m.take_cache_update() else {
            return false;
        };
        if let Some(slot) = update.write_slot {
            let text = &m.text[..m.text_len];
            if text.is_empty() || !write_file(api, SLOT_NAMES[slot as usize], text) {
                return false;
            }
        }
        let Some(n) = m.history.save(meta) else {
            return false;
        };
        if api.save(&meta[..n]) != 0 {
            return false;
        }
        if let Some(old) = update.delete_slot {
            let _ = api.file_delete(SLOT_NAMES[old as usize]);
        }
        true
    }

    fn select_note(api: &Api, m: &mut Model, index: usize) {
        let Some(e) = m.visible_history().get(index) else {
            return;
        };
        let local = Model::is_local_entry(&e);
        m.select_entry(&e);
        m.browser.busy = false;
        m.browser.failed = false;
        m.browser.more = false;
        m.browser.text_offset = 0;
        m.browser.revision = e.revision;
        if local {
            let _ = load_local(api, m, e.slot);
        } else {
            m.browser.start(Action::Read { doc: e.doc, offset: 0 }, api.now());
        }
    }

    fn finish_capture(api: &Api, mic: &mut Mic, m: &mut Model, flush: bool) {
        if flush {
            mic.flush(|b| m.on_block(b));
        }
        mic.close(api);
        if flush {
            m.input_done();
        }
    }

    fn service_capture(api: &Api, mic: &mut Mic, m: &mut Model) {
        let svc = mic.service(api, |b| m.on_block(b));
        let n = mic.total();
        let full = m.on_samples(n);
        match svc {
            Svc::MicFailed => {
                mic.close(api);
                m.mic_failed();
            }
            Svc::Full => finish_capture(api, mic, m, true),
            Svc::Run if full => finish_capture(api, mic, m, true),
            Svc::Run if !m.wants_capture() => mic.close(api),
            Svc::Run => {}
        }
    }

    fn start_capture(api: &Api, mic: &mut Mic, m: &mut Model) -> bool {
        if !mic.start(api) {
            m.mic_failed();
            return false;
        }
        m.begin_recording(api.now(), wall(api));
        true
    }

    fn release(api: &Api, mic: &mut Mic, m: &mut Model) {
        if mic.running() && m.wants_capture() {
            service_capture(api, mic, m);
        }
        if m.wants_capture() && m.release() {
            finish_capture(api, mic, m, true);
        }
    }

    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn back(api: &Api, mic: &mut Mic, m: &mut Model) -> bool {
        match m.screen {
            Screen::Home => {
                if mic.running() {
                    mic.close(api);
                }
                if let Some(cancel) = m.abandon() {
                    let _ = api.send(&cancel);
                }
                true
            }
            Screen::Recording | Screen::Processing => {
                if mic.running() {
                    mic.close(api);
                }
                if let Some(cancel) = m.abandon() {
                    let _ = api.send(&cancel);
                }
                false
            }
            Screen::Error => {
                if m.can_retry() || m.error_back() == Screen::Home {
                    if mic.running() {
                        mic.close(api);
                    }
                    if let Some(cancel) = m.abandon() {
                        let _ = api.send(&cancel);
                    }
                } else {
                    m.dismiss_error();
                }
                false
            }
            Screen::Result if m.reading => {
                m.screen = Screen::History;
                m.reading = false;
                false
            }
            Screen::Result => {
                if m.save != Save::Pending {
                    m.abandon();
                }
                false
            }
            Screen::History => {
                m.screen = Screen::Home;
                false
            }
            Screen::ConfirmDelete if m.delete_busy() => false,
            Screen::ConfirmDelete => {
                m.cancel_delete();
                m.screen = Screen::Result;
                false
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if screen::open_fonts(&mut b, &lv).is_err() {
            return 1;
        }

        let m = unsafe { &mut *addr_of_mut!(MODEL) };
        let mic = unsafe { &mut *addr_of_mut!(MIC) };
        let blob = unsafe { &mut *addr_of_mut!(BLOB) };
        const { assert!(META_LEN <= STORE_MAX) };
        m.new_note();
        let n = api.load(blob);
        if n > 0 {
            m.load_history(&blob[..n as usize]);
        }
        api.own_back(true);

        let mut ui: Option<Ui> = None;
        if screen::show(&mut b, &lv, &mut ui, m).is_err() {
            return 2;
        }
        let mut key = m.view_key();
        let mut screen_dirty = false;
        let mut drawn_at = api.now();
        let mut talk_held = false;
        let mut keep_on = false;

        loop {
            let now = api.now();
            m.tick(now);
            m.browser.tick(now);
            if let Some(msg) = m.browser.poll() {
                let rc = api.send(&msg);
                m.browser.sent(rc);
            }

            if mic.running() && !m.wants_capture() && m.screen != Screen::Processing {
                mic.close(api);
            }
            if m.screen == Screen::Recording {
                service_capture(api, mic, m);
            } else if mic.running() {
                mic.close(api);
            }
            if talk_held && !m.wants_capture() {
                talk_held = false;
            }
            loop {
                let Some(msg) = m.poll(now) else { break };
                let rc = api.send(&msg);
                m.sent(rc);
                if rc != 0 {
                    break;
                }
            }

            let next_key = m.view_key();
            if screen_dirty || next_key != key || ui.is_none() {
                if screen::show(&mut b, &lv, &mut ui, m).is_err() {
                    return 4;
                }
                key = next_key;
                screen_dirty = false;
                drawn_at = now;
            } else if m.screen == Screen::Recording && now.wrapping_sub(drawn_at) >= 100 {
                if let Some(s) = ui.as_ref() {
                    let _ = screen::update_recording(&mut b, &lv, s, m);
                }
                drawn_at = now;
            }

            let on = matches!(m.screen, Screen::Recording | Screen::Processing);
            if on != keep_on {
                api.keep_screen_on(on);
                keep_on = on;
            }
            let mut wait = m.wait(now);
            if m.browser.busy {
                wait = wait.min(50);
            }
            if m.screen == Screen::Recording {
                wait = wait.min(20);
            }

            let mut ev = api.event(wait);
            while let Some(e) = ev {
                let now = api.now();
                match e.kind {
                    BUTTON => {
                        if back(api, mic, m) {
                            return 0;
                        }
                        talk_held = false;
                    }
                    PAUSE => {
                        if mic.running() {
                            mic.close(api);
                        }
                        if m.save != Save::Pending {
                            if let Some(cancel) = m.abandon() {
                                let _ = api.send(&cancel);
                            }
                        }
                        talk_held = false;
                        api.keep_screen_on(false);
                        keep_on = false;
                        if !paused(api) {
                            return 0;
                        }
                    }
                    RESUME => {}
                    CROWN => {}
                    LV => {
                        let Some(action) = ui.as_ref().and_then(|u| screen::input(u, &e)) else {
                            ev = api.event(0);
                            continue;
                        };
                        match action {
                            Input::TalkDown
                                if m.screen == Screen::Home && m.save != Save::Pending =>
                            {
                                if start_capture(api, mic, m) {
                                    talk_held = true;
                                }
                            }
                            Input::TalkUp if talk_held => {
                                release(api, mic, m);
                                talk_held = false;
                            }
                            Input::NewNote if m.selected.is_some() => {
                                m.new_note();
                                m.screen = Screen::Home;
                            }
                            Input::History => {
                                m.open_history();
                                m.browser.start(
                                    Action::List { offset: 0, snapshot: 0 },
                                    now,
                                );
                            }
                            Input::Row(i) => {
                                select_note(api, m, i);
                            }
                            Input::Previous if !m.browser.busy => {
                                let offset = m.browser.prev_offset();
                                m.browser.start(
                                    Action::List {
                                        offset,
                                        snapshot: m.browser.snapshot,
                                    },
                                    now,
                                );
                            }
                            Input::Next if !m.browser.busy => {
                                let offset =
                                    m.browser.offset + m.browser.history.len as u32;
                                m.browser.start(
                                    Action::List {
                                        offset,
                                        snapshot: m.browser.snapshot,
                                    },
                                    now,
                                );
                            }
                            Input::Retry => {
                                if m.screen == Screen::Error {
                                    m.retry(now);
                                } else if m.screen == Screen::Result {
                                    m.retry(now);
                                } else {
                                    m.browser.retry(now);
                                }
                                screen_dirty = true;
                            }
                            Input::ReaderRetry if m.reading && !m.browser.busy => {
                                if let Some(doc) = m.selected {
                                    m.browser.start(
                                        Action::Read {
                                            doc,
                                            offset: m.browser.text_offset,
                                        },
                                        now,
                                    );
                                }
                            }
                            Input::LoadMore
                                if m.reading
                                    && !m.browser.busy
                                    && m.browser.more
                                    && m.selected.is_some() =>
                            {
                                if let Some(doc) = m.selected {
                                    m.browser.start(
                                        Action::Read {
                                            doc,
                                            offset: m.browser.text_offset
                                                + m.text_len as u32,
                                        },
                                        now,
                                    );
                                }
                            }
                            Input::LoadPrev
                                if m.reading
                                    && !m.browser.busy
                                    && m.browser.text_offset > 0
                                    && m.selected.is_some() =>
                            {
                                if let Some(doc) = m.selected {
                                    m.browser.start(
                                        Action::Read {
                                            doc,
                                            offset: m.browser
                                                .text_offset
                                                .saturating_sub(rpc::DOC_READ_MAX as u32),
                                        },
                                        now,
                                    );
                                }
                            }
                            Input::Done => {
                                if m.screen == Screen::Error {
                                    m.dismiss_error();
                                    screen_dirty = true;
                                } else if m.screen == Screen::Result {
                                    if m.reading {
                                        m.reading = false;
                                        m.screen = Screen::Home;
                                        screen_dirty = true;
                                    } else if m.save == Save::Pending {
                                    } else {
                                        m.abandon();
                                        screen_dirty = true;
                                    }
                                }
                            }
                            Input::Delete
                                if m.screen == Screen::Result
                                    && m.reading
                                    && m.can_delete() =>
                            {
                                if !m.browser.failed {
                                    m.screen = Screen::ConfirmDelete;
                                    screen_dirty = true;
                                }
                            }
                            Input::Cancel if m.screen == Screen::ConfirmDelete => {
                                if !m.delete_busy() {
                                    m.cancel_delete();
                                    m.screen = Screen::Result;
                                    screen_dirty = true;
                                }
                            }
                            Input::ConfirmDelete
                                if m.screen == Screen::ConfirmDelete && !m.delete_busy() =>
                            {
                                if m.delete_failed() {
                                    m.retry(now);
                                } else {
                                    m.start_delete(now);
                                }
                                screen_dirty = true;
                            }
                            _ => {}
                        }
                        ev = api.event(0);
                        break;
                    }
                    _ => {}
                }
                if e.kind != LV {
                    ev = api.event(0);
                }
            }
            let mut buf = [0u8; MSG_MAX];
            while let Some(msg) = api.recv(&mut buf) {
                if let Some(action) = m.browser.reply(msg, &mut m.text, &mut m.text_len) {
                    match action {
                        Action::List { .. } => {
                            screen_dirty = true;
                        }
                        Action::Read { .. } => {
                            if m.reading {
                                m.selected_revision = m.browser.revision;
                            }
                            screen_dirty = true;
                        }
                    }
                }
                if m.reply(msg, api.now()) {
                    let was_history = m.screen == Screen::History;
                    if apply_cache_update(api, m, (&mut blob[..META_LEN]).try_into().unwrap()) && was_history {
                        let offset = if m.browser.history.len == 0 && m.browser.offset > 0 {
                            m.browser.prev_offset()
                        } else {
                            m.browser.offset
                        };
                        m.browser.start(Action::List { offset, snapshot: 0 }, api.now());
                    }
                    // Pending polls and chunk acknowledgements change no visible state.
                    // The view key covers status changes. History can replace same-length rows.
                    screen_dirty |= was_history;
                }
            }
        }
    }
}
