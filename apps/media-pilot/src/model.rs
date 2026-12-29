//! The media remote without `Api`: `media.now_playing` and `media.control` through FMC Companion
//! (`companion-rpc`), the poll timer, the words on the screen and the widget card's text.

use companion_rpc as rpc;
use rpc::NowPlaying;

/// Ask what is playing again this long after an answer.
pub const POLL_MS: u32 = 1_000;
/// While the phone waits for the user to allow Media, or after a denial: ask again slowly.
pub const USER_MS: u32 = 10_000;
/// The longest wait between tries when the phone does not answer.
pub const LONGEST_MS: u32 = 30_000;
/// After a control command went through: look at the state at once.
pub const AFTER_ACTION_MS: u32 = 50;

/// How the last exchange with the phone ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    /// Not asked yet in this run.
    #[default]
    Waiting,
    /// The phone answered; `Remote::now` is the track, or None when nothing plays.
    Ok,
    /// The phone asks the user to allow Media for this app (FMC Companion, the Apps tab).
    Ask,
    /// The user said no there.
    Denied,
    /// This phone can't answer it (FMC Companion needs Android).
    Unavailable,
    /// No answer.
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    NowPlaying,
    Control,
}

pub struct Remote {
    pub state: State,
    pub now: Option<NowPlaying>,
    call: rpc::Call,
    ids: u8,
    asking: Option<Ask>,
    action: Option<u8>,
    record: [u8; rpc::RECORD_MAX],
    record_len: usize,
}

impl Remote {
    pub const fn new() -> Remote {
        Remote {
            state: State::Waiting,
            now: None,
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            asking: None,
            action: None,
            record: [0; rpc::RECORD_MAX],
            record_len: 0,
        }
    }

    /// Ask at once: at start and on `RESUME`.
    pub fn refresh(&mut self, now: u32) {
        self.call.now(now);
    }

    /// A tap on Play/Pause, Previous or Next: send this `media.control` action first, then ask again.
    pub fn control(&mut self, action: u8, now: u32) {
        self.action = Some(action);
        self.call.now(now);
    }

    /// Ms until `poll` has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// True once a request went unanswered and the next one is due: the phone is not answering, so the last track
    /// is stale. Cleared by the next answer.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// The request to send now, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        if let Some(action) = self.action.take() {
            self.asking = Some(Ask::Control);
            return Some(rpc::media_control(id, action));
        }
        self.asking = Some(Ask::NowPlaying);
        self.record_len = 0;
        Some(rpc::media_now_playing(id))
    }

    /// One message from `api.recv`; true when what the screen shows may have changed.
    pub fn reply(&mut self, m: &[u8], now: u32) -> bool {
        let before = (self.state, self.now, self.call.silent());
        let control = matches!(self.asking, Some(Ask::Control));
        match self.call.take(m) {
            rpc::Got::Nothing => return false,
            rpc::Got::Status(rpc::OK) if !control => {
                // OK without a record: nothing plays
                self.now = None;
                self.state = State::Ok;
                self.call.after(now, POLL_MS);
            }
            rpc::Got::Status(status) => self.ended(status, control, now),
            rpc::Got::Record { index, record, last, .. } => {
                if index == 0 && !control && record.len() <= rpc::RECORD_MAX {
                    self.record[..record.len()].copy_from_slice(record);
                    self.record_len = record.len();
                }
                if last {
                    if control {
                        self.call.after(now, AFTER_ACTION_MS);
                    } else if let Some(np) = NowPlaying::decode(&self.record[..self.record_len]) {
                        self.now = Some(np);
                        self.state = State::Ok;
                        self.call.after(now, POLL_MS);
                    } else {
                        self.ended(rpc::BAD_REQUEST, false, now);
                    }
                }
            }
        }
        (self.state, self.now, self.call.silent()) != before
    }

    fn ended(&mut self, status: u8, control: bool, now: u32) {
        let wait = match status {
            rpc::OK => AFTER_ACTION_MS, // a control command went through
            rpc::ASK => {
                self.state = State::Ask;
                USER_MS
            }
            rpc::DENIED => {
                self.state = State::Denied;
                USER_MS
            }
            rpc::UNAVAILABLE if !control => {
                self.now = None;
                self.state = State::Unavailable;
                USER_MS
            }
            rpc::UNAVAILABLE => USER_MS, // the control had no session to act on: look again
            _ => {
                if !control {
                    self.now = None;
                    self.state = State::Failed;
                }
                rpc::RETRY_MS
            }
        };
        self.call.after(now, wait);
    }
}

