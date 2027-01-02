#!/usr/bin/env python3
"""PC Mouse server: receives tiny JSON commands from the watch (through FMC Companion) and drives this PC's mouse.

Setup on the PC (any OS with Python 3.10+):

    pip install -r requirements.txt          # pynput; not needed with --dry-run
    python pc_mouse_server.py --token SECRET

It listens on 127.0.0.1:8765, plain HTTP, localhost only. FMC Companion on the phone makes the watch's HTTPS requests
and only talks to https:// hosts whose certificate the phone trusts (no plain http, no self-signed certificates), so
put an HTTPS front in front of this server and enter that https:// address on the app's settings page in FMC
Companion (see README.md in the app's folder):

  * Cloudflare Tunnel (free, works anywhere):
        cloudflared tunnel --url http://127.0.0.1:8765        -> https://<random-words>.trycloudflare.com
  * Tailscale (private, stable name):
        tailscale serve --bg --https=443 http://127.0.0.1:8765 -> https://<pc>.<tailnet>.ts.net
  * own domain and certificate (LAN or port forwarding):
        python pc_mouse_server.py --host 0.0.0.0 --port 8443 --tls-cert fullchain.pem --tls-key privkey.pem
        -> https://pc.example.com:8443

Endpoints (every one needs `Authorization: Bearer <token>` when a token is set):

    GET  /health -> 200 {"ok":true,"name":"pc-mouse","version":1}
    POST /a      -> body, a JSON object, any of:
                      "dx", "dy"   relative pointer move in pixels (integers, at most +-20000)
                      "c"          click: "l" left, "r" right, "m" middle, "d" double left
                      "s"          wheel steps, positive up (at most +-50)
                      "down", "up" hold / release a button ("l", "r", "m") for drags
                    200 with an empty body. Moves are applied first, then down, up, click and scroll.
                    {} does nothing: the watch's connectivity probe.

Safety: a button held with "down" is released after --hold-timeout seconds (default 20) without any command, and on
Ctrl+C, so a lost connection cannot leave the left button stuck. --dry-run prints commands instead of moving the
mouse (for trying the link without a pointer jumping around).

Smoothing: moves are not applied in one jump. A move adds to a pending offset that a helper thread walks the
pointer to (default: at least --speed 3600 px/s, catching up exponentially with the time constant --tau-ms 45 so
big bursts drain fast and small ones settle gently, at most --max-speed 12000 px/s), in small steps every --tick-ms
(4 ms, 250 a second). Clicks, scrolls and button presses wait for the pending movement first, so they land where
the watch pointed. --speed 0 applies every move at once.
"""

from __future__ import annotations

import argparse
import hmac
import json
import math
import os
import socket
import ssl
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlsplit

VERSION = 1
BODY_MAX = 4096
MOVE_MAX = 20000
SCROLL_MAX = 50

BUTTON_NAMES = ("l", "r", "m")


def log(*args: object) -> None:
    print(time.strftime("%H:%M:%S"), *args, flush=True)


