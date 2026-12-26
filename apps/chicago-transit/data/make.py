"""Writes the stop tables the app is built from, out of the CTA's published schedule data.

  python3 data/make.py <GTFS stops.txt> <L stops JSON>

- GTFS: stops.txt from https://www.transitchicago.com/downloads/sch_data/google_transit.zip
- L stops: https://data.cityofchicago.org/resource/8pix-ypme.json?$limit=1000 (the city's "CTA - System
  Information - List of 'L' Stops": which lines stop at each platform)

Out, next to this file: bus-stops.csv (stop id, latitude and longitude in 1e-5 degrees), l-stations.csv (station
id, name, position, lines) and l-platforms.csv (platform id, station id, where it goes). build.rs packs them.
"""
import csv, json, re, sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).parent
# Train Tracker's route codes, in the order of the bits build.rs gives them
LINES = [("red", "Red"), ("blue", "Blue"), ("brn", "Brn"), ("g", "G"), ("o", "Org"), ("p", "P"), ("pnk", "Pink"), ("y", "Y")]


def e5(x):
    return round(float(x) * 100000)


def main(stops_txt, lstops_json):
    rows = list(csv.DictReader(open(stops_txt, encoding="utf-8-sig")))
    bus = sorted((int(r["stop_id"]), e5(r["stop_lat"]), e5(r["stop_lon"])) for r in rows
                 if int(r["stop_id"]) < 30000 and r["location_type"] in ("", "0"))
    with open(HERE / "bus-stops.csv", "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["stop", "lat_e5", "lon_e5"])
        w.writerows(bus)

    plat = json.load(open(lstops_json))
    stations = defaultdict(lambda: {"lat": [], "lon": [], "lines": set(), "name": None})
    platforms = []
    for p in plat:
        s = stations[int(p["map_id"])]
        s["name"] = p["station_name"]
        s["lat"].append(float(p["location"]["latitude"]))
        s["lon"].append(float(p["location"]["longitude"]))
        lines = {code for key, code in LINES if p.get(key)}
        if p.get("pexp"):
            lines.add("P")
        s["lines"] |= lines
        platforms.append((int(p["stop_id"]), int(p["map_id"]), p["stop_name"]))
    with open(HERE / "l-stations.csv", "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["station", "name", "lat_e5", "lon_e5", "lines"])
        for mid in sorted(stations):
            s = stations[mid]
            lines = " ".join(code for _, code in LINES if code in s["lines"])
            w.writerow([mid, s["name"], e5(sum(s["lat"]) / len(s["lat"])), e5(sum(s["lon"]) / len(s["lon"])), lines])
    with open(HERE / "l-platforms.csv", "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["platform", "station", "name"])
        w.writerows(sorted(platforms))
    print(len(bus), "bus stops,", len(stations), "stations,", len(platforms), "platforms")
    page()


def page():
    """Writes the stations and platforms into settings.html, between its data markers."""
    stations = [[int(r["station"]), r["name"], r["lines"]] for r in csv.DictReader(open(HERE / "l-stations.csv"))]
    platforms = []
    for r in csv.DictReader(open(HERE / "l-platforms.csv")):
        direction = re.search(r"\(([^)]*)\)\s*$", r["name"])
        platforms.append([int(r["platform"]), int(r["station"]), (direction[1] if direction else r["name"]).replace("-Bound", "-bound").replace("Terminal Arrival", "Terminal arrival")])
    data = ("  /* data */\n  const STATIONS = " + json.dumps(stations, separators=(",", ":"))
            + "\n  const PLATFORMS = " + json.dumps(platforms, separators=(",", ":")) + "\n  /* end data */")
    html = HERE.parent / "settings.html"
    text = html.read_text()
    start, end = text.index("  /* data */"), text.index("/* end data */") + len("/* end data */")
    html.write_text(text[:start] + data + text[end:])


if __name__ == "__main__":
    page() if sys.argv[1:] == ["page"] else main(*sys.argv[1:3])
