# Wrist Deck host daemon

Supported setup: the Wrist Deck watch app on a CMF Watch Pro 2 or CMF Watch 3 Pro with patched firmware and the
current matching App Loader (ABI 1.3 or newer; installing the App Loader through FMC Companion or from a PC is
equivalent), plus this host software on a **Linux PC**. Windows, macOS, phones and tablets are not supported
as hosts. The daemon runs commands with your desktop user's permissions; key actions depend on X11/XWayland,
`ydotool` or `wtype` as described below, and the unlock helper is specific to Bedrock/Monolith.

`deck.py` serves the configured pages to the watch app and runs each pad's action on your Linux PC. `gui.py` is the
desktop app for editing those pages and setting up the host. `mic-indicator.py` shows a muted-microphone icon in the
desktop bar while the default audio input is muted.

## Desktop app

`gui.py` is a GTK 4 / libadwaita app (needs `python3-gobject`, `gir1.2-gtk-4.0` and `gir1.2-adw-1`, for example
`python3-gtk` and `gir1.2-adw-1` on Debian/Ubuntu; run it with a system `python3` that has `gi`):

```bash
python3 host/gui.py                       # edit ~/.config/wrist-deck/config.toml
python3 host/gui.py --config FILE         # edit another deck file
python3 host/gui.py --install-desktop     # add the app to the desktop launcher and cache helpers, then exit
python3 host/gui.py --install-helpers     # install/update unlock helpers and the mic indicator, then exit
```

- The page sidebar adds (max 8), reorders, deletes and renames pages. Each page has a 2×2 pad editor (label,
  Shell command or Key chord, timeout, detach, eight watch colours) and a live preview of the watch face.
- Save validates with the daemon's rules, writes `config.toml` atomically, keeps its permissions and the daemon
  hot-reloads it. Unsaved edits prompt on close; external changes reload while clean and warn while dirty.
  `Ctrl+S` saves and `Ctrl+R` reloads from disk.
- **Setup & status** shows whether the daemon is running (command lines are not shown), whether
  `~/.cache/wp2apps/sessions.json` exists (it is never read) and the age of `~/.cache/wrist-deck-daemon.log`.
  It installs/updates `wrist-deck-unlock`, `wrist-deck-set-password` and `wrist-deck-mic-indicator` into
  `~/.local/bin`, enables the indicator at login with `~/.config/autostart/wrist-deck-mic-indicator.desktop` (and
  starts it immediately), edits the `inject.key` command, and installs the desktop launcher/icon
  (`~/.local/bin/wrist-deck-gui`, `~/.local/share/applications/wrist-deck.desktop`,
  `~/.local/share/icons/hicolor/scalable/apps/wrist-deck.svg`).
- **Unlock password** is set through a hidden double-entry dialog and saved atomically (mode `0600`) at
  `~/.config/wrist-deck/unlock-password`; it is never displayed or logged. Remove deletes it.
- The app only writes the config/password files. It never starts or stops the daemon. Run it as the same desktop
  user as the daemon so `UNLOCK` can use that session.

## Daemon setup

You need a Python environment with the [cmf-watch-sdk](https://github.com/cmf-tech-community/cmf-watch-sdk)
Python package (`uv sync` in a checkout installs it, including `bleak`).

```bash
# an example to edit; the daemon also accepts --config FILE
mkdir -p ~/.config/wrist-deck
cp host/config.toml ~/.config/wrist-deck/config.toml

# find your watch's BLE address (the watch must be advertising/pairable)
uv run --locked --project /path/to/cmf-watch-sdk wp2apps scan --show-address

# start the daemon before opening Wrist Deck on the watch; leave it running
uv run --locked --project /path/to/cmf-watch-sdk \
  python host/deck.py --address <watch-address> -v
```

`-v` logs each action and result. The daemon keeps the session key in `~/.cache/wp2apps/sessions.json` (mode 0600)
so reconnects do not show the "Paired" popup again. Start the daemon before opening Wrist Deck: without a cached
session the daemon binds and the watch shows the stock "Paired" popup. Close that popup with the watch button
before opening the app (closing it while the app is running ends the app); the daemon resumes the cached session.

The watch accepts one Bluetooth central; turn Bluetooth off on the phone while the daemon is connected.

## Config

`config.toml` is reloaded while the daemon runs (valid edits bump the deck generation and refresh the watch; an
invalid edit is logged and the old deck keeps serving).

```toml
[inject]
key = ["xdotool", "key", "--clearmodifiers"]  # default for pads with `keys`

[[pages]]
title = "MEDIA"
pads = [
  { label = "PLAY", run = "playerctl play-pause", color = 0 },
  { label = "NEXT", run = "playerctl next", color = 1 },
  { label = "PREV", run = "playerctl previous", color = 5 },
  { label = "MUTE", run = "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle", color = 3 },
]
```

- Up to 8 pages, each with a title and up to 4 pads. A pad needs exactly one of `run` (shell command) or `keys`
  (key chord); `detach = true` starts a long-running GUI program, waits 250 ms to report an immediate failure
  (for example a missing binary), then returns `OK`.
- `timeout_ms` is 500..7000 (default 5000). On timeout the process group is killed and the pad reports `TIMEOUT`.
- `color` is 0..7 (orange, blue, green, purple, yellow, indigo, pink, lime); default is the pad index.
- Labels are cleaned to uppercase-agnostic ASCII: non-ASCII becomes `?`, whitespace collapses to one space, and they
  are cut to 12 characters (title 16).
- `xdotool` only reaches focused X11/XWayland windows; on Wayland desktops (including Bedrock/Monolith) use
  `run` with `playerctl`/`wpctl` for media keys. For native key injection use `ydotool` (with `ydotoold`) or
  `wtype`, or `run` with a shell pipeline for sequences.

The daemon runs actions concurrently, so a slow pad does not block the others. Results show as `OK` / `FAILED`
with the first non-empty output line (or `TIMEOUT`, `EMPTY`, `NO PAD`, `STALE`).

## Unlocking Monolith (Bedrock)

`host/config.toml` has an `UNLOCK` pad next to `LOCK` on the DESK page for Bedrock/Monolith. Install the helpers
from the desktop app's **Setup & status** page, or by hand:

```bash
install -m 755 host/unlock.py ~/.local/bin/wrist-deck-unlock
install -m 755 host/set-password.py ~/.local/bin/wrist-deck-set-password
```

Save your desktop login password locally with hidden input (never in `config.toml`, and never paste it in chat),
using the desktop app or the helper:

```bash
~/.local/bin/wrist-deck-set-password
```

The set-password helper asks twice, refuses empty/control-character input, and writes a mode `0600` file at
`~/.config/wrist-deck/unlock-password`. To write it by hand instead, create the file with `install -m 600 /dev/null
~/.config/wrist-deck/unlock-password` and put the password followed by one newline in it.

`wrist-deck-unlock` first asks Bedrock's IPC whether the session is locked (through the `window-shot` probe, which
is refused with `locked` while locked); if not locked it exits with `not locked` and types nothing. It reads the active
XKB layout from `~/.config/bedrock/config.toml` and `input.toml` plus Bedrock IPC (including dead-key compose
sequences), creates a temporary `/dev/uinput` keyboard, types the password and Enter, then waits for the lock to clear
and reports `unlocked` (`OK` on the watch) or `still locked (wrong password?)`. `wrist-deck-unlock --probe` prints
`locked` or `unlocked` without reading the password.

