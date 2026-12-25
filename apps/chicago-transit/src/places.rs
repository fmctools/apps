//! Where the L stations and the bus stops are, from the CTA's schedule data (`data/`, packed by `build.rs`), and the
//! ones nearest a position. Positions are in 1e-5 degrees, about a metre.

pub struct Station {
    /// Train Tracker's `mapid`: both directions.
    pub id: u16,
    pub name: &'static str,
    pub lat: i32,
    pub lon: i32,
    /// A bit per [`LINES`] entry.
    pub lines: u8,
}

include!(concat!(env!("OUT_DIR"), "/tables.rs"));
static BUS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bus.bin"));

/// An L line: Train Tracker's and the alerts' route code, its name, its color (RGB565).
pub struct Line {
    pub code: &'static str,
    pub name: &'static str,
    pub color: i32,
}

const fn rgb(c: u32) -> i32 {
    ((((c >> 19) & 0x1F) << 11) | (((c >> 10) & 0x3F) << 5) | ((c >> 3) & 0x1F)) as i32
}

pub const LINES: [Line; 8] = [
    Line { code: "Red", name: "Red Line", color: rgb(0xC60C30) },
    Line { code: "Blue", name: "Blue Line", color: rgb(0x00A1DE) },
    Line { code: "Brn", name: "Brown Line", color: rgb(0x62361B) },
    Line { code: "G", name: "Green Line", color: rgb(0x009B3A) },
    Line { code: "Org", name: "Orange Line", color: rgb(0xF9461C) },
    Line { code: "P", name: "Purple Line", color: rgb(0x522398) },
    Line { code: "Pink", name: "Pink Line", color: rgb(0xE27EA6) },
    Line { code: "Y", name: "Yellow Line", color: rgb(0xF9E300) },
];

/// A bus route's glyph: a light grey, so it shows on the row.
pub const BUS_COLOR: i32 = rgb(0xA7A9AC);

/// The line with this code, any case; Train Tracker also says "Brown", "Green", "Orange", "Purple" in places.
pub fn line(code: &str) -> Option<u8> {
    let eq = |a: &str| a.eq_ignore_ascii_case(code);
    LINES.iter().position(|l| eq(l.code) || eq(l.name) || l.name.split(' ').next().is_some_and(eq)).map(|i| i as u8)
}

pub fn station(id: u16) -> Option<&'static Station> {
    STATIONS.iter().find(|s| s.id == id)
}

/// The station of a station id or of one of its platforms.
pub fn station_of(id: u16) -> Option<&'static Station> {
    station(id).or_else(|| PLATFORMS.iter().find(|p| p.0 == id).map(|p| &STATIONS[p.1 as usize]))
}

/// Where a platform's trains go, "Loop-bound"; `None` for a station (both ways).
pub fn direction(id: u16) -> Option<&'static str> {
    PLATFORMS.iter().find(|p| p.0 == id).map(|p| DIRECTIONS[p.2 as usize])
}

/// Metres between two positions; flat earth is close enough across a city.
pub fn metres(lat: i32, lon: i32, lat2: i32, lon2: i32) -> u32 {
    // 1e-5 degrees: 111.3 cm north-south, 82.9 cm east-west at Chicago's 41.9 degrees north
    let dy = (lat2 - lat) as i64 * 1113;
    let dx = (lon2 - lon) as i64 * 829;
    isqrt((dy * dy + dx * dx) as u64) / 1000
}

/// The square root rounded down, two bits at a time: no 64-bit division, whose code would take about 900 bytes of
/// an image that is close to full. Under 2^64 the root fits a `u32`.
fn isqrt(n: u64) -> u32 {
    let (mut x, mut r) = (n, 0u64);
    let mut bit = 1u64 << 62;
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r as u32
}

/// The `n` nearest stations as (index in [`STATIONS`], metres), nearest first, filling `out`.
pub fn nearest_stations(lat: i32, lon: i32, out: &mut [(u8, u32)]) -> usize {
    let mut n = 0;
    for (i, s) in STATIONS.iter().enumerate() {
        insert(out, &mut n, (i as u8, metres(lat, lon, s.lat, s.lon)));
    }
    n
}

/// Keeps `out[..n]` sorted by distance with the nearest ones.
fn insert<T: Copy>(out: &mut [(T, u32)], n: &mut usize, v: (T, u32)) {
    let mut at = *n;
    while at > 0 && out[at - 1].1 > v.1 {
        at -= 1;
    }
    if at >= out.len() {
        return;
    }
    let end = (*n).min(out.len() - 1);
    for j in (at..end).rev() {
        out[j + 1] = out[j];
    }
    out[at] = v;
    *n = (*n + 1).min(out.len());
}

fn cell_start(cell: i32) -> usize {
    let o = cell as usize * 2;
    u16::from_le_bytes([BUS[o], BUS[o + 1]]) as usize
}

