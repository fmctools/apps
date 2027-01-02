#!/usr/bin/env python3
"""Type Wrist Deck's saved password into Monolith's lock screen on Bedrock.

This is a small helper for a Wrist Deck `run` pad on Bedrock/Monolith. It only types while Bedrock
reports the session locked (its IPC `window-shot` probe refuses with "locked"), types the saved
password through a transient /dev/uinput keyboard in the current XKB layout, presses Enter, and
checks that the lock is gone.

Password file (default ~/.config/wrist-deck/unlock-password): UTF-8 text, mode 0600, one trailing
newline is ignored. Use `--probe` to print "locked" or "unlocked" without reading the password.
"""
from __future__ import annotations

import argparse
import ctypes
import fcntl
import json
import os
from pathlib import Path
import socket
import stat
import sys
import time
import tomllib

DEFAULT_PASSWORD_FILE = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "wrist-deck" / "unlock-password"

EV_SYN = 0
SYN_REPORT = 0
EV_KEY = 1
KEY_ENTER = 28
KEY_LEFTSHIFT = 42
KEY_RIGHTALT = 100

UI_DEV_CREATE = ord("U") << 8 | 1
UI_DEV_DESTROY = ord("U") << 8 | 2
UI_SET_EVBIT = (1 << 30) | (4 << 16) | (ord("U") << 8) | 100
UI_SET_KEYBIT = (1 << 30) | (4 << 16) | (ord("U") << 8) | 101

XKB_MOD_INVALID = 0xFFFFFFFF
XKB_COMPOSE_NOTHING = 0
XKB_COMPOSE_COMPOSING = 1
XKB_COMPOSE_COMPOSED = 2


class UnlockError(Exception):
    """Something the pad can show on the watch."""


class TimeVal(ctypes.Structure):
    _fields_ = [("tv_sec", ctypes.c_long), ("tv_usec", ctypes.c_long)]


class InputEvent(ctypes.Structure):
    _fields_ = [("time", TimeVal), ("type", ctypes.c_ushort), ("code", ctypes.c_ushort), ("value", ctypes.c_int)]


class InputId(ctypes.Structure):
    _fields_ = [("bustype", ctypes.c_ushort), ("vendor", ctypes.c_ushort),
                ("product", ctypes.c_ushort), ("version", ctypes.c_ushort)]


class UinputSetup(ctypes.Structure):
    _fields_ = [("id", InputId), ("name", ctypes.c_char * 80), ("ff_effects_max", ctypes.c_uint32)]


UI_DEV_SETUP = (1 << 30) | (ctypes.sizeof(UinputSetup) << 16) | (ord("U") << 8) | 3


def read_password(path: Path) -> str:
    try:
        st = path.lstat()
    except OSError:
        raise UnlockError(f"missing password file {path}") from None
    if not stat.S_ISREG(st.st_mode):
        raise UnlockError("password file is not a regular file")
    if st.st_uid != os.getuid():
        raise UnlockError("password file must be owned by you")
    if stat.S_IMODE(st.st_mode) & 0o077:
        raise UnlockError("password file must be chmod 600")
    try:
        data = path.read_bytes()
    except OSError:
        raise UnlockError("cannot read password file") from None
    if data.endswith(b"\n"):
        data = data[:-1]
    if data.endswith(b"\r"):
        data = data[:-1]
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise UnlockError("password file is not UTF-8") from None
    if not text:
        raise UnlockError("password file is empty")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in text):
        raise UnlockError("password has a control character")
    return text


def bedrock_socket_path() -> str:
    if os.environ.get("BEDROCK_SOCKET"):
        return os.environ["BEDROCK_SOCKET"]
    runtime = os.environ.get("XDG_RUNTIME_DIR") or f"/run/user/{os.getuid()}"
    display = os.environ.get("WAYLAND_DISPLAY") or "wayland-0"
    return str(Path(runtime) / f"bedrock-{display}.sock")


