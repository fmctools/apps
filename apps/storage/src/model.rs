use cmf_wp2_app::storage::{Filesystem, Partition};
use core::fmt::{self, Write};

pub struct Text {
    buf: [u8; 64],
    len: usize,
}
impl Text {
    pub fn new() -> Self {
        Self {
            buf: [0; 64],
            len: 0,
        }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("?")
    }
    pub fn bytes(n: u32) -> Self {
        let mut s = Self::new();
        if n >= 1048576 && n % 1048576 == 0 {
            let _ = write!(s, "{} MiB", n / 1048576);
        } else if n >= 1048576 {
            let _ = write!(
                s,
                "{}.{:02} MiB",
                n / 1048576,
                (u64::from(n % 1048576) * 100 / 1048576)
            );
        } else if n >= 1024 {
            if n % 1024 == 0 {
                let _ = write!(s, "{} KiB", n / 1024);
            } else {
                let _ = write!(s, "{}.{:02} KiB", n / 1024, (n % 1024) * 100 / 1024);
            }
        } else {
            let _ = write!(s, "{} B", n);
        }
        s
    }
}
impl Write for Text {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.len + s.len() > self.buf.len() {
            return Err(fmt::Error);
        }
        self.buf[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}
pub fn total(parts: &[Partition], device: u8) -> Option<u32> {
    let mut total = 0u32;
    for (i, p) in parts.iter().enumerate().filter(|(_, p)| p.device == device) {
        let end = p.offset.checked_add(p.allocated)?;
        for q in &parts[..i] {
            if q.device == device && p.offset < q.offset.checked_add(q.allocated)? && q.offset < end
            {
                return None;
            }
        }
        total = total.checked_add(p.allocated)?;
    }
    Some(total)
}
pub fn other(fs: &Filesystem) -> Option<u32> {
    fs.total
        .checked_sub(fs.free)?
        .checked_sub(fs.apps)?
        .checked_sub(fs.app_data)?
        .checked_sub(fs.widgets)?
        .checked_sub(fs.loader)
}
pub fn percent(used: u32, total: u32) -> i16 {
    if total == 0 {
        0
    } else {
        (u64::from(used).min(total as u64) * 100 / total as u64) as i16
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i16,
    pub y: i16,
    pub w: i16,
    pub h: i16,
}
impl Rect {
    pub const fn new(x: i16, y: i16, w: i16, h: i16) -> Self {
        Self { x, y, w, h }
    }
    pub fn in_round_screen(self, margin: i32) -> bool {
        let r = 233 - margin;
        [self.x as i32, self.x as i32 + self.w as i32]
            .into_iter()
            .all(|x| {
                [self.y as i32, self.y as i32 + self.h as i32]
                    .into_iter()
                    .all(|y| (x - 233) * (x - 233) + (y - 233) * (y - 233) <= r * r)
            })
    }
}
pub const TITLE: Rect = Rect::new(113, 46, 240, 42);
pub const MAP: Rect = Rect::new(78, 142, 310, 174);
pub const BOTTOM: Rect = Rect::new(128, 376, 210, 52);
pub const CATEGORY_NAMES: [&str; 4] = ["Apps", "Saved data", "App loader", "Other + allocation"];
pub fn used_categories(f: &Filesystem) -> Option<[u32; 4]> {
    Some([
        f.apps,
        f.app_data.checked_add(f.widgets)?,
        f.loader,
        other(f)?,
    ])
}
/// Binary treemap. Preserve proportions; tiny categories are selected in the details list.
pub fn treemap(values: [u32; 4], bounds: Rect) -> [Rect; 4] {
    fn split(items: &[(usize, u32)], r: Rect, out: &mut [Rect; 4]) {
        if items.is_empty() {
            return;
        }
        if items.len() == 1 {
            out[items[0].0] = r;
            return;
        }
        let total: u64 = items.iter().map(|i| i.1 as u64).sum();
        let mut left = 0u64;
        let mut cut = 1;
        let mut best = u64::MAX;
        for i in 1..items.len() {
            left += items[i - 1].1 as u64;
            let distance = (2 * left).abs_diff(total);
            if distance < best {
                best = distance;
                cut = i;
            }
        }
        let part: u64 = items[..cut].iter().map(|i| i.1 as u64).sum();
        let mut a = r;
        let mut b = r;
        if r.w >= r.h {
            a.w = (r.w as u64 * part / total) as i16;
            b.x += a.w;
            b.w -= a.w;
        } else {
            a.h = (r.h as u64 * part / total) as i16;
            b.y += a.h;
            b.h -= a.h;
        }
        split(&items[..cut], a, out);
        split(&items[cut..], b, out);
    }
    let mut items = [(0usize, 0u32); 4];
    let mut n = 0;
    for (i, v) in values.into_iter().enumerate() {
        if v > 0 {
            items[n] = (i, v);
            n += 1;
        }
    }
    items[..n].sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out = [Rect::default(); 4];
    split(&items[..n], bounds, &mut out);
    out
}
/// Exclusive allocation categories: firmware/boot, resources, writable files, reserved/settings/other.
pub fn allocation_groups(parts: &[Partition]) -> Option<[u32; 4]> {
    let mut out = [0u32; 4];
    for p in parts {
        let i = match p.file_id {
            1..=5 => 0,
            10..=39 => 1,
            40 => 2,
            _ => 3,
        };
        out[i] = out[i].checked_add(p.allocated)?;
    }
    for dev in 0..16 {
        total(parts, dev)?;
    }
    Some(out)
}
pub fn widths(values: &[u32], width: u32) -> [u32; 5] {
    let mut out = [0; 5];
    let total: u64 = values.iter().map(|&x| u64::from(x)).sum();
    if total == 0 {
        return out;
    }
    let mut sum = 0u64;
    let mut previous = 0;
    for (i, &v) in values.iter().take(5).enumerate() {
        sum += u64::from(v);
        let end = (sum * u64::from(width) / total) as u32;
        out[i] = end - previous;
        previous = end;
    }
    out
}
/// Reserve separators only for segments that are visible at the current pixel width.
pub fn separated_widths(values: &[u32], width: u32) -> [u32; 5] {
    // Pick visible segments once, then remove only segments that cannot retain a pixel after reserving gaps.
    // Removed segments never reappear, so tiny values cannot oscillate at a separator boundary.
    let initial = widths(values, width);
    let mut filtered = [0u32; 5];
    for i in 0..values.len().min(5) {
        if initial[i] > 0 {
            filtered[i] = values[i];
        }
    }
    for _ in 0..5 {
        let n = filtered.iter().filter(|&&v| v > 0).count();
        let out = widths(
            &filtered,
            width.saturating_sub(n.saturating_sub(1) as u32 * 2),
        );
        if out.iter().all(|&v| v == 0) && filtered.iter().any(|&v| v > 0) {
            let best = (0..5).max_by_key(|&i| filtered[i]).unwrap();
            let v = filtered[best];
            filtered = [0; 5];
            filtered[best] = v;
            continue;
        }
        let mut removed = false;
        for i in 0..5 {
            if filtered[i] > 0 && out[i] == 0 {
                filtered[i] = 0;
                removed = true;
            }
        }
        if !removed {
            return out;
        }
    }
    widths(&filtered, width)
}
#[cfg(test)]
mod separator_tests {
    use super::*;
    #[test]
    fn separators_fill_requested_bounds() {
        for v in [
            [20, 30, 10, 40, 900],
            [1, 0, 0, 0, 999999],
            [10, 10, 10, 10, 0],
            [0; 5],
            [1, 373, 0, 0, 0],
        ] {
            let w = separated_widths(&v, 374);
            let n = w.iter().filter(|&&x| x > 0).count();
            assert_eq!(
                w.iter().sum::<u32>() + n.saturating_sub(1) as u32 * 2,
                if n > 0 { 374 } else { 0 }
            );
        }
    }
}
pub fn purpose(p: &Partition, wp3: bool) -> &'static str {
    if wp3 {
        match p.name() {
            "res_f" => return "Voice recordings",
            "dstorage" => return "Health & records",
            "res_b" => return "GNSS & UI font",
            "nvram_fa" if p.file_id == 6 => return "Factory config",
            "nvram_fa" if p.file_id == 7 => return "Factory writable",
            "nvram_us" => return "User settings",
            "logbuf" => return "Panic log",
            "runtimel" => return "Runtime logs",
            _ => {}
        }
    }
    match p.name() {
        "fw0_boot" | "fw1_boot" => "Boot code",
        "fw0_para" | "fw1_para" => "Partition table",
        "fw0_rec" => "Recovery",
        "fw0_sys" => "Firmware",
        "fw0_sdfs" => "System files",
        "nvram_fa" | "nvram_us" => "Settings",
        "font" => "Fonts & emoji",
        "res_d" => "Built-in faces",
        "res_a" => "UI resources",
        "res_b" => "Resource data",
        "res_e" => "Exercise clips",
        "res_f" => "Additional volume",
        "res_g" => "Resource reserve",
        "sdfs_k" => "Boot & sounds",
        "udisk" => "App storage",
        "dstorage" => "Device records",
        "big_data" => "Data reserve",
        "runtimel" | "logbuf" => "Logs",
        "coredump" => "Crash data",
        "fw0_temp" => "OTA staging",
        _ => "Reserved region",
    }
}

pub fn description(p: &Partition, wp3: bool) -> &'static str {
    if wp3 {
        match p.name() {
            "res_f" => {
                return "Stock recordings and their index use /NAND2:. Its free space is not measured here or included in app storage.";
            }
            "dstorage" => {
                return "Binary records for settings, health, GPS and coaching. The groups below show reserved capacity, not live usage.";
            }
            "res_b" => {
                return "Stock GNSS patch and UI font archive. This is separate from writable app files.";
            }
            "nvram_fa" if p.file_id == 6 => {
                return "Factory configuration store. This is separate from factory-writable and user settings; values are not read.";
            }
            "nvram_fa" if p.file_id == 7 => {
                return "Factory-writable configuration store, not a duplicate backup. Values and reset rules are not inspected.";
            }
            "nvram_us" => {
                return "User key/value settings, separate from files and health records. Personal values are not read.";
            }
            "logbuf" => {
                return "NOR diagnostics, including an SRAM panic-log snapshot. Separate from runtime logs and crash memory.";
            }
            "runtimel" => {
                return "NAND runtime logs, separate from NOR panic logs and crash memory. Log contents are not read.";
            }
            "coredump" => {
                return "Dedicated crash memory, separate from runtime logs. Its contents may be private and are not read.";
            }
            _ => {}
        }
    }
    match p.name() {
        "res_f" => "Additional FAT volume. App storage statistics do not include this volume.",
        "res_g" | "big_data" | "reserved" => {
            "Reserved region. File usage and safe reuse are not established."
        }
        "res_d" => "Built-in watch face resources, separate from downloaded face files.",
        "res_b" => {
            "System resource archive. Contents depend on the firmware; this is not writable app storage."
        }
        "font" => "Font resources. Other UI fonts may be stored in separate resource partitions.",
        "res_a" => "UI styles, graphics, language strings and display fonts.",
        "res_e" => "Exercise guidance animations, separate from installed watch faces.",
        "udisk" => "Writable app and file volume. Free space is measured live on /NAND:.",
        "fw0_temp" => "Temporary update staging. This capacity is not available for app files.",
        "dstorage" => "Stock device records. This app does not inspect personal history.",
        "runtimel" | "logbuf" | "coredump" => {
            "Diagnostic reservation. This app does not read log or crash contents."
        }
        "fw0_para" | "fw1_para" => {
            "Partition-table reservation. Offsets refer to this device, not to a filesystem path."
        }
        "fw0_boot" | "fw1_boot" | "fw0_rec" => {
            "Boot or recovery reservation. Its capacity does not establish a recovery procedure."
        }
        "nvram_fa" | "nvram_us" => {
            "Persistent settings reservation. Personal values are not inspected."
        }
        _ => "Reserved capacity does not report how many bytes are in use.",
    }
}

