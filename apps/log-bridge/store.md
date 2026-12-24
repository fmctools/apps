A live hardware diagnostic viewer and Channel-K log bridge for the CMF Watch Pro 2, built with native watch components (`cmf-look`).

Displays `Api::gps()` hold state, GGA fix/satellite/TTFF status, GSV SNR counts/peak, hardware GPS power/mode/special-mode flags from `Api::diag()`, boolean BLE/phone-link/Channel-K status flags, and battery percentage without logging coordinates or keys.

Use the **GPS** switch to toggle GPS ON/OFF, tap **Event log** to scroll smoothly through recent diagnostic events with the crown, clear buffered entries via **Clear log**, or press the crown button to exit.

## Requirements

- The [patched firmware](/firmware) (with Channel-K log bridge and `wp2-vis` patch applied) and the [App Loader](/firmware) with `Api::diag` and `Api::gps`.
- Optional: [`cmf-watch-log-bridge`](https://github.com/ztype764/cmf-watch-log-bridge) (`uv run log-bridge watch`) on a paired host over Channel K to decode and save live trace logs.
