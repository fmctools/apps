//! Signal notifications as the watch reads them, without `Api`: the `notifications` call to FMC Companion
//! (`companion-rpc`), the Signal ones kept, the poll timer, and the words on the screen and the widget card.

use companion_rpc as rpc;
use rpc::{Notification, Text};

/// Ask the phone again this long after an answer.
pub const POLL_MS: u32 = 10_000;
/// While the phone waits for the user to allow Notifications, or after a denial: ask again slowly.
pub const USER_MS: u32 = 10_000;
/// The longest wait between tries when the phone does not answer.
pub const LONGEST_MS: u32 = 60_000;
/// Notifications asked per call (the phone takes 1..=10, newest first).
pub const LIMIT: u8 = 10;
/// Signal notifications shown on the watch.
pub const MOST: usize = 5;

pub const WAITING: &str = "Checking the phone...";
pub const ALLOW: &str = "Allow Notifications for Signal Pilot on the phone: FMC Companion, Apps, Signal Pilot.";
pub const OFF: &str = "Notifications are off for Signal Pilot in FMC Companion: Apps, Signal Pilot.";
pub const ANDROID: &str = "Signal Pilot needs FMC Companion on an Android phone.";
pub const NO_ANSWER: &str = "No answer from the phone. Is FMC Companion running?";
pub const NONE: &str = "No new Signal notifications.";
pub const HIDDEN_HINT: &str = "Turn on Show text on the watch for Signal Pilot in FMC Companion.";
pub const REFRESH_HINT: &str = "Tap a row to check again.";

/// How the last exchange with the phone ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    /// Not asked yet in this run.
    #[default]
    Waiting,
    /// The phone answered; `Feed::rows[..Feed::n]` are the Signal notifications shown now.
    Ok,
    /// The phone asks the user to allow Notifications for this app (FMC Companion, the Apps tab).
    Ask,
    /// The user said no there.
    Denied,
    /// This phone can't answer it: FMC Companion needs Android and its notification access.
    Unavailable,
    /// No answer.
    Failed,
}

/// One Signal notification as the watch shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Row {
    /// The sender: the text before the first ": " ("Ala: Hej"), or "Signal" when there is none.
    pub title: Text,
    /// The message after it; empty when the phone hides the text.
    pub body: Text,
    /// Minutes since it was posted.
    pub age: u16,
    pub hidden: bool,
}

/// What the screen shows, compared to know when to build it again.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Screen {
    pub state: State,
    pub silent: bool,
    pub n: usize,
    pub rows: [Row; MOST],
}

pub struct Feed {
    state: State,
    call: rpc::Call,
    ids: u8,
    gotten: [Notification; LIMIT as usize],
    total: u8,
    rows: [Row; MOST],
    n: usize,
}

impl Feed {
    pub const fn new() -> Feed {
        Feed {
            state: State::Waiting,
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            gotten: [Notification { age: 0, flags: 0, app: Text::EMPTY, text: Text::EMPTY }; LIMIT as usize],
            total: 0,
            rows: [Row { title: Text::EMPTY, body: Text::EMPTY, age: 0, hidden: false }; MOST],
            n: 0,
        }
    }

    /// Ask at once: at start and on `RESUME`.
    pub fn refresh(&mut self, now: u32) {
        self.call.now(now);
    }

    /// Ms until `poll` has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// True once a request went unanswered and the next one is due: the phone is not answering, so the rows are
    /// stale. Cleared by the next answer.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// What the screen shows now.
    pub fn screen(&self) -> Screen {
        Screen { state: self.state, silent: self.call.silent(), n: self.n, rows: self.rows }
    }

