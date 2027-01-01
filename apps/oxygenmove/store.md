Category: Productivity & Utilities
Companion: Companion Needed
Companion link: https://github.com/icantbelieveitsazulene/oxygenmove-pc

Turn your **CMF Watch 3 Pro** into a wireless gyroscope air mouse for your Windows PC over BLE.

## Features

- **Gyroscope cursor control:** Uses the Watch 3 Pro gyroscope (`25` samples/sec, sent in `5 Hz` batches); the Windows receiver interpolates those batches into ~`120 Hz` cursor movement.
- **Mouse buttons & crown scroll:** Dedicated **L**, optional **M** (middle click), and **R** buttons, plus **crown** scrolling with crisp `20 ms` haptic ticks.
- **Wrist-flick gestures (optional):** Enable **Gestures** in Settings to trigger Left Click (tap flick) or Right Click (wrist roll) hands-free.
- **Visual status icons:** Green check / yellow minus / red X for gyro state, and green / grey PC icon for host link state.
- **Customizable Settings:** Sensitivity slider (`10`–`100`) with `[-]`/`[+]` buttons, **Middle Btn**, **Crown Hint**, **Gestures**, **Swap X/Y**, **Invert X**, **Invert Y**, and **Pause Btn** (hidden by default), saved persistently on the watch.

## Requirements

- CMF Watch 3 Pro as it utilizes the gyroscope
- The [patched firmware](/firmware) and the [App Loader](/firmware) on a **CMF Watch 3 Pro** (requires a gyroscope).
- **Windows PC receiver (`oxygenmove_pc.py`):** Download and setup instructions are in the standalone receiver repository:
  - Repository: <https://github.com/icantbelieveitsazulene/oxygenmove-pc>
  - Quick setup on Windows:
    1. Install [uv](https://docs.astral.sh/uv/) and clone the receiver repository.
    2. Run `uv run python oxygenmove_pc.py` and select your watch from the BLE scan list.
    3. Open **oxygenmove** on your watch.
