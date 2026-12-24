use cmf_look::{self as look, Batch, Confirm, LvError, Obj, Switch, WHITE};
use core::fmt::Write;

use crate::proto::{mode_name, rc_text, split_log_entry, Line, LogRing, VIEW_LOGS};

cmf_look::glyph_slots!(2);

pub trait UiSink {
    fn submit(&mut self, b: &mut Batch) -> Result<(), LvError>;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct UiState {
    pub gps_on: bool,
    pub gps_rc: i32,
    pub hw_mode: u8,
    pub hw_act: u8,
    pub hw_spc: u8,
    pub has_diag: bool,
    pub ble_on: bool,
    pub phone_up: bool,
    pub send_rc: i32,
    pub bat: u8,
    pub fix: u8,
    pub sats: u8,
    pub ttff_s: u16,
    pub snr_cnt: u32,
    pub snr_max: u8,
    pub log_count: usize,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            gps_on: false,
            gps_rc: 0,
            hw_mode: 0,
            hw_act: 0,
            hw_spc: 0,
            has_diag: false,
            ble_on: false,
            phone_up: false,
            send_rc: -107,
            bat: 0,
            fix: 0,
            sats: 0,
            ttff_s: 0,
            snr_cnt: 0,
            snr_max: 0,
            log_count: 0,
        }
    }
}

pub enum Action {
    ToggleGps,
    OpenLogs,
    OpenClearConfirm,
    CloseLogs,
    CancelClear,
    ConfirmClear,
}

struct MainScreen {
    list: Obj,
    bar: Obj,
    gps_card: Obj,
    gps_switch: Switch,
    fix_val: Obj,
    hw_val: Obj,
    link_val: Obj,
    host_val: Obj,
    logs_card: Obj,
    logs_val: Obj,
    clear_card: Obj,
}

struct LogScreen {
    list: Obj,
    back_card: Obj,
}

pub struct View {
    accent: i32,
    main: MainScreen,
    logs: Option<LogScreen>,
    confirm: Option<Confirm>,
    shown: UiState,
}

fn fmt_fix(st: &UiState) -> Line<40> {
    let mut l = Line::new();
    if st.gps_rc != 0 {
        let _ = write!(l, "Err {} ({})", st.gps_rc, rc_text(st.gps_rc));
    } else if st.fix > 0 {
        let _ = write!(l, "Locked - {} sat - {}s", st.sats, st.ttff_s);
    } else if st.gps_on || st.hw_act != 0 {
        let _ = write!(l, "Searching - snr {}/{}", st.snr_cnt, st.snr_max);
    } else {
        let _ = write!(l, "Idle - OK");
    }
    l
}

fn fmt_hw(st: &UiState) -> Line<40> {
    let mut l = Line::new();
    if st.has_diag {
        let _ = write!(
            l,
            "HW:{} Act:{} Spc:{}",
            mode_name(st.hw_mode),
            mode_name(st.hw_act),
            mode_name(st.hw_spc),
        );
    } else {
        let _ = write!(l, "Diag N/A (stub)");
    }
    l
}

fn fmt_link(st: &UiState) -> Line<32> {
    let mut l = Line::new();
    let _ = write!(
        l,
        "BLE:{} - Ph:{}",
        if st.ble_on { "ON" } else { "OFF" },
        if st.phone_up { "UP" } else { "DOWN" },
    );
    l
}

fn fmt_host_bat(st: &UiState) -> Line<32> {
    let mut l = Line::new();
    let host = if st.send_rc == 0 {
        "OK"
    } else if st.send_rc == -107 {
        "Wait"
    } else {
        "Err"
    };
    let _ = write!(l, "Host:{} - {}%", host, st.bat);
    l
}

fn fmt_logs_count(count: usize) -> Line<32> {
    let mut l = Line::new();
    if count == 0 {
        let _ = write!(l, "Empty");
    } else if count == 1 {
        let _ = write!(l, "1 entry");
    } else {
        let _ = write!(l, "{} entries", count);
    }
    l
}

fn build_main(b: &mut Batch, sink: &mut impl UiSink, accent: i32, st: &UiState) -> Result<MainScreen, LvError> {
    look::theme(b)?;
    let (list, bar) = look::titled_list(b, "Log Bridge", accent)?;
    let (gps_card, _, gps_switch) = look::switch_row(b, list, "GPS", st.gps_on)?;
    sink.submit(b)?;

    let (fix_s, hw_s, link_s) = (fmt_fix(st), fmt_hw(st), fmt_link(st));
    let (_, _, fix_val) = look::value_row(b, list, "GPS fix", fix_s.as_str())?;
    let (_, _, hw_val) = look::value_row(b, list, "Hardware", hw_s.as_str())?;
    let (_, _, link_val) = look::value_row(b, list, "Link", link_s.as_str())?;
    sink.submit(b)?;

    let (host_s, logs_s) = (fmt_host_bat(st), fmt_logs_count(st.log_count));
    let (_, _, host_val) = look::value_row(b, list, "Host & battery", host_s.as_str())?;
    let (logs_card, _, logs_val) = look::value_row(b, list, "Event log", logs_s.as_str())?;
    let clear_card = look::delete_row(b, list, "Clear log", "Clear buffered entries", accent)?;
    sink.submit(b)?;

    Ok(MainScreen {
        list,
        bar,
        gps_card,
        gps_switch,
        fix_val,
        hw_val,
        link_val,
        host_val,
        logs_card,
        logs_val,
        clear_card,
    })
}

