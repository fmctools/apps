//! The last ten questions and answers, newest first, in the app's 4 KiB `save` blob on the watch.
//!
//! Blob: `ASK1`, a count, then per entry `qlen:u8 q alen:u16le a`. A question keeps up to [`Q_MAX`] bytes and an
//! answer up to [`A_MAX`] (longer ones are cut at a word, with "..."), so ten always fit.

use crate::text::{self, Buf};

pub const LEN: usize = 10;
pub const Q_MAX: usize = 90;
pub const A_MAX: usize = 290;
const MAGIC: &[u8; 4] = b"ASK1";
pub const BLOB_MAX: usize = 5 + LEN * (3 + Q_MAX + A_MAX);

#[derive(Clone, Copy)]
pub struct Entry {
    pub q: Buf<Q_MAX>,
    pub a: Buf<A_MAX>,
}

impl Entry {
    pub const EMPTY: Entry = Entry { q: Buf::new(), a: Buf::new() };
}

pub struct History {
    pub entries: [Entry; LEN],
    pub len: usize,
}

impl History {
    pub const fn new() -> History {
        History { entries: [Entry::EMPTY; LEN], len: 0 }
    }

    pub fn get(&self, i: usize) -> Option<&Entry> {
        self.entries[..self.len].get(i)
    }

    /// A new entry first; the oldest goes past ten.
    #[inline(never)]
    pub fn add(&mut self, q: &str, a: &str) {
        let keep = self.len.min(LEN - 1);
        self.entries.copy_within(0..keep, 1);
        let e = &mut self.entries[0];
        text::short(q, Q_MAX, &mut e.q);
        text::short(a, A_MAX, &mut e.a);
        self.len = keep + 1;
    }

    pub fn save(&self, out: &mut [u8]) -> usize {
        out[..4].copy_from_slice(MAGIC);
        out[4] = self.len as u8;
        let mut n = 5;
        for e in &self.entries[..self.len] {
            out[n] = e.q.n as u8;
            n += 1;
            out[n..n + e.q.n].copy_from_slice(e.q.bytes());
            n += e.q.n;
            out[n..n + 2].copy_from_slice(&(e.a.n as u16).to_le_bytes());
            n += 2;
            out[n..n + e.a.n].copy_from_slice(e.a.bytes());
            n += e.a.n;
        }
        n
    }

    /// Takes what `save` wrote; anything else (another layout, cut short, bad UTF-8) gives what was read before the fault.
    #[inline(never)]
    pub fn load(&mut self, b: &[u8]) {
        let h = self;
        h.len = 0;
        if b.len() < 5 || &b[..4] != MAGIC {
            return;
        }
        let count = (b[4] as usize).min(LEN);
        let mut i = 5;
        for _ in 0..count {
            let Some(&ql) = b.get(i) else { break };
            let ql = ql as usize;
            let Some(q) = b.get(i + 1..i + 1 + ql) else { break };
            i += 1 + ql;
            let Some(al) = b.get(i..i + 2) else { break };
            let al = u16::from_le_bytes([al[0], al[1]]) as usize;
            let Some(a) = b.get(i + 2..i + 2 + al) else { break };
            i += 2 + al;
            let (Ok(q), Ok(a)) = (core::str::from_utf8(q), core::str::from_utf8(a)) else { break };
            if ql > Q_MAX || al > A_MAX {
                break;
            }
            let e = &mut h.entries[h.len];
            text::short(q, Q_MAX, &mut e.q);
            text::short(a, A_MAX, &mut e.a);
            h.len += 1;
        }
    }
}
