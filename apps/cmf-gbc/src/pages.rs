//! Disposable, per-cartridge acceleration for loaders without random file seeks.
//! The original ROM is always authoritative. Only the suffix needs page files.
use crate::storage::{MAX_ROM, crc, extend_crc, word};
use cmf_wp2_app::{Api, FILE_CHUNK, storage::Storage};

pub const BANK: usize = 16384;
const PAGE: usize = BANK * 4;
const RANGE: usize = 0xfe;
const INDEX: usize = 0xff;
const RESERVE: usize = 1024 * 1024;

fn key(slot: u8, page: usize) -> [u8; 4] {
    let hex = b"0123456789abcdef";
    [b'c', slot, hex[page >> 4], hex[page & 15]]
}

fn name(key: &[u8]) -> &str {
    core::str::from_utf8(key).unwrap()
}

fn write(api: &Api, key: &[u8], data: &[u8]) -> bool {
    data.chunks(FILE_CHUNK)
        .enumerate()
        .all(|(i, chunk)| api.file_write(name(key), chunk, i != 0) == chunk.len() as i32)
}

// Write this range before creating any page. A power loss midway through
// preparation leaves a bounded list to clean up on the next launch.
pub fn clear(api: &Api, slot: u8) {
    let mut range = [0; 2];
    let meta = key(slot, RANGE);
    if api.file_read(name(&meta), 0, &mut range) == 2 {
        api.file_delete(name(&key(slot, INDEX)));
        for i in range[0] as usize..(range[1] as usize).min(MAX_ROM / PAGE) {
            api.file_delete(name(&key(slot, i)));
        }
        api.file_delete(name(&meta));
    }
}

fn checksum(index: &[u8]) -> u32 {
    extend_crc(crc(&index[..12]), &index[16..])
}

// The first page is always resident, so the first four bank CRCs double
// as the index header (ROM CRC, resident CRC, page range, index CRC).
pub fn prepare(
    api: &Api,
    source: &[u8; 11],
    len: usize,
    digest: u32,
    rom: &mut [u8],
    index: &mut [u8],
    mut progress: impl FnMut(usize, usize),
) -> Result<usize, ()> {
    if len > MAX_ROM || !len.is_power_of_two() {
        return Err(());
    }
    let slot = source[1];
    let pages = len / PAGE;
    let capacity = rom.len() / PAGE;
    let raw = name(source);
    let manifest = key(slot, INDEX);
    let mut old = [0; 2];
    // Reuse an existing cache across small variations in the loader's grant.
    let resident = if api.file_read(name(&key(slot, RANGE)), 0, &mut old) == 2 {
        old[0] as usize
    } else {
        0
    };
    let cached = resident > 0
        && resident < capacity
        && old[1] as usize == pages
        && api.file_read(name(&manifest), 0, index) == index.len() as i32
        && word(index) == digest
        && index[8..10] == old
        && word(&index[12..]) == checksum(index);
    let first = if cached { resident } else { capacity * 2 / 3 };
    let start = first * PAGE;
    let range = [first as u8, pages as u8];
    if cached {
        progress(0, start);
        for (i, page) in rom[..start].chunks_exact_mut(PAGE).enumerate() {
            if api.file_read(raw, i * PAGE, page) != PAGE as i32 {
                return Err(());
            }
            progress((i + 1) * PAGE, start);
        }
        if crc(&rom[..start]) != word(&index[4..]) {
            return Err(());
        }
        return Ok(start / BANK);
    }
    if first > 0 {
        clear(api, slot);
        let enough = Storage::open(api)
            .and_then(|s| s.filesystem())
            .is_ok_and(|fs| {
                let unit = (fs.allocation_unit as usize).max(1);
                unit <= PAGE
                    && fs.free as usize
                        >= (pages - first) * PAGE.next_multiple_of(unit) + 2 * PAGE + RESERVE
            });
        if enough && write(api, &key(slot, RANGE), &range) {
            index.fill(0);
            index[..4].copy_from_slice(&digest.to_le_bytes());
            index[8..10].copy_from_slice(&range);
            // Read the source in RAM-sized batches. Every write closes the
            // loader's sequential reader, so interleaving small reads is slow.
            let total = 2 * pages - first;
            progress(0, total);
            let mut sum = 0;
            let (prefix, scratch) = rom.split_at_mut(start);
            for (i, page) in prefix.chunks_exact_mut(PAGE).enumerate() {
                if api.file_read(raw, i * PAGE, page) != PAGE as i32 {
                    clear(api, slot);
                    return Err(());
                }
                sum = extend_crc(sum, page);
                progress(i + 1, total);
            }
            index[4..8].copy_from_slice(&sum.to_le_bytes());
            let batch = capacity - first;
            let mut ok = true;
            'batches: for pos in (first..pages).step_by(batch) {
                let data = &mut scratch[..(pages - pos).min(batch) * PAGE];
                let base = pos * 2 - first;
                for (i, page) in data.chunks_exact_mut(PAGE).enumerate() {
                    if api.file_read(raw, (pos + i) * PAGE, page) != PAGE as i32 {
                        ok = false;
                        break 'batches;
                    }
                    sum = extend_crc(sum, page);
                    progress(base + i + 1, total);
                }
                for (i, page) in data.chunks_exact(PAGE).enumerate() {
                    let p = pos + i;
                    for (j, bank) in page.chunks_exact(BANK).enumerate() {
                        let at = p * 16 + j * 4;
                        index[at..at + 4].copy_from_slice(&crc(bank).to_le_bytes());
                    }
                    if !write(api, &key(slot, p), page) {
                        ok = false;
                        break 'batches;
                    }
                    progress(base + data.len() / PAGE + i + 1, total);
                }
            }
            if ok && sum != digest {
                clear(api, slot);
                return Err(());
            }
            let check = checksum(index);
            index[12..16].copy_from_slice(&check.to_le_bytes());
            if ok && write(api, &manifest, index) {
                return Ok(start / BANK);
            }
            clear(api, slot);
            return Ok(1);
        }
    }
    if api.file_read(raw, 0, &mut rom[..BANK]) != BANK as i32 {
        return Err(());
    }
    Ok(1)
}

pub fn read(
    api: &Api,
    source: &str,
    bank: usize,
    dest: &mut [u8],
    cached: bool,
    expected: u32,
) -> i32 {
    if cached {
        let slot = source.as_bytes()[1];
        if api.file_read(name(&key(slot, bank / 4)), bank % 4 * BANK, dest) == BANK as i32
            && crc(dest) == expected
        {
            return BANK as i32;
        }
        // Rebuild next launch. For now recover only from the original ROM.
        api.file_delete(name(&key(slot, INDEX)));
    }
    let got = api.file_read(source, bank * BANK, dest);
    if cached && got == BANK as i32 && crc(dest) != expected {
        return -1;
    }
    got
}
