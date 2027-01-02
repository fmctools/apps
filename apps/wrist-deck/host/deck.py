"""Host side of Wrist Deck: serves the configured pages over the ABI 1.1 channel and runs a shell command
or key chord when a pad is tapped. Config: ~/.config/wrist-deck/config.toml (host/config.toml is an example).

Run from a cmf-watch-sdk checkout's Python environment (`uv run --project /path/to/cmf-watch-sdk python deck.py`),
or copy this file to `src/wp2apps/deck.py` in that checkout and call `wp2apps.channel` from the `wp2apps` CLI.
"""
import argparse
import asyncio
from dataclasses import dataclass
import json
import os
from pathlib import Path
import signal
import sys
import time
import tomllib
import zlib

from wp2apps import channel

MAGIC = b"d1"
MAX_PAGES = 8
PADS = 4
TITLE_MAX = 16
LABEL_MAX = 12
RESULT_MAX = 48
MSG_MAX = 128

STATUS_RUNNING, STATUS_OK, STATUS_FAIL = 0, 1, 2
DEFAULT_TIMEOUT_MS = 5000
MIN_TIMEOUT_MS, MAX_TIMEOUT_MS = 500, 7000
DEFAULT_KEY_CMD = ("xdotool", "key", "--clearmodifiers")


class ConfigError(Exception):
    """The deck TOML is missing, malformed or has an invalid pad."""


def default_config_path() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME")
    return (Path(base) if base else Path.home() / ".config") / "wrist-deck" / "config.toml"


def _clean(value: str) -> str:
    return " ".join("".join(ch if 32 <= ord(ch) < 127 else " " if ch.isspace() else "?" for ch in value).split())


def _ascii(value, max_chars: int, what: str) -> bytes:
    if not isinstance(value, str):
        raise ConfigError(f"{what} must be a string")
    text = _clean(value)
    if not text:
        raise ConfigError(f"{what} must not be empty")
    return text[:max_chars].encode("ascii")


def _result_text(text: str, fallback: str = "OK") -> bytes:
    shown = _clean(text) or fallback
    return shown[:RESULT_MAX].encode("ascii")


@dataclass(frozen=True)
class Action:
    run: str | None = None
    keys: str | None = None
    detach: bool = False
    timeout_ms: int = DEFAULT_TIMEOUT_MS


@dataclass(frozen=True)
class Pad:
    label: bytes
    color: int
    action: Action | None = None  # None: empty, disabled pad


@dataclass(frozen=True)
class Page:
    title: bytes
    pads: tuple[Pad, ...]  # always PADS entries


@dataclass(frozen=True)
class Config:
    pages: tuple[Page, ...]
    key_cmd: tuple[str, ...] = DEFAULT_KEY_CMD


def parse_config(raw: bytes, name: str = "config") -> Config:
    try:
        data = tomllib.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise ConfigError(f"{name}: {error}") from None
    if not isinstance(data, dict):
        raise ConfigError(f"{name}: top level must be a table")

    key_cmd = DEFAULT_KEY_CMD
    inject = data.get("inject")
    if inject is not None:
        if not isinstance(inject, dict):
            raise ConfigError(f"{name}: [inject] must be a table")
        key = inject.get("key")
        if key is not None:
            if not isinstance(key, list) or not key or not all(isinstance(x, str) and x for x in key):
                raise ConfigError(f"{name}: inject.key must be a non-empty list of strings")
            key_cmd = tuple(key)

    pages_raw = data.get("pages", [])
    if not isinstance(pages_raw, list):
        raise ConfigError(f"{name}: pages must be an array of tables")
    if len(pages_raw) > MAX_PAGES:
        raise ConfigError(f"{name}: at most {MAX_PAGES} pages (got {len(pages_raw)})")
    pages = []
    for pi, page in enumerate(pages_raw, 1):
        where = f"{name}: page {pi}"
        if not isinstance(page, dict):
            raise ConfigError(f"{where}: must be a table")
        title = _ascii(page.get("title"), TITLE_MAX, f"{where}: title")
        pads_raw = page.get("pads", [])
        if not isinstance(pads_raw, list):
            raise ConfigError(f"{where}: pads must be an array of tables")
        if len(pads_raw) > PADS:
            raise ConfigError(f"{where}: at most {PADS} pads (got {len(pads_raw)})")
        pads = []
        for i, item in enumerate(pads_raw):
            at = f"{where}: pad {i + 1}"
            if not isinstance(item, dict):
                raise ConfigError(f"{at}: must be a table")
            label = _ascii(item.get("label"), LABEL_MAX, f"{at}: label")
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
            if isinstance(timeout, bool) or not isinstance(timeout, int) or not MIN_TIMEOUT_MS <= timeout <= MAX_TIMEOUT_MS:
                raise ConfigError(f"{at}: timeout_ms must be an integer in {MIN_TIMEOUT_MS}..{MAX_TIMEOUT_MS}")
            color = item.get("color", i % 8)
            if isinstance(color, bool) or not isinstance(color, int) or not 0 <= color <= 7:
                raise ConfigError(f"{at}: color must be an integer in 0..7")
            action = Action(run=run, keys=keys, detach=detach, timeout_ms=timeout)
            pads.append(Pad(label=label, color=color, action=action))
        pads += [Pad(b"", 0, None)] * (PADS - len(pads))
        pages.append(Page(title=title, pads=tuple(pads)))
    return Config(pages=tuple(pages), key_cmd=key_cmd)


