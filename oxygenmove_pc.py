"""PC receiver for oxygenmove (.wp2app).

Connects directly to the CMF Watch 3 Pro over BLE (via wp2apps channel K)
and translates oxygenmove packets (M=move, C=click, S=scroll) into Windows
mouse input. Also supports --udp <port> for forwarding from an Android phone.
"""
import argparse
import asyncio
import ctypes
import socket
import struct
import sys
from pathlib import Path

SDK_SRC = Path(__file__).resolve().parent / "refs" / "cmf-watch-sdk" / "src"
if SDK_SRC.exists():
    sys.path.insert(0, str(SDK_SRC))


# --- Windows SendInput mouse driver (zero external deps) ---
INPUT_MOUSE = 0
MOUSEEVENTF_MOVE = 0x0001
MOUSEEVENTF_LEFTDOWN = 0x0002
MOUSEEVENTF_LEFTUP = 0x0004
MOUSEEVENTF_RIGHTDOWN = 0x0008
MOUSEEVENTF_RIGHTUP = 0x0010
MOUSEEVENTF_MIDDLEDOWN = 0x0020
MOUSEEVENTF_MIDDLEUP = 0x0040
MOUSEEVENTF_WHEEL = 0x0800
WHEEL_DELTA = 120


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", ctypes.c_long),
        ("dy", ctypes.c_long),
        ("mouseData", ctypes.c_ulong),
        ("dwFlags", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("dwExtraInfo", ctypes.POINTER(ctypes.c_ulong)),
    ]


