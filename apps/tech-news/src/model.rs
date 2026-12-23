//! Tech News' state, without `Api`: the stories, the `http.request` call that refreshes them through FMC Companion,
//! the cache blob and the widget card's text.
//!
//! One request at a time, each with a new id; replies for an older id are dropped by [`rpc::Call`]. The URL is 153
//! bytes, past `http.get`'s 123, so it goes as `http.request` GET, a request of two parts sent back to back
//! ([`Model::poll`], [`Model::sent`]). After an answer the next one is due in [`PERIOD_MS`], or sooner while the phone
//! waits for the user's "allow" ([`ASK_AGAIN_MS`]) or after a failure ([`RETRY_FAILED_MS`]). A phone that doesn't
//! answer is asked again after 3 s, then 6, 12, 24, 48 and every [`LONGEST_MS`].

use crate::format::{self, Line};
use crate::parse::{self, N, Story, TITLE_MAX};
use companion_rpc as rpc;
use companion_rpc::clock::{self, Hours};

/// The front page's 8 top stories, only the fields shown, no highlighting (with it the answer is ~5 KB: TOO_LARGE).
pub const URL: &str = "https://hn.algolia.com/api/v1/search?tags=front_page&hitsPerPage=8&attributesToRetrieve=title,points,num_comments,created_at_i&attributesToHighlight=none";

/// A new request this often while the app or its page is shown.
pub const PERIOD_MS: u32 = 15 * 60_000;
/// While the phone waits for the user to allow the host.
pub const ASK_AGAIN_MS: u32 = 10_000;
/// After `DENIED`, `UNAVAILABLE`, an HTTP error or a body we can't read.
pub const RETRY_FAILED_MS: u32 = 60_000;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 60_000;
/// Before sending a part again that the full outbox refused.
pub const PART_RETRY_MS: u32 = 100;
/// Headlines fetched longer ago than this are marked as old.
pub const STALE_MIN: i32 = 60;
/// Coming back to the screen asks again when the headlines are this old.
pub const RESUME_MIN: i32 = 10;
/// The largest body `http.request` gives (`TOO_LARGE` above).
pub const BODY_MAX: usize = 2048;
/// Characters per widget card line that the stock card draws without wrapping (about 17 of its font fit; markets).
pub const WIDGET_LINE_MAX: usize = 15;

/// Messages of the request: `method ‖ url_len ‖ url` in chunks of 121 bytes.
pub const PARTS: u8 = (2 + URL.len()).div_ceil(rpc::CHUNK_MAX) as u8;

/// `api.send`'s "the outbox is full".
const EAGAIN: i32 = -11;

/// How the phone answered last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Not answered yet in this run.
    Waiting,
    Ok,
    /// The phone asked the user to allow the host.
    Ask,
    /// The user said no.
    Denied,
    /// No network, a timeout, an HTTP error or a body we can't read.
    Failed,
}

/// What a message changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Got {
    Nothing,
    /// Redraw.
    Changed,
}

/// The body of the open request: its records may come in any order.
struct Body {
    buf: [u8; BODY_MAX],
    head: Option<rpc::HttpHead>,
    /// Bytes from 0 that some record covered (the end of the furthest chunk).
    end: usize,
    bad: bool,
}

impl Body {
    const fn new() -> Body {
        Body { buf: [0; BODY_MAX], head: None, end: 0, bad: false }
    }

    fn clear(&mut self) {
        self.head = None;
        self.end = 0;
        self.bad = false;
    }

    /// Record `index` of `total`: the head first, then the body in chunks of 121 bytes (each but the last full).
    fn put(&mut self, index: u8, total: u8, record: &[u8]) {
        if index == 0 {
            self.head = rpc::HttpHead::decode(record);
            self.bad |= self.head.is_none();
            return;
        }
        let at = (index as usize - 1) * rpc::RECORD_MAX;
        let full = record.len() == rpc::RECORD_MAX;
        let to = at + record.len();
        if (index + 1 < total && !full) || record.len() > rpc::RECORD_MAX || to > BODY_MAX {
            self.bad = true;
            return;
        }
        self.buf[at..to].copy_from_slice(record);
        self.end = self.end.max(to);
    }

