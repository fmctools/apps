//! Markets' state, without `Api`: the instruments, the last quote of each, the round of `http.get` calls that
//! refreshes them through FMC Companion, the cache blob and the widget card's text.
//!
//! A round asks the phone for one URL at a time ([`REQS`]: one Yahoo chart per index, then one CoinGecko price for
//! every coin), each with a new id; replies for an older id are dropped by [`rpc::Call`]. A refused host (`ASK`,
//! `DENIED`) skips that host's other URLs for the round. After a round the next one is due in [`PERIOD_MS`], or
//! sooner while the phone waits for the user's "allow" ([`ASK_AGAIN_MS`]) or failed ([`RETRY_ROUND_MS`]). A phone that
//! doesn't answer gets the same URL again after 3 s, then less often, up to [`LONGEST_MS`].

use crate::format::{self, Line};
use crate::parse::{self, Parsed};
use companion_rpc as rpc;
use companion_rpc::clock::{self, Hours};

/// A new round this often while the app or its page is shown.
pub const PERIOD_MS: u32 = 5 * 60_000;
/// Characters per widget card line that the stock card draws without wrapping: it fits about 17 of its font, and a
/// wider line wraps and is cut with "..." (seen in the emulator).
pub const WIDGET_LINE_MAX: usize = 15;
/// While the phone waits for the user to allow a host.
pub const ASK_AGAIN_MS: u32 = 10_000;
/// After a round in which a host was denied or every answer failed.
pub const RETRY_ROUND_MS: u32 = 60_000;
/// Between two calls of a round: the phone answers one at a time, and its replies fill the inbox.
pub const PACE_MS: u32 = 250;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 60_000;
/// Quotes fetched longer ago than this are marked as old.
pub const STALE_MIN: i32 = 30;
/// Coming back to the screen asks again when the newest quote is this old.
pub const RESUME_MIN: i32 = 5;
/// The largest body `http.get` gives (`TOO_LARGE` above).
pub const BODY_MAX: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Yahoo,
    CoinGecko,
}

impl Source {
    pub fn index(self) -> usize {
        self as usize
    }
}

pub struct Instrument {
    pub name: &'static str,
    /// For the widget card's second line.
    pub short: &'static str,
    /// Yahoo: the URL of its chart. CoinGecko: its coin id in the shared answer.
    pub key: &'static str,
    pub decimals: u8,
}

macro_rules! yahoo {
    ($symbol:literal) => {
        concat!("https://query1.finance.yahoo.com/v8/finance/chart/%5E", $symbol, "?range=1d&interval=1d")
    };
}

const COINGECKO_URL: &str =
    "https://api.coingecko.com/api/v3/simple/price?ids=bitcoin,ethereum,solana&vs_currencies=usd&include_24hr_change=true";

pub const N: usize = 9;

pub const INSTRUMENTS: [Instrument; N] = [
    Instrument { name: "S&P 500", short: "S&P", key: yahoo!("GSPC"), decimals: 2 },
    Instrument { name: "Nasdaq", short: "NDQ", key: yahoo!("IXIC"), decimals: 2 },
    Instrument { name: "Dow Jones", short: "DOW", key: yahoo!("DJI"), decimals: 2 },
    Instrument { name: "DAX", short: "DAX", key: yahoo!("GDAXI"), decimals: 2 },
    Instrument { name: "FTSE 100", short: "FTSE", key: yahoo!("FTSE"), decimals: 2 },
    Instrument { name: "Nikkei 225", short: "N225", key: yahoo!("N225"), decimals: 2 },
    Instrument { name: "Bitcoin", short: "BTC", key: "bitcoin", decimals: 0 },
    Instrument { name: "Ethereum", short: "ETH", key: "ethereum", decimals: 2 },
    Instrument { name: "Solana", short: "SOL", key: "solana", decimals: 2 },
];

/// Calls per round: one per Yahoo instrument, then CoinGecko once for all coins.
pub const REQS: usize = 7;
const FIRST_COIN: usize = 6;
pub const BTC: usize = 6;

/// The source and URL of call `r` of a round.
pub fn request(r: usize) -> (Source, &'static str) {
    if r < FIRST_COIN { (Source::Yahoo, INSTRUMENTS[r].key) } else { (Source::CoinGecko, COINGECKO_URL) }
}