pub const NAND_MAIN: u32 = 128 * 1048576;
pub const NAND_LOGICAL: u32 = 123 * 1048576;
pub const NOR_MAIN: u32 = 4 * 1048576;
pub const FTL_MANAGEMENT: u32 = 5 * 1048576;
pub const LOGICAL_TAIL: u32 = 11010048;
const VERIFIED_LAYOUT: &[(u8, u8, u32, u32)] = &[
    (0, 1, 0x00000000, 4096),
    (0, 2, 0x00001000, 4096),
    (0, 1, 0x00002000, 4096),
    (0, 2, 0x00003000, 4096),
    (0, 3, 0x00004000, 131072),
    (0, 4, 0x00024000, 3452928),
    (0, 248, 0x0036f000, 409600),
    (0, 5, 0x003d3000, 65536),
    (0, 6, 0x003e3000, 4096),
    (0, 7, 0x003e4000, 8192),
    (0, 8, 0x003e6000, 8192),
    (0, 251, 0x003e8000, 16384),
    (2, 249, 0x00480000, 2097152),
    (0, 253, 0x003ec000, 81920),
    (2, 10, 0x01280000, 10485760),
    (2, 12, 0x00680000, 12582912),
    (2, 11, 0x01c80000, 8388608),
    (2, 14, 0x02480000, 67108864),
    (2, 20, 0x00380000, 1048576),
    (2, 254, 0x00000000, 3670016),
    (2, 250, 0x06480000, 2097152),
    (2, 40, 0x06680000, 10485760),
];
pub fn reference_layout(parts: &[Partition]) -> bool {
    parts.len() == VERIFIED_LAYOUT.len()
        && VERIFIED_LAYOUT
            .iter()
            .all(|&(device, id, offset, allocated)| {
                parts
                    .iter()
                    .filter(|p| {
                        p.device == device
                            && p.file_id == id
                            && p.offset == offset
                            && p.allocated == allocated
                    })
                    .count()
                    == 1
            })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapacityReference {
    pub main: u32,
    pub logical: u32,
    pub management: u32,
    pub tail: u32,
}

const WP3_LAYOUT: &[(u8, u8, u32, u32)] = &[
    (2, 254, 0x00000000, 3670016),
    (2, 20, 0x00380000, 1048576),
    (2, 249, 0x00480000, 2097152),
    (2, 12, 0x00680000, 7340032),
    (2, 13, 0x00d80000, 19922944),
    (2, 10, 0x02080000, 16777216),
    (2, 11, 0x03080000, 1048576),
    (2, 14, 0x03180000, 48234496),
    (2, 15, 0x05f80000, 114819072),
    (2, 16, 0x0cd00000, 6291456),
    (2, 250, 0x0d300000, 2097152),
    (2, 248, 0x0d500000, 2097152),
    (2, 40, 0x0d700000, 32505856),
    (0, 1, 0x00000000, 4096),
    (0, 2, 0x00001000, 4096),
    (0, 1, 0x00002000, 4096),
    (0, 2, 0x00003000, 4096),
    (0, 3, 0x00004000, 131072),
    (0, 4, 0x00024000, 3452928),
    (0, 248, 0x0036f000, 409600),
    (0, 5, 0x003d3000, 65536),
    (0, 6, 0x003e3000, 4096),
    (0, 7, 0x003e4000, 8192),
    (0, 8, 0x003e6000, 8192),
    (0, 251, 0x003e8000, 16384),
    (0, 253, 0x003ec000, 81920),
];

pub fn capacity_reference(parts: &[Partition]) -> Option<CapacityReference> {
    if reference_layout(parts) {
        return Some(CapacityReference {
            main: NAND_MAIN,
            logical: NAND_LOGICAL,
            management: FTL_MANAGEMENT,
            tail: LOGICAL_TAIL,
        });
    }
    if parts.len() != WP3_LAYOUT.len() || !(0..16).all(|device| total(parts, device).is_some()) {
        return None;
    }
    if !WP3_LAYOUT.iter().all(|&(device, id, offset, allocated)| {
        parts
            .iter()
            .filter(|p| {
                p.device == device
                    && p.file_id == id
                    && p.offset == offset
                    && p.allocated == allocated
            })
            .count()
            == 1
    }) {
        return None;
    }
    Some(CapacityReference {
        main: 256 * 1048576,
        logical: 246 * 1048576,
        management: 10 * 1048576,
        tail: 0,
    })
}

#[cfg(test)]
pub fn wp3_test_layout() -> [Partition; 26] {
    let mut parts = [Partition::default(); 26];
    let names: [&[u8]; 26] = [
        b"fw0_temp",
        b"sdfs_k",
        b"dstorage",
        b"font",
        b"res_d",
        b"res_a",
        b"res_b",
        b"res_e",
        b"res_f",
        b"res_g",
        b"runtimel",
        b"big_data",
        b"udisk",
        b"fw0_boot",
        b"fw0_para",
        b"fw1_boot",
        b"fw1_para",
        b"fw0_rec",
        b"fw0_sys",
        b"reserved",
        b"fw0_sdfs",
        b"nvram_fa",
        b"nvram_fa",
        b"nvram_us",
        b"logbuf",
        b"coredump",
    ];
    for ((p, &(device, file_id, offset, allocated)), name) in
        parts.iter_mut().zip(WP3_LAYOUT).zip(names)
    {
        *p = Partition {
            device,
            file_id,
            offset,
            allocated,
            ..Default::default()
        };
        p.name[..name.len()].copy_from_slice(name);
    }
    parts
}

pub fn valid_filesystem(f: &Filesystem) -> bool {
    f.total > 0
        && f.allocation_unit.is_power_of_two()
        && f.total % f.allocation_unit == 0
        && f.free % f.allocation_unit == 0
        && other(f).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verified_reference_requires_exact_device_layout() {
        let mut parts: [Partition; 22] = [Partition::default(); 22];
        for (p, &(device, file_id, offset, allocated)) in parts.iter_mut().zip(VERIFIED_LAYOUT) {
            *p = Partition {
                device,
                file_id,
                offset,
                allocated,
                ..Default::default()
            };
        }
        assert!(reference_layout(&parts));
        assert_eq!(total(&parts, 2), Some(1125 * 1048576 / 10));
        assert_eq!(total(&parts, 0), Some(NOR_MAIN));
        assert_eq!(NAND_LOGICAL - total(&parts, 2).unwrap(), LOGICAL_TAIL);
        assert_eq!(NAND_MAIN - NAND_LOGICAL, FTL_MANAGEMENT);
        parts[0].allocated += 1;
        assert!(!reference_layout(&parts));
    }
    #[test]
    fn invalid_live_counters_are_not_presented_as_usage() {
        assert!(!valid_filesystem(&Filesystem::default()));
        assert!(!valid_filesystem(&Filesystem {
            total: 1024,
            free: 2048,
            allocation_unit: 1024,
            ..Default::default()
        }));
        assert!(valid_filesystem(&Filesystem {
            total: 10240,
            free: 8192,
            apps: 1024,
            allocation_unit: 1024,
            ..Default::default()
        }));
    }
    #[test]
    fn units() {
        assert_eq!(Text::bytes(1048576).as_str(), "1 MiB");
        assert_eq!(Text::bytes(0).as_str(), "0 B");
    }
    #[test]
    fn never_double_counts_overlaps() {
        let a = Partition {
            device: 2,
            offset: 0,
            allocated: 100,
            ..Default::default()
        };
        assert_eq!(total(&[a, a], 2), None);
        assert_eq!(total(&[a, Partition { offset: 100, ..a }], 2), Some(200));
    }
    #[test]
    fn inconsistent_live_snapshot_is_unknown() {
        assert_eq!(
            other(&Filesystem {
                total: 10,
                free: 11,
                ..Default::default()
            }),
            None
        );
    }
    #[test]
    fn bar_is_bounded() {
        assert_eq!(percent(u32::MAX, u32::MAX), 100);
        assert_eq!(percent(3, 0), 0);
    }
    #[test]
    fn segments_cover_exact_width() {
        assert_eq!(widths(&[1, 1, 1], 370).iter().sum::<u32>(), 370);
        assert_eq!(widths(&[0, 0], 370), [0; 5]);
    }
    #[test]
    fn fixed_controls_fit_the_round_safe_area() {
        for r in [
            TITLE,
            MAP,
            BOTTOM,
            Rect::new(123, 376, 104, 52),
            Rect::new(239, 376, 104, 52),
            Rect::new(63, 332, 340, 34),
            Rect::new(68, 136, 330, 86),
            Rect::new(68, 234, 330, 86),
        ] {
            assert!(r.in_round_screen(8), "{r:?}");
        }
    }
    #[test]
    fn treemap_covers_area_without_overlaps() {
        for values in [
            [17982, 0, 49944, 6802],
            [0, 0, 0, 1],
            [1, 1, 1, 1],
            [u32::MAX, 1, 3, 0],
        ] {
            let rects = treemap(values, MAP);
            assert_eq!(
                rects
                    .iter()
                    .map(|r| i32::from(r.w) * i32::from(r.h))
                    .sum::<i32>(),
                i32::from(MAP.w) * i32::from(MAP.h)
            );
            for (i, a) in rects.iter().enumerate().filter(|(_, r)| r.w > 0 && r.h > 0) {
                assert!(
                    a.x >= MAP.x
                        && a.y >= MAP.y
                        && a.x + a.w <= MAP.x + MAP.w
                        && a.y + a.h <= MAP.y + MAP.h
                );
                for b in &rects[..i] {
                    assert!(
                        b.w == 0
                            || b.h == 0
                            || a.x >= b.x + b.w
                            || b.x >= a.x + a.w
                            || a.y >= b.y + b.h
                            || b.y >= a.y + a.h
                    );
                }
            }
        }
        assert_eq!(treemap([0; 4], MAP), [Rect::default(); 4]);
    }
}

/// Nominal integer glyph advances from the extracted WP2 font48M (hash in design/VISUAL-REVISION.md).
/// Used for the unit's position, not claimed to be a full kerning engine.
pub fn number_width(s: &str) -> i16 {
    const DIGITS: [i16; 10] = [31, 19, 29, 30, 31, 29, 30, 27, 30, 30];
    s.bytes()
        .map(|b| match b {
            b'0'..=b'9' => DIGITS[(b - b'0') as usize],
            b'.' => 14,
            _ => 24,
        })
        .sum()
}

/// Visible-ink centering for the actual WP2 font32M. Native baseline measured at26px.
/// Nominal ASCII advances/bearings come from the extracted font, not string length.
pub fn button_label_position(text: &str, height: i16) -> (i16, i16) {
    const GLYPHS: [(i16, i16, i16, i16, i16); 95] = [
        (8, 0, 0, 0, 0),
        (9, 2, 0, 6, 24),
        (15, 3, 14, 10, 10),
        (20, 0, 0, 20, 24),
        (20, 1, -3, 19, 31),
        (31, 3, 0, 26, 24),
        (20, 1, 0, 20, 24),
        (10, 3, 14, 4, 10),
        (11, 3, -4, 8, 30),
        (11, 1, -4, 8, 30),
        (16, 2, 10, 13, 14),
        (21, 2, 2, 17, 16),
        (9, 1, -6, 7, 10),
        (14, 2, 8, 11, 4),
        (9, 2, 0, 6, 5),
        (11, 0, -4, 12, 29),
        (20, 1, 0, 18, 24),
        (13, 1, 0, 10, 24),
        (19, 2, 0, 16, 24),
        (20, 1, 0, 18, 24),
        (21, 1, 0, 19, 24),
        (19, 2, 0, 17, 24),
        (20, 1, 0, 18, 24),
        (18, 1, 0, 16, 24),
        (20, 1, 0, 18, 24),
        (20, 1, 0, 18, 24),
        (9, 2, 0, 6, 17),
        (10, 1, -6, 7, 23),
        (21, 2, 0, 16, 19),
        (21, 3, 4, 15, 11),
        (21, 3, 0, 16, 19),
        (16, 1, 0, 15, 24),
        (31, 1, -7, 29, 30),
        (22, 0, 0, 22, 24),
        (21, 2, 0, 18, 24),
        (23, 1, 0, 21, 24),
        (23, 2, 0, 20, 24),
        (19, 2, 0, 16, 24),
        (18, 2, 0, 16, 24),
        (23, 1, 0, 22, 24),
        (23, 2, 0, 20, 24),
        (8, 2, 0, 5, 24),
        (18, 1, 0, 15, 24),
        (22, 2, 0, 20, 24),
        (18, 2, 0, 15, 24),
        (29, 2, 0, 25, 24),
        (24, 2, 0, 20, 24),
        (24, 1, 0, 22, 24),
        (20, 2, 0, 17, 24),
        (24, 1, -2, 22, 26),
        (20, 2, 0, 18, 24),
        (20, 1, 0, 19, 24),
        (20, 1, 0, 19, 24),
        (23, 2, 0, 20, 24),
        (22, 0, 0, 22, 24),
        (32, 0, 0, 32, 24),
        (22, 0, 0, 22, 24),
        (22, 0, 0, 22, 24),
        (20, 1, 0, 18, 24),
        (11, 3, -4, 7, 30),
        (11, 0, -4, 12, 29),
        (11, 1, -4, 8, 30),
        (15, 1, 13, 14, 10),
        (14, 0, -3, 15, 3),
        (10, 2, 20, 7, 5),
        (18, 1, 0, 15, 18),
        (19, 2, 0, 17, 24),
        (18, 1, 0, 17, 18),
        (19, 1, 0, 17, 24),
        (18, 1, 0, 17, 18),
        (12, 0, 0, 12, 25),
        (19, 1, -7, 17, 25),
        (19, 2, 0, 15, 24),
        (8, 1, 0, 6, 25),
        (8, -1, -7, 8, 32),
        (17, 2, 0, 16, 24),
        (8, 2, 0, 4, 24),
        (28, 2, 0, 25, 18),
        (19, 2, 0, 15, 18),
        (19, 1, 0, 17, 18),
        (19, 2, -7, 17, 25),
        (19, 1, -7, 17, 25),
        (12, 2, 0, 10, 18),
        (17, 1, 0, 15, 18),
        (10, 0, 0, 11, 22),
        (19, 2, 0, 15, 18),
        (18, 0, 0, 18, 18),
        (26, 0, 0, 26, 18),
        (17, 0, 0, 17, 18),
        (18, 0, -7, 18, 25),
        (17, 1, 0, 15, 18),
        (14, 2, -4, 11, 30),
        (11, 3, -8, 5, 39),
        (14, 1, -4, 11, 30),
        (21, 2, 6, 17, 7),
    ];
    let (mut pen, mut left, mut right, mut top, mut bottom) =
        (0i16, i16::MAX, i16::MIN, i16::MAX, i16::MIN);
    for c in text.bytes() {
        if !(32..127).contains(&c) {
            continue;
        }
        let (a, x, y, w, h) = GLYPHS[(c - 32) as usize];
        if w > 0 && h > 0 {
            left = left.min(pen + x);
            right = right.max(pen + x + w);
            top = top.min(-y - h);
            bottom = bottom.max(-y);
        }
        pen += a;
    }
    if left == i16::MAX {
        return (0, (height - 32) / 2);
    }
    (
        (pen - left - right) / 2,
        (height - (bottom - top)) / 2 - (26 + top),
    )
}

/// Each overview band covers one third of this same filesystem, not a separate chip.
pub fn band_used(used: u32, total: u32, index: u8) -> u32 {
    if total == 0 || index >= 3 {
        return 0;
    }
    ((u64::from(used.min(total)) * 3).saturating_sub(u64::from(index) * u64::from(total)))
        .min(u64::from(total)) as u32
}
#[cfg(test)]
mod visual_tests {
    use super::*;
    #[test]
    fn storage_bands_preserve_usage() {
        for total in [1, 3, 1000, 10223616, u32::MAX] {
            for used in [0, total / 100, total / 3, total / 2, total - 1, total] {
                let sum: u64 = (0..3).map(|i| u64::from(band_used(used, total, i))).sum();
                assert_eq!(sum, u64::from(used) * 3);
            }
        }
        assert_eq!(band_used(200, 100, 0), 100);
        assert_eq!(band_used(1, 0, 0), 0);
        assert_eq!(band_used(100, 100, 3), 0);
    }
    #[test]
    fn action_text_uses_visible_ink() {
        assert_eq!(button_label_position("Back", 72), (-1, 22));
        assert_eq!(button_label_position("Refresh", 72), (0, 22));
    }
}

/// Nominal advances for the compact24M legend labels.
pub fn legend_width(s: &str) -> i16 {
    match s {
        "Apps" => 57,
        "Faces" => 66,
        "Loader" => 77,
        "Other" => 63,
        "Free" => 51,
        "Used" => 57,
        _ => 100,
    }
}

#[cfg(test)]
mod wp3_tests {
    use super::*;
    #[test]
    fn wp3_reference_requires_the_complete_nonoverlapping_layout() {
        let mut parts = wp3_test_layout();
        let r = capacity_reference(&parts).unwrap();
        assert_eq!(r.logical, total(&parts, 2).unwrap());
        assert_eq!(r.main - r.logical, r.management);
        assert_eq!(r.tail, 0);
        assert_eq!(total(&parts, 0), Some(NOR_MAIN));
        for p in &parts {
            assert!(!p.name().is_empty());
            assert!(description(p, true).len() <= 128);
        }
        parts.reverse();
        assert!(capacity_reference(&parts).is_some());
        parts[0].allocated += 1;
        assert!(capacity_reference(&parts).is_none());
        assert!(capacity_reference(&parts[..25]).is_none());
    }
    #[test]
    fn wp3_live_volume_usage_is_not_combined_with_res_f() {
        let f = Filesystem {
            total: 32243712,
            free: 28 * 1048576,
            allocation_unit: 2048,
            ..Default::default()
        };
        assert!(valid_filesystem(&f));
        assert_eq!(other(&f), Some(11 * 1048576 / 4));
    }
}

#[derive(Clone, Copy)]
pub struct RecordArea {
    pub name: &'static str,
    pub offset: u32,
    pub bytes: u32,
    pub stride: u32,
    pub slots: u32,
    pub object_bytes: u32,
}

const WP3_RECORD_AREAS: [RecordArea; 15] = [
    RecordArea {
        name: "Config group 0",
        offset: 0x0,
        bytes: 32768,
        stride: 16384,
        slots: 2,
        object_bytes: 15920,
    },
    RecordArea {
        name: "Config group 1",
        offset: 0x8000,
        bytes: 24576,
        stride: 12288,
        slots: 2,
        object_bytes: 9264,
    },
    RecordArea {
        name: "Config group 2",
        offset: 0xe000,
        bytes: 8192,
        stride: 4096,
        slots: 2,
        object_bytes: 2544,
    },
    RecordArea {
        name: "Heart rate",
        offset: 0x10000,
        bytes: 143360,
        stride: 4096,
        slots: 35,
        object_bytes: 2328,
    },
    RecordArea {
        name: "Blood oxygen",
        offset: 0x33000,
        bytes: 16384,
        stride: 2048,
        slots: 8,
        object_bytes: 408,
    },
    RecordArea {
        name: "Steps",
        offset: 0x37000,
        bytes: 16384,
        stride: 2048,
        slots: 8,
        object_bytes: 792,
    },
    RecordArea {
        name: "Sleep",
        offset: 0x3b000,
        bytes: 28672,
        stride: 2048,
        slots: 14,
        object_bytes: 848,
    },
    RecordArea {
        name: "Motion",
        offset: 0x42000,
        bytes: 65536,
        stride: 4096,
        slots: 16,
        object_bytes: 232,
    },
    RecordArea {
        name: "Exercise heart rate",
        offset: 0x52000,
        bytes: 249856,
        stride: 2048,
        slots: 122,
        object_bytes: 2024,
    },
    RecordArea {
        name: "GPS",
        offset: 0x8f000,
        bytes: 372736,
        stride: 2048,
        slots: 182,
        object_bytes: 2024,
    },
    RecordArea {
        name: "Stress",
        offset: 0xea000,
        bytes: 16384,
        stride: 2048,
        slots: 8,
        object_bytes: 408,
    },
    RecordArea {
        name: "Step changes",
        offset: 0xee000,
        bytes: 16384,
        stride: 2048,
        slots: 8,
        object_bytes: 792,
    },
    RecordArea {
        name: "Schedules",
        offset: 0xf2000,
        bytes: 860160,
        stride: 2048,
        slots: 420,
        object_bytes: 1072,
    },
    RecordArea {
        name: "Tracking",
        offset: 0x1c4000,
        bytes: 65536,
        stride: 4096,
        slots: 16,
        object_bytes: 2424,
    },
    RecordArea {
        name: "AI coach courses",
        offset: 0x1d4000,
        bytes: 49152,
        stride: 512,
        slots: 96,
        object_bytes: 224,
    },
];

pub fn wp3_reference(parts: &[Partition]) -> bool {
    capacity_reference(parts).is_some_and(|r| r.main == 256 * 1048576)
}

pub fn record_areas(parts: &[Partition], p: &Partition) -> &'static [RecordArea] {
    if wp3_reference(parts)
        && p.device == 2
        && p.file_id == 249
        && p.name() == "dstorage"
        && p.offset == 0x480000
        && p.allocated == 0x200000
    {
        &WP3_RECORD_AREAS
    } else {
        &[]
    }
}