/// The bus stops of one cell: (stop id, lat, lon).
fn cell_stops(row: i32, col: i32) -> impl Iterator<Item = (u16, i32, i32)> {
    let ok = (0..BUS_ROWS).contains(&row) && (0..BUS_COLS).contains(&col);
    let cell = row * BUS_COLS + col;
    let (from, to) = if ok { (cell_start(cell), cell_start(cell + 1)) } else { (0, 0) };
    let base = (BUS_ROWS * BUS_COLS + 1) as usize * 2;
    (from..to).map(move |i| {
        let o = base + i * 3;
        let v = u32::from_le_bytes([BUS[o], BUS[o + 1], BUS[o + 2], 0]);
        let (dy, dx) = (((v >> 15) & 0x1F) as i32, ((v >> 20) & 0xF) as i32);
        // the middle of the stop's 1/32 by 1/16 of the cell
        let lat = BUS_LAT0 + row * CELL + (2 * dy + 1) * CELL / 64;
        let lon = BUS_LON0 + col * CELL + (2 * dx + 1) * CELL / 32;
        ((v & 0x7FFF) as u16, lat, lon)
    })
}

/// The bus stops nearest a position within `max_m` metres, as (stop id, metres), nearest first.
pub fn nearest_bus_stops(lat: i32, lon: i32, max_m: u32, out: &mut [(u16, u32)]) -> usize {
    let row = (lat - BUS_LAT0).div_euclid(CELL);
    let col = (lon - BUS_LON0).div_euclid(CELL);
    // the cells around: enough for 1.1 km north-south and 0.8 km east-west each way
    let mut n = 0;
    for r in row - 1..=row + 1 {
        for c in col - 1..=col + 1 {
            for (id, la, lo) in cell_stops(r, c) {
                let m = metres(lat, lon, la, lo);
                if m <= max_m {
                    insert(out, &mut n, (id, m));
                }
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus_stop_count() -> usize {
        cell_start(BUS_ROWS * BUS_COLS)
    }

    /// Where a bus stop is, if the table has it.
    fn bus_stop(id: u16) -> Option<(i32, i32)> {
        (0..BUS_ROWS).flat_map(|r| (0..BUS_COLS).map(move |c| (r, c))).find_map(|(r, c)| {
            cell_stops(r, c).find(|s| s.0 == id).map(|s| (s.1, s.2))
        })
    }

    #[test]
    fn tables_are_whole() {
        assert_eq!(STATIONS.len(), 144);
        assert_eq!(PLATFORMS.len(), 302);
        assert_eq!(bus_stop_count(), 10678);
        assert_eq!(station_of(30070).map(|s| s.name), Some("Southport")); // a platform
        assert_eq!(direction(30258), Some("Loop-bound"));
        assert_eq!(direction(41320), None);
        assert_eq!(station_of(40360).map(|s| s.name), Some("Southport"));
    }

    #[test]
    fn belmont_red_is_nearest_to_belmont_and_sheffield() {
        let (lat, lon) = (4193970, -8765341); // Belmont and Sheffield
        let mut out = [(0u8, 0u32); 2];
        assert_eq!(nearest_stations(lat, lon, &mut out), 2);
        let s = &STATIONS[out[0].0 as usize];
        assert_eq!(s.name, "Belmont");
        assert!(s.lines & 1 != 0 && out[0].1 < 150, "{} m", out[0].1);
        assert!(out[1].1 >= out[0].1);
    }

    #[test]
    fn bus_stops_come_back_where_the_data_put_them() {
        // stop 1 is the Jackson and Austin terminal: 41.87633, -87.77411
        let (lat, lon) = bus_stop(1).unwrap();
        assert!((lat - 4187633).abs() <= 16 && (lon - -8777411).abs() <= 32, "{lat} {lon}");
        let mut out = [(0u16, 0u32); 4];
        let n = nearest_bus_stops(4187633, -8777411, 500, &mut out);
        assert!(n >= 2);
        assert_eq!(out[0].0, 1);
        assert!(out[0].1 <= 35, "{} m", out[0].1);
        assert!(out[..n].windows(2).all(|w| w[0].1 <= w[1].1));
    }

    #[test]
    fn nowhere_near_chicago_has_no_bus_stops() {
        let mut out = [(0u16, 0u32); 4];
        assert_eq!(nearest_bus_stops(4071280, -7400600, 500, &mut out), 0); // New York
    }

    #[test]
    fn line_codes() {
        assert_eq!(line("Brn"), Some(2));
        assert_eq!(line("brown"), Some(2));
        assert_eq!(line("Pink Line"), Some(6));
        assert_eq!(line("22"), None);
        assert_eq!(LINES[0].color, 0xC066);
    }

    /// The root as Newton's method gives it, the way `metres` took it before.
    fn newton(n: u64) -> u64 {
        if n < 2 {
            return n;
        }
        let (mut x, mut y) = (n, n.div_ceil(2));
        while y < x {
            x = y;
            y = (x + n / x) / 2;
        }
        x
    }

    #[test]
    fn the_root_is_rounded_down() {
        let mut n = 1u64;
        while n < 1 << 63 {
            for v in [n - 1, n, n + 1, n * 3 / 2] {
                assert_eq!(u64::from(isqrt(v)), newton(v), "{v}");
            }
            n <<= 1;
        }
        for v in (0..100_000u64).chain((1..2000u64).map(|k| k * k)).chain((1..2000u64).map(|k| k * k - 1)) {
            assert_eq!(u64::from(isqrt(v)), newton(v), "{v}");
        }
        // every pair of stations, as `metres` gave it before
        for a in STATIONS {
            for b in STATIONS {
                let (dy, dx) = ((b.lat - a.lat) as i64 * 1113, (b.lon - a.lon) as i64 * 829);
                let before = (newton((dy * dy + dx * dx) as u64) / 1000) as u32;
                assert_eq!(metres(a.lat, a.lon, b.lat, b.lon), before);
            }
        }
    }
}
