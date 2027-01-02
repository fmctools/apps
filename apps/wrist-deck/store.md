Category: Productivity & Utilities
Companion: Companion Needed
Companion link: https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host

Wrist Deck turns the watch into a four-pad macro pad for a Linux PC, with up to eight pages.

Each page has four large, colour-coded pads with a label. Turn the crown to switch pages; tap a pad to run the
shell command or send the key chord configured for it on your PC. The tapped pad fills in while the action runs,
then flashes green or red with a short result line (for example `OK`, a command's output, or `TIMEOUT`), and the
watch buzzes on success or failure. The last deck is cached on the watch, so it is still shown if the PC is away.

## Requirements

- **Watch:** a CMF Watch Pro 2 or CMF Watch 3 Pro with the [patched firmware](/firmware) and the current matching
  [App Loader](/firmware) (ABI 1.3 or newer; the App Loader installed by FMC Companion is the same one). The same app
  package runs on both models.
- **Host:** a Linux PC with Bluetooth. Windows, macOS, phones and tablets are not supported as hosts. The host
  software is in [`host/`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host):
  [`host/deck.py`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/deck.py) is the daemon that owns
  the pages and runs the actions; [`host/gui.py`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/gui.py)
  is an optional desktop editor and setup tool; `host/unlock.py`, `host/set-password.py` and
  `host/mic-indicator.py` are optional helpers described below and in
  [`host/README.md`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/README.md).
  [`host/config.toml`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/config.toml) is an example deck.
- The daemon needs a [cmf-watch-sdk](https://github.com/cmf-tech-community/cmf-watch-sdk) Python environment. The GUI
  needs GTK 4, libadwaita and PyGObject. Setup and the config format are in
  [`host/README.md`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/README.md).
- Key actions use `xdotool` by default (X11 and XWayland); configure `inject.key` for a Wayland tool such as
  `ydotool` or `wtype`, or use shell commands instead.
- The watch accepts one Bluetooth central at a time: turn Bluetooth off on the phone while the PC daemon is
  connected.

## Setup

1. Install Wrist Deck on the watch (for example from the Store in FMC Companion or with `wp2apps install`), then use
   the desktop app (`python3 host/gui.py`) or copy `host/config.toml` to
   `~/.config/wrist-deck/config.toml` and edit its pages and pads. Changes are reloaded within a second while the
   daemon runs, and a valid edit refreshes the watch. The desktop app also shows daemon/session status, installs the
   unlock helpers and desktop launcher, and sets the unlock password without displaying it.
2. Start the daemon (`uv run --locked --project /path/to/cmf-watch-sdk python host/deck.py --address <watch-address> -v`)
   before opening Wrist Deck on the watch.
3. Open Wrist Deck from **Apps**. If the daemon was not running when the app first connected, start it and reopen
   the app.

Pads can run any shell command as your desktop user, including launching detached programs (for example an editor,
OBS or a terminal). Results longer than one line are shortened on the watch.

## Actions

- The daemon and the commands it runs use the environment of the desktop session it was started from. That matters
  for tools that need `DISPLAY`, `WAYLAND_DISPLAY` or the session D-Bus.
- Each `run` action has a timeout (default 5 s, up to 7 s); use `detach = true` for programs that keep running.
- For a key chord use `keys`, which appends the chord as one argument to `inject.key` (default
  `xdotool key --clearmodifiers`). `ydotool` (with `ydotoold`) and `wtype` also work.
- On Bedrock/Monolith, the example DESK page's `UNLOCK` pad uses the optional `host/unlock.py` helper
  (installed as `~/.local/bin/wrist-deck-unlock`) with the saved login password in the local file
  `~/.config/wrist-deck/unlock-password` (mode `0600`). The password is only read on the PC by that helper, is
  never sent to the watch or over Bluetooth, and is typed only while Bedrock reports the session locked. Setup and
  security notes are in
  [`host/README.md`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/README.md); the unlock helper is
  specific to Bedrock/Monolith, while other Linux desktops need their own lock/unlock commands.
- The optional `host/mic-indicator.py` daemon (installed as `~/.local/bin/wrist-deck-mic-indicator` and enabled at
  login) puts a muted-microphone icon in the desktop bar whenever the default audio input is muted, whether it was
  muted by Wrist Deck, the Fn mic-mute key (Fn+F4, including ThinkPads that report the chord as a raw F4),
  `wpctl` or a mixer. See
  [`host/README.md`](https://github.com/fmctools/apps/blob/main/apps/wrist-deck/host/README.md).

## Privacy

The watch app only sends the current page and tapped pad to your PC and displays results from it. Page contents
and command output cross Bluetooth and are visible to your PC daemon; commands run on your PC with your permissions.