class _INPUT_UNION(ctypes.Union):
    _fields_ = [("mi", MOUSEINPUT)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", ctypes.c_ulong), ("union", _INPUT_UNION)]


def _send_mouse(dx: int = 0, dy: int = 0, data: int = 0, flags: int = 0) -> None:
    if sys.platform != "win32":
        return
    inp = INPUT(
        type=INPUT_MOUSE,
        union=_INPUT_UNION(
            mi=MOUSEINPUT(
                dx=dx,
                dy=dy,
                mouseData=ctypes.c_ulong(data).value,
                dwFlags=flags,
                time=0,
                dwExtraInfo=None,
            )
        ),
    )
    ctypes.windll.user32.SendInput(1, ctypes.byref(inp), ctypes.sizeof(INPUT))


class SmoothCursor:
    """Interpolates 5 Hz watch gyro batches into smooth ~120 Hz cursor motion."""

    def __init__(self, step_hz: float = 120.0, horizon_s: float = 0.16) -> None:
        self.dt = 1.0 / step_hz
        self.steps = max(1, int(horizon_s * step_hz))
        self.rem_x = 0.0
        self.rem_y = 0.0
        self.acc_x = 0.0
        self.acc_y = 0.0

    def add_delta(self, dx: int, dy: int) -> None:
        self.rem_x += dx
        self.rem_y += dy

    async def run(self) -> None:
        while True:
            await asyncio.sleep(self.dt)
            if abs(self.rem_x) < 0.01 and abs(self.rem_y) < 0.01:
                self.rem_x = 0.0
                self.rem_y = 0.0
                continue
            step_x = self.rem_x / self.steps
            step_y = self.rem_y / self.steps
            # Snap tiny tails so cursor finishes cleanly
            if abs(self.rem_x) < 0.5:
                step_x = self.rem_x
            if abs(self.rem_y) < 0.5:
                step_y = self.rem_y
            self.rem_x -= step_x
            self.rem_y -= step_y
            self.acc_x += step_x
            self.acc_y += step_y
            ix = int(self.acc_x)
            iy = int(self.acc_y)
            if ix or iy:
                self.acc_x -= ix
                self.acc_y -= iy
                _send_mouse(dx=ix, dy=iy, flags=MOUSEEVENTF_MOVE)


def handle_packet(data: bytes, cursor: SmoothCursor | None = None) -> None:
    if not data:
        return
    kind = data[0:1]
    if kind == b"M" and len(data) >= 5:
        dx, dy = struct.unpack_from("<hh", data, 1)
        if dx or dy:
            if cursor is not None:
                cursor.add_delta(dx, dy)
            else:
                _send_mouse(dx=dx, dy=dy, flags=MOUSEEVENTF_MOVE)
    elif kind == b"C" and len(data) >= 3:
        btn = data[1]
        if btn == 1:
            _send_mouse(flags=MOUSEEVENTF_LEFTDOWN)
            _send_mouse(flags=MOUSEEVENTF_LEFTUP)
        elif btn == 2:
            _send_mouse(flags=MOUSEEVENTF_RIGHTDOWN)
            _send_mouse(flags=MOUSEEVENTF_RIGHTUP)
        elif btn == 3:
            _send_mouse(flags=MOUSEEVENTF_MIDDLEDOWN)
            _send_mouse(flags=MOUSEEVENTF_MIDDLEUP)
    elif kind == b"S" and len(data) >= 3:
        (delta,) = struct.unpack_from("<h", data, 1)
        if delta:
            _send_mouse(data=delta * WHEEL_DELTA, flags=MOUSEEVENTF_WHEEL)


async def pick_watch() -> str:
    from bleak import BleakScanner
    from wp2apps import blegatt

    while True:
        print("Scanning for CMF Watch (6s)...")
        devices = await blegatt.scan(timeout=6.0)
        if not devices:
            print("No 'CMF' watch found in quick scan. Showing nearby named BLE devices...")
            found = await BleakScanner.discover(timeout=5.0, return_adv=True)
            devices = [
                (d.name or adv.local_name or "Unknown", adv.rssi, d.address)
                for d, adv in found.values()
                if (d.name or adv.local_name)
            ]
            devices.sort(key=lambda item: item[1] if item[1] is not None else -999, reverse=True)
        else:
            devices.sort(key=lambda item: item[1] if item[1] is not None else -999, reverse=True)

        if not devices:
            choice = input("No BLE devices found. Press [Enter] to rescan or 'q' to quit: ").strip().lower()
            if choice == "q":
                raise SystemExit(0)
            continue

        print("\nFound watches / BLE devices:")
        for idx, (name, rssi, addr) in enumerate(devices, start=1):
            rssi_str = f"{rssi} dBm" if rssi is not None else "? dBm"
            print(f"  [{idx}] {name}  ({addr})  RSSI: {rssi_str}")

        raw = input("\nSelect number to connect [1], 'r' to rescan, or 'q' to quit: ").strip().lower()
        if raw == "q":
            raise SystemExit(0)
        if raw == "r":
            continue
        if raw == "":
            return devices[0][2]
        if raw.isdigit() and 1 <= int(raw) <= len(devices):
            return devices[int(raw) - 1][2]
        print("Invalid selection, try again.\n")


async def run_ble(address: str | None) -> None:
    from wp2apps import channel

    if not address:
        address = await pick_watch()

    cursor = SmoothCursor()
    smoother = asyncio.create_task(cursor.run())
    print(f"Connecting to {address} (open oxygenmove on your watch)...")
    try:
        async with channel.Channel(address=address, channel_key=True, poll=0.02) as host:
            print("oxygenmove PC receiver active (120 Hz smoothing)! Press Ctrl+C to stop.")
            while True:
                msg = await host.recv()
                handle_packet(msg.data, cursor)
    finally:
        smoother.cancel()


def run_udp(port: int) -> None:
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("0.0.0.0", port))
    print(f"Listening for oxygenmove UDP packets on 0.0.0.0:{port}... (Ctrl+C to stop)")
    while True:
        data, _ = sock.recvfrom(128)
        handle_packet(data)


def main() -> None:
    parser = argparse.ArgumentParser(description="oxygenmouse PC Receiver")
    parser.add_argument("--address", help="Watch BLE MAC address or UUID (auto-scans if omitted)")
    parser.add_argument("--udp", type=int, help="Listen for forwarded UDP packets on this port instead of BLE")
    args = parser.parse_args()

    try:
        if args.udp:
            run_udp(args.udp)
        else:
            asyncio.run(run_ble(args.address))
    except KeyboardInterrupt:
        print("\nStopped.")


if __name__ == "__main__":
    main()