Requirements: `/dev/uinput` writable by your user (for example a udev/seat rule), `libxkbcommon.so.0`, and Python
3.11+ (`tomllib`). The password is stored as plain text at `~/.config/wrist-deck/unlock-password` (mode `0600`),
protected by the file's permissions. It is only read on the PC by this local helper, never sent to the watch or over
Bluetooth; the daemon's `-v` log shows the command but never its input. The helper is specific to Bedrock/Monolith's
lock screen; other desktops need their own lock/unlock commands.

## Desktop microphone indicator

`host/mic-indicator.py` is a lightweight StatusNotifierItem (system tray) daemon. It watches PipeWire's default audio
input (`wpctl get-volume @DEFAULT_AUDIO_SOURCE@`) and shows a white microphone crossed by a red slash in the desktop
bar while that input is muted, no matter how it was muted: Wrist Deck's `MUTE`/`MUTE ALL` pads, the Fn mic-mute key,
`wpctl` or a mixer. Left-clicking the icon toggles the default input's mute state. It needs `python3-dbus-next` and
`wpctl` (PipeWire), runs independently of the Wrist Deck daemon and the watch connection, and a per-user lock in
`XDG_RUNTIME_DIR` keeps it to one copy.

When `/dev/input/event*` is readable (the session user is in the `input` group), it also recognizes Fn+F4 on
ThinkPads whose firmware reports that chord as `KEY_WAKEUP` followed by a plain `KEY_F4` instead of `KEY_MICMUTE`:
it toggles `@DEFAULT_AUDIO_SOURCE@` on that chord and the icon follows within one poll.
Plain F4 and autorepeat are ignored; normal `KEY_MICMUTE` still uses the desktop keymap.

On Monolith the bar's tray is an `org.kde.StatusNotifierWatcher` host; the indicator registers an
`org.kde.StatusNotifierItem` with it. While muted it is `Active`; while unmuted it is `Passive`, which Monolith's
tray hides by default (`bar.tray.showIdle`), so the icon is shown only when muted without changing bar settings. The
original `mic-off.svg` asset is installed to `~/.local/share/wrist-deck/mic-off.svg`.

The setup page and `--install-helpers` install it as `~/.local/bin/wrist-deck-mic-indicator`, write the XDG autostart
entry `~/.config/autostart/wrist-deck-mic-indicator.desktop` so it starts at every login, and start it immediately.
To install it by hand:

```bash
install -m 755 host/mic-indicator.py ~/.local/bin/wrist-deck-mic-indicator
mkdir -p ~/.config/autostart
cat > ~/.config/autostart/wrist-deck-mic-indicator.desktop <<EOF
[Desktop Entry]
Type=Application
Name=Microphone mute indicator
Comment=Show a microphone-off icon in the bar while the default input is muted
Exec=$HOME/.local/bin/wrist-deck-mic-indicator
Icon=microphone-sensitivity-muted-symbolic
Terminal=false
X-GNOME-Autostart-enabled=true
EOF
~/.local/bin/wrist-deck-mic-indicator &
```

On other desktops the entry works wherever XDG autostart is honored and a StatusNotifierItem tray is present; if the
desktop's tray does not hide passive items, the unmuted icon may be visible dimmed.

## Emulator / simulator

```bash
# host simulator: starts a TCP channel that scripts/sim --tcp PORT connects to
uv run --locked --project /path/to/cmf-watch-sdk \
  python host/deck.py --sim 47817 --config host/config.toml -v
```