#[cfg(test)]
mod findings_tests {
    use super::*;
    #[test]
    fn record_slots_are_reference_capacity_not_live_usage() {
        let parts = wp3_test_layout();
        let areas = record_areas(&parts, &parts[2]);
        assert_eq!(areas.len(), 15);
        let mut end = 0;
        for area in areas {
            assert_eq!(area.offset, end);
            assert_eq!(area.bytes, area.stride * area.slots);
            assert!(area.object_bytes <= area.stride);
            end += area.bytes;
        }
        assert_eq!(end, 0x1e0000);
        assert_eq!(parts[2].allocated - end, 0x20000);
        assert_eq!(areas[7].name, "Motion");
        assert_eq!(areas[14].name, "AI coach courses");
        assert!(record_areas(&parts, &parts[8]).is_empty());
        let mut changed = parts;
        changed[2].allocated += 1;
        assert!(!wp3_reference(&changed));
        assert!(record_areas(&changed, &changed[2]).is_empty());
    }
    #[test]
    fn wp3_roles_require_model_context_and_keep_mounts_separate() {
        let parts = wp3_test_layout();
        assert_eq!(purpose(&parts[8], true), "Voice recordings");
        assert_eq!(purpose(&parts[8], false), "Additional volume");
        assert!(description(&parts[8], true).contains("/NAND2:"));
        assert!(description(&parts[8], true).contains("not measured"));
        assert_eq!(purpose(&parts[21], true), "Factory config");
        assert_eq!(purpose(&parts[22], true), "Factory writable");
        assert_eq!(purpose(&parts[23], true), "User settings");
        assert_ne!(purpose(&parts[24], true), purpose(&parts[10], true));
    }
}
