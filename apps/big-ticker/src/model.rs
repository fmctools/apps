//! Big Ticker's state, without `Api`: settings read from the phone's store, one `http.get` at a time through FMC
//! Companion, a cache blob and the widget card's text.
//!
//! A round asks the phone for one URL at a time, each with a fresh id; replies for an older id are dropped by
//! [`rpc::Call`]. After a round the next one is due in [`Settings::period_ms`], sooner while the phone waits for the
//! user's "allow" or failed. A phone that doesn't answer gets the same URL again after 3 s, then less often.

use crate::parse::{self, Parsed};
use companion_rpc as rpc;

pub const MAX_SYMS: usize = 6;
pub const SYM_MAX: usize = 8;
pub const BODY_MAX: usize = 2048;
pub const SETTINGS_MAX: usize = 128;

/// While the phone waits for the user to allow a host.
pub const ASK_AGAIN_MS: u32 = 10_000;
/// After a round in which a host was denied or every answer failed.
pub const FAIL_AGAIN_MS: u32 = 60_000;
/// Between two calls of a round: the phone answers one at a time, and its replies fill the inbox.
pub const PACE_MS: u32 = 250;
/// The longest wait between two tries while the phone is silent.
pub const LONGEST_MS: u32 = 60_000;
/// A quote is marked stale after this many minutes.
pub const STALE_MIN: i32 = 15;
/// Reload phone settings on RESUME if they were read longer ago than this.
pub const SETTINGS_AGE_MS: u32 = 60_000;

const KEYS: [&str; 3] = ["symbols", "provider", "period"];
const YAHOO_HOST: &str = "https://query1.finance.yahoo.com/v8/finance/chart/";
const YAHOO_ARGS: &str = "?range=1d&interval=1d";
const ALPACA_HOST: &str = "https://data.alpaca.markets/v2/stocks/";
const ALPACA_ARGS: &str = "/trades/latest?feed=iex";
const TASTY_HOST: &str = "https://api.tastyworks.com/market-data/by-type?equity=";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    Yahoo,
    Alpaca,
    Tasty,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub symbols: [[u8; SYM_MAX]; MAX_SYMS],
    pub lens: [u8; MAX_SYMS],
    pub count: usize,
    pub active: usize,
    pub provider: Provider,
    /// Refresh interval in ms (15..300 s).
    pub period_ms: u32,
}

impl Settings {
    pub const fn default_settings() -> Settings {
        let mut symbols = [[0u8; SYM_MAX]; MAX_SYMS];
        let defs: [&[u8]; 5] = [b"SPY", b"QQQ", b"VIX", b"TNX", b"USO"];
        let mut i = 0;
        while i < defs.len() {
            let s = defs[i];
            let mut j = 0;
            while j < s.len() {
                symbols[i][j] = s[j];
                j += 1;
            }
            i += 1;
        }
        Settings {
            symbols,
            lens: [3, 3, 3, 3, 3, 0],
            count: 5,
            active: 0,
            provider: Provider::Yahoo,
            period_ms: 30_000,
        }
    }

    pub fn symbol(&self, i: usize) -> &str {
        let n = self.lens.get(i).copied().unwrap_or(0) as usize;
        let sym = self.symbols.get(i).unwrap_or(&self.symbols[0]);
        core::str::from_utf8(&sym[..n.min(SYM_MAX)]).unwrap_or("")
    }

