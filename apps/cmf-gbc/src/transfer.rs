use crate::storage::{MAX_ROM, Record, crc, extend_crc, valid, word};
use cmf_wp2_app::Api;

// Messages must live inside the loader's app image.
static mut INBOX: [u8; 128] = [0; 128];

// Two alternating pages absorb reordered packets while the first page is flushed.
const PAGE: usize = 128 * 124;
pub struct Transfer {
    staged: Option<u8>,
    flushed: usize,
    digest: u32,
    seen: [bool; 256],
    pub size: usize,
    expected: u32,
    pub slot: u32,
    pub received: usize,
}

impl Transfer {
    pub fn new() -> Self {
        Self {
            staged: None,
            flushed: 0,
            digest: 0,
            seen: [false; 256],
            size: 0,
            expected: 0,
            slot: 0,
            received: 0,
        }
    }

    pub fn cancel(&mut self, api: &Api) {
        if let Some(bank) = self.staged.take() {
            Record::new(b'r', self.slot).discard(api, bank);
        }
        self.size = 0;
    }

    fn stream(&mut self, api: &Api, bank: u8, rom: &mut [u8], offset: usize, data: &[u8]) -> bool {
        if offset < self.flushed {
            return true;
        }
        if offset - self.flushed >= PAGE * 2 {
            return false;
        }
        let start = offset % (PAGE * 2);
        let index = start / 124;
        if self.seen[index] {
            return true;
        }
        self.seen[index] = true;
        rom[start..start + data.len()].copy_from_slice(data);
        self.received += data.len();
        while self.flushed < self.size {
            let pos = self.flushed % (PAGE * 2);
            let n = PAGE.min(self.size - self.flushed);
            let bits = &mut self.seen[pos / 124..pos / 124 + n.div_ceil(124)];
            if bits.contains(&false) {
                break;
            }
            let chunk = &rom[pos..pos + n];
            if self.flushed == 0 && !valid(chunk, self.size) {
                return false;
            }
            if !Record::new(b'r', self.slot).append(api, bank, chunk, self.flushed == 0) {
                return false;
            }
            self.digest = extend_crc(self.digest, chunk);
            bits.fill(false);
            self.flushed += n;
        }
        true
    }

    pub fn poll(&mut self, api: &Api, rom: &mut [u8]) -> Option<&'static str> {
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(INBOX) };
        while let Some(packet) = api.recv(buf) {
            if packet == b"LIST" && self.size == 0 {
                static mut LIST: [u8; 100] = [0; 100];
                let reply = unsafe { &mut *core::ptr::addr_of_mut!(LIST) };
                reply[..4].copy_from_slice(b"LIB8");
                reply[4..8].copy_from_slice(&(MAX_ROM as u32).to_le_bytes());
                for (i, entry) in reply[8..].chunks_exact_mut(23).enumerate() {
                    Record::new(b'r', i as u32 + 1).describe(api, entry);
                }
                api.send(reply);
            } else if packet.len() == 9
                && packet.starts_with(b"DROP")
                && self.size == 0
                && (1..=4).contains(&packet[4])
            {
                let ok = Record::new(b'r', packet[4] as u32).remove(api, word(&packet[5..]));
                api.send(if ok { b"REMOVED" } else { b"ERROR" });
                if ok {
                    return Some("Removed");
                }
            } else if packet == b"STOP" && self.size > 0 {
                self.cancel(api);
                api.send(b"STOPPED");
                return Some("Cancelled");
            } else if packet.len() == 13 && packet.starts_with(b"ROM4") {
                self.cancel(api);
                let length = word(&packet[5..]) as usize;
                if !(1..=4).contains(&packet[4])
                    || !length.is_power_of_two()
                    || !(32768..=MAX_ROM).contains(&length)
                {
                    api.send(b"ERROR");
                    return Some("Bad ROM size");
                }
                self.slot = packet[4] as u32;
                // Reclaim this slot's disposable cache before staging a replacement.
                crate::pages::clear(api, b'0' + packet[4]);
                self.size = length;
                self.expected = word(&packet[9..]);
                self.received = 0;
                if length > rom.len() {
                    self.staged = Some(Record::new(b'r', self.slot).staging(api));
                    self.flushed = 0;
                    self.digest = 0;
                    self.seen.fill(false);
                } else {
                    rom[..length].fill(0);
                }
                api.send(b"READY");
            } else if self.size > 0 && packet.len() > 4 && packet[0] == b'D' {
                let offset = ((word(packet) >> 8) as usize) * 124;
                if offset < self.size && packet.len() - 4 == (self.size - offset).min(124) {
                    if let Some(bank) = self.staged {
                        if !self.stream(api, bank, rom, offset, &packet[4..]) {
                            self.cancel(api);
                            api.send(b"ERROR");
                            return Some("Write failed");
                        }
                        continue;
                    }
                    rom[offset..offset + packet.len() - 4].copy_from_slice(&packet[4..]);
                    self.received = (self.received + packet.len() - 4).min(self.size);
                }
            } else if self.size > 0 && packet == b"DONE" {
                let ok = if let Some(bank) = self.staged {
                    self.flushed == self.size
                        && self.digest == self.expected
                        && Record::new(b'r', self.slot).commit(api, bank, self.size, self.expected)
                } else {
                    let data = &rom[..self.size];
                    self.received == self.size
                        && valid(data, data.len())
                        && crc(data) == self.expected
                        && Record::new(b'r', self.slot).write(api, data)
                };
                if !ok {
                    self.cancel(api);
                } else {
                    self.staged = None;
                }
                self.size = 0;
                api.send(if ok { b"SAVED" } else { b"ERROR" });
                return Some(if ok { "ROM saved" } else { "Upload failed" });
            }
        }
        None
    }
}
