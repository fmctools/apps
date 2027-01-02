# PC Mouse

Use the watch as a trackpad for a PC: swipes move the pointer, taps and the LMB / RMB buttons click, a still hold
starts a drag, the arrow buttons scroll. The watch talks to FMC Companion on the phone, which sends tiny HTTPS
requests to a small server on the PC that moves its mouse.

```
watch (Rust, this app)  --R1Q http.request-->  FMC Companion (phone)  --HTTPS-->  tunnel / TLS front  -->  pc_mouse_server.py (PC)
   gesture.rs + phone.rs                         checks the certificate             (trusted certificate)     pynput: moves the mouse
```

## Gestures

| Where | What | What the PC gets |
|---|---|---|
| pad, swipe | moves the pointer, scaled by the speed (1×–3×) | `{"dx":..,"dy":..}` relative pixels |
| pad, tap (no travel, under half a second) | left click | `{"c":"l"}` |
| **LMB** / **RMB** buttons | left / right click | `{"c":"l"}` / `{"c":"r"}` |
| pad, hold still 0.55 s, then move | drag: the left button is held down until you lift | `{"down":"l"}`, moves, `{"up":"l"}` |
| **▲** / **▼** buttons (hold to repeat) | scroll up / down, 3 wheel steps a press | `{"s":3}` / `{"s":-3}` |
| crown, turn | scroll up / down, one wheel step a detent: the fine scroll wheel | `{"s":1}` / `{"s":-1}` |
| crown press | leave the app (a held drag is released, best effort) | — |

The status line under the clock shows the state: `Ready 2x`, `Connecting`, `Set up on phone`, `Bad address`,
`Allow on phone`, `Denied on phone`, `Offline`, `Check token`, `PC error <code>`, or `Drag` while a drag is held.
Input is only sent when the state is `Ready`; while the PC is not reachable input is dropped (never sent late) and
the next gesture asks for a probe at once.

The app needs a loader with touch moves (`Api::touch_moves`, `TOUCH_MOVE`); on an older one it says "Update the App
Loader" and exits on the crown press. It calls `own_back(true)` and `swipe_back(false)` so that the stock right-swipe
drag from the left rim (which would otherwise grab the finger on a full-screen trackpad) does nothing: the crown
press is the way out. `store.toml` declares `custom_ui = "drawing"` (the touchpad is drawn on the canvas with
`cmf-wp2-ui`).

## Why the address must be HTTPS

FMC Companion's `http.get` / `http.request` services (`docs/miniapp-rpc.md` in the companion repository) take
`https://` URLs only, and both phone apps verify the certificate the normal way — Android through OkHttp's system
trust store, iOS through `URLSession`/App Transport Security, with no exceptions in the companion's `Info.plist`.
A plain `http://192.168.1.10:8765` is refused by the protocol itself, and a self-signed certificate is refused by the
phone (Android's OkHttp does not trust user-installed CAs either). So the PC server listens on localhost in plain
HTTP and an HTTPS front with a **publicly trusted certificate** sits in front of it:

### Option A — Cloudflare Tunnel (quick, works anywhere, free)

```powershell
# Windows: winget install --id Cloudflare.cloudflared     (macOS: brew install cloudflared; Linux: see the docs)
cloudflared tunnel --url http://127.0.0.1:8765
```

It prints an address like `https://blue-forest-1234.trycloudflare.com`; use it on the settings page. A quick tunnel
gets a new name every time it starts, so update the address in the app's settings after a restart (the watch re-reads
it on "Saved" or when it resumes). Traffic runs through Cloudflare and the URL is public — **set a token**
(`--token`). For a fixed name, make a named tunnel with your own domain.

### Option B — Tailscale (private, stable name)

```powershell
tailscale serve --bg --https=443 http://127.0.0.1:8765
```

This prints `https://<pc>.<tailnet>.ts.net` with a real Let's Encrypt certificate, reachable only from your tailnet.
Install Tailscale on the phone too (the companion's request then goes through the phone's VPN). No port forwarding,
nothing public.