/// The first call of the next source after call `r`.
fn next_source(r: usize) -> usize {
    if r < FIRST_COIN { FIRST_COIN } else { REQS }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Quote {
    /// ×[`parse::SCALE`].
    pub price: i64,
    /// Hundredths of a percent.
    pub change: Option<i32>,
    /// Wall-clock minutes of the answer.
    pub at: i32,
}

/// How a host answered last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Not asked yet in this run.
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

/// The body of the open `http.get`: its records may come in any order.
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
    pub quotes: [Option<Quote>; N],
    pub pinned: usize,
    /// Per [`Source`].
    pub status: [Status; 2],
    /// 12 or 24 hours, as chosen on the phone; `None` until it was.
    pub clock: Option<Hours>,
    hours: clock::Fetch,
    /// A source answered with data in this round.
    round_ok: [bool; 2],
    call: rpc::Call,
    ids: u8,
    /// The call of the round being asked; meaningful while `running`.
    cursor: usize,
    running: bool,
    body: Body,
    /// Quotes came in this round and are not marked for storage yet.
    fresh: bool,
    /// Something worth keeping changed since the last [`Model::save`].
    dirty: bool,
}

/// Storage: magic, version, pinned, then per instrument flags, price, change, minute, then the clock chosen on the
/// phone (12, 24 or 0 for none); a blob of before the choice ends before that byte.
const MAGIC: &[u8; 2] = b"MK";
const VERSION: u8 = 1;
const QUOTE_BYTES: usize = 1 + 8 + 4 + 4;
pub const BLOB_MAX: usize = 4 + N * QUOTE_BYTES + 1;
const HAS_QUOTE: u8 = 1;
const HAS_CHANGE: u8 = 2;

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

impl Model {
    pub const fn new() -> Model {
        Model {
            quotes: [None; N],
            pinned: 0,
            status: [Status::Waiting; 2],
            clock: None,
            hours: clock::Fetch::new(),
            round_ok: [false; 2],
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            cursor: 0,
            running: false,
            body: Body::new(),
            fresh: false,
            dirty: false,
        }
    }

    /// A round is being asked.
    pub fn running(&self) -> bool {
        self.running
    }

    /// The phone left the last call unanswered.
    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    /// Start a round at once, unless one runs (start, the refresh button); a silent phone is asked again at once.
    pub fn refresh(&mut self, now: u32) {
        if !self.running || self.silent() {
            self.call.now(now);
        }
    }

    /// Waiting for a phone that answers: what the refresh button can't speed up.
    pub fn busy(&self) -> bool {
        self.running && !self.silent()
    }

    /// Back on screen after `PAUSE`: the open call again (its answer was refused while paused), or a new round
    /// when the newest quote is older than [`RESUME_MIN`].
    pub fn resume(&mut self, now: u32, wall: i32) {
        if self.running || self.newest().is_none_or(|at| wall - at >= RESUME_MIN) {
            self.call.now(now);
        }
    }

