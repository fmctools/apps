//! Nocturne Watch Remote for CMF Watch Pro 2.
//! Controls Nocturne Mobile (and Nocturne PC via Play Anywhere) over the FMC BLE app channel.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod model;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod screens;

cmf_wp2_app::bitmaps!();

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::model::*;
    use crate::screens::{self, Kind, Screen};
    use cmf_wp2_app::lv::{Batch, Lv, Obj, ROOT};
    use cmf_wp2_app::{
        Api, BUTTON, CROWN, LV, MEDIA_VOLUME_DOWN, MEDIA_VOLUME_UP, MESSAGE, MSG_MAX, PAUSE, RESUME,
    };

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    const HELLO_MS: u32 = 600;
    const HELLO_MAX_MS: u32 = 3000;
    const IDLE_MS: u32 = 4000;
    const ROLL_MS: u32 = 60;
    const ROLL_PX: i16 = 3;
    const ROLL_HOLD_MS: u32 = 1400;
    const BACK_GAP_MS: u32 = 250;
    const VOL_FLASH_MS: u32 = 1800;
    const VOL_STEP: u8 = 5;
    const WIDGET_VALUE: usize = 40;

    static mut MODEL: Model = Model::new();

    fn after(now: u32, t: u32) -> bool {
        (now.wrapping_sub(t) as i32) >= 0
    }

    fn fit(text: &str, buf: &mut [u8]) -> usize {
        let mut n = text.len().min(buf.len() - 1);
        while n > 0 && !text.is_char_boundary(n) {
            n -= 1;
        }
        buf[..n].copy_from_slice(&text.as_bytes()[..n]);
        n
    }

    fn format_vol(vol: u8, buf: &mut [u8; 10]) -> &str {
        let v = vol.min(100);
        buf[0..4].copy_from_slice(b"VOL ");
        let len = if v == 100 {
            buf[4..7].copy_from_slice(b"100");
            7
        } else if v >= 10 {
            buf[4] = b'0' + (v / 10);
            buf[5] = b'0' + (v % 10);
            6
        } else {
            buf[4] = b'0' + v;
            5
        };
        buf[len] = b'%';
        core::str::from_utf8(&buf[..len + 1]).unwrap_or("VOL")
    }

    struct App {
        api: &'static Api,
        lv: Lv,
        b: Batch,
        s: Screen,
        m: &'static mut Model,
        heard: bool,
        tries: u8,
        next_hello: u32,
        last_colour: u16,
        title_seen: [u8; TITLE_MAX],
        title_len: u8,
        roll_x: i16,
        roll_at: u32,
        roll_hold: bool,
        last_now: u8,
        queue_seen: u8,
        devices_seen: u8,
        browse_seen: u8,
        browse_loading: bool,
        devices_from_home: bool,
        query: [u8; QUERY_MAX],
        query_len: u8,
        vol_until: u32,
        last_back: u32,
        on_page: bool,
        widget_value: [u8; WIDGET_VALUE],
        widget_len: u8,
        quit: bool,
    }

    impl App {
        fn now(&self) -> u32 {
            self.api.now()
        }

        fn send(&self, data: &[u8]) {
            self.api.send(data);
        }

        fn badge_text<'a>(&'a self, now_ms: u32, vol_buf: &'a mut [u8; 10]) -> &'a str {
            if self.vol_until != 0 && !after(now_ms, self.vol_until) {
                return format_vol(self.m.now.vol, vol_buf);
            }
            if !self.m.alive(now_ms) && self.m.ever_rx {
                return "OFFLINE";
            }
            let q = self.m.now.quality();
            if q.is_empty() {
                "NOCTURNE"
            } else {
                q
            }
        }

        fn go(&mut self, kind: Kind) {
            let now_ms = self.now();
            let mut vol_buf = [0u8; 10];
            let mut badge_copy = [0u8; 16];
            let badge_len = {
                let s = self.badge_text(now_ms, &mut vol_buf);
                fit(s, &mut badge_copy)
            };
            let badge_str = core::str::from_utf8(&badge_copy[..badge_len]).unwrap_or("");

            let App { b, lv, s, m, .. } = self;
            let mut flush = |b: &mut Batch| b.submit(lv);
            if screens::leave(b, s).is_ok() {
                s.page = ROOT;
                s.title = ROOT;
                s.back_btn = ROOT;
                s.queue_btn = ROOT;
                s.devices_btn = ROOT;
                s.like_btn = ROOT;
                s.like_off_icon = ROOT;
                s.like_on_icon = ROOT;
                s.row_count = 0;
                s.key_count = 0;
                s.device_count = 0;
            }
            let q_str = core::str::from_utf8(&self.query[..self.query_len as usize]).unwrap_or("");
            let built = match kind {
                Kind::Home => screens::home(b, &mut flush, m),
                Kind::Controller => screens::controller(b, &mut flush, m, badge_str),
                Kind::Library => screens::library(b, &mut flush),
                Kind::List => screens::list(b, &mut flush, m, self.browse_loading),
                Kind::Search => screens::search(b, &mut flush, q_str),
                Kind::Queue => screens::queue(b, &mut flush, m),
                Kind::Devices => screens::devices(b, &mut flush, m),
            };
            if let Ok(next) = built {
                *s = next;
            } else if let Ok(fallback) = screens::notice(b, &mut flush) {
                *s = fallback;
            }
            let _ = b.submit(lv);
            self.last_now = self.m.now_version;
            self.last_colour = self.m.now.colour;
            self.queue_seen = self.m.queue_version;
            self.devices_seen = self.m.devices_version;
            self.browse_seen = self.m.browse_version;
            let n = (self.m.now.tlen as usize).min(TITLE_MAX);
            self.title_seen = [0; TITLE_MAX];
            self.title_seen[..n].copy_from_slice(&self.m.now.title[..n]);
            self.title_len = n as u8;
            self.roll_reset();
            self.widget();
        }

        fn roll_reset(&mut self) {
            self.roll_x = 0;
            self.roll_hold = true;
            self.roll_at = self.now().wrapping_add(ROLL_HOLD_MS);
        }

        fn roll_step(&mut self, now_ms: u32) {
            if self.s.kind != Kind::Controller || !screens::title_rolls(self.m.now.title()) {
                return;
            }
            if !after(now_ms, self.roll_at) {
                return;
            }
            let max_x = (screens::title_width(self.m.now.title()) - screens::TITLE_BOX + 24).max(0)
                as i16;
            if self.roll_hold {
                self.roll_hold = false;
                if self.roll_x > 0 {
                    self.roll_x = 0;
                    self.roll_hold = true;
                    self.roll_at = now_ms.wrapping_add(ROLL_HOLD_MS);
                } else {
                    self.roll_x = ROLL_PX.min(max_x);
                    self.roll_at = now_ms.wrapping_add(ROLL_MS);
                }
            } else if self.roll_x >= max_x {
                self.roll_hold = true;
                self.roll_at = now_ms.wrapping_add(ROLL_HOLD_MS);
            } else {
                self.roll_x = (self.roll_x + ROLL_PX).min(max_x);
                self.roll_at = now_ms.wrapping_add(ROLL_MS);
            }
            let _ = screens::roll_to(&mut self.b, &self.s, self.roll_x);
            let _ = self.b.submit(&self.lv);
        }

        fn widget(&mut self) {
            let mut buf = [0u8; WIDGET_VALUE];
            let n = fit(self.m.now.title(), &mut buf);
            if n == self.widget_len as usize && buf[..n] == self.widget_value[..n] {
                return;
            }
            self.widget_value = buf;
            self.widget_len = n as u8;
            if let Ok(text) = core::str::from_utf8(&buf[..n]) {
                let _ = self.api.widget("Nocturne", text);
            }
        }

        fn refresh_controller(&mut self, now_ms: u32) {
            if self.s.kind != Kind::Controller {
                return;
            }
            if self.m.now.colour != self.last_colour {
                self.go(Kind::Controller);
                return;
            }
            let mut vol_buf = [0u8; 10];
            let mut badge_copy = [0u8; 16];
            let badge_len = {
                let s = self.badge_text(now_ms, &mut vol_buf);
                fit(s, &mut badge_copy)
            };
            let badge_str = core::str::from_utf8(&badge_copy[..badge_len]).unwrap_or("");

            let title_changed = {
                let n = (self.m.now.tlen as usize).min(TITLE_MAX);
                n != self.title_len as usize || self.m.now.title[..n] != self.title_seen[..n]
            };
            if title_changed {
                let n = (self.m.now.tlen as usize).min(TITLE_MAX);
                self.title_seen = [0; TITLE_MAX];
                self.title_seen[..n].copy_from_slice(&self.m.now.title[..n]);
                self.title_len = n as u8;
                let _ = screens::show_track(&mut self.b, &self.s, self.m.now.title());
                self.roll_reset();
                self.widget();
            }
            let App { b, lv, s, m, .. } = self;
            let mut flush = |b: &mut Batch| b.submit(lv);
            let _ = screens::show_now(b, &mut flush, s, m, badge_str, true);
            let _ = b.submit(lv);
            self.last_now = self.m.now_version;
        }

        fn on_crown(&mut self, delta: i16) {
            if self.s.kind != Kind::Controller || delta == 0 {
                return;
            }
            let up = delta > 0;
            let next_vol = if up {
                self.m.now.vol.saturating_add(VOL_STEP).min(100)
            } else {
                self.m.now.vol.saturating_sub(VOL_STEP)
            };
            self.m.now.vol = next_vol;
            let _ = self.api.media_key(if up { MEDIA_VOLUME_UP } else { MEDIA_VOLUME_DOWN });
            self.send(&enc_volume(next_vol));
            let now_ms = self.now();
            self.vol_until = now_ms.wrapping_add(VOL_FLASH_MS);
            let mut vol_buf = [0u8; 10];
            let label = format_vol(next_vol, &mut vol_buf);
            let _ = screens::show_badge(&mut self.b, &self.s, label);
            let _ = screens::show_volume(&mut self.b, &self.s, next_vol, true);
            let _ = self.b.submit(&self.lv);
        }

        fn open_browse(&mut self, cat: u8, sub: u8, title: &str) {
            self.m.browse_cat = cat;
            self.m.browse_sub = sub;
            self.m.browse_count = 0;
            self.m.browse_flags = 0;
            self.m.browse_title = [0; DEV_NAME_MAX];
            let n = title.len().min(DEV_NAME_MAX);
            self.m.browse_title[..n].copy_from_slice(&title.as_bytes()[..n]);
            self.m.browse_title_len = n as u8;
            self.browse_loading = true;
            self.send(&enc_browse_req(cat, sub));
            self.go(Kind::List);
        }

        fn on_click(&mut self, id: u16) {
            let obj = Obj(id);
            if obj == self.s.back_btn {
                self.go_back();
                return;
            }
            match self.s.kind {
                Kind::Home => {
                    for i in 0..self.s.row_count as usize {
                        if self.s.rows[i] == obj {
                            match i {
                                0 => self.go(Kind::Controller),
                                1 => self.go(Kind::Library),
                                2 => self.go(Kind::Search),
                                3 => {
                                    self.devices_from_home = true;
                                    self.send(&enc_devices_req());
                                    self.go(Kind::Devices);
                                }
                                _ => {}
                            }
                            return;
                        }
                    }
                }
                Kind::Library => {
                    for i in 0..self.s.row_count as usize {
                        if self.s.rows[i] == obj {
                            match i {
                                0 => self.open_browse(CAT_QUICK_PICKS, SUB_NONE, "Quick picks"),
                                1 => self.open_browse(CAT_LISTEN_AGAIN, SUB_NONE, "Listen again"),
                                2 => self.open_browse(CAT_LIKED, SUB_NONE, "Liked songs"),
                                3 => self.open_browse(CAT_PLAYLISTS, SUB_NONE, "Playlists"),
                                4 => self.open_browse(CAT_OFFLINE, SUB_NONE, "Offline"),
                                _ => {}
                            }
                            return;
                        }
                    }
                }
                Kind::List => {
                    for i in 0..self.s.row_count as usize {
                        if self.s.rows[i] == obj {
                            if self.m.browse_is_folder() {
                                let cat = self.m.browse_cat;
                                let mut tbuf = [0u8; DEV_NAME_MAX];
                                let tn = fit(self.m.browse_items[i].title(), &mut tbuf);
                                let title = core::str::from_utf8(&tbuf[..tn]).unwrap_or("Playlist");
                                self.open_browse(cat, i as u8, title);
                            } else {
                                self.send(&enc_browse_play(self.m.browse_cat, self.m.browse_sub, i as u8));
                                self.go(Kind::Controller);
                            }
                            return;
                        }
                    }
                }
                Kind::Search => {
                    let Some(code) = screens::key_at(&self.s, id) else {
                        return;
                    };
                    match code {
                        screens::KEY_DEL => {
                            if self.query_len > 0 {
                                self.query_len -= 1;
                            }
                        }
                        screens::KEY_SPACE => {
                            if (self.query_len as usize) < QUERY_MAX && self.query_len > 0 {
                                self.query[self.query_len as usize] = b' ';
                                self.query_len += 1;
                            }
                        }
                        screens::KEY_GO => {
                            if self.query_len > 0 {
                                let mut pkt = [0u8; 4 + QUERY_MAX];
                                let q = core::str::from_utf8(&self.query[..self.query_len as usize])
                                    .unwrap_or("");
                                let len = enc_search_req(q, &mut pkt);
                                self.m.browse_cat = CAT_SEARCH;
                                self.m.browse_sub = SUB_NONE;
                                self.m.browse_count = 0;
                                self.m.browse_flags = 0;
                                self.m.browse_title = [0; DEV_NAME_MAX];
                                self.m.browse_title[..6].copy_from_slice(b"Search");
                                self.m.browse_title_len = 6;
                                self.browse_loading = true;
                                self.send(&pkt[..len]);
                                self.go(Kind::List);
                            }
                            return;
                        }
                        letter if letter < 26 => {
                            if (self.query_len as usize) < QUERY_MAX {
                                self.query[self.query_len as usize] = b'a' + letter;
                                self.query_len += 1;
                            }
                        }
                        _ => return,
                    }
                    let q = core::str::from_utf8(&self.query[..self.query_len as usize]).unwrap_or("");
                    let _ = screens::show_query(&mut self.b, &self.s, q);
                    let _ = self.b.submit(&self.lv);
                }
                Kind::Controller => {
                    if obj == self.s.play {
                        self.send(&enc_transport(CMD_TOGGLE));
                    } else if obj == self.s.next {
                        self.send(&enc_transport(CMD_NEXT));
                    } else if obj == self.s.prev {
                        self.send(&enc_transport(CMD_PREV));
                    } else if obj == self.s.like_btn {
                        self.m.now.liked = !self.m.now.liked;
                        let _ = screens::show_like(&mut self.b, &self.s, self.m.now.liked);
                        let _ = self.b.submit(&self.lv);
                        self.send(&enc_transport(CMD_LIKE));
                    } else if obj == self.s.queue_btn {
                        self.send(&enc_queue_req());
                        self.go(Kind::Queue);
                    } else if obj == self.s.devices_btn {
                        self.devices_from_home = false;
                        self.send(&enc_devices_req());
                        self.go(Kind::Devices);
                    }
                }
                Kind::Queue => {
                    for i in 0..self.s.row_count as usize {
                        if self.s.rows[i] == obj {
                            self.send(&enc_queue_play(i as u8));
                            self.go(Kind::Controller);
                            return;
                        }
                    }
                }
                Kind::Devices => {
                    for i in 0..self.s.device_count as usize {
                        if self.s.device_rows[i] == obj {
                            self.send(&enc_device_select(i as u8));
                            self.go(Kind::Controller);
                            return;
                        }
                    }
                }
            }
        }

        fn go_back(&mut self) {
            let now_ms = self.now();
            if now_ms.wrapping_sub(self.last_back) < BACK_GAP_MS {
                return;
            }
            self.last_back = now_ms;
            match self.s.kind {
                Kind::Queue => self.go(Kind::Controller),
                Kind::Devices => self.go(if self.devices_from_home { Kind::Home } else { Kind::Controller }),
                Kind::List => {
                    if self.m.browse_cat == CAT_PLAYLISTS && self.m.browse_sub != SUB_NONE {
                        self.open_browse(CAT_PLAYLISTS, SUB_NONE, "Playlists");
                    } else if self.m.browse_cat == CAT_SEARCH {
                        self.go(Kind::Search);
                    } else {
                        self.go(Kind::Library);
                    }
                }
                Kind::Library | Kind::Search => self.go(Kind::Home),
                Kind::Controller => {
                    if !self.on_page {
                        self.go(Kind::Home);
                    }
                }
                Kind::Home => {
                    if !self.on_page {
                        self.quit = true;
                    }
                }
            }
        }

        fn drain_messages(&mut self) {
            let mut buf = [0u8; MSG_MAX];
            let now_ms = self.now();
            let mut got_now = false;
            let mut got_queue = false;
            let mut got_devices = false;
            let mut got_browse = false;
            while let Some(msg) = self.api.recv(&mut buf) {
                if let Some(kind) = self.m.apply(msg, now_ms) {
                    self.heard = true;
                    match kind {
                        NOW => got_now = true,
                        QUEUE | QUEUE_ITEMS => got_queue = true,
                        DEVICES => got_devices = true,
                        LIST_HDR | LIST_ITEMS => {
                            self.browse_loading = false;
                            got_browse = true;
                        }
                        _ => {}
                    }
                }
            }
            if got_now && self.s.kind == Kind::Controller {
                self.refresh_controller(now_ms);
            }
            if got_queue && self.s.kind == Kind::Queue && self.m.queue_version != self.queue_seen {
                self.go(Kind::Queue);
            }
            if got_devices
                && self.s.kind == Kind::Devices
                && self.m.devices_version != self.devices_seen
            {
                self.go(Kind::Devices);
            }
            if got_browse && self.s.kind == Kind::List && self.m.browse_version != self.browse_seen {
                self.go(Kind::List);
            }
        }

        fn run(&mut self) {
            let _ = screens::fonts(&mut self.b);
            let _ = self.b.submit(&self.lv);
            let _ = screens::theme(&mut self.b);
            let _ = self.b.submit(&self.lv);

            self.on_page = self.api.on_page();
            if !self.on_page {
                self.api.own_back(true);
            }

            // Page mode opens straight into the player; app mode opens on the Start menu.
            self.go(if self.on_page { Kind::Controller } else { Kind::Home });
            self.send(&enc_hello());
            self.next_hello = self.now().wrapping_add(HELLO_MS);

            while !self.quit {
                let now_ms = self.now();
                let mut wait = IDLE_MS;
                if !self.heard {
                    let rem = self.next_hello.saturating_sub(now_ms);
                    wait = wait.min(rem.max(50));
                }
                if self.s.kind == Kind::Controller && screens::title_rolls(self.m.now.title()) {
                    let rem = self.roll_at.saturating_sub(now_ms);
                    wait = wait.min(rem.max(30));
                }
                if self.vol_until != 0 && !after(now_ms, self.vol_until) {
                    let rem = self.vol_until.saturating_sub(now_ms);
                    wait = wait.min(rem.max(50));
                }

                if let Some(ev) = self.api.event(wait) {
                    match ev.kind {
                        MESSAGE => self.drain_messages(),
                        LV if ev.y == screens::CLICKED => self.on_click(ev.x as u16),
                        CROWN => self.on_crown(ev.delta),
                        BUTTON => self.go_back(),
                        RESUME => {
                            self.heard = false;
                            self.tries = 0;
                            self.send(&enc_hello());
                            self.next_hello = self.now().wrapping_add(HELLO_MS);
                        }
                        PAUSE => {}
                        _ => {}
                    }
                }

                let now_ms = self.now();
                if !self.heard && after(now_ms, self.next_hello) {
                    self.send(&enc_hello());
                    self.tries = self.tries.saturating_add(1);
                    let delay = (HELLO_MS << self.tries.min(3)).min(HELLO_MAX_MS);
                    self.next_hello = now_ms.wrapping_add(delay);
                }
                if self.vol_until != 0 && after(now_ms, self.vol_until) {
                    self.vol_until = 0;
                    self.refresh_controller(now_ms);
                }
                self.roll_step(now_ms);
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(b) = Batch::new() else { return -1 };
        // SAFETY: single-threaded watch app entry point; `MODEL` is owned exclusively by `App`.
        let m = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        let mut app = App {
            api,
            lv,
            b,
            s: Screen::empty(),
            m,
            heard: false,
            tries: 0,
            next_hello: 0,
            last_colour: 0,
            title_seen: [0; TITLE_MAX],
            title_len: 0,
            roll_x: 0,
            roll_at: 0,
            roll_hold: true,
            last_now: 0,
            queue_seen: 0,
            devices_seen: 0,
            browse_seen: 0,
            browse_loading: false,
            devices_from_home: false,
            query: [0; QUERY_MAX],
            query_len: 0,
            vol_until: 0,
            last_back: 0,
            on_page: false,
            widget_value: [0; WIDGET_VALUE],
            widget_len: 0,
            quit: false,
        };
        app.run();
        0
    }
}