def bedrock_request(req: dict, timeout: float = 1.5) -> dict:
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.settimeout(timeout)
    try:
        sock.connect(bedrock_socket_path())
        sock.sendall((json.dumps(req) + "\n").encode("utf-8"))
        chunks = []
        while True:
            chunk = sock.recv(4096)
            if not chunk:
                break
            chunks.append(chunk)
            if b"\n" in chunk:
                break
    except OSError:
        raise UnlockError("Bedrock IPC is not reachable") from None
    finally:
        sock.close()
    try:
        reply = json.loads(b"".join(chunks).split(b"\n", 1)[0].decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        raise UnlockError("bad reply from Bedrock IPC") from None
    if not isinstance(reply, dict):
        raise UnlockError("bad reply from Bedrock IPC")
    return reply


def is_locked() -> bool:
    # window-shot is refused with "locked" while the session is locked. The id is deliberately
    # invalid, so unlocked it only says "which window" and captures nothing.
    reply = bedrock_request({"cmd": "window-shot", "id": "probe"})
    if "err" in reply:
        return reply["err"] == "locked"
    return False


def active_layout_group() -> int:
    try:
        reply = bedrock_request({"cmd": "keyboard_layout"})
        group = reply.get("ok", {}).get("current_index", 0)
        return group if isinstance(group, int) and group >= 0 else 0
    except UnlockError:
        return 0


def keyboard_config() -> tuple[str, str, str | None]:
    """Bedrock's XKB layout/variant/options: config.toml [input], then input.toml [keyboard] over it."""
    base = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "bedrock"
    layout, variant, options = "us", "", None
    for filename, section in (("config.toml", "input"), ("input.toml", "keyboard")):
        try:
            data = tomllib.loads((base / filename).read_text(encoding="utf-8"))
        except (OSError, ValueError, UnicodeDecodeError):
            continue
        table = data.get(section)
        if not isinstance(table, dict):
            continue
        if isinstance(table.get("layout"), str) and table["layout"].strip():
            layout = table["layout"].strip()
        if isinstance(table.get("variant"), str) and table["variant"].strip():
            variant = table["variant"].strip()
        if isinstance(table.get("options"), str):
            options = table["options"]
    return layout, variant, options


class XkbLayout:
    """Maps each password character to (evdev key, modifier mask) strokes in the active XKB layout."""

    def __init__(self, layout: str, variant: str, options: str | None):
        try:
            self.x = ctypes.CDLL("libxkbcommon.so.0")
        except OSError:
            raise UnlockError("libxkbcommon.so.0 is not available") from None
        self._declare()
        self.ctx = self.x.xkb_context_new(0)
        if not self.ctx:
            raise UnlockError("cannot create XKB context")

        class RuleNames(ctypes.Structure):
            _fields_ = [("rules", ctypes.c_char_p), ("model", ctypes.c_char_p),
                        ("layout", ctypes.c_char_p), ("variant", ctypes.c_char_p),
                        ("options", ctypes.c_char_p)]

        names = RuleNames(None, None, layout.encode("utf-8"), variant.encode("utf-8"),
                          options.encode("utf-8") if options else None)
        self.km = self.x.xkb_keymap_new_from_names(self.ctx, ctypes.byref(names), 0)
        if not self.km:
            raise UnlockError(f"cannot load keyboard layout {layout!r}")

        shift_index = self.x.xkb_keymap_mod_get_index(self.km, b"Shift")
        mod5_index = self.x.xkb_keymap_mod_get_index(self.km, b"Mod5")
        self.shift_mask = 0 if shift_index == XKB_MOD_INVALID else 1 << shift_index
        self.mod5_mask = 0 if mod5_index == XKB_MOD_INVALID else 1 << mod5_index

        self.st = self.x.xkb_state_new(self.km)
        self.compose = None
        locale = (os.environ.get("LC_ALL") or os.environ.get("LC_CTYPE") or os.environ.get("LANG") or "C").encode("utf-8")
        table = self.x.xkb_compose_table_new_from_locale(self.ctx, locale, 0)
        if table:
            self.compose = self.x.xkb_compose_state_new(table, 0)

    def _declare(self) -> None:
        x = self.x
        x.xkb_context_new.argtypes = [ctypes.c_int]
        x.xkb_context_new.restype = ctypes.c_void_p
        x.xkb_keymap_new_from_names.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int]
        x.xkb_keymap_new_from_names.restype = ctypes.c_void_p
        x.xkb_keymap_mod_get_index.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        x.xkb_keymap_mod_get_index.restype = ctypes.c_uint32
        x.xkb_state_new.argtypes = [ctypes.c_void_p]
        x.xkb_state_new.restype = ctypes.c_void_p
        x.xkb_state_update_mask.argtypes = [ctypes.c_void_p] + [ctypes.c_uint32] * 6
        x.xkb_state_update_mask.restype = ctypes.c_int
        x.xkb_state_key_get_one_sym.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        x.xkb_state_key_get_one_sym.restype = ctypes.c_uint32
        x.xkb_state_key_get_utf8.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t]
        x.xkb_state_key_get_utf8.restype = ctypes.c_int
        x.xkb_keysym_get_name.argtypes = [ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t]
        x.xkb_keysym_get_name.restype = ctypes.c_int
        x.xkb_compose_table_new_from_locale.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
        x.xkb_compose_table_new_from_locale.restype = ctypes.c_void_p
        x.xkb_compose_state_new.argtypes = [ctypes.c_void_p, ctypes.c_int]
        x.xkb_compose_state_new.restype = ctypes.c_void_p
        x.xkb_compose_state_feed.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        x.xkb_compose_state_feed.restype = ctypes.c_int
        x.xkb_compose_state_get_status.argtypes = [ctypes.c_void_p]
        x.xkb_compose_state_get_status.restype = ctypes.c_int
        x.xkb_compose_state_get_utf8.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t]
        x.xkb_compose_state_get_utf8.restype = ctypes.c_int
        x.xkb_compose_state_reset.argtypes = [ctypes.c_void_p]
        x.xkb_compose_state_reset.restype = None

    def _mask(self, mods: int, group: int) -> None:
        self.x.xkb_state_update_mask(self.st, mods, 0, 0, 0, 0, group)

    def _sym_name(self, sym: int) -> str:
        buf = ctypes.create_string_buffer(64)
        self.x.xkb_keysym_get_name(sym, buf, len(buf))
        return buf.value.decode("ascii", "replace")

    def _compose_result(self, first: int, second: int) -> str | None:
        if not self.compose:
            return None
        self.x.xkb_compose_state_reset(self.compose)
        self.x.xkb_compose_state_feed(self.compose, first)
        if self.x.xkb_compose_state_get_status(self.compose) != XKB_COMPOSE_COMPOSING:
            return None
        self.x.xkb_compose_state_feed(self.compose, second)
        if self.x.xkb_compose_state_get_status(self.compose) != XKB_COMPOSE_COMPOSED:
            return None
        buf = ctypes.create_string_buffer(64)
        n = self.x.xkb_compose_state_get_utf8(self.compose, buf, len(buf))
        return buf.raw[:n].decode("utf-8", "replace") if n > 0 else None

    def candidate_strokes(self, group: int) -> list[tuple[int, int, int, str]]:
        """(evdev key, modifier mask, keysym, utf8) for every key and Shift/AltGr combination."""
        masks = [0]
        for bit in (self.shift_mask, self.mod5_mask):
            if bit:
                masks += [m | bit for m in masks]
        masks = list(dict.fromkeys(masks))
        out = []
        for ev in range(1, 249):
            kc = ev + 8
            for mods in masks:
                self._mask(mods, group)
                buf = ctypes.create_string_buffer(32)
                n = self.x.xkb_state_key_get_utf8(self.st, kc, buf, len(buf))
                utf8 = buf.raw[:n].decode("utf-8", "replace") if n > 0 else ""
                sym = self.x.xkb_state_key_get_one_sym(self.st, kc)
                if utf8 or sym:
                    out.append((ev, mods, sym, utf8))
        return out

    def plan(self, text: str, group: int) -> list[tuple[int, int]]:
        candidates = self.candidate_strokes(group)
        direct: dict[str, tuple[int, int]] = {}
        dead: list[tuple[int, int, int]] = []
        second: list[tuple[int, int, int]] = []
        second_dead: list[tuple[int, int, int]] = []
        for ev, mods, sym, utf8 in candidates:
            if utf8 and utf8 not in direct:
                direct[utf8] = (ev, mods)
            if sym:
                if self._sym_name(sym).startswith("dead_"):
                    dead.append((ev, mods, sym))
                    second_dead.append((ev, mods, sym))
                if utf8:
                    second.append((ev, mods, sym))
        strokes: list[tuple[int, int]] = []
        for ch in text:
            if ch in direct:
                strokes.append(direct[ch])
                continue
            found = None
            for seconds in (second, second_dead):
                for dev, dmods, dsym in dead:
                    for ev, mods, sym in seconds:
                        if self._compose_result(dsym, sym) == ch:
                            found = [(dev, dmods), (ev, mods)]
                            break
                    if found:
                        break
                if found:
                    break
            if not found:
                raise UnlockError(f"cannot type character U+{ord(ch):04X} in this layout")
            strokes.extend(found)
        return strokes