impl View {
    pub fn init(b: &mut Batch, sink: &mut impl UiSink, accent: i32, st: UiState) -> Result<Self, LvError> {
        look::font(b)?;
        sink.submit(b)?;
        let main = build_main(b, sink, accent, &st)?;
        Ok(Self {
            accent,
            main,
            logs: None,
            confirm: None,
            shown: st,
        })
    }

    pub fn active_list(&self) -> Obj {
        self.logs.as_ref().map_or(self.main.list, |l| l.list)
    }

    pub fn modal_open(&self) -> bool {
        self.confirm.is_some()
    }

    pub fn set_accent(&mut self, b: &mut Batch, sink: &mut impl UiSink, accent: i32) -> Result<(), LvError> {
        if accent == self.accent {
            return Ok(());
        }
        self.close_confirm(b, sink)?;
        self.close_logs(b, sink)?;
        b.del(self.main.list)?;
        sink.submit(b)?;
        self.accent = accent;
        let st = self.shown;
        self.main = build_main(b, sink, accent, &st)?;
        Ok(())
    }

    pub fn sync(&mut self, b: &mut Batch, sink: &mut impl UiSink, st: &UiState) -> Result<(), LvError> {
        if *st == self.shown {
            return Ok(());
        }
        let mut dirty = false;

        if st.gps_on != self.shown.gps_on {
            look::set_switch(b, self.main.gps_switch, st.gps_on)?;
            dirty = true;
        }
        let fix_new = fmt_fix(st);
        if fix_new.as_str() != fmt_fix(&self.shown).as_str() {
            b.text(self.main.fix_val, fix_new.as_str())?;
            dirty = true;
        }
        let hw_new = fmt_hw(st);
        if hw_new.as_str() != fmt_hw(&self.shown).as_str() {
            b.text(self.main.hw_val, hw_new.as_str())?;
            dirty = true;
        }
        let link_new = fmt_link(st);
        if link_new.as_str() != fmt_link(&self.shown).as_str() {
            b.text(self.main.link_val, link_new.as_str())?;
            dirty = true;
        }
        let host_new = fmt_host_bat(st);
        if host_new.as_str() != fmt_host_bat(&self.shown).as_str() {
            b.text(self.main.host_val, host_new.as_str())?;
            dirty = true;
        }
        let logs_new = fmt_logs_count(st.log_count);
        if logs_new.as_str() != fmt_logs_count(self.shown.log_count).as_str() {
            b.text(self.main.logs_val, logs_new.as_str())?;
            dirty = true;
        }

        self.shown = *st;
        if dirty {
            sink.submit(b)?;
        }
        Ok(())
    }

    pub fn open_logs(&mut self, b: &mut Batch, sink: &mut impl UiSink, ring: &LogRing) -> Result<(), LvError> {
        if self.logs.is_some() {
            return Ok(());
        }
        look::show(b, (self.main.list, self.main.bar), false)?;
        let (list, _bar) = look::titled_list(b, "Event log", WHITE)?;
        let (back_card, _) = look::button_row(b, list, "Back")?;
        sink.submit(b)?;

        let shown_n = ring.len().min(VIEW_LOGS);
        if shown_n == 0 {
            look::note(b, list, "No events logged yet.")?;
            sink.submit(b)?;
        } else {
            let mut batch_rows = 0usize;
            for i in 0..shown_n {
                if let Some(raw) = ring.recent(i) {
                    let (tag, body) = split_log_entry(raw);
                    let mut name = Line::<32>::new();
                    let _ = write!(name, "{}", tag);
                    let mut val = Line::<96>::new();
                    if body.is_empty() {
                        let _ = write!(val, "-");
                    } else {
                        let _ = write!(val, "{}", body);
                    }
                    look::fact(b, list, name.as_str(), val.as_str())?;
                    batch_rows += 1;
                    if batch_rows == 3 {
                        sink.submit(b)?;
                        batch_rows = 0;
                    }
                }
            }
            if batch_rows > 0 {
                sink.submit(b)?;
            }
        }

        b.knob(list)?;
        sink.submit(b)?;

        self.logs = Some(LogScreen { list, back_card });
        Ok(())
    }

    pub fn close_logs(&mut self, b: &mut Batch, sink: &mut impl UiSink) -> Result<(), LvError> {
        let Some(sub) = self.logs.take() else {
            return Ok(());
        };
        b.del(sub.list)?;
        look::show(b, (self.main.list, self.main.bar), true)?;
        sink.submit(b)?;
        Ok(())
    }