    /// Parses the `symbols` setting: one symbol a line, uppercase, `A-Z 0-9 . -`, ≤ 8 bytes each.
    pub fn set_symbols(&mut self, value: &[u8]) {
        let mut next = Settings::default_settings();
        next.count = 0;
        next.lens = [0; MAX_SYMS];
        next.symbols = [[0; SYM_MAX]; MAX_SYMS];
        for line in value.split(|&c| c == b'\n') {
            let line = trim_ascii(line);
            if line.is_empty() || line.len() > SYM_MAX || next.count == MAX_SYMS {
                continue;
            }
            if !line.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'.') {
                continue;
            }
            for (dst, c) in next.symbols[next.count][..line.len()].iter_mut().zip(line) {
                *dst = c.to_ascii_uppercase();
            }
            next.lens[next.count] = line.len() as u8;
            next.count += 1;
        }
        if next.count == 0 {
            return;
        }
        next.active = self.active.min(next.count - 1);
        next.provider = self.provider;
        next.period_ms = self.period_ms;
        *self = next;
    }

    pub fn set_provider(&mut self, value: &[u8]) {
        let v = trim_ascii(value);
        self.provider = if v.eq_ignore_ascii_case(b"alpaca") {
            Provider::Alpaca
        } else if v.eq_ignore_ascii_case(b"tasty") || v.eq_ignore_ascii_case(b"tastytrade") {
            Provider::Tasty
        } else {
            Provider::Yahoo
        };
    }

    pub fn set_period(&mut self, value: &[u8]) {
        let mut n: u32 = 0;
        for c in trim_ascii(value) {
            if !c.is_ascii_digit() {
                return;
            }
            n = n.saturating_mul(10).saturating_add((c - b'0') as u32);
        }
        if (15..=300).contains(&n) {
            self.period_ms = n * 1000;
        }
    }
}

fn trim_ascii(mut b: &[u8]) -> &[u8] {
    while b.first().is_some_and(u8::is_ascii_whitespace) {
        b = &b[1..];
    }
    while b.last().is_some_and(u8::is_ascii_whitespace) {
        b = &b[..b.len() - 1];
    }
    b
}

/// A quote: price and change in cents, change in hundredths of a percent, and when it arrived.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Quote {
    pub price: i64,
    pub change: Option<i64>,
    pub pct: Option<i32>,
    /// Wall-clock minute of the answer (from the watch's clock).
    pub at: i32,
    /// Minute of the day in the exchange's timezone, from Yahoo.
    pub exchange_min: Option<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Waiting,
    Ok,
    Ask,
    Denied,
    /// The provider answered 401/403: the API key or access token needs renewing in settings.
    Expired,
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

/// A small ASCII formatter for labels, URLs and the widget card: no heap, no floats.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Buf<N> {
    pub const fn new() -> Buf<N> {
        Buf { buf: [0; N], len: 0 }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push(&mut self, b: u8) {
        if self.len < N {
            self.buf[self.len] = b;
            self.len += 1;
        }
    }

    pub fn str(&mut self, s: &str) {
        for b in s.as_bytes() {
            self.push(*b);
        }
    }

    pub fn int(&mut self, v: impl Into<i64>) {
        let v = v.into();
        let mut tmp = [0u8; 20];
        let mut n = 0;
        let neg = v < 0;
        let mut u = v.unsigned_abs();
        loop {
            tmp[n] = b'0' + (u % 10) as u8;
            n += 1;
            u /= 10;
            if u == 0 {
                break;
            }
        }
        if neg {
            self.push(b'-');
        }
        for c in tmp[..n].iter().rev() {
            self.push(*c);
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len.min(N)]).unwrap_or("")
    }
}

/// Formats a price (cents) with two decimals, e.g. `345.67`.
pub fn price_text<const N: usize>(price: i64, out: &mut Buf<N>) {
    let neg = price < 0;
    let p = price.unsigned_abs();
    if neg {
        out.push(b'-');
    }
    out.int((p / 100) as i64);
    out.push(b'.');
    out.push(b'0' + ((p % 100) / 10) as u8);
    out.push(b'0' + (p % 10) as u8);
}

/// Formats the change line: `+0.95%`, `-0.95%`, or `No change data`.
pub fn change_text(quote: &Quote, out: &mut Buf<32>) {
    if let Some(pct) = quote.pct {
        out.push(if pct > 0 { b'+' } else if pct < 0 { b'-' } else { b' ' });
        out.int((pct.unsigned_abs() / 100) as i64);
        out.push(b'.');
        let frac = pct.unsigned_abs() % 100;
        out.push(b'0' + (frac / 10) as u8);
        out.push(b'0' + (frac % 10) as u8);
        out.push(b'%');
    } else {
        out.str("No change data");
    }
}

