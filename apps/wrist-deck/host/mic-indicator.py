#!/usr/bin/env python3
"""Show a muted-microphone icon in the desktop bar while the default input is muted.

The indicator is a StatusNotifierItem (system tray icon).  It follows the default
PipeWire/PulseAudio source, @DEFAULT_AUDIO_SOURCE@, independent of how the mute was
toggled (Wrist Deck, a keyboard/Fn key, wpctl, a mixer, ...).  The icon is Active
(visible) while muted and Passive (hidden by a tray that ignores idle icons) while
unmuted.  Left-clicking the icon toggles the default source's mute state.

When the laptop's firmware reports Fn+F4 as KEY_WAKEUP followed by a plain F4
instead of KEY_MICMUTE (as on some ThinkPads), the helper also reads the
keyboard's evdev stream and toggles the default input on that chord.

Needs python3-dbus-next and wpctl (PipeWire).  Only one copy runs per session.
"""
from __future__ import annotations

import asyncio
import glob
import os
from pathlib import Path
import struct
import sys
import time

SNI_ID = "wrist-deck-mic"
TITLE = "Microphone muted"
WATCHER = "org.kde.StatusNotifierWatcher"
WATCHER_PATH = "/StatusNotifierWatcher"
ITEM_PATH = "/StatusNotifierItem"
ICON_NAME = "mic-off"
POLL_SECONDS = 0.4
EV_KEY = 1
KEY_F4 = 62
KEY_WAKEUP = 143
FN_CHORD_SECONDS = 1.0
INPUT_EVENT = struct.Struct("@llHHi")

MIC_OFF_SVG = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 22 22" width="22" height="22">
  <path fill="#ffffff" d="M11 2.6c-1.6 0-2.8 1.3-2.8 2.8v4.4c0 1.6 1.2 2.8 2.8 2.8s2.8-1.2 2.8-2.8V5.4c0-1.5-1.2-2.8-2.8-2.8z"/>
  <path fill="none" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M5.5 10.1v.7a5.5 5.5 0 0 0 11 0v-.7M11 16.3v2.9M8.1 19.2h5.8"/>
  <path fill="none" stroke="#ff5c5c" stroke-width="1.8" stroke-linecap="round" d="M3.2 3.2l15.6 15.6"/>
</svg>
"""


def data_home() -> Path:
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share")


def icon_dir() -> Path:
    return data_home() / "wrist-deck"


def icon_path() -> Path:
    return icon_dir() / f"{ICON_NAME}.svg"


def ensure_icon(path: Path | None = None) -> Path:
    """Install the tray icon if it is missing or differs; return its path."""
    target = Path(path) if path is not None else icon_path()
    target.parent.mkdir(parents=True, exist_ok=True)
    data = MIC_OFF_SVG.encode("utf-8")
    try:
        if target.read_bytes() == data:
            return target
    except OSError:
        pass
    temporary = target.with_name(f".{target.name}.{os.getpid()}.tmp")
    temporary.write_bytes(data)
    os.replace(temporary, target)
    return target


def parse_muted(output: str) -> bool:
    """Parse `wpctl get-volume @DEFAULT_AUDIO_SOURCE@` output."""
    return "[MUTED]" in output or "Mute: yes" in output


class FnMicChord:
    """Recognize Fn+F4 from the raw evdev stream.

    On some ThinkPads the firmware does not translate Fn+F4 into
    KEY_MICMUTE: the AT keyboard reports Fn as KEY_WAKEUP (and releases it
    when F4 goes down) followed by a plain F4.  Arm on the Fn press and
    toggle on an F4 press within a short window.
    """

    def __init__(self, window: float = FN_CHORD_SECONDS):
        self.window = window
        self.fn_down_at: float | None = None

    def feed(self, code: int, value: int, now: float) -> bool:
        if code == KEY_WAKEUP and value == 1:
            self.fn_down_at = now
            return False
        if code == KEY_F4 and value == 1:
            armed = (
                self.fn_down_at is not None
                and 0.0 <= now - self.fn_down_at <= self.window
            )
            if armed:
                self.fn_down_at = None
            return armed
        return False


def key_mask_has_fn_chord(mask: str) -> bool:
    """True when a sysfs capabilities/key bitmap includes Fn and F4."""
    words = mask.split()
    if not words:
        return False
    try:
        by_word = [int(word, 16) for word in words]
    except ValueError:
        return False
    word_bits = struct.calcsize("@L") * 8
    for bit in (KEY_WAKEUP, KEY_F4):
        word_index, offset = divmod(bit, word_bits)
        if word_index >= len(by_word):
            return False
        if not ((by_word[-1 - word_index] >> offset) & 1):
            return False
    return True


def fn_chord_device_paths() -> list[str]:
    """Return event devices whose key bitmap can emit KEY_WAKEUP + F4."""
    paths = []
    for entry in sorted(glob.glob("/sys/class/input/event*")):
        try:
            mask = Path(entry, "device", "capabilities", "key").read_text(encoding="ascii")
        except OSError:
            continue
        if key_mask_has_fn_chord(mask):
            paths.append(f"/dev/input/{Path(entry).name}")
    return paths


async def read_muted() -> bool:
    """Read the default input's current mute state (False if it cannot be read)."""
    try:
        process = await asyncio.create_subprocess_exec(
            "wpctl", "get-volume", "@DEFAULT_AUDIO_SOURCE@",
            stdin=asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.DEVNULL,
        )
        stdout, _ = await process.communicate()
    except (OSError, asyncio.SubprocessError):
        return False
    if process.returncode != 0:
        return False
    return parse_muted(stdout.decode("utf-8", "replace"))