### Option C — SSH reverse tunnel (serveo.net)

If Cloudflare Tunnel is refused by the network (cloudflared logs `connection with edge closed` / `rpc: connection
closed`), Windows' built-in OpenSSH can open a reverse tunnel to [serveo.net](https://serveo.net) instead:

```powershell
ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=NUL -o ServerAliveInterval=30 -R 80:127.0.0.1:8765 serveo.net
```

It prints `Forwarding HTTP traffic from https://<hash>-<ip>.serveousercontent.com` — that is the address for the
settings page. Use `127.0.0.1`, not `localhost`: ssh may try the IPv6 `::1` first while the server listens on IPv4
only, and serveo then answers `502 Bad Gateway`. The address changes on every start, like a quick tunnel, and the
tunnel is run by a third party: keep a token on. `start.ps1` in `%USERPROFILE%\pc-mouse` (made for this PC) uses
this option.

### Option D — your own domain and certificate

Point a DNS name at the PC (a LAN address like `192.168.1.10` works while the phone is on the same Wi-Fi; the phone
must be able to reach it) and get a real certificate, e.g. with `certbot certonly --dns-…` or `acme.sh --dns` (DNS-01
needs no open port 80):

```powershell
python pc_mouse_server.py --host 0.0.0.0 --port 8443 --tls-cert fullchain.pem --tls-key privkey.pem --token SECRET
```

Use `https://your.name:8443` on the settings page. Allow TCP 8443 in the PC's firewall. iOS may additionally ask
for local-network permission for a LAN address, which the companion may not have declared; if the phone cannot reach
it, options A or B avoid LAN access entirely.

## PC side

`server/pc_mouse_server.py` (Python 3.10+, `pip install -r server/requirements.txt`; `pynput` is only needed when
actually moving the mouse):

```powershell
python server/pc_mouse_server.py --token YOUR-SECRET
# listening on http://127.0.0.1:8765   (localhost only; the tunnel or proxy connects to it)
cloudflared tunnel --url http://127.0.0.1:8765
```