/// Formats an age in minutes: `5m ago` under an hour, `2h ago` from then on.
fn ago_text<const N: usize>(age: i32, out: &mut Buf<N>) {
    if age < 60 {
        out.int(age);
        out.str("m ago");
    } else {
        out.int(age / 60);
        out.str("h ago");
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Settings(u8),
    Quotes(usize),
}

pub struct Model {
    pub settings: Settings,
    pub quotes: [Option<Quote>; MAX_SYMS],
    pub status: Status,
    phase: Phase,
    call: rpc::Call,
    ids: u8,
    body: Body,
    settings_buf: [u8; SETTINGS_MAX],
    settings_len: usize,
    settings_expect: usize,
    url: Buf<123>,
    /// Wall minute when settings were last loaded.
    settings_at: i32,
    /// When the crown last switched tickers, for the turn cooldown.
    last_turn: Option<u32>,
    /// A quote changed in the round still in progress.
    round_fresh: bool,
    fresh: bool,
    dirty: bool,
}

/// Minimum gap between crown turns that switch tickers: a quick spin moves one ticker at a time.
pub const TURN_COOLDOWN_MS: u32 = 400;

/// Storage: magic, version, active, count, provider, period_s, symbols, quotes.
const MAGIC: &[u8; 2] = b"BT";
const VERSION: u8 = 3;
const QUOTE_BYTES: usize = 1 + 8 + 8 + 4 + 4 + 2;
pub const BLOB_MAX: usize = 2 + 1 + 1 + 1 + 1 + 2 + MAX_SYMS * (1 + SYM_MAX) + MAX_SYMS * QUOTE_BYTES;
const HAS_QUOTE: u8 = 1;
const HAS_CHANGE: u8 = 2;
const HAS_PCT: u8 = 4;
const HAS_EXCHANGE_MIN: u8 = 8;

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
            settings: Settings::default_settings(),
            quotes: [None; MAX_SYMS],
            status: Status::Waiting,
            phase: Phase::Settings(0),
            call: rpc::Call::new(LONGEST_MS),
            ids: 0,
            body: Body::new(),
            settings_buf: [0; SETTINGS_MAX],
            settings_len: 0,
            settings_expect: 0,
            url: Buf::new(),
            settings_at: 0,
            last_turn: None,
            round_fresh: false,
            fresh: false,
            dirty: false,
        }
    }

    /// Read the phone's settings, then ask for quotes. `storage.get` needs no permission and is cheap.
    pub fn start(&mut self, now: u32) {
        self.phase = Phase::Settings(0);
        self.call.now(now);
    }

    pub fn take_dirty(&mut self) -> bool {
        let d = self.dirty || self.fresh;
        self.dirty = false;
        self.fresh = false;
        d
    }

    pub fn silent(&self) -> bool {
        self.call.silent()
    }

    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// The active symbol's quote, if any.
    pub fn active_quote(&self) -> Option<&Quote> {
        self.quotes.get(self.settings.active).and_then(|q| q.as_ref())
    }

    /// The next request to send, if one is due.
    pub fn poll(&mut self, now: u32) -> Option<rpc::Msg> {
        match self.phase {
            Phase::Settings(i) => {
                let id = self.call.due(now, &mut self.ids)?;
                rpc::storage_get(id, KEYS[i as usize])
            }
            Phase::Quotes(cursor) => {
                if cursor >= self.settings.count {
                    return None;
                }
                let id = self.call.due(now, &mut self.ids)?;
                self.build_url(cursor);
                rpc::http_get(id, self.url.as_str())
            }
        }
    }

    fn build_url(&mut self, cursor: usize) {
        self.url.clear();
        let sym = self.settings.symbol(cursor);
        match self.settings.provider {
            Provider::Yahoo => {
                self.url.str(YAHOO_HOST);
                // Yahoo uses ^VIX/^TNX; we keep the short names in settings and encode the caret.
                if sym.eq_ignore_ascii_case("VIX") || sym.eq_ignore_ascii_case("TNX") {
                    self.url.str("%5E");
                }
                self.url.str(sym);
                self.url.str(YAHOO_ARGS);
            }
            Provider::Alpaca => {
                self.url.str(ALPACA_HOST);
                self.url.str(sym);
                self.url.str(ALPACA_ARGS);
            }
            Provider::Tasty => {
                self.url.str(TASTY_HOST);
                self.url.str(sym);
            }
        }
    }

    /// One message from `api.recv`.
    pub fn reply(&mut self, msg: &[u8], now: u32, wall: i32) -> Got {
        let got = self.call.take(msg);
        match got {
            rpc::Got::Nothing => Got::Nothing,
            rpc::Got::Status(st) => match self.phase {
                Phase::Settings(_) => {
                    // No stored value (or the phone couldn't be read): keep the built-in default.
                    self.settings_at = wall;
                    self.advance_settings(now)
                }
                Phase::Quotes(cursor) => {
                    self.body.clear();
                    self.finish_quote(now, cursor, status_of(st), false)
                }
            },
            rpc::Got::Record { index, total, record, last } => match self.phase {
                Phase::Settings(i) => {
                    if index == 0 {
                        self.settings_expect = rpc::storage_length(record).unwrap_or(0) as usize;
                        self.settings_len = 0;
                    } else {
                        let at = (index as usize - 1) * rpc::RECORD_MAX;
                        let to = at + record.len();
                        if (index + 1 < total && record.len() != rpc::RECORD_MAX)
                            || to > SETTINGS_MAX
                            || to > self.settings_expect
                        {
                            self.settings_expect = 0;
                            self.settings_len = 0;
                        } else {
                            self.settings_buf[at..to].copy_from_slice(record);
                            self.settings_len = self.settings_len.max(to);
                        }
                    }
                    if last {
                        if self.settings_expect > 0 && self.settings_len == self.settings_expect {
                            let v = &self.settings_buf[..self.settings_len];
                            match i {
                                0 => self.settings.set_symbols(v),
                                1 => self.settings.set_provider(v),
                                _ => self.settings.set_period(v),
                            }
                        }
                        self.settings_at = wall;
                        self.advance_settings(now)
                    } else {
                        Got::Nothing
                    }
                }
                Phase::Quotes(cursor) => {
                    self.body.put(index, total, record);
                    if last {
                        let code = self.body.head.map(|h| h.code);
                        let mut active_changed = false;
                        let st = match self.body.ok().and_then(|b| match self.settings.provider {
                            Provider::Yahoo => parse::yahoo(b),
                            Provider::Alpaca => parse::alpaca(b),
                            Provider::Tasty => parse::tasty(b),
                        }) {
                            Some(Parsed { price, change, pct, exchange_min }) => {
                                let q = Quote { price, change, pct, at: wall, exchange_min };
                                if cursor == self.settings.active && self.quotes[cursor].as_ref() != Some(&q) {
                                    active_changed = true;
                                }
                                self.quotes[cursor] = Some(q);
                                self.round_fresh = true;
                                Status::Ok
                            }
                            None => if matches!(code, Some(401 | 403)) { Status::Expired } else { Status::Failed },
                        };
                        self.body.clear();
                        self.finish_quote(now, cursor, st, active_changed)
                    } else {
                        Got::Nothing
                    }
                }
            },
        }
    }

    fn advance_settings(&mut self, now: u32) -> Got {
        let Phase::Settings(i) = self.phase else { return Got::Nothing };
        if i + 1 < KEYS.len() as u8 {
            self.phase = Phase::Settings(i + 1);
            self.call.now(now);
        } else {
            self.phase = Phase::Quotes(0);
            self.call.now(now);
        }
        Got::Changed
    }

    fn finish_quote(&mut self, now: u32, cursor: usize, st: Status, active_changed: bool) -> Got {
        let changed = self.status != st || active_changed;
        self.status = st;
        if cursor + 1 < self.settings.count {
            self.phase = Phase::Quotes(cursor + 1);
            self.call.after(now, PACE_MS);
        } else {
            self.phase = Phase::Quotes(0);
            if self.round_fresh {
                self.round_fresh = false;
                self.fresh = true;
            }
            let delay = match st {
                Status::Ask => ASK_AGAIN_MS,
                Status::Denied | Status::Expired | Status::Failed => FAIL_AGAIN_MS,
                Status::Ok | Status::Waiting => self.settings.period_ms,
            };
            self.call.after(now, delay);
        }
        if changed { Got::Changed } else { Got::Nothing }
    }

    /// Ask for a fresh quote right now.
    pub fn refresh(&mut self, now: u32) {
        if self.round_fresh {
            self.round_fresh = false;
            self.fresh = true;
        }
        self.body.clear();
        self.status = Status::Waiting;
        self.phase = Phase::Quotes(0);
        self.call.now(now);
    }

    /// Re-read phone settings if they are old, otherwise refresh quotes.
    pub fn resume(&mut self, now: u32, wall: i32) {
        if wall.saturating_sub(self.settings_at) >= (SETTINGS_AGE_MS / 60_000) as i32 {
            self.phase = Phase::Settings(0);
            self.settings_at = wall;
            self.call.now(now);
        } else {
            self.refresh(now);
        }
    }

    /// Turn the crown to another ticker. Returns true if the active symbol changed. Turns within
    /// [`TURN_COOLDOWN_MS`] of the last switch are ignored, so a quick spin moves one ticker at a time.
    pub fn turn(&mut self, delta: i16, now: u32) -> bool {
        let n = self.settings.count;
        if n < 2 || delta == 0 {
            return false;
        }
        if let Some(last) = self.last_turn {
            if now.wrapping_sub(last) < TURN_COOLDOWN_MS {
                return false;
            }
        }
        let step = if delta > 0 { 1isize } else { -1isize };
        self.settings.active = ((self.settings.active as isize + step).rem_euclid(n as isize)) as usize;
        self.last_turn = Some(now);
        self.dirty = true;
        self.refresh(now);
        true
    }

    /// Widget card's two lines (≤ 23 B / ≤ 39 B, `\n` starts a second value line).
    pub fn widget(&self, wall: i32) -> (Buf<23>, Buf<39>) {
        let mut title = Buf::<23>::new();
        let mut value = Buf::<39>::new();
        title.str(self.settings.symbol(self.settings.active));
        let Some(q) = self.active_quote() else {
            title.str(" ...");
            match self.status {
                Status::Ask => value.str("Allow in Companion"),
                Status::Denied => value.str("Enable in Companion"),
                Status::Expired => value.str("Renew token"),
                Status::Failed => value.str("No data"),
                Status::Waiting | Status::Ok => value.str("Waiting for phone"),
            }
            return (title, value);
        };
        if let Some(pct) = q.pct {
            title.str("  ");
            title.push(if pct > 0 { b'+' } else if pct < 0 { b'-' } else { b' ' });
            title.int((pct.unsigned_abs() / 100) as i64);
            title.push(b'.');
            let frac = pct.unsigned_abs() % 100;
            title.push(b'0' + (frac / 10) as u8);
            title.push(b'0' + (frac % 10) as u8);
            title.str("%");
        }
        value.push(b'$');
        price_text(q.price, &mut value);
        value.push(b'\n');
        let age = (wall - q.at).max(0);
        ago_text(age, &mut value);
        (title, value)
    }

    /// Status line shown under the change.
    pub fn status_line(&self, wall: i32, out: &mut Buf<64>) {
        if self.silent() {
            out.str(if self.status == Status::Ask { "Allow in Companion" } else { "Waiting for phone" });
            return;
        }
        match self.status {
            Status::Ask => out.str("Allow in Companion"),
            Status::Denied => out.str("Enable in Companion"),
            Status::Expired => out.str("Renew token in settings"),
            Status::Failed if self.active_quote().is_none() => out.str("No price from phone"),
            Status::Waiting => out.str("Updating..."),
            _ => {
                let Some(q) = self.active_quote() else {
                    out.str("Updating...");
                    return;
                };
                let age = (wall - q.at).max(0);
                if age >= STALE_MIN {
                    out.str("Stale - ");
                    ago_text(age, out);
                } else if let Some(m) = q.exchange_min {
                    out.str("Quote ");
                    out.int((m / 60) as i64);
                    out.push(b':');
                    let mm = m % 60;
                    out.push(b'0' + (mm / 10) as u8);
                    out.push(b'0' + (mm % 10) as u8);
                    out.str(if self.settings.provider == Provider::Alpaca { " ET" } else { " exch" });
                } else {
                    out.str(match self.settings.provider {
                        Provider::Alpaca => "IEX real-time",
                        Provider::Tasty => "tastytrade",
                        Provider::Yahoo => "Yahoo Finance",
                    });
                }
            }
        }
    }

    pub fn save(&self, blob: &mut [u8; BLOB_MAX]) -> usize {
        let mut n = 0;
        let mut put = |b: u8| {
            if n < blob.len() {
                blob[n] = b;
                n += 1;
            }
        };
        put(MAGIC[0]);
        put(MAGIC[1]);
        put(VERSION);
        put(self.settings.active as u8);
        put(self.settings.count as u8);
        put(match self.settings.provider {
            Provider::Yahoo => 0,
            Provider::Alpaca => 1,
            Provider::Tasty => 2,
        });
        let ps = (self.settings.period_ms / 1000) as u16;
        put(ps as u8);
        put((ps >> 8) as u8);
        for i in 0..MAX_SYMS {
            put(self.settings.lens[i]);
            for j in 0..SYM_MAX {
                put(self.settings.symbols[i][j]);
            }
        }
        for i in 0..MAX_SYMS {
            match self.quotes[i] {
                Some(q) => {
                    let flags = HAS_QUOTE
                        | if q.change.is_some() { HAS_CHANGE } else { 0 }
                        | if q.pct.is_some() { HAS_PCT } else { 0 }
                        | if q.exchange_min.is_some() { HAS_EXCHANGE_MIN } else { 0 };
                    put(flags);
                    for b in q.price.to_le_bytes() { put(b); }
                    for b in q.change.unwrap_or(0).to_le_bytes() { put(b); }
                    for b in q.pct.unwrap_or(0).to_le_bytes() { put(b); }
                    for b in q.at.to_le_bytes() { put(b); }
                    for b in q.exchange_min.unwrap_or(0).to_le_bytes() { put(b); }
                }
                None => {
                    put(0);
                    for _ in 1..QUOTE_BYTES { put(0); }
                }
            }
        }
        n
    }

    pub fn load(&mut self, blob: &[u8]) {
        let mut rd = Reader { blob, at: 0 };
        if rd.take(2) != Some(MAGIC) {
            return;
        }
        let ver = rd.u8();
        if !matches!(ver, Some(1..=VERSION)) {
            return;
        }
        let ver = ver.unwrap_or(VERSION);
        let active = rd.u8().unwrap_or(0) as usize;
        let count = rd.u8().unwrap_or(0) as usize;
        let provider = match rd.u8().unwrap_or(0) {
            1 => Provider::Alpaca,
            2 => Provider::Tasty,
            _ => Provider::Yahoo,
        };
        let ps = u16::from_le_bytes([rd.u8().unwrap_or(30), rd.u8().unwrap_or(0)]) as u32;
        let mut s = Settings::default_settings();
        s.count = count.min(MAX_SYMS);
        s.active = active.min(s.count.saturating_sub(1));
        s.provider = provider;
        s.period_ms = ps.clamp(15, 300) * 1000;
        for i in 0..MAX_SYMS {
            let n = rd.u8().unwrap_or(0) as usize;
            let sym = rd.take(SYM_MAX).unwrap_or(&[0; SYM_MAX]);
            s.lens[i] = n.min(SYM_MAX) as u8;
            s.symbols[i][..s.lens[i] as usize].copy_from_slice(&sym[..s.lens[i] as usize]);
        }
        for i in 0..MAX_SYMS {
            let Some(flags) = rd.u8() else { break };
            if flags & HAS_QUOTE == 0 {
                let _ = rd.take(QUOTE_BYTES - 1);
                continue;
            }
            let Some((price, change, pct, at_min, exch)) = (|| {
                let price = i64::from_le_bytes(rd.take(8)?.try_into().ok()?);
                let change = i64::from_le_bytes(rd.take(8)?.try_into().ok()?);
                let pct = i32::from_le_bytes(rd.take(4)?.try_into().ok()?);
                let at = i32::from_le_bytes(rd.take(4)?.try_into().ok()?);
                let exch = u16::from_le_bytes(rd.take(2)?.try_into().ok()?);
                Some((price, change, pct, at, exch))
            })() else {
                break;
            };
            let (change, pct, exchange_min) = if ver >= 3 {
                (
                    (flags & HAS_CHANGE != 0).then_some(change),
                    (flags & HAS_PCT != 0).then_some(pct),
                    (flags & HAS_EXCHANGE_MIN != 0).then_some(exch),
                )
            } else {
                // v1/v2 stored only the values, so zero meant None.
                (
                    (change != 0).then_some(change),
                    (pct != 0).then_some(pct),
                    (exch != 0).then_some(exch),
                )
            };
            self.quotes[i] = Some(Quote { price, change, pct, at: at_min, exchange_min });
        }
        self.settings = s;
        self.phase = Phase::Quotes(0);
    }
}