def load_config(path: Path) -> Config:
    path = Path(path)
    try:
        raw = path.read_bytes()
    except OSError as error:
        raise ConfigError(f"{path}: {error.strerror or error}") from None
    return parse_config(raw, str(path))


def config_generation(config: Config) -> int:
    """Initial generation from the config content: a restarted daemon keeps the app's cached pages, a changed
    config does not (the app drops its cache when the generation differs)."""
    return zlib.crc32(repr(config).encode("utf-8", "replace")) & 0xFF


def meta_msg(generation: int, pages: int, seq: int) -> bytes:
    return MAGIC + b"M" + bytes([seq & 0xFF, generation & 0xFF, pages & 0xFF])


def page_msg(page_no: int, generation: int, page: Page, seq: int) -> bytes:
    out = bytearray(MAGIC + b"P" + bytes([seq & 0xFF, generation & 0xFF, page_no & 0xFF, len(page.title)]))
    out += page.title
    for pad in page.pads:
        out += bytes([pad.color, len(pad.label)]) + pad.label
    if len(out) > MSG_MAX:
        raise ValueError(f"page message is {len(out)} bytes (max {MSG_MAX})")
    return bytes(out)


def ack_msg(req: int, page: int, pad: int, status: int, text: bytes, seq: int) -> bytes:
    text = text[:RESULT_MAX]
    out = MAGIC + b"A" + bytes([seq & 0xFF, req & 0xFF, page & 0xFF, pad & 0xFF, status, len(text)]) + text
    if len(out) > MSG_MAX:
        raise ValueError(f"ack message is {len(out)} bytes (max {MSG_MAX})")
    return out


DETACH_GRACE_S = 0.25
_DETACHED: set[asyncio.Task] = set()


async def _read_all(proc) -> tuple[bytes, bytes]:
    return await proc.communicate()


def _first_line(raw: bytes) -> str:
    text = raw.decode("utf-8", "replace")
    for line in text.splitlines():
        line = line.strip()
        if line:
            return line
    return ""


async def run_process(cmd, *, shell: bool, timeout_ms: int, detach: bool = False) -> tuple[bool, str]:
    """Run a command with a deadline; never raises for a missing binary or a bad command line."""
    try:
        if shell:
            proc = await asyncio.create_subprocess_shell(
                cmd, stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE, start_new_session=True)
        else:
            proc = await asyncio.create_subprocess_exec(
                *cmd, stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE, start_new_session=True)
    except (OSError, ValueError) as error:
        return False, f"CANNOT RUN: {getattr(error, 'strerror', None) or error}"

    if detach:
        # A missing binary in a shell exits at once (127): wait briefly so detach still reports that
        # failure, then let a live process run on and drain its pipes in the background.
        try:
            await asyncio.wait_for(proc.wait(), timeout=DETACH_GRACE_S)
        except asyncio.TimeoutError:
            async def drain() -> None:
                try:
                    await proc.communicate()
                except Exception:  # noqa: BLE001 - detached daemon: nobody to tell
                    pass
            task = asyncio.create_task(drain())
            _DETACHED.add(task)
            task.add_done_callback(_DETACHED.discard)
            return True, "OK"
        out, err = await proc.communicate()
        code = proc.returncode or 0
        if code == 0:
            line = _first_line(out) or _first_line(err)
            return True, line or "OK"
        line = _first_line(err) or _first_line(out)
        return False, f"exit {code}" + (f": {line}" if line else "")

    try:
        out, err = await asyncio.wait_for(_read_all(proc), timeout=max(timeout_ms, 1) / 1000)
    except asyncio.TimeoutError:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError, OSError):
            try:
                proc.kill()
            except ProcessLookupError:
                pass
        try:
            await proc.wait()
        except Exception:  # noqa: BLE001
            pass
        return False, "TIMEOUT"
    code = proc.returncode or 0
    if code == 0:
        line = _first_line(out) or _first_line(err)
        return True, line or "OK"
    line = _first_line(err) or _first_line(out)
    return False, f"exit {code}" + (f": {line}" if line else "")