/// The three lines of the screen: the caption at the top (the player's name, or FMC Companion), the track title and
/// the artist.
pub fn words(r: &Remote) -> (&str, &str, &str) {
    if r.silent() {
        return ("FMC Companion", "No answer", "is the phone connected?");
    }
    match (&r.now, r.state) {
        (Some(np), _) => {
            let app = np.app.as_str();
            let title = if !np.title.is_empty() {
                np.title.as_str()
            } else if !np.artist.is_empty() {
                np.artist.as_str()
            } else if !app.is_empty() {
                app
            } else if np.playing {
                "Playing"
            } else {
                "Paused"
            };
            let artist = if np.title.is_empty() { "" } else { np.artist.as_str() };
            (app, title, artist)
        }
        (None, State::Waiting) => ("FMC Companion", "Waiting for the phone", ""),
        (None, State::Ok) => ("FMC Companion", "Nothing playing", ""),
        (None, State::Ask) => ("FMC Companion", "Allow Media", "on the phone: Apps tab"),
        (None, State::Denied) => ("FMC Companion", "Media is off", "turn it on: Apps tab"),
        (None, State::Unavailable) => ("FMC Companion", "Not available", "needs an Android phone"),
        (None, State::Failed) => ("FMC Companion", "No answer", "is the phone connected?"),
    }
}

/// The main button's word: what a tap will do.
pub fn action_text(r: &Remote) -> &'static str {
    match &r.now {
        Some(np) if np.playing => "Pause",
        _ => "Play",
    }
}

/// How far into the track, 0..=100; 0 with no track or a live stream (no duration).
pub fn percent(r: &Remote) -> i32 {
    let Some(np) = &r.now else { return 0 };
    if np.duration == 0 || np.duration == NowPlaying::UNKNOWN || np.position == NowPlaying::UNKNOWN {
        return 0;
    }
    (i32::from(np.position) * 100 / i32::from(np.duration)).clamp(0, 100)
}

/// Copies as much of `s` as fits `dst` on a UTF-8 boundary; returns the bytes written.
fn put(dst: &mut [u8], s: &str) -> usize {
    let mut n = 0;
    for ch in s.chars() {
        if n + ch.len_utf8() > dst.len() {
            break;
        }
        let mut b = [0u8; 4];
        let e = ch.encode_utf8(&mut b).as_bytes();
        dst[n..n + e.len()].copy_from_slice(e);
        n += e.len();
    }
    n
}

