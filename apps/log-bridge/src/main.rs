#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod proto;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::proto::{
        parse_cmd, Cmd, Line, LogRing, Scroll, LINE_H, LOG_LINE, MSG_MAX, VIEW_H, VIEW_TOP,
    };
    use cmf_wp2_app::{
        Api, Diag, BUTTON, CROWN, GPS, MESSAGE, PAUSE, RESUME, TOUCH_UP,
    };
    use core::fmt::Write;
    use core::ptr::addr_of_mut;

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const VIEW_BOT: i32 = VIEW_TOP + VIEW_H;
    const FRAME_MS: u32 = 28;
    const IDLE_POLL_MS: u32 = 250;
    const SNAP_INTERVAL_S: u32 = 5;

    static mut RING: LogRing = LogRing::new();
    static mut SCROLL: Scroll = Scroll::new();

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Snap {
        ms_s: u32,
        diag: Option<Diag>,
        bat: u8,
    }

    fn snapshot(api: &Api) -> Snap {
        Snap {
            ms_s: api.now() / 1000,
            diag: api.diag(),
            bat: api.battery().map_or(0, |b| b.percent),
        }
    }

    fn log_push(line: &Line<LOG_LINE>) {
        let ring = unsafe { &mut *addr_of_mut!(RING) };
        let scroll = unsafe { &mut *addr_of_mut!(SCROLL) };
        ring.push(line.bytes());
        scroll.on_push(1, ring.len());
    }

    fn flush(api: &Api) -> i32 {
        let ring = unsafe { &mut *addr_of_mut!(RING) };
        let mut last_rc = 0;
        while let Some(msg) = ring.peek_unsent() {
            let rc = api.send(msg);
            last_rc = rc;
            if rc == 0 {
                ring.pop_sent();
            } else {
                break;
            }
        }
        last_rc
    }

    fn emit_snap(api: &Api, s: &Snap, gps_rc: i32, evt_cnt: u32, tag: &str) {
        let mut l = Line::<LOG_LINE>::new();
        if let Some(d) = s.diag {
            let st = d.gps_state;
            let _ = write!(
                l,
                "{tag} t={} st=[{},{},{},{},{},{}] rc={} evt={}",
                s.ms_s, st[0], st[1], st[2], st[3], st[4], st[5], gps_rc, evt_cnt
            );
            log_push(&l);

            l = Line::new();
            let _ = write!(
                l,
                "LINK t={} ble={} ph={} host={} p62={} bat={}%",
                s.ms_s,
                u8::from(d.ble_connected()),
                u8::from(d.phone_linked()),
                u8::from(d.host_listening()),
                d.p62_nonzero,
                s.bat,
            );
            log_push(&l);

            l = Line::new();
            let _ = write!(
                l,
                "INFO t={} fix={} sat={} ttff={} snr={}/{}/{}",
                s.ms_s, d.gps_fix, d.gps_sats, d.gps_ttff_s, d.gps_snr_cnt, d.gps_snr_nz, d.gps_snr_max
            );
            log_push(&l);
        } else {
            let _ = write!(
                l,
                "{tag} t={} rc={} evt={} bat={}% (diag N/A)",
                s.ms_s, gps_rc, evt_cnt, s.bat
            );
            log_push(&l);
        }

        l = Line::new();
        match api.gps_fix() {
            Some(f) => {
                let _ = write!(
                    l,
                    "FIX t={} ms={} f={} sat={} ttff={}",
                    s.ms_s, f.ms, f.fix, f.sats, f.ttff_s
                );
            }
            None => {
                let _ = write!(l, "FIX t={} None", s.ms_s);
            }
        }
        log_push(&l);
    }

    fn mode_name(m: u8) -> &'static str {
        match m {
            0 => "OFF",
            1 => "Nrm",
            2 => "EPO",
            3 => "FW",
            4 => "M4",
            5 => "M5",
            _ => "Unk",
        }
    }

    fn rc_text(rc: i32) -> &'static str {
        match rc {
            0 => "OK",
            -1 => "NoPerm",
            -11 => "Busy",
            -22 => "OldLoader",
            -95 => "NoSup",
            -107 => "NoBLE",
            _ => "Err",
        }
    }

    fn draw_row(api: &Api, x: i16, y: i16, clear_x: i16, clear_w: u16, txt: &str, color: u16) {
        api.rect(clear_x, y - 2, clear_w, 20, 0x0000);
        api.text(x, y, txt, color);
    }

    fn draw_header(api: &Api, s: &Snap, on: bool, gps_rc: i32, evt_cnt: u32, send_rc: i32, full: bool) {
        if full {
            let mut l = Line::<20>::new();
            let _ = write!(l, "LOG BRIDGE v1.{}", api.abi_minor);
            draw_row(api, 121, 36, 108, 250, l.as_str(), 0x07FF);
            api.rect(32, 200, 402, 2, 0x39E7);
        }

        let d = s.diag.unwrap_or_default();
        let mut l = Line::<24>::new();
        let host = if send_rc == 0 {
            "Host:OK"
        } else if send_rc == -107 {
            "Host:Wait"
        } else {
            "Host:Err"
        };
        let phone = if d.phone_linked() { "Ph:UP" } else { "Ph:DOWN" };
        let _ = write!(l, "{host}  {phone}");
        draw_row(api, 82, 62, 74, 318, l.as_str(), if send_rc == 0 { 0x07E0 } else { 0xFFE0 });

        l = Line::new();
        let _ = write!(
            l,
            "BLE:{} K:{} Bat:{}%",
            if d.ble_connected() { "ON" } else { "OFF" },
            if d.host_listening() { "ON" } else { "OFF" },
            s.bat
        );
        draw_row(
            api,
            72,
            86,
            52,
            362,
            l.as_str(),
            if d.ble_connected() { 0x07E0 } else { 0xFFFF },
        );

        l = Line::new();
        let _ = write!(
            l,
            "GPS:{} {} ({})",
            if on { "ReqON" } else { "ReqOFF" },
            rc_text(gps_rc),
            gps_rc
        );
        draw_row(api, 52, 110, 40, 386, l.as_str(), if gps_rc == 0 { 0xFFFF } else { 0xF800 });

        l = Line::new();
        let st = d.gps_state;
        let _ = write!(
            l,
            "HW:{} Act:{} Spc:{}",
            mode_name(st[1]),
            mode_name(st[2]),
            mode_name(st[3])
        );
        draw_row(api, 57, 134, 30, 406, l.as_str(), if st[2] != 0 { 0x07E0 } else { 0xFD20 });

        l = Line::new();
        if d.gps_fix > 0 {
            let _ = write!(l, "FIX:LOCKED {} sat {}s", d.gps_sats, d.gps_ttff_s);
        } else {
            let _ = write!(l, "FIX:NONE snr={}/{}", d.gps_snr_cnt, d.gps_snr_max);
        }
        draw_row(api, 46, 158, 24, 418, l.as_str(), if d.gps_fix > 0 { 0x07E0 } else { 0xFD20 });

        l = Line::new();
        let _ = write!(l, "Evt:{} {}s Tap:GPS", evt_cnt, s.ms_s);
        draw_row(api, 46, 180, 24, 418, l.as_str(), 0x8410);
    }

    fn draw_logs_smooth(api: &Api, ring: &LogRing, scroll: &Scroll) {
        let base_px = scroll.cur_px;
        let first = (base_px / LINE_H).max(0) as usize;
        let frac = base_px % LINE_H;
        let count = ring.len();

        let mut cur_y = VIEW_TOP;
        let mut need_top_mask = false;
        let mut need_bot_mask = false;

        for slot in 0..8usize {
            let idx = first + slot;
            let line_y = VIEW_TOP - frac + (slot as i32) * LINE_H;
            if line_y >= VIEW_BOT {
                break;
            }
            let band_top = line_y.max(VIEW_TOP);
            let band_bot = (line_y + LINE_H).min(VIEW_BOT);
            if band_top < band_bot {
                api.rect(46, band_top as i16, 356, (band_bot - band_top) as u16, 0x0000);
                cur_y = cur_y.max(band_bot);
            }
            if let Some(txt) = ring.recent(idx) {
                if line_y < VIEW_TOP {
                    need_top_mask = true;
                }
                if line_y + 16 > VIEW_BOT {
                    need_bot_mask = true;
                }
                let mut n = txt.len().min(21);
                while !txt.is_char_boundary(n) {
                    n -= 1;
                }
                let show = &txt[..n];
                let color = if idx == 0 { 0xFFFF } else { 0xCE59 };
                api.text(58, line_y as i16, show, color);
            }
        }
        if cur_y < VIEW_BOT {
            api.rect(46, cur_y as i16, 356, (VIEW_BOT - cur_y) as u16, 0x0000);
        }

        if need_top_mask {
            api.rect(46, 202, 360, (VIEW_TOP - 202) as u16, 0x0000);
        }
        if need_bot_mask {
            api.rect(46, VIEW_BOT as i16, 360, 18, 0x0000);
        }

        let track_y: i16 = 228;
        let track_h: i32 = 156;
        api.rect(404, track_y, 4, track_h as u16, 0x18E3);
        let max_px = Scroll::max_px(count);
        if max_px > 0 {
            let total_px = max_px + VIEW_H;
            let thumb_h = ((VIEW_H * track_h) / total_px).clamp(18, track_h);
            let travel = track_h - thumb_h;
            let thumb_y = track_y + ((base_px * travel) / max_px) as i16;
            api.rect(
                404,
                thumb_y,
                4,
                thumb_h as u16,
                if scroll.at_live() { 0x07E0 } else { 0x07FF },
            );
        } else {
            api.rect(404, track_y, 4, track_h as u16, 0x39E7);
        }

        let mut fl = Line::<20>::new();
        let vis_first = (first + 1).min(count);
        let vis_last = (first + 7).min(count);
        if scroll.at_live() {
            let _ = write!(fl, "LIVE {}-{}/{}", vis_first, vis_last, count);
        } else {
            let _ = write!(fl, "LOG {}-{}/{}", vis_first, vis_last, count);
        }
        let s = fl.as_str();
        let fx = (233 - (s.len() as i16 * 8)).max(84);
        draw_row(
            api,
            fx,
            414,
            80,
            306,
            s,
            if scroll.at_live() { 0x07E0 } else { 0x07FF },
        );
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct HeaderKey {
        snap: Snap,
        on: bool,
        gps_rc: i32,
        evt_cnt: u32,
        send_rc: i32,
    }

    fn main(api: &'static Api) -> i32 {
        api.keep_screen_on(true);
        let mut gps_on = true;
        let mut gps_rc = api.gps(true);
        let mut evt_cnt = 0u32;

        let mut prev = snapshot(api);
        let mut boot = Line::<LOG_LINE>::new();
        let _ = write!(
            boot,
            "BOOT abi={}.{} gps_rc={} diag={}",
            api.abi,
            api.abi_minor,
            gps_rc,
            u8::from(prev.diag.is_some()),
        );
        log_push(&boot);
        emit_snap(api, &prev, gps_rc, evt_cnt, "INIT");
        let mut send_rc = flush(api);

        let mut last_beat = prev.ms_s;
        let mut last_frame_ms = api.now();
        let mut msg_buf = [0u8; MSG_MAX];

        let mut drawn_hdr: Option<HeaderKey> = None;
        let mut drawn_gen: u32 = 0;
        let mut drawn_px: i32 = -1;
        let mut need_full = true;

        loop {
            let ring = unsafe { &*addr_of_mut!(RING) };
            let scroll = unsafe { &*addr_of_mut!(SCROLL) };
            let cur_hdr = HeaderKey {
                snap: prev,
                on: gps_on,
                gps_rc,
                evt_cnt,
                send_rc,
            };
            let hdr_dirty = need_full || drawn_hdr != Some(cur_hdr);
            let logs_dirty = need_full || drawn_gen != ring.generation() || drawn_px != scroll.cur_px;

            if hdr_dirty || logs_dirty {
                if need_full {
                    api.rect(0, 0, api.width, api.height, 0x0000);
                }
                if hdr_dirty {
                    draw_header(api, &prev, gps_on, gps_rc, evt_cnt, send_rc, need_full);
                    drawn_hdr = Some(cur_hdr);
                }
                if logs_dirty {
                    draw_logs_smooth(api, ring, scroll);
                    drawn_gen = ring.generation();
                    drawn_px = scroll.cur_px;
                }
                need_full = false;
                api.show();
                last_frame_ms = api.now();
            }

            let wait_ms = if scroll.is_animating() {
                let elapsed = api.now().wrapping_sub(last_frame_ms);
                FRAME_MS.saturating_sub(elapsed).max(1)
            } else {
                IDLE_POLL_MS
            };

            let mut ev_opt = api.event(wait_ms);
            let mut crown_sum: i32 = 0;
            let mut burst = 0u8;

            while let Some(ev) = ev_opt {
                match ev.kind {
                    BUTTON => return 0,
                    TOUCH_UP => {
                        gps_on = !gps_on;
                        gps_rc = api.gps(gps_on);
                        let mut l = Line::<LOG_LINE>::new();
                        let _ = write!(l, "TOUCH gps={} rc={}", u8::from(gps_on), gps_rc);
                        log_push(&l);
                    }
                    CROWN => {
                        crown_sum = crown_sum.saturating_add(i32::from(ev.delta));
                    }
                    GPS => {
                        evt_cnt = evt_cnt.wrapping_add(1);
                        if evt_cnt <= 3 || ev.x > 0 || evt_cnt % 10 == 0 {
                            let mut l = Line::<LOG_LINE>::new();
                            let _ = write!(l, "GPS_EVT #{} x={} y={}", evt_cnt, ev.x, ev.y);
                            log_push(&l);
                        }
                    }
                    PAUSE => {}
                    RESUME => {
                        need_full = true;
                        let mut l = Line::<LOG_LINE>::new();
                        let _ = write!(l, "LIFECYCLE kind={}", ev.kind);
                        log_push(&l);
                    }
                    MESSAGE => {}
                    _ => {}
                }
                burst += 1;
                if burst >= 32 {
                    break;
                }
                ev_opt = api.event(0);
            }

            if crown_sum != 0 {
                let ring = unsafe { &*addr_of_mut!(RING) };
                unsafe { (*addr_of_mut!(SCROLL)).nudge(crown_sum, ring.len()) };
            }

            let now_ms = api.now();
            let scroll_mut = unsafe { &mut *addr_of_mut!(SCROLL) };
            if scroll_mut.is_animating() && now_ms.wrapping_sub(last_frame_ms) >= FRAME_MS - 2 {
                scroll_mut.step_smooth();
            }

            while let Some(raw) = api.recv(&mut msg_buf) {
                match parse_cmd(raw) {
                    Cmd::Ping => {
                        let s = snapshot(api);
                        emit_snap(api, &s, gps_rc, evt_cnt, "PING");
                    }
                    Cmd::Dump => unsafe { (*addr_of_mut!(RING)).replay_all() },
                    Cmd::Clear => {
                        unsafe { (*addr_of_mut!(RING)).clear() };
                        unsafe { (*addr_of_mut!(SCROLL)).clamp(0) };
                    }
                    Cmd::Gps(on) => {
                        gps_on = on;
                        gps_rc = api.gps(on);
                        let mut l = Line::<LOG_LINE>::new();
                        let _ = write!(l, "CMD_GPS on={} rc={}", u8::from(on), gps_rc);
                        log_push(&l);
                    }
                    Cmd::Unknown => {
                        let mut l = Line::<LOG_LINE>::new();
                        let _ = write!(l, "CMD_UNK {}", core::str::from_utf8(raw).unwrap_or("?"));
                        log_push(&l);
                    }
                }
            }

            let cur = snapshot(api);
            let state_changed = cur.diag != prev.diag || cur.bat != prev.bat;
            if state_changed {
                emit_snap(api, &cur, gps_rc, evt_cnt, "CHG");
                last_beat = cur.ms_s;
            } else if cur.ms_s.wrapping_sub(last_beat) >= SNAP_INTERVAL_S {
                emit_snap(api, &cur, gps_rc, evt_cnt, "TICK");
                last_beat = cur.ms_s;
            }
            prev = cur;
            send_rc = flush(api);
        }
    }
}
