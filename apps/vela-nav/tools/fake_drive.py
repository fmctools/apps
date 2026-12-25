"""A drive for Vela Nav without a phone: plays Vela's side of the protocol (src/proto.rs) to the running app, in the
emulator (--hci-port) or on a watch (--address). A route north for 1 km, then right, through a city grid of streets;
the car moves at --speed km/h and a state goes out every second, as Vela sends it. Run with the SDK's environment:

    uv run --project .sdk/wp2-apps python apps/vela-nav/tools/fake_drive.py --hci-port 7000

Open Vela Nav on the watch first. Positions are metres east and north of the route's start, as on the wire."""
import argparse
import asyncio
import math
import struct
import time

from wp2apps.channel import Channel

F_ACTIVE, F_FIX, F_CLOCK24, F_SNAPSHOT = 1, 1 << 4, 1 << 5, 1 << 6
RIGHT, ARRIVE = 6, 13  # man::RIGHT, man::ARRIVE in src/proto.rs
CHUNK, LINE_MAX, BODY_MAX = 30, 30, 124


class Phone:
    def __init__(self, ch: Channel):
        self.ch, self.seq = ch, 0

    async def send(self, kind: str, body: bytes) -> None:
        await self.ch.send(b"n1" + kind.encode() + bytes([self.seq]) + body)
        self.seq = (self.seq + 1) & 0xFF

    async def route(self, rid: int, pts: list[tuple[int, int]]) -> None:
        scale = max(abs(v) for p in pts for v in p) // 32767 + 1
        await self.send("B", struct.pack("<BHB", rid, len(pts), scale))
        for start in range(0, len(pts), CHUNK):
            part = pts[start:start + CHUNK]
            body = struct.pack("<BHB", rid, start, len(part))
            for x, y in part:
                body += struct.pack("<hh", x // scale, y // scale)
            await self.send("R", body)
        await self.send("E", struct.pack("<BH", rid, len(pts)))

    async def roads(self, sid: int, origin: tuple[int, int], lines: list[tuple[bool, list[tuple[int, int]]]]) -> None:
        await self.send("G", struct.pack("<Bii", sid, *origin))
        body, points = bytes([sid]), 0
        for major, pts in lines:
            rec = struct.pack("<BB", len(pts), int(major))
            for x, y in pts:
                rec += struct.pack("<hh", x - origin[0], y - origin[1])
            if len(body) + len(rec) > BODY_MAX:
                await self.send("H", body)
                body = bytes([sid])
            body += rec
            points += len(pts)
        if len(body) > 1:
            await self.send("H", body)
        await self.send("J", struct.pack("<BHH", sid, len(lines), points))

    async def state(self, flags, maneuver, dist, left_m, left_s, x, y, course, progress, limit=50) -> None:
        await self.send("S", struct.pack("<BBHBHHHBiiHH", flags, maneuver, min(dist, 65535), 0, 0,
                                         min(left_m // 10, 65535), min(left_s, 65535), limit, x, y, course, progress))


def route_points() -> list[tuple[int, int]]:
    """North 1 000 m, then east 1 000 m. Vela thins the line it sends: a straight road is its two ends."""
    return [(0, 0), (0, 1000), (1000, 1000)]


def grid() -> list[tuple[bool, list[tuple[int, int]]]]:
    """40 streets 80 m apart around the route's corner, every fifth a major road: 1 200 points."""
    lines, centre = [], (400, 700)
    for i in range(20):
        off = -800 + i * 80
        along = [-800 + k * 1600 // 29 for k in range(30)]
        lines.append((i % 5 == 0, [(centre[0] + a, centre[1] + off) for a in along]))
        lines.append((i % 5 == 0, [(centre[0] + off, centre[1] + a) for a in along]))
    return lines


def along(pts, s: float):
    """Position, course (1/65536 turn from north) and next point index `s` metres along `pts`."""
    for i in range(1, len(pts)):
        (ax, ay), (bx, by) = pts[i - 1], pts[i]
        seg = math.hypot(bx - ax, by - ay)
        if s <= seg:
            t = s / seg
            course = int(math.atan2(bx - ax, by - ay) / (2 * math.pi) * 65536) & 0xFFFF
            return (round(ax + (bx - ax) * t), round(ay + (by - ay) * t)), course, i
        s -= seg
    return pts[-1], 0x4000, len(pts) - 1


async def drive(ch: Channel, speed_kmh: float, weave: float = 0.0) -> None:
    phone, pts = Phone(ch), route_points()
    total, corner = 2000.0, 1000.0
    speed = speed_kmh / 3.6

    async def snapshot(s: float) -> None:
        await phone.route(1, pts)
        await phone.roads(1, (400, 700), grid())
        await phone.send("T", "Grid Avenue".encode())
        await tick(s, F_SNAPSHOT)

    async def tick(s: float, extra: int = 0) -> None:
        (x, y), course, nxt = along(pts, s)
        if weave:  # the heading swings all the time, so the map never stops turning: for measuring frames
            course = int(course + weave / 360 * 65536 * math.sin(time.monotonic() * 0.8)) & 0xFFFF
        arrived = s >= total
        flags = F_ACTIVE | F_FIX | F_CLOCK24 | extra | (2 if arrived else 0)
        maneuver, dist = (RIGHT, int(corner - s)) if s < corner else (ARRIVE, int(total - s))
        left = int(max(total - s, 0))
        await phone.state(flags, maneuver, dist, left, int(left / speed), x, y, course, nxt)

    start = time.monotonic()
    await snapshot(0.0)
    while True:
        s = min((time.monotonic() - start) * speed, total)
        await tick(s)
        # the app asks for everything again (n1Q) after a gap or a resume
        try:
            msg = await ch.recv(timeout=1.0)
            if bytes(msg.data[:3]) == b"n1Q":
                await snapshot(s)
        except TimeoutError:
            pass
        if s >= total:
            start = time.monotonic()  # round again


async def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    where = ap.add_mutually_exclusive_group(required=True)
    where.add_argument("--hci-port", type=int, help="the emulator's netsimd H4 port")
    where.add_argument("--address", help="a watch's Bluetooth address")
    ap.add_argument("--speed", type=float, default=50.0, help="km/h")
    ap.add_argument("--weave", type=float, default=0.0, help="swing the heading by this many degrees, all the time")
    args = ap.parse_args()
    # the channel key, as Vela uses it: a stock bind opens the watch's "Paired" popup over the app
    async with Channel(address=args.address, hci_port=args.hci_port, channel_key=True) as ch:
        await drive(ch, args.speed, args.weave)


if __name__ == "__main__":
    asyncio.run(main())
