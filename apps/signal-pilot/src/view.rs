//! The screen, from cmf-look's components: a list titled in the watch's accent, one card per Signal notification
//! (sender over message and age), or a note saying what to do (no new messages, allow Notifications, no answer).

use crate::model::{self, Screen, MOST};
use cmf_look::{self as look, Batch, LvError, Obj};

pub struct View {
    pub list: Obj,
    cards: [Obj; MOST],
    rows: usize,
}

impl View {
    /// Builds the list, `submit`ting as it goes (a batch holds about four rows); the caller submits the last batch.
    pub fn new(
        b: &mut Batch,
        s: &Screen,
        accent: i32,
        submit: &mut impl FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<View, LvError> {
        look::theme(b)?;
        let (list, _bar) = look::titled_list(b, "Signal", look::accent_text(accent))?;
        let mut cards = [list; MOST];
        let mut rows = 0;
        if let Some(text) = model::notice(s) {
            look::note(b, list, text)?;
        } else {
            let mut buf = [0u8; 80];
            for i in 0..s.n.min(MOST) {
                let row = s.rows[i];
                let value = model::value_line(&mut buf, &row);
                let (card, _name, _value) = look::value_row(b, list, row.title.as_str(), value)?;
                cards[i] = card;
                rows += 1;
                if i % 3 == 2 {
                    submit(b)?;
                }
            }
            if s.rows[..rows].iter().any(|r| r.hidden) {
                look::note(b, list, model::HIDDEN_HINT)?;
            }
            look::note(b, list, model::REFRESH_HINT)?;
        }
        Ok(View { list, cards, rows })
    }

    /// Whether `o` is one of the notification rows, whose tap asks the phone again.
    pub fn has_card(&self, o: Obj) -> bool {
        self.cards[..self.rows].contains(&o)
    }

    /// Takes the list away (with its scroll bar), before `new` builds it again.
    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::model::{Row, State};
    use companion_rpc::Text;
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    fn row(title: &str, body: &str, age: u16, hidden: bool) -> Row {
        Row { title: Text::new(title.as_bytes()), body: Text::new(body.as_bytes()), age, hidden }
    }

    /// Every batch the app sends, in order, against the loader's own checker (all four of the kit's fonts open).
    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut fonts = 0u8;
        assert_eq!(lvcmd::validate(b.bytes(), &t, fonts), Ok(()));
        if look::font(&mut b).is_ok() {
            assert_eq!(lvcmd::validate(b.bytes(), &t, fonts), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            fonts = 0b1111;
            b.clear();
        }
        let mut submit = |b: &mut Batch| -> Result<(), LvError> {
            assert_eq!(lvcmd::validate(b.bytes(), &t, fonts), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        let mut screens = std::vec![];
        // the states' notes
        for state in [State::Waiting, State::Ask, State::Denied, State::Unavailable, State::Failed] {
            screens.push(Screen { state, silent: false, n: 0, rows: [Row::default(); MOST] });
        }
        // OK with nothing to show
        screens.push(Screen { state: State::Ok, silent: false, n: 0, rows: [Row::default(); MOST] });
        // OK with rows: real ones, the longest texts the phone's record carries, a hidden one
        let mut s = Screen { state: State::Ok, silent: false, n: 3, rows: [Row::default(); MOST] };
        s.rows[0] = row("Ala", "Hej, jak leci? Spotkajmy sie o 18 przy rynku", 2, false);
        s.rows[1] = row(&"T".repeat(40), &"B".repeat(58), 0, false);
        s.rows[2] = row("Signal", "", 1, true);
        screens.push(s);
        // OK with the most rows
        let mut s = Screen { state: State::Ok, silent: false, n: MOST, rows: [Row::default(); MOST] };
        for (i, r) in s.rows.iter_mut().enumerate() {
            *r = row(&std::format!("Sender {i}"), &std::format!("Message number {i}"), i as u16 * 7, false);
        }
        screens.push(s);
        for s in &screens {
            let v = View::new(&mut b, s, look::ACCENT, &mut submit).unwrap();
            submit(&mut b).unwrap();
            // a tap on a row: the list is taken away and built again
            if s.state == State::Ok && s.n > 0 {
                assert!(v.has_card(v.cards[0]));
                assert!(!v.has_card(Obj(1)));
            } else {
                assert!(!v.has_card(v.cards[0]));
            }
            v.close(&mut b).unwrap();
            submit(&mut b).unwrap();
        }
    }
}