class UinputKeyboard:
    def __init__(self, keys: set[int]):
        try:
            self.fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
        except OSError as error:
            raise UnlockError(f"cannot open /dev/uinput: {error.strerror}") from None
        try:
            fcntl.ioctl(self.fd, UI_SET_EVBIT, EV_KEY)
            for key in sorted(keys):
                fcntl.ioctl(self.fd, UI_SET_KEYBIT, key)
            setup = UinputSetup()
            setup.id.bustype = 0x03  # BUS_USB
            setup.id.vendor = 0x1
            setup.id.product = 0x1
            setup.id.version = 1
            setup.name = b"Wrist Deck Unlock"
            fcntl.ioctl(self.fd, UI_DEV_SETUP, bytes(setup))
            fcntl.ioctl(self.fd, UI_DEV_CREATE)
        except OSError as error:
            os.close(self.fd)
            self.fd = -1
            raise UnlockError(f"cannot create virtual keyboard: {error.strerror}") from None
        time.sleep(0.35)

    def close(self) -> None:
        if self.fd >= 0:
            try:
                fcntl.ioctl(self.fd, UI_DEV_DESTROY)
            except OSError:
                pass
            os.close(self.fd)
            self.fd = -1

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        self.close()

    def _event(self, evtype: int, code: int, value: int) -> None:
        raw = bytes(InputEvent(time=TimeVal(0, 0), type=evtype, code=code, value=value))
        os.write(self.fd, raw)

    def _syn(self) -> None:
        self._event(EV_SYN, SYN_REPORT, 0)
        time.sleep(0.010)

    def key(self, code: int, pressed: bool) -> None:
        self._event(EV_KEY, code, 1 if pressed else 0)
        self._syn()

    def stroke(self, ev: int, mods: int, shift_mask: int, mod5_mask: int) -> None:
        held = []
        if mods & shift_mask:
            self.key(KEY_LEFTSHIFT, True)
            held.append(KEY_LEFTSHIFT)
        if mods & mod5_mask:
            self.key(KEY_RIGHTALT, True)
            held.append(KEY_RIGHTALT)
        self.key(ev, True)
        self.key(ev, False)
        for mod in reversed(held):
            self.key(mod, False)