- `GET /health` → `200 {"ok":true,"name":"pc-mouse","version":1}`; the settings page's **Test the server** uses it.
- `POST /a` → a JSON object with any of `dx`, `dy` (relative pixels, ±20000), `c` (`l`, `r`, `m`, `d` = double
  left), `s` (wheel steps, positive up, ±50), `down` / `up` (hold / release `l`, `r`, `m`). Moves are applied
  first, then down, up, click, scroll. `{}` does nothing (the watch's probe). `200` with an empty body.
- With `--token` (or env `PC_MOUSE_TOKEN`) every request needs `Authorization: Bearer <token>`; wrong or missing is
  `401`. Without a token anyone who reaches the server can move your mouse — it is worth setting one, especially
  with a public tunnel.
- A button held with `down` is released after `--hold-timeout` seconds without commands (default 20) and on Ctrl+C,
  so a dropped link cannot leave the left button stuck.
- **Smoothing:** a move only adds to a pending offset; a helper thread walks the pointer to it in small steps every
  `--tick-ms` (default 4 ms, 250 a second), instead of jumping the whole burst the watch sent at once. Each step
  moves at least `--speed` px/s (default 3600) and, with `--tau-ms` (default 45), also a share of the pending
  distance per tick — big bursts drain fast (up to `--max-speed` 12000 px/s) and small ones settle gently, so the
  pointer trails the finger by about the time constant, not by the burst size. Clicks, scrolls and button presses
  wait for the pending movement to finish, so they land where the watch pointed. `--speed 0` applies every move at
  once (no smoothing).
- `--dry-run` prints the commands instead of touching the mouse (try the link first); `--help` lists everything.
- On macOS, the terminal/Python needs Accessibility permission (System Settings → Privacy & Security →
  Accessibility). On Linux, pynput drives X11 (XWayland); native Wayland input is not supported by it.

## Phone settings page (`settings.html`)

- **Address** (`url`): an `https://` address, at most 255 bytes; a trailing `/` is trimmed. The watch posts to
  `<address>/a`, so a path prefix like `https://example.com/mouse` works too (a reverse proxy in front of the PC).
- **Token (optional)**: stored as an `Authorization: Bearer …` header on the phone only (`fmc.setHeader` via the
  kit's secret field); the watch never sees it and it never travels over Bluetooth. The watch reads only `url` and
  `gain` from the app's store.
- **Speed** (`gain`): `1`, `2` or `3`, the pointer scale for the pad swipes (default 2×).
- **Test the server** sends `GET <address>/health` with the saved header through `fmc.request`, which also asks for
  the host's permission the first time (the companion's confirmation dialog); 401/403 means the token does not match.

After saving, the companion sends `R1C` to the running app, which re-reads the settings and probes the server again.
On first use the phone answers `ASK` (and posts a notification) until `http:<host>` is allowed on the app's page in
FMC Companion's Apps tab; the watch shows `Allow on phone` and asks again every 10 s.

## Security and privacy

- Nothing personal goes over the watch channel: only relative movements, clicks and wheel steps. Anyone in BLE range
  can read the app messages, so the token stays on the phone as a header.
- The PC server binds to `127.0.0.1` by default; the HTTPS front is the only way in. Exposing it publicly (a tunnel)
  is protected by the token and by the companion's per-app, per-host grant.
- The server clamps all numbers and ignores unknown fields; it accepts bodies up to 4 KiB and answers `400` otherwise.
- Mouse commands are applied one at a time under a lock, in arrival order. The phone handles one request at a time
  and the watch keeps at most one request in flight, so clicks and drags never overtake the move before them.

## How the watch side works

- `src/gesture.rs` — pure touch logic: hit testing for the LMB/RMB/scroll buttons, the pad, tap vs swipe, the
  still-hold drag (`HOLD_MS` 550, `HOLD_SLOP` 10 px), hold-to-repeat scrolling, the finger dot clamped to the pad.
  Returns `Item`s: relative move + optional action.
- `src/phone.rs` — the companion RPC state machine: reads `url` and `gain` with `storage.get`, probes with
  `{}`, sends one `http.request` at a time, coalesces input that arrives while a request is in flight (moves add up;
  a click, scroll or drag step joins the move before it in one body), classifies answers (`Ready`, `Allow`,
  `Denied`, `Offline`, `Token`, `Failed(code)`, `BadUrl`, `SetUp`), retries probes every 10 s while waiting for the
  user or the network, and drops input instead of resending a click that timed out. `farewell()` sends a drag's
  release without waiting for a reply when the app pauses or exits.
- `src/view.rs` — the canvas UI on `cmf-wp2-ui` (status line, pad ring, pill buttons, finger dot); the dot moves
  with partial redraws (`erase_dot` + `draw_dot`), everything else is a full frame only when it changes.
- `src/main.rs` — the event loop: `touch_moves(true)`, `own_back(true)`, `swipe_back(false)`, drains `recv`, pumps
  `due`, runs the gesture timers, wakes for the phone's timers, and handles `PAUSE`/`RESUME` (a held drag is released
  on pause, settings are re-read on resume) and `BUTTON` (crown press exits).

Latency: each command is one BLE message to the phone, one HTTPS request and the reply back, so the pointer moves in
steps rather than at 60 fps; coalescing means a fast swipe still covers the whole distance. On Android the companion
answers in its foreground service. On iOS the companion only wakes for about 10 s per BLE notification and, per its
docs, it is not yet verified that notifications on the link Nothing X holds wake it in the background — works while
the companion is open.

## Development

```bash
cd apps && cargo test --target <host> -p pc-mouse     # 43 host tests: gesture, phone state machine, view
```

The simulator can drive the whole chain without a watch: run the server with `--dry-run`, connect a stand-in for
FMC Companion to the simulator's `--tcp PORT` channel (hex lines: answer `R1Q` storage.get with `url`=`https://…`
and `gain`=`2`, forward `http.request` to `http://127.0.0.1:8765`), and run the app with a touch script
(`down`/`move`/`up`); the server prints every command it would apply.
