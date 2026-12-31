use crate::model::*;
use cmf_look::*;
use cmf_wp2_app::lv::*;
pub const CLICKED: i16 = 7;
pub const VALUE_CHANGED: i16 = 28;
pub type Flush<'a> = dyn FnMut(&mut Batch) -> Result<(), LvError> + 'a;
pub fn init_fonts(b: &mut Batch) -> Result<(), LvError> {
    font(b)?;
    cmf_wp2_app::stock::theme(b)
}
#[derive(Clone, Copy)]
pub struct MainView {
    pub root: Obj,
    pub status_img: Obj,

    pub left_btn: Obj,
    pub middle_btn: Obj,
    pub right_btn: Obj,
    pub pause_btn: Obj,
    pub pause_lbl: Obj,
    pub settings_btn: Obj,
}

#[derive(Clone, Copy, Debug)]
pub struct SettingsView {
    pub root: Obj,

    pub sens_lbl: Obj,
    pub sens_slider: Obj,
    pub sens_minus: Obj,
    pub sens_plus: Obj,
    pub mid_btn: Obj,
    pub mid_lbl: Switch,
    pub hint_btn: Obj,
    pub hint_lbl: Switch,
    pub gest_btn: Obj,
    pub gest_lbl: Switch,
    pub swap_btn: Obj,
    pub swap_lbl: Switch,
    pub inv_x_btn: Obj,
    pub inv_x_lbl: Switch,
    pub inv_y_btn: Obj,
    pub inv_y_lbl: Switch,
    pub pause_toggle_btn: Obj,
    pub pause_toggle_lbl: Switch,
    pub back_btn: Obj,
}
pub fn format_sens(val: u8, buf: &mut [u8; 24]) -> usize {
    let prefix = b"";
    buf[..prefix.len()].copy_from_slice(prefix);
    let mut pos = prefix.len();
    let v = val as usize;
    if v >= 100 {
        buf[pos] = b'1';
        buf[pos + 1] = b'0';
        buf[pos + 2] = b'0';
        pos += 3;
    } else if v >= 10 {
        buf[pos] = b'0' + (v / 10) as u8;
        buf[pos + 1] = b'0' + (v % 10) as u8;
        pos += 2;
    } else {
        buf[pos] = b'0' + v as u8;
        pos += 1;
    }
    pos
}