def wait_unlocked(timeout: float = 2.5) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not is_locked():
            return True
        time.sleep(0.1)
    return not is_locked()


def unlock(password_file: Path) -> None:
    if not is_locked():
        raise UnlockError("not locked")
    password = read_password(password_file)
    layout, variant, options = keyboard_config()
    xkb = XkbLayout(layout, variant, options)
    group = active_layout_group()
    strokes = xkb.plan(password, group)
    keys = {KEY_ENTER, KEY_LEFTSHIFT, KEY_RIGHTALT}
    for ev, mods in strokes:
        keys.add(ev)
        if mods & xkb.shift_mask:
            keys.add(KEY_LEFTSHIFT)
        if mods & xkb.mod5_mask:
            keys.add(KEY_RIGHTALT)
    with UinputKeyboard(keys) as keyboard:
        for ev, mods in strokes:
            keyboard.stroke(ev, mods, xkb.shift_mask, xkb.mod5_mask)
        keyboard.key(KEY_ENTER, True)
        keyboard.key(KEY_ENTER, False)
        if not wait_unlocked():
            raise UnlockError("still locked (wrong password?)")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Type Wrist Deck's saved password into Monolith's lock screen.")
    parser.add_argument("--password-file", type=Path, default=DEFAULT_PASSWORD_FILE,
                        help=f"password file (default {DEFAULT_PASSWORD_FILE})")
    parser.add_argument("--probe", action="store_true", help="only print locked/unlocked and exit")
    args = parser.parse_args(argv)
    try:
        if args.probe:
            print("locked" if is_locked() else "unlocked")
            return 0
        unlock(args.password_file)
        print("unlocked")
        return 0
    except UnlockError as error:
        print(str(error), file=sys.stderr)
        return 1
    except Exception as error:  # noqa: BLE001 - keep pad errors short; never print the password
        print(f"unlock helper failed: {type(error).__name__}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
