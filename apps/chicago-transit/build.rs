//! Packs `data/*.csv` (written by `data/make.py`) into what the app searches: the L stations as Rust tables, and the
//! bus stops as a grid of 0.01-degree cells, 3 bytes a stop, in `bus.bin`. Layout of `bus.bin`, little endian:
//! `u16` start of each cell in stops, row by row (`ROWS * COLS + 1` of them), then the stops, 24 bits each: stop id
//! (15 bits) | latitude in the cell (5 bits, 1/32 of it: about 35 m) << 15 | longitude in the cell (4 bits, 1/16:
//! about 52 m) << 20. Close enough to tell which stop is nearest.

use std::{env, fmt::Write as _, fs, path::PathBuf};

/// A cell is 1000 of 1e-5 degrees: about 1.1 km north-south, 0.8 km east-west in Chicago.
const CELL: i32 = 1000;
const LINES: [&str; 8] = ["Red", "Blue", "Brn", "G", "Org", "P", "Pink", "Y"];

fn rows(name: &str) -> Vec<Vec<String>> {
    println!("cargo:rerun-if-changed=data/{name}");
    let text = fs::read_to_string(format!("data/{name}")).unwrap();
    text.lines().skip(1).filter(|l| !l.is_empty()).map(split).collect()
}

/// One CSV line: commas, and fields in double quotes that may hold commas.
fn split(line: &str) -> Vec<String> {
    let (mut out, mut field, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    out.push(field);
    out
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let stations = rows("l-stations.csv");
    let mut rs = String::new();
    writeln!(rs, "pub const STATIONS: [Station; {}] = [", stations.len()).unwrap();
    for s in &stations {
        let lines = s[4].split(' ').filter(|l| !l.is_empty()).fold(0u8, |m, l| {
            m | 1 << LINES.iter().position(|x| *x == l).unwrap_or_else(|| panic!("line {l}"))
        });
        let name = s[1].replace('\\', "").replace('"', "");
        writeln!(rs, "    Station {{ id: {}, name: \"{name}\", lat: {}, lon: {}, lines: {lines} }},", s[0], s[2], s[3]).unwrap();
    }
    writeln!(rs, "];").unwrap();
    let platforms = rows("l-platforms.csv");
    // "Austin (O'Hare-bound)": the part in brackets, each written once
    let direction = |p: &Vec<String>| p[2].rsplit_once('(').map_or("", |(_, d)| d.trim_end_matches(')')).to_string();
    let mut directions: Vec<String> = platforms.iter().map(direction).collect();
    directions.sort();
    directions.dedup();
    writeln!(rs, "/// Where a platform's trains go: \"Loop-bound\".").unwrap();
    writeln!(rs, "pub const DIRECTIONS: [&str; {}] = {:?};", directions.len(), directions).unwrap();
    writeln!(rs, "/// Each platform's id, its station's index in [`STATIONS`], its index in [`DIRECTIONS`].").unwrap();
    writeln!(rs, "pub const PLATFORMS: [(u16, u8, u8); {}] = [", platforms.len()).unwrap();
    for p in &platforms {
        let i = stations.iter().position(|s| s[0] == p[1]).unwrap();
        let d = directions.iter().position(|d| *d == direction(p)).unwrap();
        writeln!(rs, "    ({}, {i}, {d}),", p[0]).unwrap();
    }
    writeln!(rs, "];").unwrap();

    let stops: Vec<(u32, i32, i32)> =
        rows("bus-stops.csv").iter().map(|r| (r[0].parse().unwrap(), r[1].parse().unwrap(), r[2].parse().unwrap())).collect();
    let lat0 = stops.iter().map(|s| s.1).min().unwrap().div_euclid(CELL) * CELL;
    let lon0 = stops.iter().map(|s| s.2).min().unwrap().div_euclid(CELL) * CELL;
    let n_rows = (stops.iter().map(|s| s.1).max().unwrap() - lat0) / CELL + 1;
    let n_cols = (stops.iter().map(|s| s.2).max().unwrap() - lon0) / CELL + 1;
    let mut cells = vec![Vec::new(); (n_rows * n_cols) as usize];
    for &(id, lat, lon) in &stops {
        assert!(id < 1 << 15, "stop {id} needs more than 15 bits");
        let (r, c) = ((lat - lat0) / CELL, (lon - lon0) / CELL);
        let (dy, dx) = ((lat - lat0 - r * CELL) as u32 * 32 / CELL as u32, (lon - lon0 - c * CELL) as u32 * 16 / CELL as u32);
        cells[(r * n_cols + c) as usize].push(id | dy << 15 | dx << 20);
    }
    let mut bin = Vec::new();
    let mut at = 0u16;
    for cell in &cells {
        bin.extend_from_slice(&at.to_le_bytes());
        at += cell.len() as u16;
    }
    bin.extend_from_slice(&at.to_le_bytes());
    for s in cells.iter().flatten() {
        bin.extend_from_slice(&s.to_le_bytes()[..3]);
    }
    fs::write(out.join("bus.bin"), bin).unwrap();
    writeln!(rs, "pub const BUS_LAT0: i32 = {lat0};\npub const BUS_LON0: i32 = {lon0};").unwrap();
    writeln!(rs, "pub const BUS_ROWS: i32 = {n_rows};\npub const BUS_COLS: i32 = {n_cols};\npub const CELL: i32 = {CELL};").unwrap();
    fs::write(out.join("tables.rs"), rs).unwrap();
}