    /// The whole body of a 200 answer.
    fn ok(&self) -> Option<&[u8]> {
        let h = self.head?;
        let n = h.length as usize;
        (!self.bad && h.code == 200 && n == self.end).then(|| &self.buf[..n])
    }
}

pub struct Model {
    pub stories: [Story; N],
    pub count: usize,
    /// Wall-clock minutes of the last answer with stories.
    pub fetched: Option<i32>,
    pub status: Status,
    /// 12 or 24 hours, as chosen on the phone; `None` until it was.
    pub clock: Option<Hours>,
    hours: clock::Fetch,
    /// The last message [`Model::poll`] gave asked for the clock, not a part of the open request.
    clock_sent: bool,
    call: rpc::Call,
    ids: u8,
    /// The id of the open request.
    id: u8,
    /// The next part of the open request to send, and not before when.
    part: u8,
    part_at: u32,
    /// The joined request, for [`rpc::http_request`].
    out: [u8; rpc::JOINED_MAX],
    body: Body,
    /// A `BAD_REQUEST` was asked again at once (a request the phone got only part of); the next waits.
    bad_again: bool,
    /// Something worth keeping changed since the last [`Model::save`].
    dirty: bool,
}

/// Storage: magic, version, count, the fetch minute, then per story points, comments (`u32::MAX`: none), time,
/// title length and the title; then one byte for the clock once one was chosen on the phone (12 or 24), which a blob
/// of before the choice lacks.
const MAGIC: &[u8; 2] = b"TN";
const VERSION: u8 = 1;
const HEAD_BYTES: usize = 8;
const STORY_HEAD: usize = 13;
pub const BLOB_MAX: usize = HEAD_BYTES + N * (STORY_HEAD + TITLE_MAX) + 1;

/// Days since 1970-01-01 of a civil date.
pub fn days(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m as i32 + 9) % 12) + 2) / 5 + d as i32 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Wall-clock minutes since 1970.
pub fn wall_min(y: i32, m: u32, d: u32, hour: u32, minute: u32) -> i32 {
    days(y, m, d) * 1440 + (hour * 60 + minute) as i32
}

/// The watch's clock as the screens need it: local minutes for "Updated 14:05", UTC minutes for a story's age.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Clock {
    pub wall: i32,
    pub utc: i32,
}

impl Clock {
    /// From local minutes and the zone's offset (`i16::MIN`: the phone never set one, taken as UTC).
    pub fn new(wall: i32, offset_min: i16) -> Clock {
        let off = if offset_min == i16::MIN { 0 } else { offset_min as i32 };
        Clock { wall, utc: wall - off }
    }

    /// Minutes since a post at Unix second `t`.
    pub fn age(&self, t: u32) -> i32 {
        self.utc - (t / 60) as i32
    }
}

fn reached(now: u32, at: u32) -> bool {
    (now.wrapping_sub(at) as i32) >= 0
}

impl Model {
    pub const fn new() -> Model {
        Model {
            stories: [Story::EMPTY; N],
            count: 0,
            fetched: None,
            status: Status::Waiting,
            clock: None,
            hours: clock::Fetch::new(),
            clock_sent: false,
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            id: 0,
            part: u8::MAX,
            part_at: 0,
            out: [0; rpc::JOINED_MAX],
            body: Body::new(),
            bad_again: false,
            dirty: false,
        }
    }

    pub fn stories(&self) -> &[Story] {
        &self.stories[..self.count]
    }

    /// Waiting for an answer.
    pub fn running(&self) -> bool {
        self.call.open()
    }

    /// The phone left the last request unanswered.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// Ask at once, unless a request is open (start, the Refresh pill); a silent phone is asked again at once.
    pub fn refresh(&mut self, now: u32) {
        if !self.running() || self.silent() {
            self.call.now(now);
        }
    }

    /// Waiting for a phone that answers: what the Refresh pill can't speed up.
    pub fn busy(&self) -> bool {
        self.running() && !self.silent()
    }

