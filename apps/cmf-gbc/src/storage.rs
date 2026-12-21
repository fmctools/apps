use cmf_wp2_app::{Api, FILE_CHUNK};

pub const MAX_ROM: usize = 8 * 1024 * 1024;

pub fn crc(data: &[u8]) -> u32 {
    extend_crc(0, data)
}

pub fn extend_crc(previous: u32, data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut v = i as u32;
            let mut j = 0;
            while j < 8 {
                v = (v >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(v & 1));
                j += 1;
            }
            table[i] = v;
            i += 1;
        }
        table
    };
    let mut sum = !previous;
    for &byte in data {
        sum = (sum >> 8) ^ TABLE[((sum as u8) ^ byte) as usize];
    }
    !sum
}

pub fn word(data: &[u8]) -> u32 {
    u32::from_le_bytes(data[..4].try_into().unwrap())
}

pub fn valid(rom: &[u8], size: usize) -> bool {
    rom.len() >= 0x150
        && rom[0x148] <= 8
        && size == 32768usize << rom[0x148]
        && matches!(rom[0x147],0..=3 | 5 | 6 | 0xf..=0x13 | 0x19..=0x1e)
        && rom[0x149] <= 5
        && rom[0x134..0x14d]
            .iter()
            .fold(0u8, |a, b| a.wrapping_sub(*b).wrapping_sub(1))
            == rom[0x14d]
}

// A record is committed only after its payload and checksum have been written.
// Alternate banks so a failed transfer leaves the previous record readable.
pub struct Record {
    key: [u8; 11],
}

impl Record {
    pub fn new(kind: u8, id: u32) -> Self {
        let mut key = [b'0'; 11];
        key[0] = kind;
        for i in 0..8 {
            key[1 + i] = b"0123456789abcdef"[((id >> (4 * i)) & 15) as usize];
        }
        Self { key }
    }

    fn name(&mut self, bank: u8, part: u8) -> &str {
        self.key[9] = b'a' + bank;
        self.key[10] = part;
        core::str::from_utf8(&self.key).unwrap()
    }

    fn info(&mut self, api: &Api, bank: u8) -> [u32; 3] {
        let mut buf = [0; 16];
        if api.file_read(self.name(bank, b'i'), 0, &mut buf) == 16
            && word(&buf[12..]) == crc(&buf[..12])
        {
            [word(&buf), word(&buf[4..]), word(&buf[8..])]
        } else {
            [0; 3]
        }
    }

    fn latest(&mut self, api: &Api) -> (u8, [u32; 3]) {
        let a = self.info(api, 0);
        let b = self.info(api, 1);
        if a[0] >= b[0] { (0, a) } else { (1, b) }
    }

    pub fn cartridge(&mut self, api: &Api) -> (usize, u32, [u8; 11]) {
        let (bank, [_, size, digest]) = self.latest(api);
        self.name(bank, b'd');
        (size as usize, digest, self.key)
    }

    pub fn staging(&mut self, api: &Api) -> u8 {
        self.latest(api).0 ^ 1
    }

    pub fn discard(&mut self, api: &Api, bank: u8) {
        api.file_delete(self.name(bank, b'd'));
    }

    pub fn append(&mut self, api: &Api, bank: u8, data: &[u8], first: bool) -> bool {
        for (i, chunk) in data.chunks(FILE_CHUNK).enumerate() {
            if api.file_write(self.name(bank, b'd'), chunk, !first || i != 0) != chunk.len() as i32
            {
                return false;
            }
        }
        true
    }

    pub fn title(&mut self, api: &Api, title: &mut [u8; 15]) -> bool {
        let (bank, info) = self.latest(api);
        if info[1] == 0 || api.file_read(self.name(bank, b'd'), 0x134, title) != 15 {
            return false;
        }
        for c in title.iter_mut() {
            if !c.is_ascii_graphic() {
                *c = b' ';
            }
        }
        true
    }

    pub fn describe(&mut self, api: &Api, entry: &mut [u8]) {
        let (_, [_, size, digest]) = self.latest(api);
        entry[..4].copy_from_slice(&size.to_le_bytes());
        entry[4..8].copy_from_slice(&digest.to_le_bytes());
        let mut title = [0; 15];
        self.title(api, &mut title);
        entry[8..].copy_from_slice(&title);
    }

    pub fn remove(&mut self, api: &Api, expected: u32) -> bool {
        let (_, [_, size, digest]) = self.latest(api);
        if size == 0 || digest != expected || !self.write(api, &[]) {
            return false;
        }
        // The committed zero-length record keeps the slot empty even if cleanup fails.
        for bank in 0..2 {
            api.file_delete(self.name(bank, b'd'));
        }
        true
    }

    pub fn read(&mut self, api: &Api, buf: &mut [u8]) -> Result<usize, ()> {
        let (bank, [generation, size, sum]) = self.latest(api);
        if generation == 0 || size == 0 {
            return Ok(0);
        }
        let data = buf.get_mut(..size as usize).ok_or(())?;
        if api.file_read(self.name(bank, b'd'), 0, data) != size as i32 || crc(data) != sum {
            return Err(());
        }
        Ok(data.len())
    }

    pub fn write(&mut self, api: &Api, data: &[u8]) -> bool {
        let (old, [_, size, sum]) = self.latest(api);
        let digest = crc(data);
        if size as usize == data.len() && digest == sum {
            return true;
        }
        let bank = old ^ 1;
        self.append(api, bank, data, true) && self.commit(api, bank, data.len(), digest)
    }

    pub fn commit(&mut self, api: &Api, bank: u8, length: usize, digest: u32) -> bool {
        let (old, [generation, _, _]) = self.latest(api);
        if old == bank {
            return false;
        }
        let mut info = [0u8; 16];
        info[..4].copy_from_slice(&(generation + 1).to_le_bytes());
        info[4..8].copy_from_slice(&(length as u32).to_le_bytes());
        info[8..12].copy_from_slice(&digest.to_le_bytes());
        let check = crc(&info[..12]);
        info[12..].copy_from_slice(&check.to_le_bytes());
        if api.file_write(self.name(bank, b'i'), &info, false) != 16 {
            return false;
        }
        if self.key[0] == b'r' {
            crate::pages::clear(api, self.key[1]);
        }
        self.discard(api, old);
        true
    }
}
