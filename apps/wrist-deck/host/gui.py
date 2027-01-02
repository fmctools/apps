#!/usr/bin/env python3
"""Wrist Deck desktop app: edit the macro pages, check the host daemon, and set up unlock helpers.

The GTK 4 / libadwaita UI is loaded only when the window starts, so the config and helper
logic below can be imported and tested without PyGObject. Config changes are written with the
same rules as the host daemon (README.md); the daemon hot-reloads the file.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass, field
import os
from pathlib import Path
import re
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import tomllib

APP_NAME = "Wrist Deck"
APP_ID = "io.github.fmctools.WristDeck"
APP_VERSION = "0.1.0"

MAX_PAGES = 8
PADS = 4
TITLE_MAX = 16
LABEL_MAX = 12
MIN_TIMEOUT_MS = 500
MAX_TIMEOUT_MS = 7000
DEFAULT_TIMEOUT_MS = 5000
DEFAULT_KEY_CMD = ("xdotool", "key", "--clearmodifiers")

# The watch palette (sdk/examples/wrist-deck/src/view.rs).
PALETTE = (
    (255, 138, 52),
    (58, 190, 255),
    (84, 220, 132),
    (178, 124, 255),
    (255, 208, 84),
    (92, 140, 255),
    (255, 112, 172),
    (160, 232, 96),
)
PALETTE_NAMES = ("Orange", "Blue", "Green", "Purple", "Yellow", "Indigo", "Pink", "Lime")
PAD_RECTS = ((80, 84, 152, 152), (234, 84, 152, 152), (80, 240, 152, 152), (234, 240, 152, 152))

ICON_SVG = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96">
  <defs>
    <linearGradient id="bg" x1="0.15" y1="0.05" x2="0.85" y2="0.95"><stop offset="0" stop-color="#4B5568"/><stop offset="0.55" stop-color="#262B38"/><stop offset="1" stop-color="#12151C"/></linearGradient>
    <radialGradient id="sheen" cx="0.32" cy="0.18" r="0.75">
      <stop offset="0" stop-color="#fff" stop-opacity="0.28"/>
      <stop offset="0.6" stop-color="#fff" stop-opacity="0.04"/>
      <stop offset="1" stop-color="#fff" stop-opacity="0"/>
    </radialGradient>
    <filter id="shadow" x="-30%" y="-30%" width="160%" height="160%">
      <feDropShadow dx="0" dy="1.2" stdDeviation="1.2" flood-color="#000" flood-opacity="0.35"/>
    </filter>
  </defs>
  <circle cx="48" cy="48" r="48" fill="url(#bg)"/>
  <circle cx="48" cy="48" r="48" fill="url(#sheen)"/>
  <circle cx="48" cy="48" r="47" fill="none" stroke="#fff" stroke-opacity="0.14" stroke-width="2"/>
  <g filter="url(#shadow)">
    <rect x="23" y="24" width="23" height="21" rx="6" fill="#FF8A34"/>
    <rect x="50" y="24" width="23" height="21" rx="6" fill="#3ABEFF"/>
    <rect x="23" y="49" width="23" height="21" rx="6" fill="#54DC84"/>
    <rect x="50" y="49" width="23" height="21" rx="6" fill="#B27CFF"/>
    <rect x="27" y="29" width="15" height="2.6" rx="1.3" fill="#fff" fill-opacity="0.85"/>
    <rect x="54" y="29" width="15" height="2.6" rx="1.3" fill="#fff" fill-opacity="0.85"/>
    <rect x="27" y="54" width="15" height="2.6" rx="1.3" fill="#fff" fill-opacity="0.85"/>
    <rect x="54" y="54" width="15" height="2.6" rx="1.3" fill="#fff" fill-opacity="0.85"/>
  </g>
</svg>
"""


class ConfigError(Exception):
    """The deck TOML or GUI value is invalid."""


def config_home() -> Path:
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")


def data_home() -> Path:
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share")


def cache_home() -> Path:
    return Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")


def default_config_path() -> Path:
    return config_home() / "wrist-deck" / "config.toml"


def default_password_path() -> Path:
    return config_home() / "wrist-deck" / "unlock-password"


def default_bin_dir() -> Path:
    return Path(os.environ.get("WRIST_DECK_BIN_DIR") or Path.home() / ".local" / "bin")


def default_launcher_dir() -> Path:
    return data_home() / "wrist-deck" / "host"


def desktop_file_path() -> Path:
    return data_home() / "applications" / "wrist-deck.desktop"


def mic_indicator_autostart_path() -> Path:
    return config_home() / "autostart" / "wrist-deck-mic-indicator.desktop"


def desktop_icon_path() -> Path:
    return data_home() / "icons" / "hicolor" / "scalable" / "apps" / "wrist-deck.svg"


def daemon_log_path() -> Path:
    return cache_home() / "wrist-deck-daemon.log"


def sessions_path() -> Path:
    return Path(os.environ.get("WP2APPS_SESSIONS") or Path.home() / ".cache" / "wp2apps" / "sessions.json")


@dataclass
class Action:
    run: str | None = None
    keys: str | None = None
    detach: bool = False
    timeout_ms: int = DEFAULT_TIMEOUT_MS


@dataclass
class Pad:
    label: str = ""
    color: int = 0
    action: Action | None = None

    @property
    def active(self) -> bool:
        return self.action is not None


@dataclass
class Page:
    title: str = ""
    pads: list[Pad] = field(default_factory=lambda: [Pad(color=i) for i in range(PADS)])


@dataclass
class DeckConfig:
    pages: list[Page] = field(default_factory=list)
    key_cmd: list[str] = field(default_factory=lambda: list(DEFAULT_KEY_CMD))


def _clean(value: str) -> str:
    return " ".join("".join(ch if 32 <= ord(ch) < 127 else " " if ch.isspace() else "?" for ch in value).split())


def clean_text(value, max_chars: int, what: str) -> str:
    if not isinstance(value, str):
        raise ConfigError(f"{what} must be a string")
    text = _clean(value)
    if not text:
        raise ConfigError(f"{what} must not be empty")
    return text[:max_chars]


def _valid_color(color) -> bool:
    return isinstance(color, int) and not isinstance(color, bool) and 0 <= color <= 7


def _valid_timeout(timeout) -> bool:
    return (isinstance(timeout, int) and not isinstance(timeout, bool)
            and MIN_TIMEOUT_MS <= timeout <= MAX_TIMEOUT_MS)


def normalize_config(cfg: DeckConfig) -> DeckConfig:
    """Validate the GUI model and return a cleaned copy in the daemon's terms."""
    if not isinstance(cfg, DeckConfig):
        raise ConfigError("config must be a deck")
    if len(cfg.pages) > MAX_PAGES:
        raise ConfigError(f"at most {MAX_PAGES} pages (got {len(cfg.pages)})")
    key_cmd = cfg.key_cmd
    if (not isinstance(key_cmd, (list, tuple)) or not key_cmd
            or not all(isinstance(arg, str) and arg for arg in key_cmd)):
        raise ConfigError("inject.key must be a non-empty list of strings")

    pages: list[Page] = []
    for pi, page in enumerate(cfg.pages, 1):
        where = f"page {pi}"
        if not isinstance(page, Page):
            raise ConfigError(f"{where}: must be a page")
        title = clean_text(page.title, TITLE_MAX, f"{where}: title")
        if len(page.pads) > PADS:
            raise ConfigError(f"{where}: at most {PADS} pads (got {len(page.pads)})")
        pads: list[Pad] = []
        seen_empty = False
        for i, pad in enumerate(page.pads):
            at = f"{where}: pad {i + 1}"
            if not isinstance(pad, Pad):
                raise ConfigError(f"{at}: must be a pad")
            if pad.action is None:
                seen_empty = True
                pads.append(Pad(label="", color=i % 8, action=None))
                continue
            if seen_empty:
                raise ConfigError(f"{where}: pad {i + 1} cannot be active after an empty pad")
            if not _valid_color(pad.color):
                raise ConfigError(f"{at}: color must be an integer in 0..7")
            label = clean_text(pad.label, LABEL_MAX, f"{at}: label")
            action = pad.action
            if not isinstance(action, Action):
                raise ConfigError(f"{at}: invalid action")
            has_run, has_keys = action.run is not None, action.keys is not None
            if has_run == has_keys:
                raise ConfigError(f"{at}: give exactly one of run or keys")
            if not _valid_timeout(action.timeout_ms):
                raise ConfigError(f"{at}: timeout_ms must be an integer in {MIN_TIMEOUT_MS}..{MAX_TIMEOUT_MS}")
            if has_run:
                if not isinstance(action.run, str) or not action.run.strip():
                    raise ConfigError(f"{at}: run must be a non-empty command string")
                if not isinstance(action.detach, bool):
                    raise ConfigError(f"{at}: detach must be true or false")
                cleaned = Action(run=action.run, keys=None, detach=action.detach, timeout_ms=action.timeout_ms)
            else:
                if not isinstance(action.keys, str) or not action.keys.strip():
                    raise ConfigError(f"{at}: keys must be a non-empty string")
                if action.detach:
                    raise ConfigError(f"{at}: detach only applies to run")
                cleaned = Action(run=None, keys=action.keys, detach=False, timeout_ms=action.timeout_ms)
            pads.append(Pad(label=label, color=pad.color, action=cleaned))
        while len(pads) < PADS:
            i = len(pads)
            pads.append(Pad(label="", color=i % 8, action=None))
        pages.append(Page(title=title, pads=pads))
    return DeckConfig(pages=pages, key_cmd=list(key_cmd))


def parse_config_text(raw: bytes, name: str = "config") -> DeckConfig:
    try:
        data = tomllib.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise ConfigError(f"{name}: {error}") from None
    if not isinstance(data, dict):
        raise ConfigError(f"{name}: top level must be a table")

    key_cmd = list(DEFAULT_KEY_CMD)
    inject = data.get("inject")
    if inject is not None:
        if not isinstance(inject, dict):
            raise ConfigError(f"{name}: [inject] must be a table")
        key = inject.get("key")
        if key is not None:
            if not isinstance(key, list) or not key or not all(isinstance(x, str) and x for x in key):
                raise ConfigError(f"{name}: inject.key must be a non-empty list of strings")
            key_cmd = list(key)

    pages_raw = data.get("pages", [])
    if not isinstance(pages_raw, list):
        raise ConfigError(f"{name}: pages must be an array of tables")
    if len(pages_raw) > MAX_PAGES:
        raise ConfigError(f"{name}: at most {MAX_PAGES} pages (got {len(pages_raw)})")
    pages: list[Page] = []
    for pi, item in enumerate(pages_raw, 1):
        where = f"{name}: page {pi}"
        if not isinstance(item, dict):
            raise ConfigError(f"{where}: must be a table")
        title = clean_text(item.get("title"), TITLE_MAX, f"{where}: title")
        pads_raw = item.get("pads", [])
        if not isinstance(pads_raw, list):
            raise ConfigError(f"{where}: pads must be an array of tables")
        if len(pads_raw) > PADS:
            raise ConfigError(f"{where}: at most {PADS} pads (got {len(pads_raw)})")
        pads: list[Pad] = []
        for i, item in enumerate(pads_raw):
            at = f"{where}: pad {i + 1}"
            if not isinstance(item, dict):
                raise ConfigError(f"{at}: must be a table")
            label = clean_text(item.get("label"), LABEL_MAX, f"{at}: label")
            run, keys = item.get("run"), item.get("keys")
            if (run is None) == (keys is None):
                raise ConfigError(f"{at}: give exactly one of run or keys")
            if run is not None and (not isinstance(run, str) or not run.strip()):
                raise ConfigError(f"{at}: run must be a non-empty command string")
            if keys is not None and (not isinstance(keys, str) or not keys.strip()):
                raise ConfigError(f"{at}: keys must be a non-empty string")
            detach = item.get("detach", False)
            if not isinstance(detach, bool):
                raise ConfigError(f"{at}: detach must be true or false")
            if detach and keys is not None:
                raise ConfigError(f"{at}: detach only applies to run")
            timeout = item.get("timeout_ms", DEFAULT_TIMEOUT_MS)
            if not _valid_timeout(timeout):
                raise ConfigError(f"{at}: timeout_ms must be an integer in {MIN_TIMEOUT_MS}..{MAX_TIMEOUT_MS}")
            color = item.get("color", i % 8)
            if not _valid_color(color):
                raise ConfigError(f"{at}: color must be an integer in 0..7")
            action = Action(run=run, keys=keys, detach=detach, timeout_ms=timeout)
            pads.append(Pad(label=label, color=color, action=action))
        while len(pads) < PADS:
            i = len(pads)
            pads.append(Pad(label="", color=i % 8, action=None))
        pages.append(Page(title=title, pads=pads))
    return DeckConfig(pages=pages, key_cmd=key_cmd)