async def run_action(action: Action, key_cmd: tuple[str, ...]) -> tuple[bool, str]:
    if action.keys is not None:
        return await run_process((*key_cmd, action.keys), shell=False, timeout_ms=MAX_TIMEOUT_MS)
    assert action.run is not None
    return await run_process(action.run, shell=True, timeout_ms=action.timeout_ms, detach=action.detach)


class Deck:
    """Serve pages to the watch and run the pad actions. One task: poll the channel (and config mtime), answer
    requests, run actions concurrently and report results. Only tells a slot that just spoke to it."""

    def __init__(self, ch, config: Config, config_path: Path | None = None, runner=None, verbose: bool = False,
                 log=None, on_key=None):
        self.ch = ch
        self.config = config
        self.generation = config_generation(config)
        self.seq = 0
        self.config_path = Path(config_path) if config_path else None
        self.runner = runner
        self.verbose = verbose
        self.log = log or (lambda text: print(f"{time.strftime('%H:%M:%S')} {text}", file=sys.stderr, flush=True))
        self.on_key = on_key
        self.slot = None
        self._raw = None
        self._sig = None
        self._config_error = None
        self._tasks: set[asyncio.Task] = set()
        self._key = getattr(ch, "key", None)
        if self.config_path:
            try:
                self._raw = self.config_path.read_bytes()
                st = self.config_path.stat()
                self._sig = (st.st_mtime_ns, st.st_size)
            except OSError:
                pass

    def _next_seq(self) -> int:
        self.seq = (self.seq + 1) & 0xFF
        return self.seq

    def _meta(self) -> bytes:
        return meta_msg(self.generation, len(self.config.pages), self._next_seq())

    def _page(self, page_no: int) -> bytes:
        return page_msg(page_no, self.generation, self.config.pages[page_no], self._next_seq())

    def _ack(self, req: int, page: int, pad: int, status: int, text: bytes) -> bytes:
        return ack_msg(req, page, pad, status, text, self._next_seq())

    async def send(self, data: bytes) -> bool:
        try:
            await self.ch.send(data, timeout=5)
            return True
        except channel.NoApp:
            self.log("app is not running")
            self.slot = None
            self.ch.slot = channel.ANY
            return False
        except (ValueError, *channel.LOST) as error:
            self.log(f"send failed: {type(error).__name__}: {error}")
            self.slot = None
            self.ch.slot = channel.ANY
            return False

    async def send_meta(self) -> bool:
        return await self.send(self._meta())

    async def send_page(self, page_no: int) -> bool:
        if page_no >= len(self.config.pages):
            return await self.send_meta()
        return await self.send(self._page(page_no))

    async def message(self, m: channel.Message) -> None:
        data = bytes(m.data)
        if not data.startswith(MAGIC) or len(data) < 3:
            return
        self.slot = m.slot
        self.ch.slot = m.slot
        kind = data[2:3]
        if kind == b"R" and len(data) == 3:
            await self.send_meta()
        elif kind == b"G" and len(data) == 4:
            await self.send_page(data[3])
        elif kind == b"X" and len(data) == 7:
            await self.fire(data[3], data[4], data[5], data[6])

    async def fire(self, req: int, page: int, pad: int, generation: int) -> None:
        if generation != self.generation:
            self.log("stale pad (config changed); asking the watch to resync")
            await self.send(self._ack(req, page, pad, STATUS_FAIL, b"STALE"))
            await self.send_meta()
            return
        if page >= len(self.config.pages) or pad >= PADS:
            await self.send(self._ack(req, page, pad, STATUS_FAIL, b"NO PAD"))
            return
        entry = self.config.pages[page].pads[pad]
        if entry.action is None:
            await self.send(self._ack(req, page, pad, STATUS_FAIL, b"EMPTY"))
            return
        if not await self.send(self._ack(req, page, pad, STATUS_RUNNING, b"")):
            return  # the watch is gone; do not run a macro nobody asked for
        if self.verbose:
            label = entry.label.decode("ascii", "replace")
            what = entry.action.run if entry.action.run is not None else f"keys {entry.action.keys}"
            self.log(f"run [{label}] {what}")
        task = asyncio.create_task(self._run_and_report(req, page, pad, entry.action))
        self._tasks.add(task)
        task.add_done_callback(self._tasks.discard)

    async def _run_and_report(self, req: int, page: int, pad: int, action: Action) -> None:
        try:
            if self.runner is not None:
                ok, text = await self.runner(action, self.config.key_cmd)
            else:
                ok, text = await run_action(action, self.config.key_cmd)
        except Exception as error:  # noqa: BLE001 - a macro must never kill the daemon
            ok, text = False, f"ERROR {type(error).__name__}"
        text = _result_text(str(text), "OK" if ok else "FAILED")
        if self.verbose:
            self.log(f"-> {'ok' if ok else 'fail'} {text.decode('ascii', 'replace')}")
        await self.send(self._ack(req, page, pad, STATUS_OK if ok else STATUS_FAIL, text))

    async def check_config(self, force: bool = False) -> bool:
        """Reload the TOML when it changed on disk; an invalid edit keeps the running deck."""
        if not self.config_path:
            return False
        try:
            st = self.config_path.stat()
        except OSError as error:
            key = ("stat", str(error))
            if key != self._config_error:
                self._config_error = key
                self.log(f"config: {error}")
            return False
        sig = (st.st_mtime_ns, st.st_size)
        if not force and sig == self._sig:
            return False
        try:
            raw = self.config_path.read_bytes()
            cfg = parse_config(raw, str(self.config_path))
        except (OSError, ConfigError) as error:
            self._sig = sig
            key = ("parse", sig, str(error))
            if key != self._config_error:
                self._config_error = key
                self.log(f"config not reloaded: {error}")
            return False
        self._config_error = None
        if raw == self._raw:
            self._sig = sig
            return False
        changed = cfg != self.config
        self._raw, self._sig = raw, sig
        if not changed:
            return False
        self.config = cfg
        self.generation = (self.generation + 1) & 0xFF
        self.log(f"config reloaded: {len(cfg.pages)} page(s), generation {self.generation}")
        if self.slot is not None:
            await self.send_meta()
        return True

    async def run(self) -> None:
        loop = asyncio.get_running_loop()
        next_check = 0.0
        while True:
            now = loop.time()
            if now >= next_check:
                await self.check_config()
                next_check = now + 0.5
            self.ch.poll = 0.25 if self.slot is not None else 1.0
            try:
                m = await self.ch.recv(timeout=0.3)
            except TimeoutError:
                m = None
            except (ValueError, *channel.LOST) as error:
                self.log(f"link: {type(error).__name__}: {error}")
                m = None
                await asyncio.sleep(0.2)
            key = getattr(self.ch, "key", None)
            if key != self._key:
                self._key = key
                if key is not None:
                    self.log("connected")
                    if self.on_key:
                        self.on_key(key)
            if m is not None:
                try:
                    await self.message(m)
                except Exception as error:  # noqa: BLE001 - keep the daemon alive
                    self.log(f"message error: {type(error).__name__}: {error}")


