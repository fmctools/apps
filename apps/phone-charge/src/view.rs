//! The charge screen, from cmf-look: a ring, a big percent, the charging line, a short hint.
//! The status lines sit below the ring so they never cross it on the round panel.
//! Ring and status share one kit color: accent while charging or full, white when idle, grey while waiting.

use crate::model::Model;
use cmf_look::{self as look, Align, Batch, LvError, Obj};

const RING: i32 = 228;
const RING_W: i32 = 18;
/// Ring top, below the title and the loader clock.
const RING_Y: i16 = 100;
/// 48 px percent, centred in the ring.
const PERCENT_Y: i16 = 188;
/// Charging state, or the waiting hint when there is no reading yet.
const STATUS_Y: i16 = 342;
/// Secondary hint, only when a reading and a hint are both on screen.
const HINT_Y: i16 = 390;

pub struct View {
    pub root: Obj,
    title: Obj,
    ring: Obj,
    percent: Obj,
    charge: Obj,
    hint: Obj,
    accent: i32,
    ring_color: i32,
}

impl View {
    pub fn new(b: &mut Batch, m: &Model, accent: i32) -> Result<View, LvError> {
        look::theme(b)?;
        let root = look::layer(b)?;
        // The SDK cannot read the watch or phone language, so a tap on the screen switches it.
        look::tappable(b, root)?;
        let title = look::caption(b, root, m.title())?;
        look::ink(b, title, look::WHITE)?;
        let color = state_color(m, accent);
        let ring = look::ring(b, root, RING, RING_W, m.level.unwrap_or(0) as i32, color)?;
        b.align(ring, Align::TopMid, 0, RING_Y)?;
        let percent = look::big_text(b, root, m.percent_text(&mut [0; 5]), 200)?;
        b.align(percent, Align::TopMid, 0, PERCENT_Y)?;
        let charge = look::caption(b, root, status_line(m))?;
        b.align(charge, Align::TopMid, 0, STATUS_Y)?;
        let hint = look::hint(b, root, hint_line(m))?;
        b.align(hint, Align::TopMid, 0, HINT_Y)?;
        for o in [title, percent, charge, hint] {
            look::tappable(b, o)?;
        }
        let view = View { root, title, ring, percent, charge, hint, accent, ring_color: color };
        view.paint(b, m)?;
        Ok(view)
    }

    /// A tap on the screen, including the labels drawn on it.
    pub fn hit(&self, o: Obj) -> bool {
        [self.root, self.title, self.percent, self.charge, self.hint].contains(&o)
    }

    pub fn update(&mut self, b: &mut Batch, m: &Model) -> Result<(), LvError> {
        // The stock ring keeps the color it was made with, so a new state rebuilds the screen.
        if state_color(m, self.accent) != self.ring_color {
            b.del(self.root)?;
            *self = View::new(b, m, self.accent)?;
            return Ok(());
        }
        b.value(self.ring, m.level.unwrap_or(0) as i32, false)?;
        b.text(self.title, m.title())?;
        b.text(self.percent, m.percent_text(&mut [0; 5]))?;
        b.text(self.charge, status_line(m))?;
        b.text(self.hint, hint_line(m))?;
        self.paint(b, m)
    }

    fn paint(&self, b: &mut Batch, m: &Model) -> Result<(), LvError> {
        let color = state_color(m, self.accent);
        look::ink(b, self.charge, color)?;
        look::ink(b, self.percent, if m.level.is_some() { look::WHITE } else { look::GREY })
    }
}

/// One kit color for the ring and the status word. Full stays on the accent: the kit has no separate green.
fn state_color(m: &Model, accent: i32) -> i32 {
    match m.level {
        None => look::GREY,
        Some(_) if m.plugged => accent,
        Some(_) => look::WHITE,
    }
}

/// The line under the ring: the charging state, or the waiting hint before the first reading.
fn status_line(m: &Model) -> &'static str {
    let charge = m.charge_label();
    if charge.is_empty() { m.hint() } else { charge }
}

/// A second line: an urgent hint when there is one, otherwise how to switch language.
fn hint_line(m: &Model) -> &'static str {
    let hint = m.hint();
    if m.charge_label().is_empty() || hint.is_empty() { m.switch_hint() } else { hint }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    fn submit(b: &mut Batch, t: &mut Table) {
        assert_eq!(lvcmd::validate(b.bytes(), t, 0b1111), Ok(()));
        for r in lvcmd::records(b.bytes()) {
            lvcmd::apply(t, &r.unwrap());
        }
        b.clear();
    }

    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut m = Model::new();
        let mut v = View::new(&mut b, &m, look::ACCENT).unwrap();
        submit(&mut b, &mut t);
        m.level = Some(87);
        m.plugged = true;
        m.status = crate::model::Status::Ok;
        v.update(&mut b, &m).unwrap();
        submit(&mut b, &mut t);
        m.level = Some(100);
        v.update(&mut b, &m).unwrap();
        submit(&mut b, &mut t);
        m.plugged = false;
        m.level = Some(9);
        v.update(&mut b, &m).unwrap();
        submit(&mut b, &mut t);
        m.english = true;
        v.update(&mut b, &m).unwrap();
        submit(&mut b, &mut t);
    }

    #[test]
    fn waiting_uses_the_status_line() {
        let m = Model::new();
        assert_eq!(status_line(&m), "Ждем телефон");
        assert_eq!(hint_line(&m), "Нажать: English");
        assert_eq!(state_color(&m, look::ACCENT), look::GREY);
        let mut en = Model::new();
        en.english = true;
        assert_eq!(status_line(&en), "Waiting for phone");
        assert_eq!(hint_line(&en), "Tap for Russian");
        assert_eq!(en.title(), "Phone");
    }

    #[test]
    fn states_use_kit_colors() {
        let mut m = Model::new();
        m.level = Some(87);
        m.plugged = true;
        assert_eq!(state_color(&m, look::ACCENT), look::ACCENT);
        m.level = Some(100);
        assert_eq!(state_color(&m, look::ACCENT), look::ACCENT);
        m.plugged = false;
        assert_eq!(state_color(&m, look::ACCENT), look::WHITE);
    }
}
