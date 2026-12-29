//! The phone's choice: key `accent` in the app's storage in FMC Companion (an `fmc://set` link, or typed on the
//! app's page). Asked when the app opens and on `RESUME`; the value is short, so one record holds it. What the watch
//! has goes back under `on-watch`, for the Accent page to show.

use companion_rpc::{Call, Got, JOINED_MAX, Msg, storage_get, storage_length, storage_put};

/// The phone storage key.
pub const KEY: &str = "accent";
/// The key the app writes: what the watch has (`model::on_watch`).
pub const ON_WATCH_KEY: &str = "on-watch";
/// The longest value read; a longer one is no choice anyway.
pub const VALUE_MAX: usize = 32;
const LONGEST_MS: u32 = 60_000;

pub struct Fetch {
    call: Call,
    ids: u8,
    value: [u8; VALUE_MAX],
    want: usize,
    got: usize,
}

impl Fetch {
    pub const fn new() -> Fetch {
        Fetch { call: Call::new(LONGEST_MS), ids: 0, value: [0; VALUE_MAX], want: 0, got: 0 }
    }

    pub fn start(&mut self, now: u32) {
        self.call.now(now);
    }

    pub fn due(&mut self, now: u32) -> Option<Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        storage_get(id, KEY)
    }

    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// `storage.put` of what the watch has, one part; its answer is not waited for.
    pub fn on_watch(&mut self, value: &[u8], out: &mut [u8; JOINED_MAX]) -> Option<Msg> {
        self.ids = self.ids.wrapping_add(1);
        storage_put(self.ids, ON_WATCH_KEY, value, out)?.next()
    }

    /// A message from the phone. `Some(value)` once the whole value came; no value, an error or a value over
    /// [`VALUE_MAX`] gives `None`.
    pub fn take(&mut self, m: &[u8]) -> Option<&[u8]> {
        match self.call.take(m) {
            Got::Record { index, record, last, .. } => {
                if index == 0 {
                    self.want = storage_length(record).map_or(0, usize::from);
                    self.got = 0;
                } else if self.want <= VALUE_MAX {
                    let at = (usize::from(index) - 1) * 121;
                    let end = (at + record.len()).min(VALUE_MAX);
                    if at < end {
                        self.value[at..end].copy_from_slice(&record[..end - at]);
                        self.got = self.got.max(end);
                    }
                }
                (last && self.want > 0 && self.want <= VALUE_MAX && self.got >= self.want).then(|| &self.value[..self.want])
            }
            Got::Status(_) | Got::Nothing => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_rpc::OK;

    fn reply(id: u8, index: u8, total: u8, record: &[u8]) -> Vec<u8> {
        let mut m = vec![b'R', b'1', b'A', id, OK, index, total];
        m.extend_from_slice(record);
        m
    }

    #[test]
    fn reads_the_value() {
        let mut f = Fetch::new();
        f.start(0);
        let req = f.due(0).unwrap();
        let id = req.as_bytes()[3];
        assert_eq!(&req.as_bytes()[5..], b"accent");
        assert_eq!(f.take(&reply(id, 0, 2, &4u16.to_le_bytes())), None);
        assert_eq!(f.take(&reply(id, 1, 2, b"Teal")), Some(&b"Teal"[..]));
    }

    #[test]
    fn tells_the_phone_in_one_part() {
        let mut f = Fetch::new();
        let mut out = [0u8; JOINED_MAX];
        let m = f.on_watch(b"Teal;older-loader", &mut out).unwrap();
        let bytes = m.as_bytes();
        assert_eq!(&bytes[..3], b"R1Q");
        assert!(bytes.ends_with(b"\x08on-watchTeal;older-loader"));
        // a reply to it is not the value asked for
        assert_eq!(f.take(&reply(bytes[3], 0, 1, &[])), None);
    }

    #[test]
    fn no_value_or_too_long_is_nothing() {
        let mut f = Fetch::new();
        f.start(0);
        let id = f.due(0).unwrap().as_bytes()[3];
        assert_eq!(f.take(&reply(id, 0, 1, &0u16.to_le_bytes())), None);
        f.start(10);
        let id = f.due(10).unwrap().as_bytes()[3];
        assert_eq!(f.take(&reply(id, 0, 2, &40u16.to_le_bytes())), None);
        assert_eq!(f.take(&reply(id, 1, 2, &[b'x'; 40])), None);
    }
}