    pub fn open_confirm(&mut self, b: &mut Batch, sink: &mut impl UiSink) -> Result<(), LvError> {
        if self.confirm.is_some() {
            return Ok(());
        }
        let c = look::confirm(b, "Clear log?", self.accent)?;
        sink.submit(b)?;
        self.confirm = Some(c);
        Ok(())
    }

    pub fn close_confirm(&mut self, b: &mut Batch, sink: &mut impl UiSink) -> Result<(), LvError> {
        let Some(c) = self.confirm.take() else {
            return Ok(());
        };
        b.del(c.root)?;
        b.knob(self.active_list())?;
        sink.submit(b)?;
        Ok(())
    }

    pub fn route_tap(&self, obj: Obj) -> Option<Action> {
        if let Some(c) = self.confirm {
            if obj == c.no.obj {
                return Some(Action::CancelClear);
            }
            if obj == c.yes.obj {
                return Some(Action::ConfirmClear);
            }
            return None;
        }
        if let Some(sub) = &self.logs {
            if obj == sub.back_card {
                return Some(Action::CloseLogs);
            }
            return None;
        }
        if obj == self.main.gps_card {
            Some(Action::ToggleGps)
        } else if obj == self.main.logs_card {
            Some(Action::OpenLogs)
        } else if obj == self.main.clear_card {
            Some(Action::OpenClearConfirm)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, records, Table};

    struct HostSink {
        table: Table,
        batches: usize,
    }

    impl HostSink {
        fn new() -> Self {
            Self {
                table: Table::new(),
                batches: 0,
            }
        }
    }

    impl UiSink for HostSink {
        fn submit(&mut self, b: &mut Batch) -> Result<(), LvError> {
            let bytes = b.bytes();
            assert!(bytes.len() <= 2048);
            if !bytes.is_empty() {
                assert_eq!(lvcmd::validate(bytes, &self.table, 0b1111), Ok(()));
                for r in records(bytes) {
                    lvcmd::apply(&mut self.table, &r.unwrap());
                }
                self.batches += 1;
            }
            b.clear();
            Ok(())
        }
    }

    fn test_batch() -> Batch {
        Batch::with_buf(Box::leak(Box::new([0; 2048])))
    }

    #[test]
    fn every_screen_and_transition_passes_loaders_checker() {
        let mut b = test_batch();
        let mut sink = HostSink::new();
        let st = UiState::default();

        let mut view = View::init(&mut b, &mut sink, look::ACCENT, st).unwrap();
        assert!(sink.batches >= 4);
        assert!(!view.modal_open());
        assert!(matches!(view.route_tap(view.main.gps_card), Some(Action::ToggleGps)));
        assert!(matches!(view.route_tap(view.main.logs_card), Some(Action::OpenLogs)));
        assert!(matches!(
            view.route_tap(view.main.clear_card),
            Some(Action::OpenClearConfirm)
        ));

        let mut ring = LogRing::new();
        view.open_logs(&mut b, &mut sink, &ring).unwrap();
        let back = view.logs.as_ref().unwrap().back_card;
        assert!(matches!(view.route_tap(back), Some(Action::CloseLogs)));
        view.close_logs(&mut b, &mut sink).unwrap();

        for i in 0..24 {
            let mut line = Line::<96>::new();
            let _ = write!(line, "INFO t={} fix=1 sat={} snr=4/42", i, (i % 12) + 1);
            ring.push(line.bytes());
        }

        let mut next = UiState {
            gps_on: true,
            has_diag: true,
            hw_mode: 1,
            hw_act: 1,
            ble_on: true,
            phone_up: true,
            send_rc: 0,
            bat: 87,
            fix: 1,
            sats: 9,
            ttff_s: 12,
            log_count: ring.len(),
            ..st
        };
        view.sync(&mut b, &mut sink, &next).unwrap();

        for _ in 0..5 {
            view.open_logs(&mut b, &mut sink, &ring).unwrap();
            view.close_logs(&mut b, &mut sink).unwrap();
        }

        view.open_confirm(&mut b, &mut sink).unwrap();
        assert!(view.modal_open());
        let confirm = view.confirm.unwrap();
        assert!(matches!(view.route_tap(confirm.no.obj), Some(Action::CancelClear)));
        assert!(matches!(view.route_tap(confirm.yes.obj), Some(Action::ConfirmClear)));
        view.close_confirm(&mut b, &mut sink).unwrap();
        assert!(!view.modal_open());
        view.open_confirm(&mut b, &mut sink).unwrap();
        view.close_confirm(&mut b, &mut sink).unwrap();
        ring.clear();
        next.log_count = 0;
        view.sync(&mut b, &mut sink, &next).unwrap();

        view.set_accent(&mut b, &mut sink, 0x07FF).unwrap();
    }
}
