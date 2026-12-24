A live hardware diagnostic viewer and Channel-K log bridge for the CMF Watch Pro 2.

Displays App Loader ABI compatibility, `Api::gps()` hold state, hardware GPS power/mode/special-mode status, GSV SNR counts/peak, GGA fix quality/satellite/TTFF counts, and boolean BLE/phone-link/Channel-K status flags without logging coordinates or keys.

Turn the crown to smoothly scroll through the 48-line log ring, tap the screen to toggle GPS ON/OFF, or press the crown button to exit.

## Requirements

- The [patched firmware](/firmware) (with wp2-vis and log/debug bridge patch applied) and the [App Loader](/firmware) with `Api::diag` and `Api::gps`.
- Optional: [`cmf-watch-log-bridge`](https://github.com/ztype764/cmf-watch-log-bridge) (`uv run log-bridge watch`) on a paired host over Channel K to decode and save live trace logs.