struct Reader<'a> {
    blob: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.blob.get(self.at..self.at + n)?;
        self.at += n;
        Some(b)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
}

fn status_of(st: u8) -> Status {
    match st {
        rpc::ASK => Status::Ask,
        rpc::DENIED => Status::Denied,
        // OK with no records is an empty answer, not a price.
        _ => Status::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_parse() {
        let mut s = Settings::default_settings();
        // defaults
        assert_eq!(s.count, 5);
        assert_eq!(s.symbol(0), "SPY");
        assert_eq!(s.symbol(3), "TNX");
        s.set_symbols(b"aapl\r\nnvda\nSPY.US\nBRK-B\n");
        assert_eq!(s.count, 4);
        assert_eq!(s.symbol(0), "AAPL");
        assert_eq!(s.symbol(2), "SPY.US");
        assert_eq!(s.symbol(3), "BRK-B");
        s.set_provider(b"alpaca");
        assert_eq!(s.provider, Provider::Alpaca);
        s.set_provider(b"tastytrade");
        assert_eq!(s.provider, Provider::Tasty);
        s.set_period(b"45");
        assert_eq!(s.period_ms, 45_000);
        s.set_period(b"1");
        assert_eq!(s.period_ms, 45_000);
    }

    #[test]
    fn formats() {
        let mut b = Buf::<16>::new();
        price_text(34_567, &mut b);
        assert_eq!(b.as_str(), "345.67");
        let q = Quote { price: 34_567, change: Some(310), pct: Some(95), at: 100, exchange_min: Some(960) };
        let mut b = Buf::<32>::new();
        change_text(&q, &mut b);
        assert_eq!(b.as_str(), "+0.95%");
        let pct_only = Quote { change: None, pct: Some(-95), ..q };
        let mut b = Buf::<32>::new();
        change_text(&pct_only, &mut b);
        assert_eq!(b.as_str(), "-0.95%");
        let no_pct = Quote { change: Some(310), pct: None, ..q };
        let mut b = Buf::<32>::new();
        change_text(&no_pct, &mut b);
        assert_eq!(b.as_str(), "No change data");
    }

    #[test]
    fn crown_turns_wait_for_the_cooldown() {
        let mut m = Model::new();
        m.settings.set_symbols(b"SPY\nQQQ\nVIX");
        assert!(m.turn(1, 1_000));
        assert_eq!(m.settings.active, 1);
        assert!(!m.turn(1, 1_200));
        assert_eq!(m.settings.active, 1);
        assert!(!m.turn(-1, 1_399));
        assert!(m.turn(-1, 1_400));
        assert_eq!(m.settings.active, 0);
        assert!(!m.turn(1, 1_500));
        assert!(m.turn(1, 1_800));
        assert_eq!(m.settings.active, 1);
    }

    #[test]
    fn ages_are_in_minutes() {
        let mut m = Model::new();
        m.quotes[0] = Some(Quote {
            price: 34_567,
            change: Some(310),
            pct: Some(95),
            at: 1_000,
            exchange_min: Some(600),
        });
        let (_, value) = m.widget(1_005);
        assert!(value.as_str().ends_with("\n5m ago"), "{:?}", value.as_str());
        let (_, value) = m.widget(1_000 + 125);
        assert!(value.as_str().ends_with("\n2h ago"), "{:?}", value.as_str());
        let mut line = Buf::<64>::new();
        m.status = Status::Ok;
        m.status_line(1_014, &mut line);
        assert_eq!(line.as_str(), "Quote 10:00 exch");
        line.clear();
        m.status_line(1_015, &mut line);
        assert_eq!(line.as_str(), "Stale - 15m ago");
        line.clear();
        m.status_line(1_120, &mut line);
        assert_eq!(line.as_str(), "Stale - 2h ago");
    }

    #[test]
    fn resume_reloads_settings_after_a_minute() {
        let mut m = Model::new();
        m.phase = Phase::Quotes(2);
        m.settings_at = 100;
        m.resume(0, 100);
        assert!(matches!(m.phase, Phase::Quotes(0)));
        m.phase = Phase::Quotes(2);
        m.resume(0, 101);
        assert!(matches!(m.phase, Phase::Settings(0)));
    }

    #[test]
    fn cache_round_trip() {
        let mut m = Model::new();
        m.settings.set_symbols(b"NVDA\nAAPL");
        m.settings.active = 1;
        m.settings.set_provider(b"alpaca");
        m.settings.set_period(b"60");
        m.quotes[1] = Some(Quote { price: 34_567, change: Some(310), pct: Some(95), at: 12345, exchange_min: Some(960) });
        let mut blob = [0u8; BLOB_MAX];
        let n = m.save(&mut blob);
        let mut m2 = Model::new();
        m2.load(&blob[..n]);
        assert_eq!(m2.settings.symbol(0), "NVDA");
        assert_eq!(m2.settings.symbol(1), "AAPL");
        assert_eq!(m2.settings.active, 1);
        assert_eq!(m2.settings.provider, Provider::Alpaca);
        assert_eq!(m2.settings.period_ms, 60_000);
        assert_eq!(m2.quotes[1], m.quotes[1]);
        m.settings.set_provider(b"tastytrade");
        let n = m.save(&mut blob);
        m2.load(&blob[..n]);
        assert_eq!(m2.settings.provider, Provider::Tasty);
        assert_eq!(m2.quotes[1], m.quotes[1]);
        // A real zero change/pct and exchange midnight survive the cache.
        let q = Quote { price: 100, change: Some(0), pct: Some(0), at: 5, exchange_min: Some(0) };
        m.quotes[0] = Some(q);
        let n = m.save(&mut blob);
        let mut m3 = Model::new();
        m3.load(&blob[..n]);
        assert_eq!(m3.quotes[0], Some(q));
    }

    #[test]
    fn urls_are_short() {
        let mut m = Model::new();
        m.settings.set_symbols(b"BRK.B\nAAPL");
        for c in 0..2 {
            m.build_url(c);
            assert!(m.url.as_str().starts_with("https://") && m.url.as_str().len() <= 123);
        }
        m.settings.set_provider(b"alpaca");
        for c in 0..2 {
            m.build_url(c);
            assert!(m.url.as_str().starts_with("https://") && m.url.as_str().len() <= 123);
        }
        m.settings.set_provider(b"tastytrade");
        for c in 0..2 {
            m.build_url(c);
            assert!(m.url.as_str().starts_with("https://") && m.url.as_str().len() <= 123);
        }
    }

    #[test]
    fn yahoo_maps_vix_and_tnx() {
        let mut m = Model::new();
        m.settings.set_symbols(b"VIX\nTNX\nSPY");
        m.build_url(0);
        assert!(m.url.as_str().contains("/%5EVIX?"));
        m.build_url(1);
        assert!(m.url.as_str().contains("/%5ETNX?"));
        m.build_url(2);
        assert!(m.url.as_str().contains("/SPY?"));
    }

    #[test]
    fn expired_token_is_reported() {
        let mut m = Model::new();
        m.settings.set_provider(b"tastytrade");
        m.start(0);
        // skip the three settings requests (no stored values)
        for _ in 0..3 {
            assert!(m.poll(0).is_some());
            let msg = [b'R', b'1', b'A', m.ids, rpc::OK, 0, 0];
            m.reply(&msg, 0, 1000);
        }
        assert!(m.poll(0).is_some());
        // one record: HTTP head with code 401, length 0
        let msg = [b'R', b'1', b'A', m.ids, rpc::OK, 0, 1, 0x91, 0x01, 0, 0];
        m.reply(&msg, 0, 1000);
        assert_eq!(m.status, Status::Expired);
        let mut line = Buf::<64>::new();
        m.status_line(1000, &mut line);
        assert_eq!(line.as_str(), "Renew token in settings");
    }
}