    /// The request to send now, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        if let Some(m) = self.hours.due(now, &mut self.ids) {
            return Some(m);
        }
        let id = self.call.due(now, &mut self.ids)?;
        if !self.running {
            self.running = true;
            self.cursor = 0;
            self.round_ok = [false; 2];
        }
        self.body.clear();
        rpc::http_get(id, request(self.cursor).1)
    }

    /// Ms until [`Model::poll`] has something to do.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now).min(self.hours.wait(now))
    }

    /// Ask the phone for 12 or 24 hours (start, `RESUME`: it may have changed on the phone meanwhile).
    pub fn ask_clock(&mut self, now: u32) {
        self.hours.start(now);
    }

    /// How times of day are written: 24 hours unless 12 was chosen on the phone.
    pub fn hours(&self) -> Hours {
        self.clock.unwrap_or(Hours::TwentyFour)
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
        if !self.running {
            return Got::Nothing;
        }
        let src = request(self.cursor).0.index();
        match self.call.take(m) {
            rpc::Got::Nothing => Got::Nothing,
            rpc::Got::Status(s) => {
                match s {
                    rpc::ASK => self.status[src] = Status::Ask,
                    rpc::DENIED => self.status[src] = Status::Denied,
                    _ => self.failed(src), // UNAVAILABLE, TOO_LARGE, BAD_REQUEST, an empty OK
                }
                let next = if matches!(s, rpc::ASK | rpc::DENIED) { next_source(self.cursor) } else { self.cursor + 1 };
                self.advance(next, now);
                Got::Changed
            }
            rpc::Got::Record { index, total, record, last } => {
                self.body.put(index, total, record);
                if !last {
                    return Got::Nothing;
                }
                if !self.take_body(wall) {
                    self.failed(src);
                }
                self.advance(self.cursor + 1, now);
                Got::Changed
            }
        }
    }

    fn failed(&mut self, src: usize) {
        if !self.round_ok[src] {
            self.status[src] = Status::Failed;
        }
    }

    /// The finished body of call `cursor` into its quotes; `false` if it had none.
    fn take_body(&mut self, wall: i32) -> bool {
        let Some(body) = self.body.ok() else { return false };
        let mut got: [Option<Parsed>; N] = [None; N];
        let (src, _) = request(self.cursor);
        match src {
            Source::Yahoo => got[self.cursor] = parse::yahoo(body),
            Source::CoinGecko => {
                for (i, ins) in INSTRUMENTS.iter().enumerate().skip(FIRST_COIN) {
                    got[i] = parse::coingecko(body, ins.key.as_bytes());
                }
            }
        }
        let mut any = false;
        for (q, g) in self.quotes.iter_mut().zip(got) {
            if let Some((price, change)) = g {
                *q = Some(Quote { price, change, at: wall });
                any = true;
            }
        }
        if any {
            self.status[src.index()] = Status::Ok;
            self.round_ok[src.index()] = true;
            self.fresh = true;
        }
        any
    }

    /// On to call `next`, or the round is over.
    fn advance(&mut self, next: usize, now: u32) {
        self.cursor = next;
        if next < REQS {
            self.call.after(now, PACE_MS);
            return;
        }
        self.running = false;
        self.flush();
        let st = self.status;
        let again = if st.contains(&Status::Ask) {
            ASK_AGAIN_MS
        } else if st.contains(&Status::Denied) || st.contains(&Status::Failed) {
            RETRY_ROUND_MS
        } else {
            PERIOD_MS
        };
        self.call.after(now, again);
    }

    /// Wall minutes of the newest quote.
    pub fn newest(&self) -> Option<i32> {
        self.quotes.iter().flatten().map(|q| q.at).max()
    }

    pub fn any(&self) -> bool {
        self.quotes.iter().any(Option::is_some)
    }

    /// Makes `i` the instrument of the page and the widget card; `true` if it changed.
    pub fn pin(&mut self, i: usize) -> bool {
        if i >= N || i == self.pinned {
            return false;
        }
        self.pinned = i;
        self.dirty = true;
        true
    }

    /// The quotes of a round still running are worth keeping now (the app may end: `PAUSE`, `BUTTON`).
    pub fn flush(&mut self) {
        self.dirty |= core::mem::replace(&mut self.fresh, false);
    }

    /// Whether to [`Model::save`] now: a round's new quotes or a new pin since the last time; one NAND write per
    /// round, not per answer.
    pub fn take_dirty(&mut self) -> bool {
        core::mem::replace(&mut self.dirty, false)
    }

    /// The cache blob into `out`; its length.
    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..2].copy_from_slice(MAGIC);
        out[2] = VERSION;
        out[3] = self.pinned as u8;
        for (i, q) in self.quotes.iter().enumerate() {
            let o = &mut out[4 + i * QUOTE_BYTES..4 + (i + 1) * QUOTE_BYTES];
            o.fill(0);
            if let Some(q) = q {
                o[0] = HAS_QUOTE | if q.change.is_some() { HAS_CHANGE } else { 0 };
                o[1..9].copy_from_slice(&q.price.to_le_bytes());
                o[9..13].copy_from_slice(&q.change.unwrap_or(0).to_le_bytes());
                o[13..17].copy_from_slice(&q.at.to_le_bytes());
            }
        }
        out[BLOB_MAX - 1] = self.clock.map_or(0, Hours::to_byte);
        BLOB_MAX
    }

    /// A blob of [`Model::save`]; anything else leaves the model as it is. `true` if it loaded.
    pub fn load(&mut self, b: &[u8]) -> bool {
        if !(b.len() == BLOB_MAX || b.len() == BLOB_MAX - 1) || &b[..2] != MAGIC || b[2] != VERSION || b[3] as usize >= N {
            return false;
        }
        let mut quotes = [None; N];
        for (i, q) in quotes.iter_mut().enumerate() {
            let o = &b[4 + i * QUOTE_BYTES..4 + (i + 1) * QUOTE_BYTES];
            let le4 = |a: usize| i32::from_le_bytes([o[a], o[a + 1], o[a + 2], o[a + 3]]);
            if o[0] & HAS_QUOTE != 0 {
                let mut p = [0u8; 8];
                p.copy_from_slice(&o[1..9]);
                let price = i64::from_le_bytes(p);
                if price <= 0 {
                    return false;
                }
                *q = Some(Quote { price, change: (o[0] & HAS_CHANGE != 0).then(|| le4(9)), at: le4(13) });
            }
        }
        self.quotes = quotes;
        self.pinned = b[3] as usize;
        self.clock = b.get(BLOB_MAX - 1).copied().and_then(Hours::from_byte);
        true
    }

    /// The price of `i` as shown, or "--".
    pub fn price_text(&self, i: usize) -> Line {
        match self.quotes[i] {
            Some(q) => format::price(q.price, format::decimals(q.price, INSTRUMENTS[i].decimals)),
            None => Line::of("--"),
        }
    }

    /// The change of `i` as shown, or empty.
    pub fn change_text(&self, i: usize) -> Line {
        match self.quotes[i].and_then(|q| q.change) {
            Some(c) => format::change(c),
            None => Line::new(),
        }
    }

    /// The instrument under the pinned one on the widget card and the page: Bitcoin, or the S&P 500 when Bitcoin is
    /// pinned.
    pub fn second(&self) -> usize {
        if self.pinned == BTC { 0 } else { BTC }
    }

    /// The widget card: title (≤ 23 bytes) and value (≤ 39 bytes, two lines), e.g. "S&P 500 +0.65%" and
    /// "7,344.73\nBTC 58,893". Every line stays within [`WIDGET_LINE_MAX`] characters.
    pub fn widget(&self) -> (Line, Line) {
        let p = self.pinned;
        let (name, short) = (INSTRUMENTS[p].name, INSTRUMENTS[p].short);
        if self.quotes[p].is_none() {
            return (Line::of(name), Line::of("No price yet\nOpen to load"));
        }
        // the first line that fits: "Nikkei 225 +1.23%" is too wide, "N225 +1.23%" is not
        let ch = self.change_text(p);
        let mut title = Line::new();
        if !ch.is_empty() && name.len() + 1 + ch.len() <= WIDGET_LINE_MAX {
            title.push(name);
            title.push(" ");
            title.push(ch.as_str());
        } else if !ch.is_empty() && short.len() + 1 + ch.len() <= WIDGET_LINE_MAX {
            title.push(short);
            title.push(" ");
            title.push(ch.as_str());
        } else {
            title.push(if name.len() <= WIDGET_LINE_MAX { name } else { short });
        }
        let mut value = self.price_text(p);
        let s = self.second();
        if self.quotes[s].is_some() {
            // "BTC 59,105 -0.27%" is too wide: the price, else the change
            let (name, price, ch) = (INSTRUMENTS[s].short, self.price_text(s), self.change_text(s));
            let full = !ch.is_empty() && name.len() + 1 + price.len() + 1 + ch.len() <= WIDGET_LINE_MAX;
            let (a, b) = if full {
                (price.as_str(), ch.as_str())
            } else if name.len() + 1 + price.len() <= WIDGET_LINE_MAX {
                (price.as_str(), "")
            } else {
                (ch.as_str(), "")
            };
            let len = name.len() + 1 + a.len() + if b.is_empty() { 0 } else { 1 + b.len() };
            if !a.is_empty() && len <= WIDGET_LINE_MAX && value.len() + 1 + len <= 39 {
                value.push("\n");
                value.push(name);
                value.push(" ");
                value.push(a);
                if !b.is_empty() {
                    value.push(" ");
                    value.push(b);
                }
            }
        }
        (title, value)
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