def load_config_file(path: Path) -> DeckConfig:
    path = Path(path)
    try:
        raw = path.read_bytes()
    except OSError as error:
        raise ConfigError(f"{path}: {error.strerror or error}") from None
    return parse_config_text(raw, str(path))


def toml_string(value: str) -> str:
    out = ['"']
    for ch in value:
        code = ord(ch)
        if ch == '"':
            out.append('\\"')
        elif ch == "\\":
            out.append("\\\\")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif ch == "\t":
            out.append("\\t")
        elif code < 32 or code == 127:
            out.append(f"\\u{code:04X}")
        else:
            out.append(ch)
    out.append('"')
    return "".join(out)


def _serialize_normalized(cfg: DeckConfig) -> str:
    lines = [
        "# Wrist Deck config: four macro pads per page on the CMF Watch Pro 2.",
        "# Saved by the Wrist Deck desktop app; the host daemon hot-reloads changes.",
        "",
        "[inject]",
        "key = [" + ", ".join(toml_string(arg) for arg in cfg.key_cmd) + "]",
        "",
    ]
    for page in cfg.pages:
        active = 0
        for pad in page.pads:
            if pad.action is None:
                break
            active += 1
        lines.append("[[pages]]")
        lines.append(f"title = {toml_string(page.title)}")
        if active == 0:
            lines.append("pads = []")
            lines.append("")
            continue
        lines.append("pads = [")
        for pad in page.pads[:active]:
            action = pad.action
            fields = [f"label = {toml_string(pad.label)}"]
            if action.run is not None:
                fields.append(f"run = {toml_string(action.run)}")
                if action.detach:
                    fields.append("detach = true")
            else:
                fields.append(f"keys = {toml_string(action.keys)}")
            if action.timeout_ms != DEFAULT_TIMEOUT_MS:
                fields.append(f"timeout_ms = {action.timeout_ms}")
            fields.append(f"color = {pad.color}")
            lines.append("  { " + ", ".join(fields) + " },")
        lines.append("]")
        lines.append("")
    return "\n".join(lines).rstrip() + "\n"


def serialize_config(cfg: DeckConfig) -> str:
    return _serialize_normalized(normalize_config(cfg))


def _atomic_write(path: Path, data: bytes, mode: int) -> None:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        os.fchmod(fd, mode)
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp, path)
    finally:
        try:
            os.unlink(tmp)
        except FileNotFoundError:
            pass


def save_config_file(path: Path, cfg: DeckConfig) -> DeckConfig:
    path = Path(path)
    normalized = normalize_config(cfg)
    try:
        mode = stat.S_IMODE(path.stat().st_mode) & 0o777
    except OSError:
        mode = 0o644
    _atomic_write(path, _serialize_normalized(normalized).encode("utf-8"), mode)
    return normalized


def default_deck() -> DeckConfig:
    return DeckConfig(pages=[
        Page(title="MEDIA", pads=[
            Pad(label="PLAY", color=0, action=Action(run="playerctl play-pause")),
            Pad(label="NEXT", color=1, action=Action(run="playerctl next")),
            Pad(label="PREV", color=5, action=Action(run="playerctl previous")),
            Pad(label="MUTE", color=3, action=Action(run="wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle")),
        ]),
    ])


# --- Unlock password -------------------------------------------------------------------------

def validate_password(password: str) -> str:
    if not isinstance(password, str) or not password:
        raise ConfigError("Password must not be empty.")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in password):
        raise ConfigError("Password must not contain control characters.")
    return password


def password_file_status(path: Path | None = None) -> str:
    """Return saved, missing, insecure or invalid without reading the password."""
    path = Path(path) if path else default_password_path()
    try:
        st = path.lstat()
    except FileNotFoundError:
        return "missing"
    except OSError:
        return "invalid"
    if not stat.S_ISREG(st.st_mode) or st.st_uid != os.getuid():
        return "invalid"
    if stat.S_IMODE(st.st_mode) & 0o077:
        return "insecure"
    if st.st_size <= 0:
        return "empty"
    return "saved"


def save_password_file(path: Path, password: str) -> None:
    validate_password(password)
    _atomic_write(Path(path), (password + "\n").encode("utf-8"), 0o600)


def remove_password_file(path: Path | None = None) -> bool:
    path = Path(path) if path else default_password_path()
    try:
        path.unlink()
        return True
    except FileNotFoundError:
        return False


# --- Helpers and desktop launcher ------------------------------------------------------------

HELPER_TARGETS = {"unlock": "wrist-deck-unlock", "password": "wrist-deck-set-password",
                  "mic": "wrist-deck-mic-indicator"}
HELPER_SOURCE_NAMES = {
    "unlock": ("unlock.py", "wrist-deck-unlock"),
    "password": ("set-password.py", "wrist-deck-set-password"),
    "mic": ("mic-indicator.py", "wrist-deck-mic-indicator"),
}
HELPER_CACHE_NAMES = {"unlock": "unlock.py", "password": "set-password.py", "mic": "mic-indicator.py"}


def find_helper_sources(script_path: Path | None = None, install_dir: Path | None = None) -> dict[str, Path | None]:
    script = Path(script_path or __file__).resolve()
    script_dir = script.parent
    dest_dir = Path(install_dir or default_bin_dir()).resolve()
    dirs: list[Path] = []
    env_dir = os.environ.get("WRIST_DECK_SOURCE_DIR")
    if env_dir:
        dirs.append(Path(env_dir).expanduser())
    dirs.extend([script_dir, script_dir / "host", default_launcher_dir()])
    found: dict[str, Path | None] = {}
    for key, names in HELPER_SOURCE_NAMES.items():
        result = None
        for directory in dirs:
            try:
                resolved = directory.resolve()
            except OSError:
                continue
            for name in names:
                candidate = directory / name
                if not candidate.is_file():
                    continue
                if resolved == dest_dir and name in HELPER_TARGETS.values():
                    continue  # never use the installed copy as an update source
                result = candidate
                break
            if result is not None:
                break
        found[key] = result
    return found


def helper_status(source: Path | None, destination: Path) -> str:
    """Return installed, outdated, missing or invalid."""
    try:
        st = destination.lstat()
    except FileNotFoundError:
        return "missing"
    except OSError:
        return "invalid"
    if not stat.S_ISREG(st.st_mode) or not os.access(destination, os.X_OK):
        return "invalid"
    if source is not None:
        try:
            if source.read_bytes() != destination.read_bytes():
                return "outdated"
        except OSError:
            return "invalid"
    return "installed"


def install_helpers(sources: dict[str, Path | None], install_dir: Path | None = None) -> list[str]:
    dest_dir = Path(install_dir or default_bin_dir())
    missing = [key for key in HELPER_TARGETS if not sources.get(key)]
    if missing:
        raise ConfigError("Helper source file(s) not found next to the app: " + ", ".join(missing))
    dest_dir.mkdir(parents=True, exist_ok=True)
    changed = []
    for key, dest_name in HELPER_TARGETS.items():
        source = Path(sources[key])
        destination = dest_dir / dest_name
        data = source.read_bytes()
        same = False
        try:
            if destination.is_file() and destination.read_bytes() == data and os.access(destination, os.X_OK):
                same = True
        except OSError:
            same = False
        if not same:
            _atomic_write(destination, data, 0o755)
            changed.append(dest_name)
    return changed


def mic_indicator_autostart_entry(install_dir: Path | None = None) -> str:
    executable = Path(install_dir or default_bin_dir()) / HELPER_TARGETS["mic"]
    return (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Microphone mute indicator\n"
        "Comment=Show a microphone-off icon in the bar while the default input is muted\n"
        f"Exec={_desktop_exec_quote(str(executable))}\n"
        "Icon=microphone-sensitivity-muted-symbolic\n"
        "Terminal=false\n"
        "X-GNOME-Autostart-enabled=true\n"
    )


def install_mic_indicator_autostart(install_dir: Path | None = None) -> bool:
    """Create/update the XDG autostart entry; return True when it changed."""
    destination = mic_indicator_autostart_path()
    entry = mic_indicator_autostart_entry(install_dir)
    try:
        if destination.read_text(encoding="utf-8") == entry:
            return False
    except OSError:
        pass
    destination.parent.mkdir(parents=True, exist_ok=True)
    _atomic_write(destination, entry.encode("utf-8"), 0o644)
    return True


def start_mic_indicator(install_dir: Path | None = None) -> bool:
    """Start the installed indicator now if present (a second copy exits by itself)."""
    executable = Path(install_dir or default_bin_dir()) / HELPER_TARGETS["mic"]
    if not executable.is_file() or not os.access(executable, os.X_OK):
        return False
    try:
        subprocess.Popen([str(executable)], stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         start_new_session=True, close_fds=True)
    except OSError:
        return False
    return True


def _cache_helper_sources(sources: dict[str, Path | None], cache_dir: Path | None = None) -> None:
    directory = Path(cache_dir or default_launcher_dir())
    directory.mkdir(parents=True, exist_ok=True)
    for key, name in HELPER_CACHE_NAMES.items():
        source = sources.get(key)
        if not source:
            continue
        source = Path(source).resolve()
        destination = (directory / name).resolve()
        if source == destination:
            continue
        data = source.read_bytes()
        try:
            if destination.read_bytes() == data:
                continue
        except OSError:
            pass
        _atomic_write(destination, data, 0o644)


def _desktop_exec_quote(value: str) -> str:
    if re.fullmatch(r"[A-Za-z0-9_./+@=,:-]+", value):
        return value
    escaped = value.replace("\\", "\\\\").replace('"', '\\"').replace("`", "\\`").replace("$", "\\$")
    return f'"{escaped}"'