    /// Back on screen after `PAUSE`: the open request again (its answer was refused while paused), or a new one when
    /// the headlines are older than [`RESUME_MIN`].
    pub fn resume(&mut self, now: u32, wall: i32) {
        if self.running() || self.fetched.is_none_or(|at| wall - at >= RESUME_MIN) {
            self.call.now(now);
        }
    }

    /// The parts of the request.
    fn parts(&mut self) -> Option<rpc::Parts<'_>> {
        rpc::http_request(self.id, rpc::http::GET, URL, &[], &mut self.out)
    }

    /// The next message to send now, if one is due: a part of a new request, or the next part of the open one. Tell
    /// [`Model::sent`] what `api.send` said.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if let Some(m) = self.hours.due(now, &mut self.ids) {
            self.clock_sent = true;
            return Some(m);
        }
        if let Some(id) = self.call.due(now, &mut self.ids) {
            self.id = id;
            self.part = 0;
            self.part_at = now;
            self.body.clear();
        }
        if !self.call.open() || self.part >= PARTS || !reached(now, self.part_at) {
            return None;
        }
        let k = self.part;
        self.parts()?.nth(k as usize)
    }

    /// `api.send`'s result for the message [`Model::poll`] gave: the next part, the same again soon when the outbox
    /// was full, or no more (no phone: the call's timer asks again).
    pub fn sent(&mut self, r: i32, now: u32) {
        if core::mem::take(&mut self.clock_sent) {
            return; // the clock's own timer asks again
        }
        if r >= 0 {
            self.part = self.part.saturating_add(1);
        } else if r == EAGAIN {
            self.part_at = now.wrapping_add(PART_RETRY_MS);
        } else {
            self.part = u8::MAX;
        }
    }

    /// Ms until [`Model::poll`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        let w = self.call.wait(now).min(self.hours.wait(now));
        if self.call.open() && self.part < PARTS {
            w.min((self.part_at.wrapping_sub(now) as i32).max(0) as u32)
        } else {
            w
        }
    }

    /// One message from the phone, at `now` ms and `wall` minutes.
    pub fn reply(&mut self, m: &[u8], now: u32, wall: i32) -> Got {
        if let Some(choice) = self.hours.take(m) {
            if choice == self.clock {
                return Got::Nothing;
            }
            self.clock = choice;
            self.dirty = true;
            return Got::Changed;
        }
        match self.call.take(m) {
            rpc::Got::Nothing => Got::Nothing,
            rpc::Got::Status(s) => {
                self.part = u8::MAX;
                let again = match s {
                    rpc::ASK => {
                        self.status = Status::Ask;
                        ASK_AGAIN_MS
                    }
                    rpc::DENIED => {
                        self.status = Status::Denied;
                        RETRY_FAILED_MS
                    }
                    // the phone may hold the first part of a request whose second never came: once more, at once
                    rpc::BAD_REQUEST if !self.bad_again => {
                        self.bad_again = true;
                        self.status = Status::Failed;
                        rpc::RETRY_MS
                    }
                    _ => {
                        // UNAVAILABLE, TOO_LARGE, BAD_REQUEST again, an empty OK
                        self.status = Status::Failed;
                        RETRY_FAILED_MS
                    }
                };
                self.call.after(now, again);
                Got::Changed
            }
            rpc::Got::Record { index, total, record, last } => {
                self.body.put(index, total, record);
                if !last {
                    return Got::Nothing;
                }
                self.part = u8::MAX;
                let again = if self.take_body(wall) {
                    self.status = Status::Ok;
                    self.bad_again = false;
                    PERIOD_MS
                } else {
                    self.status = Status::Failed;
                    RETRY_FAILED_MS
                };
                self.call.after(now, again);
                Got::Changed
            }
        }
    }

    /// The finished body into the stories; `false` if it had none.
    fn take_body(&mut self, wall: i32) -> bool {
        let Some(body) = self.body.ok() else { return false };
        let mut got = [Story::EMPTY; N];
        let n = parse::front_page(body, &mut got);
        if n == 0 {
            return false;
        }
        self.stories = got;
        self.count = n;
        self.fetched = Some(wall);
        self.dirty = true;
        true
    }

    /// Whether to [`Model::save`] now: new stories since the last time; one NAND write per answer.
    pub fn take_dirty(&mut self) -> bool {
        core::mem::replace(&mut self.dirty, false)
    }

    /// The cache blob into `out`; its length.
    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2] = VERSION;
        out[3] = self.count as u8;
        out[4..8].copy_from_slice(&self.fetched.unwrap_or(i32::MIN).to_le_bytes());
        let mut at = HEAD_BYTES;
        for s in self.stories() {
            let t = s.title().as_bytes();
            out[at..at + 4].copy_from_slice(&s.points.to_le_bytes());
            out[at + 4..at + 8].copy_from_slice(&s.comments.unwrap_or(u32::MAX).to_le_bytes());
            out[at + 8..at + 12].copy_from_slice(&s.time.to_le_bytes());
            out[at + 12] = t.len() as u8;
            out[at + STORY_HEAD..at + STORY_HEAD + t.len()].copy_from_slice(t);
            at += STORY_HEAD + t.len();
        }
        if let Some(h) = self.clock {
            out[at] = h.to_byte();
            at += 1;
        }
        at
    }

    /// Ask the phone for 12 or 24 hours (start, `RESUME`: it may have changed on the phone meanwhile).
    pub fn ask_clock(&mut self, now: u32) {
        self.hours.start(now);
    }

    /// How times of day are written: 24 hours unless 12 was chosen on the phone.
    pub fn hours(&self) -> Hours {
        self.clock.unwrap_or(Hours::TwentyFour)
    }

    /// A blob of [`Model::save`]; anything else leaves the model as it is. `true` if it loaded.
    pub fn load(&mut self, b: &[u8]) -> bool {
        if b.len() < HEAD_BYTES || b.len() > BLOB_MAX || &b[..2] != MAGIC || b[2] != VERSION || b[3] as usize > N {
            return false;
        }
        let le4 = |a: usize| u32::from_le_bytes([b[a], b[a + 1], b[a + 2], b[a + 3]]);
        let count = b[3] as usize;
        let fetched = le4(4) as i32;
        let mut stories = [Story::EMPTY; N];
        let mut at = HEAD_BYTES;
        for s in stories.iter_mut().take(count) {
            let Some(&len) = b.get(at + 12) else { return false };
            let Some(raw) = b.get(at + STORY_HEAD..at + STORY_HEAD + len as usize) else { return false };
            let comments = le4(at + 4);
            let comments = (comments != u32::MAX).then_some(comments);
            let Some(story) = Story::with_raw_title(raw, le4(at), comments, le4(at + 8)) else { return false };
            *s = story;
            at += STORY_HEAD + len as usize;
        }
        // the clock's byte, in a blob of after the choice
        let clock = match b.get(at) {
            None => None,
            Some(&c) if at + 1 == b.len() => match Hours::from_byte(c) {
                Some(h) => Some(h),
                None => return false,
            },
            Some(_) => return false,
        };
        if (count > 0) == (fetched == i32::MIN) {
            return false;
        }
        self.clock = clock;
        self.stories = stories;
        self.count = count;
        self.fetched = (fetched != i32::MIN).then_some(fetched);
        true
    }

    /// The widget card: title (≤ 23 bytes) and value (≤ 39 bytes, two lines), e.g. "HN 780 pts" and
    /// "Amazon Ergo: A\nfast...". Every line stays within [`WIDGET_LINE_MAX`] characters.
    pub fn widget(&self) -> (Line, Line) {
        let Some(top) = self.stories().first() else {
            return (Line::of("Top on HN"), Line::of("No news yet\nOpen to load"));
        };
        let mut title = Line::of("HN ");
        title.push(format::points(top.points, true).as_str());
        if title.len() > WIDGET_LINE_MAX {
            title = Line::of("Top on HN");
        }
        (title, format::two_lines(top.title(), WIDGET_LINE_MAX))
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