/// Writes the widget card's title (at most 23 bytes) at `out[..24]` and its value (at most 39 bytes, `\n` a second
/// line) at `out[24..64]`, NUL padded as `api.widget` takes them; returns `(title_len, value_len)`.
pub fn widget(out: &mut [u8; 64], r: &Remote) -> (usize, usize) {
    out.fill(0);
    if r.silent() {
        return (put(&mut out[..23], "Media"), put(&mut out[24..63], "Phone not answering"));
    }
    let Some(np) = &r.now else {
        let hint = match r.state {
            State::Waiting => "Connecting...",
            State::Ok => "Nothing playing",
            State::Ask => "Allow Media in FMC Companion",
            State::Denied => "Media is off in FMC Companion",
            State::Unavailable => "Needs FMC Companion",
            State::Failed => "Phone not answering",
        };
        return (put(&mut out[..23], "Media"), put(&mut out[24..63], hint));
    };
    // the grey title: the playback state, then the player's name when there is room ("Playing - Spotify")
    let state = if np.playing { "Playing" } else { "Paused" };
    let mut tl = put(&mut out[..23], state);
    if !np.app.is_empty() && tl + 3 < 23 {
        out[tl..tl + 3].copy_from_slice(b" - ");
        tl += 3;
        tl += put(&mut out[tl..23], np.app.as_str());
    }
    // the white value: the track, then the artist on a second line when there is room for its newline
    let song = if !np.title.is_empty() {
        np.title.as_str()
    } else if !np.artist.is_empty() {
        np.artist.as_str()
    } else if !np.app.is_empty() {
        np.app.as_str()
    } else {
        state
    };
    let mut n = put(&mut out[24..63], song);
    // a full 39-byte title leaves no room for the newline: the artist is left out then
    if !np.title.is_empty() && !np.artist.is_empty() && 24 + n < 63 {
        out[24 + n] = b'\n';
        n += 1;
        n += put(&mut out[24 + n..63], np.artist.as_str());
    }
    (tl, n)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn reply(id: u8, status: u8, record: &[u8]) -> Vec<u8> {
        let mut m = std::vec![b'R', b'1', b'A', id, status, 0, if record.is_empty() { 0 } else { 1 }];
        m.extend_from_slice(record);
        m
    }

    fn track(playing: bool, app: &str, title: &str, artist: &str) -> Vec<u8> {
        let mut r = std::vec![playing as u8];
        r.extend_from_slice(&10u16.to_le_bytes());
        r.extend_from_slice(&200u16.to_le_bytes());
        for s in [app, title] {
            r.push(s.len() as u8);
            r.extend_from_slice(s.as_bytes());
        }
        r.extend_from_slice(artist.as_bytes()); // the last field runs to the end of the record
        r
    }

    fn track_at(playing: bool, position: u16, duration: u16, title: &str) -> Vec<u8> {
        let mut r = std::vec![playing as u8];
        r.extend_from_slice(&position.to_le_bytes());
        r.extend_from_slice(&duration.to_le_bytes());
        r.push(7);
        r.extend_from_slice(b"Spotify");
        r.push(title.len() as u8);
        r.extend_from_slice(title.as_bytes());
        r.extend_from_slice(b"Somebody");
        r
    }

    /// The request due at `now`: its id, method and args.
    fn asked(r: &mut Remote, now: u32) -> (u8, u8, Vec<u8>) {
        let m = r.poll(now).unwrap_or_else(|| panic!("no request due at {now}"));
        (m[3], m[4], m[5..].to_vec())
    }

    fn widget_of(r: &Remote) -> (std::string::String, std::string::String) {
        let mut out = [0u8; 64];
        let (tl, vl) = widget(&mut out, r);
        (
            std::string::String::from_utf8(out[..tl].to_vec()).unwrap(),
            std::string::String::from_utf8(out[24..24 + vl].to_vec()).unwrap(),
        )
    }

    #[test]
    fn plays_what_the_phone_answers_and_polls_again() {
        let mut r = Remote::new();
        r.refresh(0);
        let (id, method, args) = asked(&mut r, 0);
        assert_eq!((method, args.len()), (rpc::method::MEDIA_NOW_PLAYING, 0));
        assert_eq!(words(&r), ("FMC Companion", "Waiting for the phone", ""));
        assert!(r.reply(&reply(id, rpc::OK, &track(true, "Spotify", "Song", "Artist")), 0));
        let np = r.now.unwrap();
        assert_eq!((r.state, np.title.as_str(), np.artist.as_str(), np.app.as_str(), np.playing), (State::Ok, "Song", "Artist", "Spotify", true));
        assert_eq!(words(&r), ("Spotify", "Song", "Artist"));
        assert_eq!(action_text(&r), "Pause");
        // again a second later, with a new id
        assert!(r.poll(POLL_MS - 1).is_none());
        let (id2, method, _) = asked(&mut r, POLL_MS);
        assert_eq!(method, rpc::method::MEDIA_NOW_PLAYING);
        assert_ne!(id2, id);
        // paused, no player name: the words follow
        assert!(r.reply(&reply(id2, rpc::OK, &track(false, "", "Song", "")), POLL_MS));
        assert_eq!(action_text(&r), "Play");
        assert_eq!(words(&r), ("", "Song", ""));
        assert_eq!(widget_of(&r), (std::string::String::from("Paused"), std::string::String::from("Song")));
    }

    #[test]
    fn nothing_playing_is_ok_with_no_record() {
        let mut r = Remote::new();
        r.refresh(0);
        let (id, ..) = asked(&mut r, 0);
        assert!(r.reply(&reply(id, rpc::OK, &[]), 0));
        assert_eq!((r.state, r.now), (State::Ok, None));
        assert_eq!(words(&r), ("FMC Companion", "Nothing playing", ""));
        assert_eq!(action_text(&r), "Play");
        assert_eq!(percent(&r), 0);
        assert_eq!(widget_of(&r), (std::string::String::from("Media"), std::string::String::from("Nothing playing")));
        assert_eq!(asked(&mut r, POLL_MS).1, rpc::method::MEDIA_NOW_PLAYING);
    }

    #[test]
    fn ask_denied_unavailable_wait_for_the_user() {
        for (status, state, title, hint) in [
            (rpc::ASK, State::Ask, "Allow Media", "on the phone: Apps tab"),
            (rpc::DENIED, State::Denied, "Media is off", "turn it on: Apps tab"),
            (rpc::UNAVAILABLE, State::Unavailable, "Not available", "needs an Android phone"),
            (rpc::BAD_REQUEST, State::Failed, "No answer", "is the phone connected?"),
        ] {
            let mut r = Remote::new();
            r.refresh(0);
            let (id, ..) = asked(&mut r, 0);
            r.reply(&reply(id, status, &[]), 0);
            assert_eq!((r.state, words(&r)), (state, ("FMC Companion", title, hint)));
            let wait = if state == State::Failed { rpc::RETRY_MS } else { USER_MS };
            assert!(r.poll(wait - 1).is_none());
            assert_eq!(asked(&mut r, wait).1, rpc::method::MEDIA_NOW_PLAYING);
            // the widget card has the hint too
            let (t, v) = widget_of(&r);
            assert_eq!((t.as_str(), v.is_empty()), ("Media", false));
        }
    }

    #[test]
    fn a_tap_sends_control_then_polls_again() {
        for action in [rpc::media::PLAY_PAUSE, rpc::media::NEXT, rpc::media::PREVIOUS] {
            let mut r = Remote::new();
            r.refresh(0);
            let (id, ..) = asked(&mut r, 0);
            r.reply(&reply(id, rpc::OK, &track(true, "YouTube", "Clip", "")), 0);
            r.control(action, 100);
            let (id2, method, args) = asked(&mut r, 100);
            assert_eq!((method, &args[..]), (rpc::method::MEDIA_CONTROL, &[action][..]));
            assert!(!r.reply(&reply(id2, rpc::OK, &[]), 100));
            assert_eq!(r.state, State::Ok);
            // the state right after the command, with a new id
            let (id3, method, _) = asked(&mut r, 100 + AFTER_ACTION_MS);
            assert_eq!(method, rpc::method::MEDIA_NOW_PLAYING);
            assert_ne!(id3, id2);
        }
    }

    #[test]
    fn a_control_without_a_session_keeps_the_last_track_and_looks_again() {
        let mut r = Remote::new();
        r.refresh(0);
        let (id, ..) = asked(&mut r, 0);
        r.reply(&reply(id, rpc::OK, &track(true, "Spotify", "Song", "Artist")), 0);
        r.control(rpc::media::NEXT, 100);
        let (id2, ..) = asked(&mut r, 100);
        assert!(!r.reply(&reply(id2, rpc::UNAVAILABLE, &[]), 100));
        assert_eq!((r.state, r.now.is_some()), (State::Ok, true));
        // the state again, later; the last track stays meanwhile
        assert_eq!(words(&r), ("Spotify", "Song", "Artist"));
        let (id3, method, _) = asked(&mut r, 100 + USER_MS);
        assert_eq!(method, rpc::method::MEDIA_NOW_PLAYING);
        // a broken record is a failure, not a panic
        assert!(r.reply(&reply(id3, rpc::OK, &[1, 2, 3]), 100 + USER_MS));
        assert_eq!((r.state, r.now), (State::Failed, None));
    }

    #[test]
    fn a_silent_phone_shows_no_answer_until_it_answers_again() {
        let mut r = Remote::new();
        r.refresh(0);
        let (id, ..) = asked(&mut r, 0);
        r.reply(&reply(id, rpc::OK, &track(true, "Spotify", "Song", "Artist")), 0);
        // the poll at POLL_MS goes unanswered; when the retry is due the call knows the phone is silent
        let _ = asked(&mut r, POLL_MS);
        assert!(!r.silent());
        let _ = asked(&mut r, POLL_MS + rpc::RETRY_MS);
        assert!(r.silent());
        assert_eq!(words(&r), ("FMC Companion", "No answer", "is the phone connected?"));
        assert_eq!(widget_of(&r), (std::string::String::from("Media"), std::string::String::from("Phone not answering")));
        // the next poll goes through: the track is back and the call is no longer silent
        let due = POLL_MS + rpc::RETRY_MS + 2 * rpc::RETRY_MS;
        let (id2, ..) = asked(&mut r, due);
        assert!(r.reply(&reply(id2, rpc::OK, &track(true, "Spotify", "Song", "Artist")), due));
        assert!(!r.silent());
        assert_eq!(words(&r), ("Spotify", "Song", "Artist"));
    }

    #[test]
    fn progress_follows_position_and_duration() {
        let mut r = Remote::new();
        r.refresh(0);
        let (id, ..) = asked(&mut r, 0);
        r.reply(&reply(id, rpc::OK, &track_at(true, 50, 200, "Song")), 0);
        assert_eq!(percent(&r), 25);
        assert_eq!(
            widget_of(&r),
            (std::string::String::from("Playing - Spotify"), std::string::String::from("Song\nSomebody"))
        );
        // a live stream (duration 0xFFFF) or a position past the end
        r.now = Some(NowPlaying::decode(&track_at(true, 10, NowPlaying::UNKNOWN, "Live")).unwrap());
        assert_eq!(percent(&r), 0);
        r.now = Some(NowPlaying::decode(&track_at(true, 250, 200, "Song")).unwrap());
        assert_eq!(percent(&r), 100);
    }

    #[test]
    fn a_full_title_fills_the_widget_value_without_panicking() {
        // (title bytes, where the newline is, the value's length): a 39-byte title fills the value and the artist
        // gets only what is left (nothing at 38, one byte at 37, all 8 bytes at 20)
        for (n, newline, vl) in [(39, None, 39), (38, Some(38), 39), (37, Some(37), 39), (20, Some(20), 29)] {
            let mut r = Remote::new();
            r.state = State::Ok;
            r.now = Some(NowPlaying {
                playing: true,
                position: 0,
                duration: 0,
                app: rpc::Text::new(b"Spotify"),
                title: rpc::Text::new("A".repeat(n).as_bytes()),
                artist: rpc::Text::new(b"Somebody"),
            });
            let mut out = [0u8; 64];
            let (tl, len) = widget(&mut out, &r);
            assert_eq!((tl, len), (17, vl), "title of {n} bytes");
            assert_eq!(out[..17], *b"Playing - Spotify");
            let value = &out[24..24 + len];
            match newline {
                None => assert_eq!(value, &vec![b'A'; n][..]),
                Some(at) => {
                    assert_eq!(value[..at], vec![b'A'; at][..]);
                    assert_eq!(value[at], b'\n');
                    assert_eq!(&value[at + 1..], &b"Somebody"[..len - at - 1]);
                }
            }
            assert_eq!(out[63], 0);
        }
    }

    #[test]
    fn the_widget_cuts_long_text_on_a_character_boundary() {
        let mut r = Remote::new();
        r.state = State::Ok;
        // 30 two-byte characters: "ł" is 2 bytes in UTF-8; the title field holds 23 bytes, the value 39
        let app = "Aplikacja do muzyki i radia"; // 28 bytes
        r.now = Some(NowPlaying {
            playing: true,
            position: 0,
            duration: 0,
            app: rpc::Text::new(app.as_bytes()),
            title: rpc::Text::new("ł".repeat(20).as_bytes()),
            artist: rpc::Text::new("ż".repeat(30).as_bytes()),
        });
        let mut out = [0u8; 64];
        let (tl, vl) = widget(&mut out, &r);
        assert_eq!(tl, 23);
        assert!(std::str::from_utf8(&out[..tl]).is_ok());
        assert_eq!(out[23], 0);
        assert_eq!(vl, 39);
        assert!(std::str::from_utf8(&out[24..24 + vl]).is_ok());
        assert_eq!(out[63], 0);
    }
}