    /// The request to send now, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        self.total = 0;
        self.gotten = [Notification { age: 0, flags: 0, app: Text::EMPTY, text: Text::EMPTY }; LIMIT as usize];
        Some(rpc::notifications(id, LIMIT))
    }

    /// One message from `api.recv`; true when what the screen shows may have changed.
    pub fn reply(&mut self, m: &[u8], now: u32) -> bool {
        let before = self.screen();
        match self.call.take(m) {
            rpc::Got::Nothing => return false,
            rpc::Got::Status(rpc::OK) => {
                // OK without records: no notification on the phone at all
                self.state = State::Ok;
                self.n = 0;
                self.call.after(now, POLL_MS);
            }
            rpc::Got::Status(status) => self.ended(status, now),
            rpc::Got::Record { index, total, record, last } => {
                if total <= LIMIT && index < total {
                    self.total = total;
                    if let Some(n) = Notification::decode(record) {
                        self.gotten[usize::from(index)] = n;
                    }
                }
                if last {
                    self.finish(now);
                }
            }
        }
        self.screen() != before
    }

    /// Record `i` is notification `i`, newest first; the Signal ones become the rows, at most [`MOST`].
    fn finish(&mut self, now: u32) {
        self.state = State::Ok;
        self.n = 0;
        for i in 0..usize::from(self.total.min(LIMIT)) {
            let n = self.gotten[i];
            if !n.app.as_str().trim().eq_ignore_ascii_case("signal") {
                continue;
            }
            if self.n >= MOST {
                break;
            }
            self.rows[self.n] = row_of(&n);
            self.n += 1;
        }
        self.call.after(now, POLL_MS);
    }

    fn ended(&mut self, status: u8, now: u32) {
        let wait = match status {
            rpc::ASK => {
                self.state = State::Ask;
                USER_MS
            }
            rpc::DENIED => {
                self.state = State::Denied;
                USER_MS
            }
            rpc::UNAVAILABLE => {
                self.state = State::Unavailable;
                USER_MS
            }
            _ => {
                self.state = State::Failed;
                rpc::RETRY_MS
            }
        };
        self.call.after(now, wait);
    }
}

/// The phone's notification as a row: "Ala: Hej" is the sender "Ala" and the message "Hej"; a hidden text keeps
/// only that it is Signal's.
fn row_of(n: &Notification) -> Row {
    if n.flags & rpc::HIDDEN != 0 {
        return Row { title: Text::new(b"Signal"), body: Text::EMPTY, age: n.age, hidden: true };
    }
    let text = n.text.as_str();
    let (title, body) = match text.split_once(": ") {
        Some((t, b)) => (t, b),
        None => (text, ""),
    };
    let title = if title.trim().is_empty() { "Signal" } else { title };
    Row { title: Text::new(title.as_bytes()), body: Text::new(body.as_bytes()), age: n.age, hidden: false }
}

/// What the list says in place of rows, if anything: the state of the link, or that there is nothing to show.
pub fn notice(s: &Screen) -> Option<&'static str> {
    if s.silent {
        return Some(NO_ANSWER);
    }
    match s.state {
        State::Waiting => Some(WAITING),
        State::Ask => Some(ALLOW),
        State::Denied => Some(OFF),
        State::Unavailable => Some(ANDROID),
        State::Failed => Some(NO_ANSWER),
        State::Ok if s.n == 0 => Some(NONE),
        State::Ok => None,
    }
}

/// Copies `s` into `out` whole characters at a time; false when it did not fit.
fn append(out: &mut [u8], at: &mut usize, s: &str) -> bool {
    for ch in s.chars() {
        let mut b = [0u8; 4];
        let e = ch.encode_utf8(&mut b).as_bytes();
        if *at + e.len() > out.len() {
            return false;
        }
        out[*at..*at + e.len()].copy_from_slice(e);
        *at += e.len();
    }
    true
}

fn append_u16(out: &mut [u8], at: &mut usize, v: u16) -> bool {
    let mut d = [0u8; 5];
    let mut k = 0;
    let mut x = v.max(1);
    loop {
        d[k] = b'0' + (x % 10) as u8;
        k += 1;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    while k > 0 {
        k -= 1;
        if *at >= out.len() {
            return false;
        }
        out[*at] = d[k];
        *at += 1;
    }
    true
}

/// "now", "2 min", "3 h", "2 d".
fn age_text(age: u16, out: &mut [u8; 12]) -> usize {
    let mut n = 0;
    if age < 1 {
        append(out, &mut n, "now");
    } else if age < 60 {
        append_u16(out, &mut n, age);
        append(out, &mut n, " min");
    } else if age < 24 * 60 {
        append_u16(out, &mut n, age / 60);
        append(out, &mut n, " h");
    } else {
        append_u16(out, &mut n, age / 1440);
        append(out, &mut n, " d");
    }
    n
}

/// The second line of a row: how old it is and the message ("2 min - Hej"), the age alone when the text has no
/// message, or that the phone hides it. The age goes first so a long message's dot-ending keeps it. `out` holds 80
/// bytes.
pub fn value_line<'a>(out: &'a mut [u8; 80], r: &Row) -> &'a str {
    let mut n = 0;
    if r.hidden {
        append(out, &mut n, "Text hidden on the phone");
        return core::str::from_utf8(&out[..n]).unwrap_or("");
    }
    let mut tail = [0u8; 12];
    let tn = age_text(r.age, &mut tail);
    append(out, &mut n, core::str::from_utf8(&tail[..tn]).unwrap_or(""));
    if !r.body.is_empty() {
        append(out, &mut n, " - ");
        append(out, &mut n, r.body.as_str());
    }
    core::str::from_utf8(&out[..n]).unwrap_or("")
}