def install_desktop_launcher(script_path: Path | None = None,
                             sources: dict[str, Path | None] | None = None) -> tuple[Path, Path]:
    script = Path(script_path or __file__).resolve()
    bin_dir = default_bin_dir()
    bin_dir.mkdir(parents=True, exist_ok=True)
    installed_gui = bin_dir / "wrist-deck-gui"
    if script.resolve() != installed_gui.resolve():
        data = script.read_bytes()
        same = False
        try:
            same = (installed_gui.is_file() and installed_gui.read_bytes() == data
                    and os.access(installed_gui, os.X_OK))
        except OSError:
            same = False
        if not same:
            _atomic_write(installed_gui, data, 0o755)

    helpers = sources if sources is not None else find_helper_sources(script)
    try:
        _cache_helper_sources(helpers)
    except OSError:
        pass

    icon = desktop_icon_path()
    if not icon.is_file() or icon.read_text(encoding="utf-8") != ICON_SVG:
        _atomic_write(icon, ICON_SVG.encode("utf-8"), 0o644)

    desktop = desktop_file_path()
    exec_line = _desktop_exec_quote(str(installed_gui))
    entry = (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=Wrist Deck\n"
        "Comment=Edit macro pads and set up the Wrist Deck host\n"
        f"Exec={exec_line}\n"
        "Icon=wrist-deck\n"
        "Terminal=false\n"
        "Categories=Utility;\n"
        "Keywords=macro;watch;cmf;deck;\n"
        "StartupNotify=true\n"
        "StartupWMClass=wrist-deck\n"
    )
    if not desktop.is_file() or desktop.read_text(encoding="utf-8") != entry:
        _atomic_write(desktop, entry.encode("utf-8"), 0o644)

    desktop_dir = desktop.parent
    icons_dir = icon.parents[2]  # .../icons/hicolor
    for cmd in (("gtk-update-icon-cache", "-q", "-t", str(icons_dir)),
                ("update-desktop-database", "-q", str(desktop_dir))):
        executable = shutil.which(cmd[0])
        if executable:
            try:
                subprocess.run([executable, *cmd[1:]], check=False,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            except OSError:
                pass
    return installed_gui, desktop


# --- Status -----------------------------------------------------------------------------------

def _is_deck_cmd(args: list[str]) -> bool:
    for i, arg in enumerate(args):
        if Path(arg).name == "wp2apps" and i + 1 < len(args) and args[i + 1] == "deck":
            return True
    return any(Path(arg).name == "deck.py" for arg in args)


def find_daemon_pids(proc_root: Path | str = "/proc", uid: int | None = None) -> list[int]:
    root = Path(proc_root)
    uid = os.getuid() if uid is None else uid
    matches: list[tuple[int, int]] = []
    try:
        entries = list(root.iterdir())
    except OSError:
        return []
    for entry in entries:
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        try:
            if entry.stat().st_uid != uid:
                continue
            raw = (entry / "cmdline").read_bytes()
            args = [part.decode("utf-8", "replace") for part in raw.split(b"\0") if part]
            if not args or not _is_deck_cmd(args):
                continue
            try:
                tail = (entry / "stat").read_text().rsplit(")", 1)[1].split()
                if tail and tail[0] == "Z":
                    continue
            except (OSError, IndexError):
                pass
        except OSError:
            continue
        first = Path(args[0]).name
        score = 2 if first.startswith("python") or "python" in first else 1
        matches.append((score, pid))
    matches.sort(key=lambda item: (-item[0], item[1]))
    return [pid for _, pid in matches]


def session_cached(path: Path | None = None) -> bool:
    path = Path(path) if path else sessions_path()
    try:
        st = path.stat()
    except OSError:
        return False
    return stat.S_ISREG(st.st_mode) and st.st_size > 0


def launcher_installed() -> bool:
    desktop = desktop_file_path()
    try:
        return desktop.is_file() and (default_bin_dir() / "wrist-deck-gui").is_file()
    except OSError:
        return False


# --- GTK 4 / libadwaita UI --------------------------------------------------------------------

def run_gui(config_path: Path) -> int:
    try:
        import gi
        gi.require_version("Gtk", "4.0")
        gi.require_version("Adw", "1")
        gi.require_version("Pango", "1.0")
        gi.require_version("PangoCairo", "1.0")
        from gi.repository import Adw, Gdk, Gio, GLib, Gtk, Pango, PangoCairo
    except (ImportError, ValueError) as error:
        print(f"Wrist Deck needs GTK 4, libadwaita and PyGObject (python3-gobject): {error}", file=sys.stderr)
        return 1

    CSS = """
    .wrist-deck-window { background-color: @window_bg_color; color: @window_fg_color; }
    .sidebar-pane {
        background-color: alpha(@window_fg_color, 0.035);
        border-right: 1px solid alpha(@window_fg_color, 0.08);
    }
    .sidebar-heading {
        font-size: 0.76rem; font-weight: 800; letter-spacing: 1.3px;
        color: alpha(@window_fg_color, 0.52);
    }
    .section-label {
        font-size: 0.76rem; font-weight: 800; letter-spacing: 1.1px;
        color: alpha(@window_fg_color, 0.55);
    }
    .dim-label { color: alpha(@window_fg_color, 0.60); font-size: 0.9rem; }
    .hint-label { color: alpha(@window_fg_color, 0.58); font-size: 0.82rem; }
    .error-text { color: #FF7B70; font-size: 0.86rem; }
    .view-title { font-size: 1.65rem; font-weight: 800; }
    .sidebar-list, .sidebar-list row { background: transparent; }
    .sidebar-list row { padding: 0; }
    .sidebar-list row:selected { background: transparent; }
    .sidebar-row { padding: 9px 10px; border-radius: 12px; }
    .sidebar-row:hover { background-color: alpha(@window_fg_color, 0.05); }
    .sidebar-row.selected { background-color: alpha(@accent_bg_color, 0.24); }
    .sidebar-row .page-title { font-weight: 650; }
    .page-badge {
        min-width: 24px; min-height: 24px; border-radius: 12px;
        background-color: alpha(@window_fg_color, 0.08);
        font-size: 0.78rem; font-weight: 700;
    }
    .sidebar-row.selected .page-badge { background-color: @accent_bg_color; color: @accent_fg_color; }
    .setup-button {
        border-radius: 12px; padding: 9px 10px;
        background: transparent; box-shadow: none;
    }
    .setup-button:hover { background-color: alpha(@window_fg_color, 0.05); }
    .setup-button.active { background-color: alpha(@accent_bg_color, 0.22); }
    .pad-card {
        background-color: alpha(@window_fg_color, 0.045);
        border: 1px solid alpha(@window_fg_color, 0.09);
        border-radius: 18px; padding: 15px;
    }
    .pad-card-empty {
        background-color: alpha(@window_fg_color, 0.02);
        border: 1px dashed alpha(@window_fg_color, 0.20);
        border-radius: 18px; padding: 15px;
    }
    .preview-card {
        background-color: #07080B; border-radius: 24px; padding: 12px;
        border: 1px solid alpha(@window_fg_color, 0.12);
    }
    .info-card {
        background-color: alpha(@window_fg_color, 0.035);
        border: 1px solid alpha(@window_fg_color, 0.07);
        border-radius: 16px; padding: 14px;
    }
    .entry-title { font-size: 1.32rem; font-weight: 750; min-height: 40px; }
    .mono { font-family: "JetBrains Mono", "Noto Sans Mono", monospace; font-size: 0.92rem; }
    .swatch {
        min-width: 24px; min-height: 24px; padding: 0; margin: 0;
        border-radius: 999px; border: 2px solid transparent;
        box-shadow: none; background-image: none;
    }
    .swatch:hover { border-color: alpha(@window_fg_color, 0.55); }
    .swatch:checked { border-color: @window_fg_color; }
    .accent-dot { min-width: 9px; min-height: 9px; border-radius: 999px; }
    .c0 { background-color: #FF8A34; }
    .c1 { background-color: #3ABEFF; }
    .c2 { background-color: #54DC84; }
    .c3 { background-color: #B27CFF; }
    .c4 { background-color: #FFD054; }
    .c5 { background-color: #5C8CFF; }
    .c6 { background-color: #FF70AC; }
    .c7 { background-color: #A0E860; }
    .status-pill {
        padding: 3px 9px; border-radius: 999px;
        font-size: 0.76rem; font-weight: 750;
    }
    .status-ok { background-color: rgba(84, 220, 132, 0.16); color: #6EE7A0; }
    .status-warn { background-color: rgba(255, 208, 84, 0.16); color: #FFD866; }
    .status-missing { background-color: alpha(@window_fg_color, 0.09); color: alpha(@window_fg_color, 0.65); }
    .status-fail { background-color: rgba(255, 106, 90, 0.16); color: #FF8679; }
    .error { box-shadow: inset 0 0 0 1px rgba(255, 106, 90, 0.85); }
    .header-subtitle { font-size: 0.78rem; color: alpha(@window_fg_color, 0.58); }
    .header-subtitle.unsaved { color: #FFD866; }
    """

    class BrandMark(Gtk.DrawingArea):
        def __init__(self):
            super().__init__()
            self.set_content_width(28)
            self.set_content_height(28)
            self.set_valign(Gtk.Align.CENTER)
            self.set_draw_func(self._draw)

        @staticmethod
        def _rounded(cr, x, y, w, h, r):
            cr.new_sub_path()
            cr.arc(x + w - r, y + r, r, -1.5708, 0)
            cr.arc(x + w - r, y + h - r, r, 0, 1.5708)
            cr.arc(x + r, y + h - r, r, 1.5708, 3.1416)
            cr.arc(x + r, y + r, r, 3.1416, 4.7124)
            cr.close_path()

        def _draw(self, _area, cr, width, height):
            size = min(width, height)
            cr.save()
            cr.scale(size / 96.0, size / 96.0)
            cr.arc(48, 48, 48, 0, 6.2832)
            cr.set_source_rgb(0.16, 0.19, 0.25)
            cr.fill()
            for x, y, c in ((23, 24, PALETTE[0]), (50, 24, PALETTE[1]),
                            (23, 49, PALETTE[2]), (50, 49, PALETTE[3])):
                cr.set_source_rgb(c[0] / 255, c[1] / 255, c[2] / 255)
                self._rounded(cr, x, y, 23, 21, 6)
                cr.fill()
                cr.set_source_rgba(1, 1, 1, 0.85)
                self._rounded(cr, x + 4, y + 5, 15, 2.6, 1.3)
                cr.fill()
            cr.restore()

    class WatchPreview(Gtk.DrawingArea):
        def __init__(self):
            super().__init__()
            self.page = None
            self.page_index = 0
            self.page_count = 0
            self.set_content_width(330)
            self.set_content_height(330)
            self.set_hexpand(True)
            self.set_draw_func(self._draw)

        def set_model(self, page, page_index, page_count):
            self.page = page
            self.page_index = page_index
            self.page_count = page_count
            self.queue_draw()

        @staticmethod
        def _rounded(cr, x, y, w, h, r):
            cr.new_sub_path()
            cr.arc(x + w - r, y + r, r, -1.5708, 0)
            cr.arc(x + w - r, y + h - r, r, 0, 1.5708)
            cr.arc(x + r, y + h - r, r, 1.5708, 3.1416)
            cr.arc(x + r, y + r, r, 3.1416, 4.7124)
            cr.close_path()

        @staticmethod
        def _mix(a, b, amount):
            return tuple(round(a[i] * (1 - amount) + b[i] * amount) for i in range(3))

        @staticmethod
        def _text(cr, text, cx, y, max_width, rgb, px=20):
            layout = PangoCairo.create_layout(cr)
            desc = Pango.FontDescription.from_string("Inter")
            desc.set_weight(Pango.Weight.MEDIUM)
            desc.set_absolute_size(px * Pango.SCALE)
            layout.set_font_description(desc)
            layout.set_text(text, -1)
            layout.set_width(int(max_width * Pango.SCALE))
            layout.set_ellipsize(Pango.EllipsizeMode.END)
            layout.set_alignment(Pango.Alignment.CENTER)
            cr.set_source_rgb(rgb[0] / 255, rgb[1] / 255, rgb[2] / 255)
            cr.move_to(cx - max_width / 2, y)
            PangoCairo.show_layout(cr, layout)
            # show_layout leaves Cairo's current point at the end of the last glyph, so a
            # following arc() would draw a line from the text to the arc. Clear the path.
            cr.new_path()

        def _draw(self, _area, cr, width, height):
            radius = min(width, height) / 2 - 13
            if radius <= 10:
                return
            cx, cy = width / 2, height / 2
            cr.save()
            cr.arc(cx, cy + 3, radius + 5, 0, 6.2832)
            cr.set_source_rgba(0, 0, 0, 0.32)
            cr.fill()
            cr.arc(cx, cy, radius + 5, 0, 6.2832)
            cr.set_source_rgb(0.20, 0.23, 0.30)
            cr.fill()
            cr.arc(cx, cy, radius, 0, 6.2832)
            cr.set_source_rgb(7 / 255, 8 / 255, 11 / 255)
            cr.fill()
            cr.save()
            cr.arc(cx, cy, radius, 0, 6.2832)
            cr.clip()
            scale = radius * 2 / 466.0
            cr.translate(cx - radius, cy - radius)
            cr.scale(scale, scale)

            page = self.page
            title = page.title if page is not None and page.title.strip() else "WRIST DECK"
            self._text(cr, title, 233, 24, 248, (245, 245, 250))
            if self.page_count > 1:
                step = 15
                start = 233 - (self.page_count - 1) * step / 2
                for i in range(self.page_count):
                    on = i == self.page_index
                    color = PALETTE[0] if on else (96, 100, 110)
                    cr.arc(start + i * step, 66, 5 if on else 4, 0, 6.2832)
                    cr.set_source_rgb(color[0] / 255, color[1] / 255, color[2] / 255)
                    cr.fill()
            for i, (x, y, w, h) in enumerate(PAD_RECTS):
                pad = page.pads[i] if page is not None and i < len(page.pads) else Pad(color=i)
                if not pad.active:
                    fill = (13, 14, 18)
                    self._rounded(cr, x, y, w, h, 34)
                    cr.set_source_rgb(fill[0] / 255, fill[1] / 255, fill[2] / 255)
                    cr.fill()
                    continue
                accent = PALETTE[pad.color % len(PALETTE)]
                fill = self._mix((25, 27, 34), accent, 0.30)
                self._rounded(cr, x, y, w, h, 34)
                cr.set_source_rgb(fill[0] / 255, fill[1] / 255, fill[2] / 255)
                cr.fill()
                self._rounded(cr, x + 22, y + 20, w - 44, 8, 4)
                cr.set_source_rgb(accent[0] / 255, accent[1] / 255, accent[2] / 255)
                cr.fill()
                label = _clean(pad.label)
                self._text(cr, label, x + w / 2, y + 64, w - 32, (245, 245, 250))
            status = "NO PAGES" if self.page_count == 0 else "READY"
            self._text(cr, status, 233, 398, 292, (143, 148, 158), 18)
            cr.restore()
            cr.new_path()
            cr.arc(cx, cy, radius + 0.5, 0, 6.2832)
            cr.set_line_width(1.5)
            cr.set_source_rgba(1, 1, 1, 0.14)
            cr.stroke()
            cr.restore()

    class WristDeckWindow(Adw.ApplicationWindow):
        def __init__(self, app, config_path: Path):
            super().__init__(application=app)
            self.config_path = config_path
            self.set_title("Wrist Deck")
            self.set_size_request(1060, 680)
            self.set_default_size(1240, 800)
            self.add_css_class("wrist-deck-window")

            self.model = DeckConfig()
            self.dirty = False
            self.current_page: int | None = 0
            self.view = "editor"
            self._updating = False
            self._closed = False
            self._saved_close = False
            self._disk_sig = None
            self._load_error: str | None = None
            self._status_labels: dict[str, object] = {}
            self.sidebar_rows: list[dict] = []

            self._load_initial()
            self._build_ui()
            self._load_model_into_ui()
            self.refresh_status()
            self._status_source = GLib.timeout_add(1500, self._poll)
            self.connect("close-request", self._on_close_request)
            self.connect("destroy", self._on_destroy)

        # ---- initial loading and disk sync
        def _load_initial(self):
            self.model = DeckConfig()
            try:
                self.model = load_config_file(self.config_path)
                self.dirty = False
                self._load_error = None
                self._remember_disk_sig()
            except ConfigError as error:
                if not self.config_path.exists():
                    self.model = default_deck()
                    self.dirty = True
                    self._load_error = None
                    self._disk_sig = None
                else:
                    self.model = default_deck()
                    self.dirty = False
                    self._load_error = str(error)
                    self._remember_disk_sig()
                    GLib.idle_add(lambda: self.toast(f"Could not load config: {self._load_error}"))

        def _remember_disk_sig(self):
            try:
                st = self.config_path.stat()
                self._disk_sig = (st.st_mtime_ns, st.st_size)
            except OSError:
                self._disk_sig = None

        def _on_destroy(self, *_args):
            self._closed = True

        def _poll(self):
            if self._closed:
                return False
            self.refresh_status()
            self._check_disk()
            return True

        def _check_disk(self):
            try:
                st = self.config_path.stat()
                sig = (st.st_mtime_ns, st.st_size)
            except OSError:
                sig = None
            if sig == self._disk_sig:
                return
            self._disk_sig = sig
            if sig is None:
                return
            if self.dirty:
                if not self._updating:
                    self.toast("Config changed on disk — Save will overwrite it")
                return
            try:
                fresh = load_config_file(self.config_path)
            except ConfigError as error:
                self._load_error = str(error)
                self.refresh_status()
                return
            self._load_error = None
            if fresh != self.model:
                self.model = fresh
                if self.current_page is not None and self.model.pages:
                    self.current_page = min(self.current_page, len(self.model.pages) - 1)
                else:
                    self.current_page = 0 if self.model.pages else None
                self._load_model_into_ui()
                self.toast("Reloaded config from disk")

        # ---- small widget helpers
        @staticmethod
        def _clear_box(box):
            while (child := box.get_first_child()) is not None:
                box.remove(child)

        @staticmethod
        def _set_error(widget, invalid: bool):
            if invalid:
                widget.add_css_class("error")
            else:
                widget.remove_css_class("error")

        @staticmethod
        def _pill(text: str, kind: str = "missing"):
            label = Gtk.Label(label=text)
            label.add_css_class("status-pill")
            label.add_css_class(f"status-{kind}")
            label.set_valign(Gtk.Align.CENTER)
            return label

        @staticmethod
        def _set_pill(label: Gtk.Label, text: str, kind: str):
            label.set_label(text)
            for name in ("ok", "warn", "missing", "fail"):
                label.remove_css_class(f"status-{name}")
            label.add_css_class(f"status-{kind}")

        def toast(self, text: str, timeout: int = 3):
            toast = Adw.Toast(title=text)
            toast.set_timeout(timeout)
            self.toast_overlay.add_toast(toast)

        def _icon_button(self, icon: str, tooltip: str, callback=None, destructive: bool = False):
            button = Gtk.Button.new_from_icon_name(icon)
            button.set_tooltip_text(tooltip)
            button.add_css_class("flat")
            if destructive:
                button.add_css_class("destructive-action")
            if callback is not None:
                button.connect("clicked", lambda *_: callback())
            return button

        # ---- top-level UI
        def _build_ui(self):
            self.toast_overlay = Adw.ToastOverlay()
            self.toolbar = Adw.ToolbarView()
            self.header = Adw.HeaderBar()

            title_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=9)
            title_box.append(BrandMark())
            title_text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0, valign=Gtk.Align.CENTER)
            self.header_title = Gtk.Label(label="Wrist Deck", xalign=0)
            self.header_title.add_css_class("title")
            self.header_subtitle = Gtk.Label(label="Loading…", xalign=0)
            self.header_subtitle.add_css_class("header-subtitle")
            title_text.append(self.header_title)
            title_text.append(self.header_subtitle)
            title_box.append(title_text)
            self.header.set_title_widget(title_box)

            self.save_button = Gtk.Button(label="Save")
            self.save_button.set_icon_name("document-save-symbolic")
            self.save_button.add_css_class("suggested-action")
            self.save_button.set_tooltip_text("Save and hot-reload the watch deck (Ctrl+S)")
            self.save_button.connect("clicked", lambda *_: self.save())
            self.header.pack_end(self.save_button)

            menu = Gio.Menu()
            menu.append("Reload from Disk", "win.reload")
            menu.append("Install Desktop Launcher", "win.install-desktop")
            menu.append("About Wrist Deck", "win.about")
            menu_button = Gtk.MenuButton()
            menu_button.set_icon_name("open-menu-symbolic")
            menu_button.set_tooltip_text("Main menu")
            menu_button.set_menu_model(menu)
            self.header.pack_end(menu_button)

            self._add_action("reload", self._reload_action)
            self._add_action("install-desktop", self._install_desktop_action)
            self._add_action("about", self._about_action)

            self.toolbar.add_top_bar(self.header)

            root = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
            root.append(self._build_sidebar())
            self.stack = Gtk.Stack()
            self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
            self.stack.set_transition_duration(120)
            self.stack.set_hexpand(True)
            self.stack.set_vexpand(True)
            self.stack.add_named(self._build_editor_page(), "editor")
            self.stack.add_named(self._build_setup_page(), "setup")
            root.append(self.stack)
            self.toolbar.set_content(root)
            self.toast_overlay.set_child(self.toolbar)
            self.set_content(self.toast_overlay)

        def _add_action(self, name: str, callback):
            action = Gio.SimpleAction.new(name, None)
            action.connect("activate", lambda *_: callback())
            self.add_action(action)

        # ---- sidebar
        def _build_sidebar(self):
            sidebar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
            sidebar.set_size_request(250, -1)
            sidebar.add_css_class("sidebar-pane")

            top = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            top.set_margin_top(14)
            top.set_margin_bottom(8)
            top.set_margin_start(16)
            top.set_margin_end(10)
            heading = Gtk.Label(label="PAGES", xalign=0)
            heading.add_css_class("sidebar-heading")
            heading.set_hexpand(True)
            top.append(heading)
            self.page_count_label = Gtk.Label(label="0", xalign=1)
            self.page_count_label.add_css_class("dim-label")
            top.append(self.page_count_label)
            add = Gtk.Button.new_from_icon_name("list-add-symbolic")
            add.add_css_class("flat")
            add.set_tooltip_text("Add a page (max 8)")
            add.connect("clicked", lambda *_: self.add_page())
            top.append(add)
            sidebar.append(top)

            scroll = Gtk.ScrolledWindow()
            scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
            scroll.set_vexpand(True)
            self.page_list = Gtk.ListBox()
            self.page_list.add_css_class("sidebar-list")
            self.page_list.set_selection_mode(Gtk.SelectionMode.SINGLE)
            self.page_list.connect("row-selected", self._on_page_selected)
            scroll.set_child(self.page_list)
            sidebar.append(scroll)

            footer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            footer.set_margin_top(8)
            footer.set_margin_bottom(12)
            footer.set_margin_start(10)
            footer.set_margin_end(10)
            sep = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
            sep.set_margin_bottom(2)
            footer.append(sep)

            self.setup_button = Gtk.Button()
            self.setup_button.add_css_class("setup-button")
            setup_content = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            setup_icon = Gtk.Image.new_from_icon_name("preferences-system-symbolic")
            setup_content.append(setup_icon)
            setup_text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=1)
            setup_title = Gtk.Label(label="Setup & status", xalign=0)
            setup_title.add_css_class("page-title")
            self.setup_subtitle = Gtk.Label(label="Checking status…", xalign=0)
            self.setup_subtitle.add_css_class("hint-label")
            self.setup_subtitle.set_ellipsize(Pango.EllipsizeMode.END)
            setup_text.set_hexpand(True)
            setup_text.append(setup_title)
            setup_text.append(self.setup_subtitle)
            setup_content.append(setup_text)
            self.setup_button.set_child(setup_content)
            self.setup_button.connect("clicked", lambda *_: self.show_setup())
            footer.append(self.setup_button)
            sidebar.append(footer)
            self.sidebar = sidebar
            return sidebar

        def _make_sidebar_row(self, index: int, page: Page):
            row = Gtk.ListBoxRow()
            row.set_activatable(True)
            inner = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            inner.add_css_class("sidebar-row")
            badge = Gtk.Label(label=str(index + 1))
            badge.add_css_class("page-badge")
            badge.set_valign(Gtk.Align.CENTER)
            texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=1)
            texts.set_hexpand(True)
            title = Gtk.Label(label=self._page_display_title(page), xalign=0)
            title.add_css_class("page-title")
            title.set_ellipsize(Pango.EllipsizeMode.END)
            count = sum(1 for pad in page.pads if pad.active)
            subtitle = Gtk.Label(label=f"{count} pad{'s' if count != 1 else ''}" if count else "Empty page", xalign=0)
            subtitle.add_css_class("hint-label")
            texts.append(title)
            texts.append(subtitle)
            inner.append(badge)
            inner.append(texts)
            row.set_child(inner)
            return row, {"row": row, "inner": inner, "title": title, "subtitle": subtitle}

        @staticmethod
        def _page_display_title(page: Page) -> str:
            text = _clean(page.title)
            return text if text else "Untitled page"

        def rebuild_sidebar(self):
            self._updating = True
            self._clear_box(self.page_list)
            self.sidebar_rows = []
            for i, page in enumerate(self.model.pages):
                row, record = self._make_sidebar_row(i, page)
                self.page_list.append(row)
                self.sidebar_rows.append(record)
            if self.view == "editor" and self.current_page is not None and self.current_page < len(self.sidebar_rows):
                self.page_list.select_row(self.sidebar_rows[self.current_page]["row"])
            else:
                self.page_list.select_row(None)
            self._updating = False
            self.page_count_label.set_label(f"{len(self.model.pages)} / {MAX_PAGES}")
            self._apply_sidebar_selection()

        def _apply_sidebar_selection(self):
            for i, record in enumerate(self.sidebar_rows):
                if self.view == "editor" and i == self.current_page:
                    record["inner"].add_css_class("selected")
                else:
                    record["inner"].remove_css_class("selected")
            if self.view == "setup":
                self.setup_button.add_css_class("active")
            else:
                self.setup_button.remove_css_class("active")

        def _on_page_selected(self, _listbox, row):
            if self._updating or row is None:
                return
            for i, record in enumerate(self.sidebar_rows):
                if record["row"] is row:
                    self.view = "editor"
                    self.current_page = i
                    self.stack.set_visible_child_name("editor")
                    self.rebuild_editor()
                    self._apply_sidebar_selection()
                    return

        def _update_sidebar_row(self, index: int):
            if not (0 <= index < len(self.sidebar_rows)) or index >= len(self.model.pages):
                return
            page = self.model.pages[index]
            record = self.sidebar_rows[index]
            record["title"].set_label(self._page_display_title(page))
            count = sum(1 for pad in page.pads if pad.active)
            record["subtitle"].set_label(f"{count} pad{'s' if count != 1 else ''}" if count else "Empty page")

        # ---- editor page
        def _build_editor_page(self):
            scroll = Gtk.ScrolledWindow()
            scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
            scroll.set_hexpand(True)
            scroll.set_vexpand(True)
            self.editor_scroll = scroll
            self.editor_holder = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
            scroll.set_child(self.editor_holder)
            return scroll

        def _build_empty_state(self):
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
            box.set_valign(Gtk.Align.CENTER)
            box.set_halign(Gtk.Align.CENTER)
            box.set_vexpand(True)
            box.set_margin_top(70)
            icon = Gtk.Image.new_from_icon_name("view-grid-symbolic")
            icon.set_pixel_size(64)
            icon.add_css_class("dim-label")
            box.append(icon)
            title = Gtk.Label(label="No pages yet")
            title.add_css_class("view-title")
            box.append(title)
            subtitle = Gtk.Label(label="Add a page to start building your watch deck.")
            subtitle.add_css_class("dim-label")
            box.append(subtitle)
            button = Gtk.Button(label="Add Page")
            button.set_icon_name("list-add-symbolic")
            button.add_css_class("suggested-action")
            button.set_halign(Gtk.Align.CENTER)
            button.set_margin_top(8)
            button.connect("clicked", lambda *_: self.add_page())
            box.append(button)
            return box

        def rebuild_editor(self):
            self._clear_box(self.editor_holder)
            if not self.model.pages:
                self.current_page = None
                self.editor_holder.append(self._build_empty_state())
                self.preview.set_model(None, 0, 0)
                return
            if self.current_page is None or self.current_page >= len(self.model.pages):
                self.current_page = 0
            index = self.current_page
            page = self.model.pages[index]
            outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
            outer.set_margin_top(24)
            outer.set_margin_bottom(28)
            outer.set_margin_start(24)
            outer.set_margin_end(24)
            outer.set_hexpand(True)
            clamp = Adw.Clamp()
            clamp.set_maximum_size(1080)
            clamp.set_tightening_threshold(920)
            clamp.set_child(outer)
            self.editor_holder.append(clamp)

            columns = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=22)
            outer.append(columns)
            left = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
            left.set_hexpand(True)
            columns.append(left)
            right = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
            right.set_size_request(354, -1)
            columns.append(right)

            # page header
            header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            title_col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            title_col.set_hexpand(True)
            title_label = Gtk.Label(label="PAGE TITLE", xalign=0)
            title_label.add_css_class("section-label")
            title_col.append(title_label)
            self.title_entry = Gtk.Entry()
            self.title_entry.set_text(page.title)
            self.title_entry.set_placeholder_text("Page title")
            self.title_entry.set_max_length(TITLE_MAX)
            self.title_entry.set_hexpand(True)
            self.title_entry.add_css_class("entry-title")
            self.title_entry.connect("changed", self._on_title_changed)
            title_col.append(self.title_entry)
            header.append(title_col)

            buttons = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=4)
            buttons.set_valign(Gtk.Align.END)
            up = self._icon_button("go-up-symbolic", "Move page up", lambda: self.move_page(-1))
            up.set_sensitive(index > 0)
            down = self._icon_button("go-down-symbolic", "Move page down", lambda: self.move_page(1))
            down.set_sensitive(index < len(self.model.pages) - 1)
            delete = self._icon_button("user-trash-symbolic", "Delete page", self._delete_current_page, destructive=True)
            buttons.append(up)
            buttons.append(down)
            buttons.append(delete)
            header.append(buttons)
            left.append(header)

            hint = Gtk.Label(
                label="Four pads sit in the watch's 2×2 grid. The crown turns pages. "
                      "Save writes config.toml and the daemon refreshes the watch.",
                xalign=0, wrap=True)
            hint.add_css_class("dim-label")
            left.append(hint)

            grid = Gtk.Grid()
            grid.set_column_homogeneous(True)
            grid.set_row_spacing(14)
            grid.set_column_spacing(14)
            grid.set_hexpand(True)
            active_count = sum(1 for pad in page.pads if pad.active)
            for i in range(PADS):
                pad = page.pads[i] if i < len(page.pads) else Pad(color=i)
                if pad.active:
                    card = self._build_pad_card(i, pad, i == active_count - 1)
                else:
                    card = self._build_empty_pad_card(i, i == active_count)
                grid.attach(card, i % 2, i // 2, 1, 1)
            left.append(grid)

            # preview column
            preview_heading = Gtk.Label(label="WATCH PREVIEW", xalign=0)
            preview_heading.add_css_class("section-label")
            right.append(preview_heading)
            preview_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
            preview_card.add_css_class("preview-card")
            self.preview = WatchPreview()
            self.preview.set_size_request(330, 330)
            preview_card.append(self.preview)
            right.append(preview_card)
            self.preview_info = Gtk.Label(xalign=0.5)
            self.preview_info.add_css_class("hint-label")
            right.append(self.preview_info)

            info_card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=9)
            info_card.add_css_class("info-card")
            info_title = Gtk.Label(label="HOW IT WORKS", xalign=0)
            info_title.add_css_class("section-label")
            info_card.append(info_title)
            for icon_name, text in (
                ("go-up-symbolic", "Turn the crown to switch pages."),
                ("object-select-symbolic", "Tap a pad to run its command or key chord."),
                ("document-save-symbolic", "Save hot-reloads the deck within a second."),
            ):
                row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
                icon = Gtk.Image.new_from_icon_name(icon_name)
                icon.add_css_class("dim-label")
                label = Gtk.Label(label=text, xalign=0, wrap=True)
                label.set_hexpand(True)
                label.add_css_class("dim-label")
                row.append(icon)
                row.append(label)
                info_card.append(row)
            right.append(info_card)

            self._editor_page = page
            self.preview.set_model(page, index, len(self.model.pages))
            self.preview_info.set_label(f"Page {index + 1} of {len(self.model.pages)} · {active_count} of {PADS} pads")

        def _build_pad_card(self, index: int, pad: Pad, last_active: bool):
            card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=9)
            card.add_css_class("pad-card")
            card.set_hexpand(True)
            card.set_size_request(-1, 244)

            header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=7)
            dot = Gtk.Box()
            dot.add_css_class("accent-dot")
            dot.add_css_class(f"c{pad.color}")
            dot.set_valign(Gtk.Align.CENTER)
            label = Gtk.Label(label=f"PAD {index + 1}", xalign=0)
            label.add_css_class("section-label")
            label.set_hexpand(True)
            header.append(dot)
            header.append(label)
            if last_active:
                clear = self._icon_button("user-trash-symbolic", "Remove this (last) pad",
                                          lambda: self.clear_pad(index))
                clear.set_valign(Gtk.Align.CENTER)
                header.append(clear)
            card.append(header)

            label_entry = Gtk.Entry()
            label_entry.set_text(pad.label)
            label_entry.set_placeholder_text("Label (e.g. PLAY)")
            label_entry.set_max_length(LABEL_MAX)
            label_entry.set_tooltip_text("Up to 12 ASCII characters; shown centred on the pad")

            def on_label_changed(entry):
                pad.label = entry.get_text()
                self._set_error(entry, not _clean(pad.label))
                self.mark_dirty()
                if self.preview is not None:
                    self.preview.queue_draw()

            label_entry.connect("changed", on_label_changed)
            self._set_error(label_entry, not _clean(pad.label))
            card.append(label_entry)

            mode_dropdown = Gtk.DropDown.new_from_strings(["Shell command", "Key chord"])
            mode_dropdown.set_hexpand(True)
            mode_dropdown.set_tooltip_text("A pad runs either a shell command or sends one key chord")
            mode_dropdown.set_selected(0 if pad.action.run is not None else 1)
            action_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=7)
            self._populate_action_box(action_box, pad, label_entry)

            def on_mode_changed(dropdown, _pspec):
                if self._updating:
                    return
                selected = dropdown.get_selected()
                if selected == 0 and pad.action.keys is not None:
                    pad.action = Action(run="")
                    self._populate_action_box(action_box, pad, label_entry)
                    self.mark_dirty()
                elif selected == 1 and pad.action.run is not None:
                    pad.action = Action(keys="")
                    self._populate_action_box(action_box, pad, label_entry)
                    self.mark_dirty()

            mode_dropdown.connect("notify::selected", on_mode_changed)
            card.append(mode_dropdown)
            card.append(action_box)

            colour_row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=4)
            colour_label = Gtk.Label(label="COLOUR", xalign=0)
            colour_label.add_css_class("section-label")
            colour_row.append(colour_label)
            spacer = Gtk.Box()
            spacer.set_hexpand(True)
            colour_row.append(spacer)
            swatches: list[tuple[int, Gtk.ToggleButton]] = []
            for color in range(8):
                button = Gtk.ToggleButton()
                button.add_css_class("swatch")
                button.add_css_class(f"c{color}")
                button.set_tooltip_text(PALETTE_NAMES[color])
                button.set_active(color == pad.color)
                button.set_valign(Gtk.Align.CENTER)
                swatches.append((color, button))
            for color, button in swatches:
                def on_toggled(btn, chosen=color):
                    if self._updating:
                        return
                    if not btn.get_active():
                        if pad.color == chosen:
                            self._updating = True
                            btn.set_active(True)
                            self._updating = False
                        return
                    if pad.color == chosen:
                        return
                    self._updating = True
                    pad.color = chosen
                    for other_color, other in swatches:
                        if other_color != chosen:
                            other.set_active(False)
                    self._updating = False
                    dot.remove_css_class("c0")
                    for c in range(8):
                        dot.remove_css_class(f"c{c}")
                    dot.add_css_class(f"c{pad.color}")
                    self.mark_dirty()
                    if self.preview is not None:
                        self.preview.queue_draw()
                        self._update_preview_info()
                button.connect("toggled", on_toggled)
                colour_row.append(button)
            card.append(colour_row)
            return card

        def _populate_action_box(self, box: Gtk.Box, pad: Pad, label_entry: Gtk.Entry | None = None):
            self._clear_box(box)
            action = pad.action
            if action.run is not None:
                entry = Gtk.Entry()
                entry.set_text(action.run)
                entry.set_placeholder_text("Command (run with sh -c, e.g. playerctl play-pause)")
                entry.set_hexpand(True)
                entry.add_css_class("mono")
                entry.set_tooltip_text(action.run if action.run.strip() else
                                       "Shell command; the first line of output shows on the watch")

                def on_run_changed(widget):
                    action.run = widget.get_text()
                    self._set_error(widget, not action.run.strip())
                    widget.set_tooltip_text(action.run if action.run.strip() else
                                            "Shell command; the first line of output shows on the watch")
                    self.mark_dirty()

                entry.connect("changed", on_run_changed)
                self._set_error(entry, not action.run.strip())
                box.append(entry)

                opts = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
                timeout_label = Gtk.Label(label="Timeout")
                timeout_label.add_css_class("hint-label")
                opts.append(timeout_label)
                spin = Gtk.SpinButton.new_with_range(MIN_TIMEOUT_MS / 1000, MAX_TIMEOUT_MS / 1000, 0.5)
                spin.set_digits(1)
                spin.set_numeric(True)
                spin.set_value(action.timeout_ms / 1000)
                spin.set_width_chars(4)
                spin.set_tooltip_text("Seconds before the command is stopped (0.5–7.0)")
                spin.set_valign(Gtk.Align.CENTER)

                def on_timeout_changed(widget):
                    if self._updating:
                        return
                    action.timeout_ms = int(round(widget.get_value() * 1000))
                    self.mark_dirty()

                spin.connect("value-changed", on_timeout_changed)
                opts.append(spin)
                spacer = Gtk.Box()
                spacer.set_hexpand(True)
                opts.append(spacer)
                detach_label = Gtk.Label(label="Detach")
                detach_label.add_css_class("hint-label")
                opts.append(detach_label)
                detach = Gtk.Switch()
                detach.set_active(action.detach)
                detach.set_valign(Gtk.Align.CENTER)
                detach.set_tooltip_text("Return OK after 250 ms; for apps that keep running")

                def on_detach_changed(widget, _pspec):
                    if self._updating:
                        return
                    action.detach = widget.get_active()
                    self.mark_dirty()

                detach.connect("notify::active", on_detach_changed)
                opts.append(detach)
                box.append(opts)
                note = Gtk.Label(label="Detach waits 250 ms, then reports OK for GUI apps.", xalign=0, wrap=True)
                note.add_css_class("hint-label")
                box.append(note)
            else:
                entry = Gtk.Entry()
                entry.set_text(action.keys)
                entry.set_placeholder_text("Key chord (e.g. XF86AudioNext)")
                entry.set_hexpand(True)
                entry.add_css_class("mono")
                entry.set_tooltip_text("One chord, appended to the key command in Setup & status")

                def on_keys_changed(widget):
                    action.keys = widget.get_text()
                    self._set_error(widget, not action.keys.strip())
                    self.mark_dirty()

                entry.connect("changed", on_keys_changed)
                self._set_error(entry, not action.keys.strip())
                box.append(entry)
                note = Gtk.Label(label="Uses the key command from Setup & status.", xalign=0, wrap=True)
                note.add_css_class("hint-label")
                box.append(note)

        def _build_empty_pad_card(self, index: int, first_empty: bool):
            card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
            card.add_css_class("pad-card-empty")
            card.set_hexpand(True)
            card.set_size_request(-1, 244)
            header = Gtk.Label(label=f"PAD {index + 1}", xalign=0)
            header.add_css_class("section-label")
            card.append(header)
            fill = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
            fill.set_vexpand(True)
            fill.set_valign(Gtk.Align.CENTER)
            fill.set_halign(Gtk.Align.CENTER)
            if first_empty:
                icon = Gtk.Image.new_from_icon_name("list-add-symbolic")
                icon.set_pixel_size(26)
                icon.add_css_class("dim-label")
                fill.append(icon)
                text = Gtk.Label(label="Empty pad")
                text.add_css_class("dim-label")
                fill.append(text)
                button = Gtk.Button(label="Add Pad")
                button.set_halign(Gtk.Align.CENTER)
                button.connect("clicked", lambda *_: self.add_pad(index))
                fill.append(button)
            else:
                icon = Gtk.Image.new_from_icon_name("list-add-symbolic")
                icon.set_pixel_size(22)
                icon.add_css_class("dim-label")
                fill.append(icon)
                text = Gtk.Label(label="Empty slot")
                text.add_css_class("dim-label")
                fill.append(text)
                hint = Gtk.Label(label="Fill earlier pads first")
                hint.add_css_class("hint-label")
                fill.append(hint)
            card.append(fill)
            return card

        def _update_preview_info(self):
            if not hasattr(self, "preview_info") or self.current_page is None or not self.model.pages:
                return
            page = self.model.pages[self.current_page]
            active = sum(1 for pad in page.pads if pad.active)
            self.preview_info.set_label(
                f"Page {self.current_page + 1} of {len(self.model.pages)} · {active} of {PADS} pads")

        def _on_title_changed(self, entry):
            if self._updating or self.current_page is None or not self.model.pages:
                return
            page = self.model.pages[self.current_page]
            page.title = entry.get_text()
            self._set_error(entry, not _clean(page.title))
            self._update_sidebar_row(self.current_page)
            self.mark_dirty()
            if self.preview is not None:
                self.preview.queue_draw()

        def mark_dirty(self):
            if self._updating:
                return
            if not self.dirty:
                self.dirty = True
                self._update_header_state()
            self._update_config_status()

        def _update_header_state(self):
            if self._load_error and not self.dirty:
                self.header_subtitle.set_label("Config error")
                self.header_subtitle.add_css_class("unsaved")
                self.save_button.set_sensitive(True)
                return
            if self.dirty:
                self.header_subtitle.set_label("Unsaved changes")
                self.header_subtitle.add_css_class("unsaved")
                self.save_button.set_sensitive(True)
            else:
                self.header_subtitle.set_label("All changes saved")
                self.header_subtitle.remove_css_class("unsaved")
                self.save_button.set_sensitive(False)

        # ---- model operations
        def add_page(self):
            if len(self.model.pages) >= MAX_PAGES:
                self.toast(f"Maximum of {MAX_PAGES} pages reached")
                return
            taken = {_clean(page.title) for page in self.model.pages}
            n = len(self.model.pages) + 1
            while f"PAGE {n}" in taken:
                n += 1
            page = Page(title=f"PAGE {n}", pads=[Pad(color=i) for i in range(PADS)])
            self.model.pages.append(page)
            self.view = "editor"
            self.current_page = len(self.model.pages) - 1
            self.stack.set_visible_child_name("editor")
            self.mark_dirty()
            self.rebuild_sidebar()
            self.rebuild_editor()
            self._apply_sidebar_selection()
            self.editor_scroll.get_vadjustment().set_value(0)

        def _delete_current_page(self):
            if self.current_page is None or not self.model.pages:
                return
            index = self.current_page
            title = self._page_display_title(self.model.pages[index])
            self._confirm("Delete page?", f"“{title}” will be removed from the deck. Save to apply the change.",
                          "Delete", lambda: self._do_delete_page(index), destructive=True)

        def _do_delete_page(self, index: int):
            if not (0 <= index < len(self.model.pages)):
                return
            self.model.pages.pop(index)
            if self.model.pages:
                self.current_page = min(index, len(self.model.pages) - 1)
            else:
                self.current_page = None
            self.view = "editor"
            self.stack.set_visible_child_name("editor")
            self.mark_dirty()
            self.rebuild_sidebar()
            self.rebuild_editor()
            self._apply_sidebar_selection()

        def move_page(self, delta: int):
            if self.current_page is None:
                return
            target = self.current_page + delta
            if not (0 <= target < len(self.model.pages)):
                return
            pages = self.model.pages
            pages[self.current_page], pages[target] = pages[target], pages[self.current_page]
            self.current_page = target
            self.mark_dirty()
            self.rebuild_sidebar()
            self.rebuild_editor()
            self._apply_sidebar_selection()

        def add_pad(self, index: int):
            if self.current_page is None or not self.model.pages:
                return
            page = self.model.pages[self.current_page]
            if index >= PADS:
                return
            page.pads[index] = Pad(label=f"PAD {index + 1}", color=index % 8, action=Action(run="echo OK"))
            self.mark_dirty()
            self.rebuild_editor()
            self.rebuild_sidebar()
            self._update_sidebar_row(self.current_page)
            self._apply_sidebar_selection()

        def clear_pad(self, index: int):
            if self.current_page is None or not self.model.pages:
                return
            page = self.model.pages[self.current_page]
            active = [i for i, pad in enumerate(page.pads) if pad.active]
            if not active or active[-1] != index:
                self.toast("Remove pads from the last one first")
                return
            page.pads[index] = Pad(label="", color=index % 8, action=None)
            self.mark_dirty()
            self.rebuild_editor()
            self._update_sidebar_row(self.current_page)
            self._apply_sidebar_selection()

        def _load_model_into_ui(self):
            if self.current_page is None or (self.model.pages and self.current_page >= len(self.model.pages)):
                self.current_page = 0 if self.model.pages else None
            self.view = "editor"
            self.stack.set_visible_child_name("editor")
            if hasattr(self, "key_row"):
                self._updating = True
                self.key_row.set_text(shlex.join(self.model.key_cmd))
                self._set_error(self.key_row, False)
                self._updating = False
            self.rebuild_sidebar()
            self.rebuild_editor()
            self._update_header_state()
            self.refresh_status()

        def save(self):
            was_setup = self.view == "setup"
            try:
                normalized = save_config_file(self.config_path, self.model)
            except ConfigError as error:
                self.toast(f"Not saved: {error}", timeout=5)
                return
            except OSError as error:
                self.toast(f"Could not write {self.config_path}: {error.strerror or error}", timeout=5)
                return
            self.model = normalized
            self.dirty = False
            self._load_error = None
            self._remember_disk_sig()
            self._load_model_into_ui()
            if was_setup:
                self.show_setup()
            pids = find_daemon_pids()
            self.toast("Saved — the watch will refresh" if pids else "Saved — start the host daemon to serve the watch")

        def _reload_action(self):
            if self.dirty:
                self._confirm("Discard unsaved changes?",
                              "Reload config.toml from disk and discard the edits in this window?",
                              "Reload", self._do_reload, destructive=True)
            else:
                self._do_reload()

        def _do_reload(self):
            try:
                fresh = load_config_file(self.config_path)
            except ConfigError as error:
                self.toast(f"Could not reload: {error}", timeout=5)
                return
            self.model = fresh
            self.dirty = False
            self._load_error = None
            self._remember_disk_sig()
            self._load_model_into_ui()
            self.toast("Reloaded config.toml")

        # ---- setup page
        def _build_setup_page(self):
            scroll = Gtk.ScrolledWindow()
            scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
            scroll.set_hexpand(True)
            scroll.set_vexpand(True)
            outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=20)
            outer.set_margin_top(26)
            outer.set_margin_bottom(32)
            outer.set_margin_start(26)
            outer.set_margin_end(26)
            clamp = Adw.Clamp()
            clamp.set_maximum_size(760)
            clamp.set_child(outer)
            scroll.set_child(clamp)

            heading = Gtk.Label(label="Setup & status", xalign=0)
            heading.add_css_class("view-title")
            outer.append(heading)
            sub = Gtk.Label(
                label="Check the host at a glance, install the unlock helpers and desktop microphone indicator, "
                      "and manage the saved password. Passwords are written locally with mode 600 and are never displayed again.",
                xalign=0, wrap=True)
            sub.add_css_class("dim-label")
            outer.append(sub)

            # host status
            group, listbox = self._setup_group("HOST STATUS")
            row, pill = self._setup_row(listbox, "applications-system-symbolic", "Host daemon", "Checking…")
            self.daemon_row = row
            self.daemon_pill = pill
            row, pill = self._setup_row(listbox, "object-select-symbolic", "Watch session", "Checking…")
            self.session_row = row
            self.session_pill = pill
            row, pill = self._setup_row(listbox, "document-edit-symbolic", "Deck config", str(self.config_path))
            row.set_subtitle_selectable(True)
            self.config_row = row
            self.config_pill = pill
            row, pill = self._setup_row(listbox, "folder-open-symbolic", "Daemon log", str(daemon_log_path()))
            row.set_subtitle_selectable(True)
            self.log_row = row
            self.log_pill = pill
            outer.append(group)

            # helpers
            self.install_helpers_button = Gtk.Button(label="Install Helpers")
            self.install_helpers_button.set_tooltip_text(
                "Copy the helpers and microphone indicator into ~/.local/bin and enable the indicator at login")
            self.install_helpers_button.connect("clicked", lambda *_: self._install_helpers_action())
            group, listbox = self._setup_group(
                "HELPERS & DESKTOP INDICATOR",
                "The DESK page's UNLOCK pad runs wrist-deck-unlock; the microphone indicator shows muted input in the desktop bar.",
                suffix=self.install_helpers_button)
            row, pill = self._setup_row(listbox, "system-run-symbolic", "Unlock helper",
                                        str(default_bin_dir() / "wrist-deck-unlock"))
            row.set_subtitle_selectable(True)
            self.unlock_helper_row = row
            self.unlock_helper_pill = pill
            row, pill = self._setup_row(listbox, "dialog-password-symbolic", "Password setup helper",
                                        str(default_bin_dir() / "wrist-deck-set-password"))
            row.set_subtitle_selectable(True)
            self.password_helper_row = row
            self.password_helper_pill = pill
            row, pill = self._setup_row(listbox, "microphone-sensitivity-muted-symbolic",
                                        "Microphone mute indicator",
                                        str(default_bin_dir() / "wrist-deck-mic-indicator"))
            row.set_subtitle_selectable(True)
            self.mic_helper_row = row
            self.mic_helper_pill = pill
            outer.append(group)

            # password
            group, listbox = self._setup_group("UNLOCK PASSWORD")
            self.password_row = Adw.ActionRow(title="Saved desktop login password", subtitle="Checking…")
            self.password_row.set_subtitle_selectable(True)
            self.password_row.add_prefix(Gtk.Image.new_from_icon_name("dialog-password-symbolic"))
            self.password_pill = self._pill("Not set")
            pass_actions = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
            pass_actions.set_valign(Gtk.Align.CENTER)
            self.password_remove_button = self._icon_button("user-trash-symbolic", "Remove saved password",
                                                            self._remove_password_action, destructive=True)
            self.password_set_button = Gtk.Button(label="Set Password…")
            self.password_set_button.connect("clicked", lambda *_: self._open_password_dialog())
            pass_actions.append(self.password_pill)
            pass_actions.append(self.password_remove_button)
            pass_actions.append(self.password_set_button)
            self.password_row.add_suffix(pass_actions)
            listbox.append(self.password_row)
            outer.append(group)

            # key injection
            group, listbox = self._setup_group(
                "KEY INJECTION",
                "Command used by pads with a Key chord; the chord is appended as the final argument.")
            self.key_row = Adw.EntryRow()
            self.key_row.set_title("Key command")
            self.key_row.set_show_apply_button(False)
            self.key_row.connect("changed", self._on_key_command_changed)
            listbox.append(self.key_row)
            outer.append(group)

            # desktop app
            self.install_launcher_button = Gtk.Button(label="Install Launcher")
            self.install_launcher_button.set_tooltip_text("Copy this app to ~/.local/bin and add it to the application menu")
            self.install_launcher_button.connect("clicked", lambda *_: self._install_desktop_action())
            group, listbox = self._setup_group(
                "DESKTOP APP", "Install Wrist Deck in your application menu with its icon.",
                suffix=self.install_launcher_button)
            row, pill = self._setup_row(listbox, "window-close-symbolic", "Desktop launcher",
                                        str(desktop_file_path()))
            row.set_subtitle_selectable(True)
            self.launcher_row = row
            self.launcher_pill = pill
            outer.append(group)

            note = Gtk.Label(
                label="The daemon hot-reloads config.toml within a second after Save. "
                      "Run the app and daemon as the same desktop user so UNLOCK can use your session.",
                xalign=0, wrap=True)
            note.add_css_class("hint-label")
            outer.append(note)
            return scroll

        def _setup_group(self, title: str, subtitle: str | None = None, suffix: Gtk.Widget | None = None):
            outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
            head = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
            titles = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
            titles.set_hexpand(True)
            title_label = Gtk.Label(label=title, xalign=0)
            title_label.add_css_class("section-label")
            titles.append(title_label)
            if subtitle:
                sub = Gtk.Label(label=subtitle, xalign=0, wrap=True)
                sub.add_css_class("hint-label")
                titles.append(sub)
            head.append(titles)
            if suffix is not None:
                head.append(suffix)
            outer.append(head)
            listbox = Gtk.ListBox()
            listbox.add_css_class("boxed-list")
            listbox.set_selection_mode(Gtk.SelectionMode.NONE)
            outer.append(listbox)
            return outer, listbox

        def _setup_row(self, listbox: Gtk.ListBox, icon_name: str, title: str, subtitle: str):
            row = Adw.ActionRow(title=title, subtitle=subtitle)
            row.add_prefix(Gtk.Image.new_from_icon_name(icon_name))
            pill = self._pill("Checking", "missing")
            row.add_suffix(pill)
            listbox.append(row)
            return row, pill

        def _on_key_command_changed(self, row):
            if self._updating:
                return
            text = row.get_text()
            try:
                parts = shlex.split(text)
            except ValueError:
                parts = []
            if parts and all(parts):
                self.model.key_cmd = parts
                self._set_error(row, False)
            else:
                self.model.key_cmd = []
                self._set_error(row, True)
            self.mark_dirty()

        def show_setup(self):
            self.view = "setup"
            self.stack.set_visible_child_name("setup")
            self.page_list.select_row(None)
            self._apply_sidebar_selection()
            self.refresh_status()

        # ---- status refresh
        def _update_config_status(self):
            if not hasattr(self, "config_pill"):
                return
            if self._load_error and not self.dirty:
                self._set_pill(self.config_pill, "Error", "fail")
                self.config_row.set_subtitle(f"{self.config_path} · {self._load_error}")
            elif self.dirty:
                if not self.config_path.exists():
                    self.config_row.set_subtitle(f"{self.config_path} · not created yet")
                else:
                    self.config_row.set_subtitle(f"{self.config_path} · unsaved changes")
                self._set_pill(self.config_pill, "Unsaved", "warn")
            else:
                self.config_row.set_subtitle(str(self.config_path))
                self._set_pill(self.config_pill, "Saved", "ok")

        def refresh_status(self):
            if self._closed or not hasattr(self, "daemon_pill"):
                return
            pids = find_daemon_pids()
            if pids:
                self._set_pill(self.daemon_pill, "Running", "ok")
                self.daemon_row.set_subtitle(f"Running as PID {pids[0]} · hot-reloads saved config")
            else:
                self._set_pill(self.daemon_pill, "Offline", "fail")
                self.daemon_row.set_subtitle("Not running · start the daemon before opening Wrist Deck on the watch")

            if session_cached():
                self._set_pill(self.session_pill, "Cached", "ok")
                self.session_row.set_subtitle("Cached session found · reconnects without the Paired popup")
            else:
                self._set_pill(self.session_pill, "None", "missing")
                self.session_row.set_subtitle("No cached session yet · the first connection shows the Paired popup")

            self._update_config_status()

            try:
                log_mtime = daemon_log_path().stat().st_mtime
            except OSError:
                self._set_pill(self.log_pill, "No log", "missing")
            else:
                age = max(0, int(time.time() - log_mtime))
                if age < 60:
                    text = "Just now"
                elif age < 3600:
                    text = f"{age // 60} min ago"
                elif age < 86400:
                    text = f"{age // 3600} h ago"
                else:
                    text = f"{age // 86400} d ago"
                self._set_pill(self.log_pill, text, "ok" if pids else "missing")

            sources = find_helper_sources()
            helper_kinds = {"ok": 0, "warn": 0, "missing": 0, "fail": 0}
            for key, row, pill in (("unlock", self.unlock_helper_row, self.unlock_helper_pill),
                                   ("password", self.password_helper_row, self.password_helper_pill),
                                   ("mic", self.mic_helper_row, self.mic_helper_pill)):
                status = helper_status(sources.get(key), default_bin_dir() / HELPER_TARGETS[key])
                if status == "installed":
                    self._set_pill(pill, "Installed", "ok")
                    helper_kinds["ok"] += 1
                elif status == "outdated":
                    self._set_pill(pill, "Update", "warn")
                    helper_kinds["warn"] += 1
                elif status == "invalid":
                    self._set_pill(pill, "Check file", "fail")
                    helper_kinds["fail"] += 1
                else:
                    self._set_pill(pill, "Not installed", "missing")
                    helper_kinds["missing"] += 1
            have_sources = all(sources.get(key) for key in HELPER_TARGETS)
            self.install_helpers_button.set_sensitive(have_sources)
            if not have_sources:
                self.install_helpers_button.set_tooltip_text(
                    "Helper sources were not found next to the app")

            password_state = password_file_status()
            if password_state == "saved":
                self._set_pill(self.password_pill, "Saved", "ok")
                self.password_row.set_subtitle(
                    f"Saved in {default_password_path()} (mode 600). Never shown or logged.")
                self.password_remove_button.set_sensitive(True)
            elif password_state == "missing":
                self._set_pill(self.password_pill, "Not set", "missing")
                self.password_row.set_subtitle(
                    "No password saved · the UNLOCK pad fails until one is set and the helper is installed.")
                self.password_remove_button.set_sensitive(False)
            elif password_state == "insecure":
                self._set_pill(self.password_pill, "Repair", "fail")
                self.password_row.set_subtitle(
                    f"{default_password_path()} has permissions other than 600 · set the password again.")
                self.password_remove_button.set_sensitive(True)
            elif password_state == "empty":
                self._set_pill(self.password_pill, "Empty", "fail")
                self.password_row.set_subtitle(f"{default_password_path()} is empty · set the password again.")
                self.password_remove_button.set_sensitive(True)
            else:
                self._set_pill(self.password_pill, "Invalid", "fail")
                self.password_row.set_subtitle(
                    f"{default_password_path()} is not a regular file owned by you · set it again.")
                self.password_remove_button.set_sensitive(True)

            if launcher_installed():
                self._set_pill(self.launcher_pill, "Installed", "ok")
                self.install_launcher_button.set_label("Reinstall Launcher")
            else:
                self._set_pill(self.launcher_pill, "Not installed", "missing")
                self.install_launcher_button.set_label("Install Launcher")

            # Sidebar summary
            daemon_text = "Daemon online" if pids else "Daemon offline"
            pass_text = "password set" if password_state == "saved" else "no password"
            self.setup_subtitle.set_label(f"{daemon_text} · {pass_text}")

        # ---- dialogs and actions
        def _confirm(self, heading: str, body: str, action_label: str, callback, destructive: bool = False):
            dialog = Adw.AlertDialog(heading=heading, body=body)
            dialog.add_response("cancel", "Cancel")
            dialog.add_response("ok", action_label)
            if destructive:
                dialog.set_response_appearance("ok", Adw.ResponseAppearance.DESTRUCTIVE)
            else:
                dialog.set_response_appearance("ok", Adw.ResponseAppearance.SUGGESTED)
            dialog.set_close_response("cancel")
            dialog.set_default_response("cancel")

            def on_response(_dialog, response):
                if response == "ok":
                    callback()

            dialog.connect("response", on_response)
            dialog.present(self)

        def _open_password_dialog(self):
            dialog = Adw.Window(transient_for=self, modal=True, title="Set unlock password")
            dialog.set_default_size(480, 340)
            dialog.set_resizable(False)
            toolbar = Adw.ToolbarView()
            header = Adw.HeaderBar()
            header.set_show_start_title_buttons(False)
            header.set_show_end_title_buttons(False)
            cancel = Gtk.Button(label="Cancel")
            save = Gtk.Button(label="Save Password")
            save.add_css_class("suggested-action")
            header.pack_start(cancel)
            header.pack_end(save)
            toolbar.add_top_bar(header)

            content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
            content.set_margin_top(20)
            content.set_margin_bottom(22)
            content.set_margin_start(24)
            content.set_margin_end(24)
            explanation = Gtk.Label(
                label="This is stored only on this PC in a mode 600 file at "
                      f"{default_password_path()}. The UNLOCK pad reads it only while Bedrock reports the desktop locked.",
                xalign=0, wrap=True)
            explanation.add_css_class("dim-label")
            content.append(explanation)

            rows = Gtk.ListBox()
            rows.add_css_class("boxed-list")
            rows.set_selection_mode(Gtk.SelectionMode.NONE)
            row1 = Adw.PasswordEntryRow()
            row1.set_title("Desktop login password")
            row2 = Adw.PasswordEntryRow()
            row2.set_title("Confirm password")
            rows.append(row1)
            rows.append(row2)
            content.append(rows)

            error_label = Gtk.Label(xalign=0, wrap=True)
            error_label.add_css_class("error-text")
            error_label.set_visible(False)
            content.append(error_label)
            toolbar.set_content(content)
            dialog.set_content(toolbar)

            def show_error(text):
                error_label.set_label(text)
                error_label.set_visible(True)

            def clear_rows():
                row1.set_text("")
                row2.set_text("")

            def close_dialog(*_args):
                clear_rows()
                dialog.close()

            def submit(*_args):
                first = row1.get_text()
                second = row2.get_text()
                try:
                    validate_password(first)
                except ConfigError as error:
                    show_error(str(error))
                    row1.grab_focus()
                    return
                if first != second:
                    show_error("The two passwords do not match.")
                    row2.grab_focus()
                    return
                try:
                    save_password_file(default_password_path(), first)
                except ConfigError as error:
                    show_error(str(error))
                    return
                except OSError as error:
                    show_error(f"Could not save password: {error.strerror or error}")
                    return
                first = ""
                second = ""
                close_dialog()
                self.refresh_status()
                self.toast("Unlock password saved (mode 600)")

            for row in (row1, row2):
                try:
                    row.connect("changed", lambda *_: error_label.set_visible(False))
                except TypeError:
                    pass
            cancel.connect("clicked", close_dialog)
            save.connect("clicked", submit)
            dialog.set_default_widget(save)
            key_controller = Gtk.EventControllerKey()

            def on_key(_controller, keyval, _keycode, _state):
                if keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter):
                    submit()
                    return True
                if keyval == Gdk.KEY_Escape:
                    close_dialog()
                    return True
                return False

            key_controller.connect("key-pressed", on_key)
            dialog.add_controller(key_controller)
            dialog.present()
            row1.grab_focus()

        def _remove_password_action(self):
            self._confirm("Remove saved password?",
                          "The UNLOCK pad will stop working until a password is saved again.",
                          "Remove", self._do_remove_password, destructive=True)

        def _do_remove_password(self):
            try:
                removed = remove_password_file()
            except OSError as error:
                self.toast(f"Could not remove password: {error.strerror or error}")
                return
            self.refresh_status()
            self.toast("Saved password removed" if removed else "No password was saved")

        def _install_helpers_action(self):
            try:
                sources = find_helper_sources()
                changed = install_helpers(sources)
                autostart_changed = install_mic_indicator_autostart()
                start_mic_indicator()
            except (ConfigError, OSError) as error:
                self.toast(f"Could not install helpers: {error}", timeout=5)
                return
            self.refresh_status()
            if changed or autostart_changed:
                self.toast("Helpers installed; the mic indicator is enabled at login")
            else:
                self.toast("Helpers and the mic indicator are already up to date")

        def _install_desktop_action(self):
            try:
                install_desktop_launcher(Path(__file__).resolve())
            except OSError as error:
                self.toast(f"Could not install launcher: {error.strerror or error}", timeout=5)
                return
            self.refresh_status()
            self.toast("Desktop launcher installed")

        def _about_action(self):
            about = Adw.AboutWindow(transient_for=self, modal=True)
            about.set_application_name(APP_NAME)
            about.set_application_icon("wrist-deck")
            about.set_version(APP_VERSION)
            about.set_developer_name("Falako")
            about.set_comments("Edit macro pads for the CMF Watch Pro 2 and manage the host setup.")
            about.set_website("https://github.com/fmctools/apps")
            about.present()

        def _on_close_request(self, *_args):
            if self._saved_close or not self.dirty:
                return False
            self._confirm("Discard unsaved changes?",
                          "Your edits have not been saved to config.toml.",
                          "Discard", self._force_close, destructive=True)
            return True

        def _force_close(self):
            self._saved_close = True
            self.close()

        _saved_close = False

    class WristDeckApplication(Adw.Application):
        def __init__(self):
            super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.NON_UNIQUE)
            self.connect("startup", self._startup)
            self.connect("activate", self._activate)

        def _startup(self, _app):
            provider = Gtk.CssProvider()
            provider.load_from_data(CSS.encode("utf-8"))
            display = Gdk.Display.get_default()
            if display is not None:
                Gtk.StyleContext.add_provider_for_display(display, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
            try:
                Gtk.Window.set_default_icon_name("wrist-deck")
            except Exception:
                pass
            for action, accels in (("win.save", ["<Control>s"]), ("win.reload", ["<Control>r"])):
                self.set_accels_for_action(action, accels)

        def _activate(self, _app):
            win = WristDeckWindow(self, Path(config_path).expanduser())
            self.add_window(win)
            win.present()

    app = WristDeckApplication()
    return app.run([sys.argv[0]])


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Wrist Deck desktop app: edit macro pads, check the host daemon, and set up unlock helpers")
    parser.add_argument("--config", type=Path, help="deck TOML (default ~/.config/wrist-deck/config.toml)")
    parser.add_argument("--install-desktop", action="store_true",
                        help="install the launcher, icon and cached helper sources, then exit")
    parser.add_argument("--install-helpers", action="store_true",
                        help="install unlock helpers and the microphone indicator into ~/.local/bin, then exit")
    parser.add_argument("--version", action="version", version=f"Wrist Deck {APP_VERSION}")
    args = parser.parse_args(argv)
    if args.install_desktop:
        try:
            gui, desktop = install_desktop_launcher(Path(__file__).resolve())
        except (ConfigError, OSError) as error:
            print(f"wrist-deck-gui: {error}", file=sys.stderr)
            return 1
        print(f"Installed launcher {desktop} and app {gui}")
        return 0
    if args.install_helpers:
        try:
            sources = find_helper_sources()
            changed = install_helpers(sources)
            autostart_changed = install_mic_indicator_autostart()
            start_mic_indicator()
        except (ConfigError, OSError) as error:
            print(f"wrist-deck-gui: {error}", file=sys.stderr)
            return 1
        notes = []
        if changed:
            notes.append("installed " + ", ".join(changed))
        if autostart_changed:
            notes.append(f"enabled mic indicator autostart at {mic_indicator_autostart_path()}")
        if notes:
            print("; ".join(notes))
        else:
            print("Helpers and microphone indicator are already up to date")
        return 0
    return run_gui(args.config.expanduser() if args.config else default_config_path())


if __name__ == "__main__":
    raise SystemExit(main())