def as_int(value: object, bound: int) -> int:
    """An integer from the JSON value, clamped to +-bound; anything else is 0."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return 0
    try:
        n = int(value)
    except (OverflowError, ValueError):
        return 0
    return max(-bound, min(bound, n))


class Mouse:
    """The PC's mouse. With dry_run nothing is touched, commands are only printed.

    Moves are smoothed: a move only adds to a pending offset and a helper thread walks the pointer to it in small
    steps every `tick_ms`. Each step moves at least `speed` pixels a second (never more than `max_speed`), and with
    `tau_ms` > 0 also a share proportional to the pending distance (dt / tau), so big bursts drain fast and small
    ones settle gently; `speed` 0 applies every move at once. Clicks, scrolls and button presses wait until the
    pending movement has finished, so they land where the watch pointed."""

    def __init__(self, dry_run: bool, hold_timeout: float, speed: float = 3600.0, tick_ms: float = 4.0,
                 tau_ms: float = 45.0, max_speed: float = 12000.0) -> None:
        self.dry_run = dry_run
        self.hold_timeout = hold_timeout
        self.speed = max(0.0, float(speed))
        self.max_speed = max(self.speed, float(max_speed))
        self.tau = max(0.0, float(tau_ms) / 1000.0)
        self.tick = max(0.001, float(tick_ms) / 1000.0)
        self._cond = threading.Condition()  # guards the device, the held buttons, the pending offset
        self._held: set[str] = set()
        self._last_cmd = time.monotonic()
        self._px = 0.0  # pending movement, pixels
        self._py = 0.0
        self._stopping = False
        self._ctl = None
        self._buttons: dict[str, object] = {}
        if not dry_run:
            try:
                from pynput.mouse import Button, Controller
            except ImportError:
                sys.exit("pynput is not installed: run `pip install -r requirements.txt` (or try --dry-run)")
            self._ctl = Controller()
            self._buttons = {"l": Button.left, "r": Button.right, "m": Button.middle}
        self._mover = threading.Thread(target=self._smooth_loop, name="pc-mouse-smoother", daemon=True)
        self._mover.start()

    # -- smoothing (called with _cond held) -------------------------------------------------------------------

    def _smooth_loop(self) -> None:
        """Walks the pointer to the pending offset, one small step a tick, until nothing is pending."""
        last = 0.0
        with self._cond:
            while not self._stopping:
                if self._px == 0.0 and self._py == 0.0:
                    last = 0.0
                    self._cond.wait()
                    continue
                now = time.monotonic()
                dt = self.tick if last == 0.0 else min(now - last, 0.05)
                dist = math.hypot(self._px, self._py)
                allow = self.speed * dt
                if self.tau > 0.0:
                    # exponential catch-up: a share of the pending distance per tick, never slower than `speed`
                    # and never faster than `max_speed`
                    allow = min(max(allow, dist * dt / self.tau), self.max_speed * dt)
                if allow >= dist:
                    mx, my = round(self._px), round(self._py)
                    self._px = self._py = 0.0
                else:
                    scale = allow / dist
                    mx, my = int(self._px * scale), int(self._py * scale)
                    self._px -= mx
                    self._py -= my
                if mx or my:
                    last = now
                    if self._ctl is not None:
                        self._ctl.move(mx, my)
                if self._px == 0.0 and self._py == 0.0:
                    self._cond.notify_all()  # wake actions waiting for the movement to finish
                else:
                    self._cond.wait(self.tick)  # sub-pixel steps: the budget adds up over the next ticks

    # -- commands ---------------------------------------------------------------------------------------------

    def _action(self, down: object, up: object, click: object, scroll: int) -> None:
        ctl = self._ctl
        if ctl is None:
            return
        if isinstance(down, str) and down in BUTTON_NAMES:
            self._held.add(down)
            ctl.press(self._buttons[down])
        if isinstance(up, str) and up in BUTTON_NAMES:
            self._held.discard(up)
            ctl.release(self._buttons[up])
        if isinstance(click, str):
            if click == "d":
                ctl.click(self._buttons["l"], 2)
            elif click in BUTTON_NAMES:
                ctl.click(self._buttons[click], 1)
        if scroll:
            ctl.scroll(0, scroll)

    def apply(self, cmd: dict) -> None:
        dx = as_int(cmd.get("dx"), MOVE_MAX)
        dy = as_int(cmd.get("dy"), MOVE_MAX)
        down = cmd.get("down")
        up = cmd.get("up")
        click = cmd.get("c")
        scroll = as_int(cmd.get("s"), SCROLL_MAX)
        with self._cond:
            self._last_cmd = time.monotonic()
            if self.dry_run:
                shown = {k: cmd[k] for k in ("dx", "dy", "down", "up", "c", "s") if k in cmd}
                log("dry-run:", json.dumps(shown, separators=(",", ":")))
                return
            if dx or dy:
                if self.speed > 0.0:
                    idle = self._px == 0.0 and self._py == 0.0
                    self._px += dx
                    self._py += dy
                    if idle:
                        self._cond.notify_all()  # start the smoother
                elif self._ctl is not None:
                    self._ctl.move(dx, dy)
            act = (
                isinstance(down, str) and down in BUTTON_NAMES
                or isinstance(up, str) and up in BUTTON_NAMES
                or isinstance(click, str) and (click == "d" or click in BUTTON_NAMES)
                or scroll != 0
            )
            if not act:
                return
            # An action lands where the watch pointed: let the pending movement glide there first.
            deadline = time.monotonic() + 2.0
            while (self._px != 0.0 or self._py != 0.0) and time.monotonic() < deadline:
                self._cond.wait(0.01)
            self._action(down, up, click, scroll)

    def _release_locked(self, why: str) -> None:
        if not self._held:
            return
        names = sorted(self._held)
        self._held.clear()
        for name in names:
            if self._ctl is not None:
                try:
                    self._ctl.release(self._buttons[name])
                except Exception as exc:  # the desktop went away; nothing more to do
                    log("release failed:", exc)
        log(f"released {', '.join(names)} ({why})")

    def release_held(self, why: str) -> None:
        with self._cond:
            self._release_locked(why)

    def watchdog(self, stop: threading.Event) -> None:
        """Lets go of buttons held with `down` when the watch went quiet: a lost link must not keep them stuck."""
        while not stop.wait(0.5):
            with self._cond:
                if self._held and time.monotonic() - self._last_cmd > self.hold_timeout:
                    self._release_locked(f"nothing for {self.hold_timeout:g} s")

    def shutdown(self) -> None:
        """Stops the smoother (finishing a pending move at once) and lets go of held buttons."""
        with self._cond:
            self._stopping = True
            if self._ctl is not None and (self._px != 0.0 or self._py != 0.0):
                self._ctl.move(round(self._px), round(self._py))
            self._px = self._py = 0.0
            self._cond.notify_all()
        self._mover.join(timeout=1.0)
        self.release_held("shutting down")


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "PCMouse/" + str(VERSION)

    def log_message(self, fmt: str, *args: object) -> None:  # one line per request is too much for a mouse
        pass

    # -- helpers ----------------------------------------------------------------------------------------------

    def _send(self, status: int, body: bytes = b"", content_type: str = "application/json") -> None:
        self.send_response(status)
        if body or status != 200:
            self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if body:
            self.wfile.write(body)
        if getattr(self.server, "log_requests", False):
            log(f"{self.command} {self.path} -> {status}")

    def _json(self, status: int, obj: dict) -> None:
        self._send(status, json.dumps(obj, separators=(",", ":")).encode())

    def _authorized(self) -> bool:
        token: str = self.server.token  # type: ignore[attr-defined]
        if not token:
            return True
        header = self.headers.get("Authorization", "")
        scheme, _, given = header.partition(" ")
        return scheme.lower() == "bearer" and hmac.compare_digest(given.strip().encode(), token.encode())

    def _path(self) -> str:
        return urlsplit(self.path).path.rstrip("/") or "/"

    # -- routes -----------------------------------------------------------------------------------------------

    def do_GET(self) -> None:  # noqa: N802
        path = self._path()
        if path != "/health":
            self._json(404, {"ok": False, "error": "not found"})
            return
        if not self._authorized():
            self._json(401, {"ok": False, "error": "unauthorized"})
            return
        self._json(200, {"ok": True, "name": "pc-mouse", "version": VERSION})

    def do_POST(self) -> None:  # noqa: N802
        path = self._path()
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            length = -1
        if length < 0 or length > BODY_MAX:
            self.close_connection = True
            self._json(413 if length > BODY_MAX else 400, {"ok": False, "error": "bad length"})
            return
        body = self.rfile.read(length) if length else b""
        if path != "/a":
            self._json(404, {"ok": False, "error": "not found"})
            return
        if not self._authorized():
            self._json(401, {"ok": False, "error": "unauthorized"})
            return
        try:
            cmd = json.loads(body.decode("utf-8")) if body else None
        except (UnicodeDecodeError, json.JSONDecodeError):
            cmd = None
        if not isinstance(cmd, dict):
            self._json(400, {"ok": False, "error": "expected a JSON object"})
            return
        self.server.mouse.apply(cmd)  # type: ignore[attr-defined]
        self._send(200)

    def do_HEAD(self) -> None:  # noqa: N802
        self._send(405)


class Server(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, addr: tuple[str, int], handler, ctx: ssl.SSLContext | None, token: str, mouse: Mouse,
                 log_requests: bool = False) -> None:
        self.ctx = ctx
        self.token = token
        self.mouse = mouse
        self.log_requests = log_requests
        super().__init__(addr, handler)

    def get_request(self):  # type: ignore[override]
        sock, addr = self.socket.accept()
        if self.ctx is not None:
            try:
                sock = self.ctx.wrap_socket(sock, server_side=True)
            except OSError:
                sock.close()
                raise  # socketserver logs nothing and keeps serving
        return sock, addr


def lan_addresses() -> list[str]:
    """This machine's addresses on local networks, for a server bound beyond localhost."""
    found: list[str] = []
    try:
        for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET):
            ip = info[4][0]
            if not ip.startswith("127.") and ip not in found:
                found.append(ip)
    except OSError:
        pass
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description="PC Mouse server: moves this PC's mouse from the watch through FMC Companion.")
    parser.add_argument("--host", default="127.0.0.1", help="address to listen on (default 127.0.0.1: localhost only, for a tunnel or proxy)")
    parser.add_argument("--port", type=int, default=8765, help="port to listen on (default 8765)")
    parser.add_argument("--token", default=os.environ.get("PC_MOUSE_TOKEN", ""), help="shared secret; requests must send it as `Authorization: Bearer <token>` (env PC_MOUSE_TOKEN)")
    parser.add_argument("--tls-cert", help="PEM certificate chain: serve HTTPS directly instead of plain HTTP")
    parser.add_argument("--tls-key", help="PEM private key for --tls-cert")
    parser.add_argument("--hold-timeout", type=float, default=20.0, help="release a button held with `down` after this many idle seconds (default 20)")
    parser.add_argument("--dry-run", action="store_true", help="print commands instead of moving the mouse")
    parser.add_argument("--speed", type=float, default=3600.0, help="lowest glide speed (px/s) for incoming moves; 0 applies every move at once (default 3600)")
    parser.add_argument("--tau-ms", type=float, default=45.0, help="glide catch-up time constant in ms: bigger is smoother, smaller is snappier; 0 = constant speed only (default 45)")
    parser.add_argument("--max-speed", type=float, default=12000.0, help="top glide speed (px/s) for big bursts (default 12000)")
    parser.add_argument("--tick-ms", type=float, default=4.0, help="smoothing step in milliseconds (default 4, 250 steps a second)")
    parser.add_argument("--log-requests", action="store_true", help="log every request with its status to stdout (for checking the link)")
    args = parser.parse_args()

    if bool(args.tls_cert) != bool(args.tls_key):
        parser.error("--tls-cert and --tls-key go together")
    ctx = None
    if args.tls_cert:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        ctx.load_cert_chain(args.tls_cert, args.tls_key)
    token = args.token.strip()
    mouse = Mouse(args.dry_run, args.hold_timeout, speed=args.speed, tick_ms=args.tick_ms, tau_ms=args.tau_ms,
                  max_speed=args.max_speed)
    try:
        server = Server((args.host, args.port), Handler, ctx, token, mouse, log_requests=args.log_requests)
    except OSError as exc:
        sys.exit(f"cannot listen on {args.host}:{args.port}: {exc}")

    scheme = "https" if ctx else "http"
    port = server.server_address[1]
    loopback = args.host in ("127.0.0.1", "localhost", "::1")
    host_for_url = "127.0.0.1" if loopback else args.host
    print("PC Mouse server" + (" (dry run)" if args.dry_run else ""))
    print(f"  listening on {scheme}://{host_for_url}:{port}")
    print(f"  token: {'required' if token else 'NOT set: anyone who reaches this server can move your mouse'}")
    if not token:
        print("         set one with --token SECRET and the same token in the app's settings on the phone")
    if args.speed > 0:
        tau = f", catch-up time constant {args.tau_ms:g} ms" if args.tau_ms > 0 else ""
        print(f"  smoothing: moves glide at {args.speed:g}..{args.max_speed:g} px/s in {args.tick_ms:g} ms steps{tau} (--speed 0 turns it off)")
    else:
        print("  smoothing: off, every move is applied at once (--speed PIXELS_PER_SECOND turns it on)")
    if loopback:
        print("  localhost only: put an HTTPS tunnel or proxy in front (Cloudflare Tunnel, Tailscale Serve, ...),")
        print("  or use --host 0.0.0.0 with --tls-cert/--tls-key for a certificate of your own.")
        print(f"  over a tunnel:  point it at http://127.0.0.1:{port} and enter the tunnel's https:// address in PC Mouse settings")
    else:
        for ip in lan_addresses():
            print(f"  this PC on the local network: {scheme}://{ip}:{port}")
        print("  the phone must reach this address, the certificate must be valid for the name you type in the app,")
        print("  and the firewall must allow the port.")
    print("  endpoints: GET /health, POST /a   (Ctrl+C stops)")

    stop = threading.Event()
    watcher = threading.Thread(target=mouse.watchdog, args=(stop,), daemon=True)
    watcher.start()
    try:
        server.serve_forever(poll_interval=0.25)
    except KeyboardInterrupt:
        print()
    finally:
        stop.set()
        mouse.shutdown()
        server.server_close()


if __name__ == "__main__":
    main()