def toggle_mute() -> None:
    """Left click on the tray icon toggles the default input's mute state."""
    import subprocess
    try:
        subprocess.Popen(
            ["wpctl", "set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except OSError:
        pass


async def watch_fn_mic_key() -> None:
    """Toggle the default input when Fn+F4 arrives as KEY_WAKEUP + KEY_F4."""
    loop = asyncio.get_running_loop()
    detector = FnMicChord()
    watched: dict[int, str] = {}

    def close_device(fd: int) -> None:
        watched.pop(fd, None)
        try:
            loop.remove_reader(fd)
        except Exception:
            pass
        try:
            os.close(fd)
        except OSError:
            pass

    def on_readable(fd: int) -> None:
        try:
            chunk = os.read(fd, INPUT_EVENT.size * 64)
        except BlockingIOError:
            return
        except OSError:
            close_device(fd)
            return
        if not chunk:
            close_device(fd)
            return
        for offset in range(0, len(chunk) - INPUT_EVENT.size + 1, INPUT_EVENT.size):
            _, _, event_type, code, value = INPUT_EVENT.unpack_from(chunk, offset)
            if event_type == EV_KEY and detector.feed(code, value, time.monotonic()):
                toggle_mute()

    def scan() -> None:
        for path in fn_chord_device_paths():
            if path in watched.values():
                continue
            try:
                fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
            except OSError:
                continue
            watched[fd] = path
            try:
                loop.add_reader(fd, on_readable, fd)
            except Exception:
                close_device(fd)

    try:
        while True:
            scan()
            await asyncio.sleep(5.0)
    finally:
        for fd in list(watched):
            close_device(fd)


def single_instance_lock():
    """Return an open locked file, or None when another copy already runs."""
    directory = Path(os.environ.get("XDG_RUNTIME_DIR") or "/tmp")
    path = directory / f"wrist-deck-mic-indicator-{os.getuid()}.lock"
    try:
        handle = open(path, "a+", encoding="ascii")
    except OSError:
        return None
    try:
        import fcntl
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except (ImportError, OSError):
        handle.close()
        return None
    try:
        handle.seek(0)
        handle.truncate()
        handle.write(str(os.getpid()))
        handle.flush()
    except OSError:
        pass
    return handle


async def run_indicator() -> int:
    try:
        from dbus_next import BusType, PropertyAccess
        from dbus_next.aio import MessageBus
        from dbus_next.service import ServiceInterface, dbus_property, method, signal
    except ImportError as error:
        print(f"wrist-deck-mic-indicator: needs python3-dbus-next: {error}", file=sys.stderr)
        return 1

    class StatusNotifierItem(ServiceInterface):
        def __init__(self, active: bool, directory: str):
            super().__init__("org.kde.StatusNotifierItem")
            self.active = active
            self.directory = directory

        @property
        def status(self) -> str:
            return "Active" if self.active else "Passive"

        @property
        def tooltip(self):
            if self.active:
                return ["", [], TITLE, "System microphone is muted"]
            return ["", [], "Microphone", "System microphone is not muted"]

        def set_muted(self, muted: bool) -> bool:
            if self.active == muted:
                return False
            self.active = muted
            self.NewStatus(self.status)
            if muted:
                self.NewIcon()
            self.emit_properties_changed({"Status": self.status, "ToolTip": self.tooltip})
            return True

        @dbus_property(access=PropertyAccess.READ)
        def Category(self) -> "s": return "ApplicationStatus"

        @dbus_property(access=PropertyAccess.READ)
        def Id(self) -> "s": return SNI_ID

        @dbus_property(access=PropertyAccess.READ)
        def Title(self) -> "s": return TITLE

        @dbus_property(access=PropertyAccess.READ)
        def Status(self) -> "s": return self.status

        @dbus_property(access=PropertyAccess.READ)
        def WindowId(self) -> "i": return 0

        @dbus_property(access=PropertyAccess.READ)
        def IconName(self) -> "s": return ICON_NAME

        @dbus_property(access=PropertyAccess.READ)
        def IconPixmap(self) -> "a(iiay)": return []

        @dbus_property(access=PropertyAccess.READ)
        def IconThemePath(self) -> "s": return self.directory

        @dbus_property(access=PropertyAccess.READ)
        def OverlayIconName(self) -> "s": return ""

        @dbus_property(access=PropertyAccess.READ)
        def OverlayIconPixmap(self) -> "a(iiay)": return []

        @dbus_property(access=PropertyAccess.READ)
        def AttentionIconName(self) -> "s": return ""

        @dbus_property(access=PropertyAccess.READ)
        def AttentionIconPixmap(self) -> "a(iiay)": return []

        @dbus_property(access=PropertyAccess.READ)
        def AttentionMovieName(self) -> "s": return ""

        @dbus_property(access=PropertyAccess.READ)
        def ToolTip(self) -> "(sa(iiay)ss)": return self.tooltip

        @dbus_property(access=PropertyAccess.READ)
        def ItemIsMenu(self) -> "b": return False

        @dbus_property(access=PropertyAccess.READ)
        def Menu(self) -> "o": return "/"

        @method()
        def ContextMenu(self, x: "i", y: "i"):
            pass

        @method()
        def Activate(self, x: "i", y: "i"):
            toggle_mute()

        @method()
        def SecondaryActivate(self, x: "i", y: "i"):
            pass

        @method()
        def Scroll(self, delta: "i", orientation: "s"):
            pass

        @signal()
        def NewStatus(self, status: "s") -> "s":
            return status

        @signal()
        def NewIcon(self):
            return None

        @signal()
        def NewTitle(self):
            return None

    icon = ensure_icon()
    muted = await read_muted()
    sni = StatusNotifierItem(muted, str(icon.parent))

    try:
        bus = await MessageBus(bus_type=BusType.SESSION).connect()
    except Exception as error:
        print(f"wrist-deck-mic-indicator: no session bus: {error}", file=sys.stderr)
        return 1
    bus.export(ITEM_PATH, sni)

    async def registration_loop() -> None:
        # The bar's tray owns the watcher.  Retry until it is there and register
        # again if it restarts (Monolith's watcher forgets items when it does).
        while True:
            try:
                introspection = await bus.introspect(WATCHER, WATCHER_PATH)
                proxy = bus.get_proxy_object(WATCHER, WATCHER_PATH, introspection)
                watcher = proxy.get_interface(WATCHER)
                items = await watcher.get_registered_status_notifier_items()
                if not any(str(item).startswith(bus.unique_name) for item in items):
                    await watcher.call_register_status_notifier_item(bus.unique_name)
            except Exception:
                pass
            await asyncio.sleep(2.0)

    tasks = [
        asyncio.create_task(registration_loop()),
        asyncio.create_task(watch_fn_mic_key()),
    ]
    try:
        while True:
            await asyncio.sleep(POLL_SECONDS)
            sni.set_muted(await read_muted())
    finally:
        for task in tasks:
            task.cancel()
        for task in tasks:
            try:
                await task
            except asyncio.CancelledError:
                pass
            except Exception:
                pass
        try:
            await bus.disconnect()
        except Exception:
            pass
    return 0


def main() -> int:
    if "--check" in sys.argv[1:]:
        result = subprocess_run_wpctl()
        print("muted" if parse_muted(result) else "unmuted")
        return 0
    lock = single_instance_lock()
    if lock is None:
        return 0
    try:
        return asyncio.run(run_indicator())
    except KeyboardInterrupt:
        return 0
    finally:
        try:
            lock.close()
        except OSError:
            pass


def subprocess_run_wpctl() -> str:
    import subprocess
    try:
        done = subprocess.run(["wpctl", "get-volume", "@DEFAULT_AUDIO_SOURCE@"],
                              capture_output=True, text=True, timeout=3)
        return done.stdout if done.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


if __name__ == "__main__":
    raise SystemExit(main())