pub fn build_main_view(
    b: &mut Batch,
    flush: &mut Flush,
    m: &OxygenModel,
) -> Result<MainView, LvError> {
    let root = layer(b)?;
    let status_img = caption(b, root, "")?;
    b.align(status_img, Align::Center, 0, -144)?;
    if m.show_crown_hint {
        let h = hint(b, root, "Turn crown to scroll")?;
        b.align(h, Align::Center, 0, -103)?;
    }
    flush(b)?;
    let mut key = |name: &str, x: i16| -> Result<Obj, LvError> {
        let (o, _) = button_row(b, root, name)?;
        b.size(o, if m.show_middle { 132 } else { 196 }, 142)?;
        b.align(o, Align::Center, x, -4)?;
        Ok(o)
    };
    let x = if m.show_middle { 142 } else { 104 };
    let left_btn = key("L", -x)?;
    let middle_btn = if m.show_middle { key("M", 0)? } else { Obj(0) };
    let right_btn = key("R", x)?;
    flush(b)?;
    let (settings_btn, _) = footer_button(b, root, "Settings", m.show_pause)?;
    b.align(
        settings_btn,
        Align::Center,
        if m.show_pause { 78 } else { 0 },
        121,
    )?;
    let (pause_btn, pause_lbl) = if m.show_pause {
        let (o, l) = footer_button(b, root, "Pause", true)?;
        b.align(o, Align::Center, -78, 121)?;
        (o, l)
    } else {
        (Obj(0), Obj(0))
    };
    let v = MainView {
        root,
        status_img,
        left_btn,
        middle_btn,
        right_btn,
        pause_btn,
        pause_lbl,
        settings_btn,
    };
    refresh_main_status(b, &v, m)?;
    Ok(v)
}
pub fn refresh_main_status(b: &mut Batch, v: &MainView, m: &OxygenModel) -> Result<(), LvError> {
    let (name, color) = if m.paused {
        ("Paused", 0xff20)
    } else if !m.gyro_ok {
        ("Gyro unavailable", 0xfa08)
    } else if m.host_linked {
        ("Connected", 0x47ec)
    } else {
        ("Waiting for PC", GREY)
    };
    b.text(v.status_img, name)?;
    ink(b, v.status_img, color)?;
    if v.pause_lbl.0 != 0 {
        b.text(v.pause_lbl, if m.paused { "Resume" } else { "Pause" })?;
    }
    Ok(())
}
pub fn set_toggle_style(b: &mut Batch, _: Obj, s: Switch, on: bool) -> Result<(), LvError> {
    set_switch(b, s, on)
}
pub fn build_settings_view(
    b: &mut Batch,
    flush: &mut Flush,
    m: &OxygenModel,
) -> Result<SettingsView, LvError> {
    let (root, _bar) = titled_list(b, "Settings", WHITE)?;
    flush(b)?;
    let mut buf = [0; 24];
    let n = format_sens(m.sensitivity, &mut buf);
    let (sens_lbl, sens_slider) = slider_row(
        b,
        root,
        "Sensitivity",
        core::str::from_utf8(&buf[..n]).unwrap_or(""),
        (
            MIN_SENSITIVITY as i32,
            MAX_SENSITIVITY as i32,
            m.sensitivity as i32,
        ),
        ACCENT,
    )?;
    flush(b)?;
    let (sens_minus, _) = button_row(b, root, "Decrease")?;
    let (sens_plus, _) = button_row(b, root, "Increase")?;
    flush(b)?;
    let (mid_btn, _, mid_lbl) = switch_row(b, root, "Middle click", m.show_middle)?;
    flush(b)?;
    let (hint_btn, _, hint_lbl) = switch_row(b, root, "Crown hint", m.show_crown_hint)?;
    flush(b)?;
    let (gest_btn, _, gest_lbl) = switch_row(b, root, "Wrist gestures", m.gestures)?;
    flush(b)?;
    let (swap_btn, _, swap_lbl) = switch_row(b, root, "Swap axes", m.swap_xy)?;
    flush(b)?;
    let (inv_x_btn, _, inv_x_lbl) = switch_row(b, root, "Invert X", m.invert_x)?;
    flush(b)?;
    let (inv_y_btn, _, inv_y_lbl) = switch_row(b, root, "Invert Y", m.invert_y)?;
    flush(b)?;
    let (pause_toggle_btn, _, pause_toggle_lbl) =
        switch_row(b, root, "Pause button", m.show_pause)?;
    flush(b)?;
    let (back_btn, _) = button_row(b, root, "Back")?;
    Ok(SettingsView {
        root,

        sens_lbl,
        sens_slider,
        sens_minus,
        sens_plus,
        back_btn,
        mid_btn,
        mid_lbl,
        hint_btn,
        hint_lbl,
        gest_btn,
        gest_lbl,
        swap_btn,
        swap_lbl,
        inv_x_btn,
        inv_x_lbl,
        inv_y_btn,
        inv_y_lbl,
        pause_toggle_btn,
        pause_toggle_lbl,
    })
}

#[test]
fn layouts() {
    let mut peak = 0;
    let mut flush = |b: &mut Batch| {
        peak = peak.max(b.bytes().len());
        b.clear();
        Ok(())
    };
    let mut b = Batch::new().unwrap();
    init_fonts(&mut b).unwrap();
    flush(&mut b).unwrap();
    for mask in 0..16 {
        let mut m = OxygenModel::new();
        m.show_middle = mask & 1 != 0;
        m.show_pause = mask & 2 != 0;
        m.show_crown_hint = mask & 4 != 0;
        m.paused = mask & 8 != 0;
        let v = build_main_view(&mut b, &mut flush, &m).unwrap();
        flush(&mut b).unwrap();
        assert_ne!(v.left_btn.0, v.right_btn.0);
        assert_eq!(v.middle_btn.0 != 0, m.show_middle);
        assert_eq!(v.pause_btn.0 != 0, m.show_pause);
        b.del(v.root).unwrap();
        flush(&mut b).unwrap();
        let s = build_settings_view(&mut b, &mut flush, &m).unwrap();
        flush(&mut b).unwrap();
        b.del(s.root).unwrap();
        flush(&mut b).unwrap();
    }
    println!("peak {peak}");
}

