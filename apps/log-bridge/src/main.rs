#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), no_main)]

mod proto;
mod view;

#[cfg(target_os = "none")]
mod app {
    use core::fmt::Write;
    use core::ptr::addr_of_mut;

    use cmf_look::{self as look, Batch, LvError, Taps};
    use cmf_wp2_app::lv::Lv;
    use cmf_wp2_app::{app_icon, entry, Api, BUTTON, CROWN, LV, PAUSE, RESUME};

    use crate::proto::{parse_cmd, Cmd, Diag, Line, LogRing, DIAG_LEN, LOG_LINE, MSG_MAX};
    use crate::view::{Action, UiSink, UiState, View};

    const POLL_MS: u32 = 250;
    const SNAP_INTERVAL_S: u32 = 5;

    static mut RING: LogRing = LogRing::new();
    static mut LV_BUF: [u8; 2048] = [0; 2048];

    entry!(run);
    app_icon!();

    struct LvSink<'a> {
        lv: &'a Lv,
    }

    impl UiSink for LvSink<'_> {
        fn submit(&mut self, b: &mut Batch) -> Result<(), LvError> {
            b.submit(self.lv)
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Snap {
        ms_s: u32,
        diag: Option<Diag>,
        bat: u8,
    }

    /// Probes the optional non-personal Diag record (op 0x28) over `lv_submit`
    /// so this builds against upstream `cmf-wp2-app` before `Api::diag` merges.
    fn read_diag(api: &Api) -> Option<Diag> {
        if api.abi_minor < 2 {
            return None;
        }
        static mut BUF: [u8; 4 + DIAG_LEN] = [0; 4 + DIAG_LEN];
        let buf = unsafe { &mut *addr_of_mut!(BUF) };
        buf.fill(0);
        buf[0] = 0x28;
        buf[1] = DIAG_LEN as u8;
        if (api.lv_submit)(buf.as_ptr(), buf.len()) != 0 {
            return None;
        }
        let out = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(BUF)) };
        let payload: &[u8; DIAG_LEN] = out[4..].try_into().ok()?;
        Some(Diag::from_bytes(payload))
    }

    fn snapshot(api: &Api) -> Snap {
        Snap {
            ms_s: api.now() / 1000,
            diag: read_diag(api),
            bat: api.battery().map_or(0, |b| b.percent),
        }
    }

    fn log_push(line: &Line<LOG_LINE>) {
        let ring = unsafe { &mut *addr_of_mut!(RING) };
        ring.push(line.bytes());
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

    fn make_ui_state(s: &Snap, gps_on: bool, gps_rc: i32, send_rc: i32, log_count: usize) -> UiState {
        let d = s.diag.unwrap_or_default();
        UiState {
            gps_on,
            gps_rc,
            hw_mode: d.gps_state[1],
            hw_act: d.gps_state[2],
            hw_spc: d.gps_state[3],
            has_diag: s.diag.is_some(),
            ble_on: d.ble_connected(),
            phone_up: d.phone_linked(),
            send_rc,
            bat: s.bat,
            fix: d.gps_fix,
            sats: d.gps_sats,
            ttff_s: d.gps_ttff_s,
            snr_cnt: d.gps_snr_cnt,
            snr_max: d.gps_snr_max,
            log_count,
        }
    }

    fn run(api: &Api) -> i32 {
        let Some(lv) = api.lv() else {
            return 0;
        };
        api.keep_screen_on(true);

        let mut gps_on = false;
        let mut gps_rc = api.gps(false);
        let mut evt_cnt: u32 = 0;

        let mut snap = snapshot(api);
        emit_snap(api, &snap, gps_rc, evt_cnt, "BOOT");
        let mut send_rc = flush(api);

        let mut b = Batch::with_buf(unsafe { &mut *addr_of_mut!(LV_BUF) });
        let mut sink = LvSink { lv: &lv };
        let ring = unsafe { &mut *addr_of_mut!(RING) };

        let mut view = match View::init(
            &mut b,
            &mut sink,
            look::accent(api),
            make_ui_state(&snap, gps_on, gps_rc, send_rc, ring.len()),
        ) {
            Ok(v) => v,
            Err(_) => {
                let _ = api.gps(false);
                api.keep_screen_on(false);
                return 0;
            }
        };

        let mut taps = Taps::new();
        let mut msg_buf = [0u8; MSG_MAX];
        let mut last_snap_s = snap.ms_s;

        loop {
            if let Some(e) = api.event(POLL_MS) {
                if e.kind == BUTTON {
                    taps.cancel();
                    break;
                }

                if e.kind == PAUSE {
                    taps.cancel();
                } else if e.kind == RESUME {
                    taps.cancel();
                    api.keep_screen_on(true);
                    let _ = view.set_accent(&mut b, &mut sink, look::accent(api));
                    let _ = b.knob(view.active_list());
                    let _ = sink.submit(&mut b);
                } else if e.kind == CROWN && !view.modal_open() {
                    let _ = b.knob(view.active_list());
                    let _ = sink.submit(&mut b);
                } else if e.kind == LV {
                    if let Some(obj) = taps.event(&e, api.now()) {
                        if let Some(act) = view.route_tap(obj) {
                            match act {
                                Action::ToggleGps => {
                                    gps_on = !gps_on;
                                    gps_rc = api.gps(gps_on);
                                    snap = snapshot(api);
                                    emit_snap(api, &snap, gps_rc, evt_cnt, "TAP");
                                }
                                Action::OpenLogs => {
                                    if view.open_logs(&mut b, &mut sink, ring).is_ok() {
                                        taps.screen_changed(api.now());
                                    }
                                }
                                Action::OpenClearConfirm => {
                                    if view.open_confirm(&mut b, &mut sink).is_ok() {
                                        taps.screen_changed(api.now());
                                    }
                                }
                                Action::CloseLogs => {
                                    if view.close_logs(&mut b, &mut sink).is_ok() {
                                        taps.screen_changed(api.now());
                                    }
                                }
                                Action::CancelClear => {
                                    if view.close_confirm(&mut b, &mut sink).is_ok() {
                                        taps.screen_changed(api.now());
                                    }
                                }
                                Action::ConfirmClear => {
                                    ring.clear();
                                    if view.close_confirm(&mut b, &mut sink).is_ok() {
                                        taps.screen_changed(api.now());
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut need_snap = false;
            while let Some(raw) = api.recv(&mut msg_buf) {
                match parse_cmd(raw) {
                    Cmd::Ping => {
                        let mut l = Line::<LOG_LINE>::new();
                        let _ = write!(l, "PONG");
                        log_push(&l);
                    }
                    Cmd::Dump => {
                        ring.replay_all();
                    }
                    Cmd::Clear => {
                        ring.clear();
                    }
                    Cmd::Gps(want) => {
                        gps_on = want;
                        gps_rc = api.gps(want);
                        need_snap = true;
                        let mut l = Line::<LOG_LINE>::new();
                        let _ = write!(l, "CMD gps={} rc={}", u8::from(want), gps_rc);
                        log_push(&l);
                    }
                    Cmd::Unknown => {}
                }
            }

            let cur = snapshot(api);
            let diag_changed = cur.diag != snap.diag;
            let periodic = cur.ms_s.saturating_sub(last_snap_s) >= SNAP_INTERVAL_S;

            if need_snap || diag_changed || periodic {
                if cur.diag != snap.diag {
                    evt_cnt = evt_cnt.wrapping_add(1);
                }
                snap = cur;
                last_snap_s = cur.ms_s;
                let tag = if need_snap {
                    "CMD"
                } else if diag_changed {
                    "CHG"
                } else {
                    "LOG"
                };
                emit_snap(api, &snap, gps_rc, evt_cnt, tag);
            } else {
                snap = cur;
            }

            send_rc = flush(api);
            let st = make_ui_state(&snap, gps_on, gps_rc, send_rc, ring.len());
            let _ = view.sync(&mut b, &mut sink, &st);
        }

        let _ = api.gps(false);
        api.keep_screen_on(false);
        0
    }
}