SESSIONS = Path(os.environ.get("WP2APPS_SESSIONS") or Path.home() / ".cache/wp2apps/sessions.json")


def cached_key(target: str) -> bytes | None:
    try:
        return bytes.fromhex(json.loads(SESSIONS.read_text())[target])
    except (OSError, ValueError, KeyError):
        return None


def cache_key(target: str, key: bytes) -> None:
    try:
        known = json.loads(SESSIONS.read_text())
    except (OSError, ValueError):
        known = {}
    known[target] = key.hex()
    SESSIONS.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(SESSIONS, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as out:
        json.dump(known, out)


def main(args) -> int:
    path = Path(args.config).expanduser() if getattr(args, "config", None) else default_config_path()
    try:
        config = load_config(path)
    except ConfigError as error:
        print(f"wrist-deck: {error}", file=sys.stderr)
        return 1

    if getattr(args, "sim", None):
        ch, on_key = channel.SimChannel(args.sim), None
    else:
        target = f"ble:{args.address}" if args.address else f"hci:{args.hci_port}"
        ch = channel.Channel(address=args.address, hci_port=args.hci_port)
        ch.key = cached_key(target)
        on_key = lambda key: cache_key(target, key)  # noqa: E731
    daemon = Deck(ch, config, config_path=path, verbose=getattr(args, "verbose", False), on_key=on_key)
    daemon.log("connecting" + ("" if on_key is None else " (cached session)" if ch.key
                               else " (no cached session: binds, open the app after)"))
    try:
        asyncio.run(daemon.run())
    except KeyboardInterrupt:
        pass
    return 0


def cli() -> int:
    parser = argparse.ArgumentParser(description="Host daemon for the Wrist Deck watch app")
    where = parser.add_mutually_exclusive_group(required=True)
    where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
    where.add_argument("--address", help="BLE address of the watch")
    where.add_argument("--sim", type=int, metavar="PORT", help="host simulator (scripts/sim --tcp PORT)")
    parser.add_argument("--config", type=Path, help="deck TOML (default ~/.config/wrist-deck/config.toml)")
    parser.add_argument("-v", "--verbose", action="store_true", help="log every action and its result")
    return main(parser.parse_args())


if __name__ == "__main__":
    raise SystemExit(cli())