/// Copies as much of `s` as fits `dst` on a UTF-8 boundary; returns the bytes written.
fn put(dst: &mut [u8], s: &str) -> usize {
    let mut n = 0;
    append(dst, &mut n, s);
    n
}

/// Writes the widget card's title ("Signal") at `out[..24]` and its value at `out[24..64]`, NUL padded as
/// `api.widget` takes them; returns `(title_len, value_len)`. The value is only the count or the state: no message
/// text on the card.
pub fn widget(out: &mut [u8; 64], f: &Feed) -> (usize, usize) {
    out.fill(0);
    let tl = put(&mut out[..23], "Signal");
    let s = f.screen();
    let mut tmp = [0u8; 24];
    let mut tn = 0;
    if s.silent {
        append(&mut tmp, &mut tn, "Phone not answering");
    } else {
        match s.state {
            State::Waiting => {
                append(&mut tmp, &mut tn, "Checking...");
            }
            State::Ok if s.n == 0 => {
                append(&mut tmp, &mut tn, "No new messages");
            }
            State::Ok => {
                append_u16(&mut tmp, &mut tn, s.n as u16);
                append(&mut tmp, &mut tn, " new");
            }
            State::Ask => {
                append(&mut tmp, &mut tn, "Allow Notifications");
            }
            State::Denied => {
                append(&mut tmp, &mut tn, "Off in FMC Companion");
            }
            State::Unavailable => {
                append(&mut tmp, &mut tn, "Needs FMC Companion");
            }
            State::Failed => {
                append(&mut tmp, &mut tn, "Phone not answering");
            }
        }
    }
    let value = core::str::from_utf8(&tmp[..tn]).unwrap_or("");
    let vl = put(&mut out[24..63], value);
    (tl, vl)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    /// A `notifications` record: age:u16 ‖ flags:u8 ‖ app_len:u8 ‖ app ‖ text (none when hidden).
    fn notif(age: u16, app: &str, text: &str, hidden: bool) -> Vec<u8> {
        let mut r = age.to_le_bytes().to_vec();
        r.push(if hidden { rpc::HIDDEN } else { 0 });
        r.push(app.len() as u8);
        r.extend_from_slice(app.as_bytes());
        if !hidden {
            r.extend_from_slice(text.as_bytes());
        }
        r
    }

    /// The phone's OK reply with `records`, as messages (newest first: record 0 is the newest).
    fn answer(id: u8, records: &[Vec<u8>]) -> Vec<Vec<u8>> {
        let n = records.len() as u8;
        records
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut m = std::vec![b'R', b'1', b'A', id, rpc::OK, i as u8, n];
                m.extend_from_slice(r);
                m
            })
            .collect()
    }

    fn status(id: u8, s: u8) -> Vec<u8> {
        std::vec![b'R', b'1', b'A', id, s, 0, 0]
    }

    /// The request due at `now`: its id, method and args.
    fn asked(f: &mut Feed, now: u32) -> (u8, u8, Vec<u8>) {
        let m = f.poll(now).unwrap_or_else(|| panic!("no request due at {now}"));
        (m[3], m[4], m[5..].to_vec())
    }

    fn strings(r: &Row) -> (String, String) {
        (String::from(r.title.as_str()), String::from(r.body.as_str()))
    }

    fn widget_of(f: &Feed) -> (String, String) {
        let mut out = [0u8; 64];
        let (tl, vl) = widget(&mut out, f);
        (String::from_utf8(out[..tl].to_vec()).unwrap(), String::from_utf8(out[24..24 + vl].to_vec()).unwrap())
    }

    #[test]
    fn lists_only_signal_notifications_newest_first() {
        let mut f = Feed::new();
        f.refresh(0);
        let (id, method, args) = asked(&mut f, 0);
        assert_eq!((method, args.as_slice()), (rpc::method::NOTIFICATIONS, &[LIMIT][..]));
        assert_eq!(notice(&f.screen()), Some(WAITING));
        let ms = answer(
            id,
            &[
                notif(2, "Signal", "Ala: Hej", false),
                notif(5, "Spotify", "Neon Tide", false),
                notif(7, "Signal", "Bob: Siema", false),
                notif(1, "Messages", "X: Y", false),
            ],
        );
        // any order of the records
        for m in ms.iter().rev() {
            f.reply(m, 0);
        }
        let s = f.screen();
        assert_eq!((s.state, s.n), (State::Ok, 2));
        assert_eq!(strings(&s.rows[0]), (String::from("Ala"), String::from("Hej")));
        assert_eq!(strings(&s.rows[1]), (String::from("Bob"), String::from("Siema")));
        assert_eq!((s.rows[0].age, s.rows[0].hidden), (2, false));
        assert_eq!(notice(&s), None);
        let mut buf = [0u8; 80];
        assert_eq!(value_line(&mut buf, &s.rows[0]), "2 min - Hej");
        assert_eq!(value_line(&mut buf, &s.rows[1]), "7 min - Siema");
        assert_eq!(widget_of(&f), (String::from("Signal"), String::from("2 new")));
        // again ten seconds later, with a new id
        assert!(f.poll(POLL_MS - 1).is_none());
        let (id2, method, _) = asked(&mut f, POLL_MS);
        assert_eq!(method, rpc::method::NOTIFICATIONS);
        assert_ne!(id2, id);
    }

    #[test]
    fn a_hidden_text_keeps_only_the_sender_slot() {
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        for m in answer(id, &[notif(0, "Signal", "", true), notif(3, "Signal", "Ala: Hi", false)]) {
            f.reply(&m, 0);
        }
        let s = f.screen();
        assert_eq!((s.state, s.n), (State::Ok, 2));
        assert!(s.rows[0].hidden);
        assert_eq!(strings(&s.rows[0]), (String::from("Signal"), String::from("")));
        assert_eq!(strings(&s.rows[1]), (String::from("Ala"), String::from("Hi")));
        let mut buf = [0u8; 80];
        assert_eq!(value_line(&mut buf, &s.rows[0]), "Text hidden on the phone");
        assert_eq!(value_line(&mut buf, &s.rows[1]), "3 min - Hi");
    }

    #[test]
    fn a_text_without_a_colon_is_the_title_and_ages_read_as_words() {
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        let ages = [0u16, 5, 59, 60, 23 * 60 + 59];
        let records: Vec<Vec<u8>> = ages.iter().map(|&a| notif(a, "Signal", "Ala", false)).collect();
        for m in answer(id, &records) {
            f.reply(&m, 0);
        }
        let s = f.screen();
        assert_eq!(s.n, ages.len());
        assert_eq!(strings(&s.rows[0]), (String::from("Ala"), String::from("")));
        let mut buf = [0u8; 80];
        let want = ["now", "5 min", "59 min", "1 h", "23 h"];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(value_line(&mut buf, &s.rows[i]), *w, "age {}", ages[i]);
        }
        // days
        let old = Row { title: Text::new(b"Ala"), body: Text::EMPTY, age: 24 * 60, hidden: false };
        assert_eq!(value_line(&mut buf, &old), "1 d");
        let older = Row { title: Text::new(b"Ala"), body: Text::EMPTY, age: 2880, hidden: false };
        assert_eq!(value_line(&mut buf, &older), "2 d");
    }

    #[test]
    fn at_most_five_signal_rows_and_the_rest_dropped() {
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        let records: Vec<Vec<u8>> = (0..8).map(|i| notif(i, "Signal", &std::format!("A{i}: m{i}"), false)).collect();
        for m in answer(id, &records) {
            f.reply(&m, 0);
        }
        let s = f.screen();
        assert_eq!((s.state, s.n), (State::Ok, MOST));
        assert_eq!(strings(&s.rows[MOST - 1]), (String::from("A4"), String::from("m4")));
        assert_eq!(widget_of(&f), (String::from("Signal"), String::from("5 new")));
    }

    #[test]
    fn nothing_shown_is_ok_and_empty() {
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        assert!(f.reply(&status(id, rpc::OK), 0));
        let s = f.screen();
        assert_eq!((s.state, s.n), (State::Ok, 0));
        assert_eq!(notice(&s), Some(NONE));
        assert_eq!(widget_of(&f), (String::from("Signal"), String::from("No new messages")));
        assert_eq!(asked(&mut f, POLL_MS).1, rpc::method::NOTIFICATIONS);
        // only other apps' notifications: OK with records, none of them Signal's
        let (id2, ..) = asked(&mut f, 2 * POLL_MS);
        for m in answer(id2, &[notif(1, "Gmail", "X: Y", false)]) {
            f.reply(&m, 2 * POLL_MS);
        }
        let s = f.screen();
        assert_eq!((s.state, s.n), (State::Ok, 0));
        assert_eq!(notice(&s), Some(NONE));
    }

    #[test]
    fn ask_denied_unavailable_wait_for_the_user() {
        for (st, state, text, wait) in [
            (rpc::ASK, State::Ask, ALLOW, USER_MS),
            (rpc::DENIED, State::Denied, OFF, USER_MS),
            (rpc::UNAVAILABLE, State::Unavailable, ANDROID, USER_MS),
            (rpc::BAD_REQUEST, State::Failed, NO_ANSWER, rpc::RETRY_MS),
        ] {
            let mut f = Feed::new();
            f.refresh(0);
            let (id, ..) = asked(&mut f, 0);
            assert!(f.reply(&status(id, st), 0));
            let s = f.screen();
            assert_eq!((s.state, notice(&s)), (state, Some(text)));
            assert!(f.poll(wait - 1).is_none());
            assert_eq!(asked(&mut f, wait).1, rpc::method::NOTIFICATIONS);
            let w = widget_of(&f).1;
            assert!(!w.is_empty());
        }
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        f.reply(&status(id, rpc::ASK), 0);
        assert_eq!(widget_of(&f), (String::from("Signal"), String::from("Allow Notifications")));
    }

    #[test]
    fn a_silent_phone_shows_no_answer_until_it_answers_again() {
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        for m in answer(id, &[notif(1, "Signal", "Ala: Hej", false)]) {
            f.reply(&m, 0);
        }
        // the poll at POLL_MS goes unanswered; when the retry is due the call knows the phone is silent
        let _ = asked(&mut f, POLL_MS);
        assert!(!f.silent());
        let _ = asked(&mut f, POLL_MS + rpc::RETRY_MS);
        assert!(f.silent());
        assert_eq!(notice(&f.screen()), Some(NO_ANSWER));
        assert_eq!(widget_of(&f), (String::from("Signal"), String::from("Phone not answering")));
        // it answers again: the rows are back and the call is no longer silent
        let due = POLL_MS + rpc::RETRY_MS + 2 * rpc::RETRY_MS;
        let (id2, ..) = asked(&mut f, due);
        for m in answer(id2, &[notif(1, "Signal", "Ala: Hej", false)]) {
            f.reply(&m, due);
        }
        assert!(!f.silent());
        assert_eq!((f.screen().state, f.screen().n), (State::Ok, 1));
    }

    #[test]
    fn long_texts_are_cut_on_a_character_boundary() {
        // the phone cuts text at 64 bytes; "ł" and "ż" are 2 bytes each in UTF-8: the cut keeps whole characters
        let mut f = Feed::new();
        f.refresh(0);
        let (id, ..) = asked(&mut f, 0);
        let long_title = std::format!("{}: message", "ł".repeat(40));
        let long_body = std::format!("Ala: {}", "ż".repeat(40));
        for m in answer(id, &[notif(1, "Signal", &long_title, false), notif(2, "Signal", &long_body, false)]) {
            f.reply(&m, 0);
        }
        let s = f.screen();
        assert_eq!(s.n, 2);
        let (title, body) = strings(&s.rows[0]);
        assert!(title.chars().all(|c| c == 'ł'));
        assert!(title.len() <= 64 && body.is_empty());
        let (title, body) = strings(&s.rows[1]);
        assert_eq!(title, "Ala");
        assert!(body.chars().all(|c| c == 'ż'));
        assert!(body.len() <= 58);
        let mut buf = [0u8; 80];
        let line = value_line(&mut buf, &s.rows[1]);
        assert!(line.starts_with("2 min - "));
        assert!(std::str::from_utf8(line.as_bytes()).is_ok());
    }
}
