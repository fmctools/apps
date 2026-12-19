Control up to ten Home Assistant entities from the wrist: lights, switches, fans, plugs, anything that turns on and off. The Android companion lists every entity in your Home Assistant; you pick each control's kind, short watch name and section, and the watch shows them grouped and centered.

- **Stock cards**, one per control, with the icon in the watch face's accent color while it is on.
- **Tap a card to turn it on or off.** A light comes back at its last brightness.
- **Dimmers have a brightness slider in their card**: drag left or right, the level is sent when you let go. A long press opens the full-screen dimmer page, where the crown sets the level once it stops turning.
- **The newest command wins**: commands go out one at a time, in order, and a tap made while one is running replaces anything still waiting.
- **Choose a Material icon for each control** in the Android app, or leave it on Auto to match the control name.
- **Up to five favorites** live on the page next to the watch face and the widget card; everything else stays in the Apps row.
- **Inactive** appears when Home Assistant has no data for a device (it lost power): the row greys out instead of failing, and comes back when the device does.

The phone is the only Home Assistant client: it sends commands over the encrypted app channel and reports the confirmed state, including changes made from other apps.

## Requirements

- FMC patched firmware/App Loader with channel key K support (2026-11-13 or later). The optional page and widget need firmware stub v4+ and a loader from 2026-11-15 or later.
- The Home Assistant companion app v0.3.0 or later on the same phone as Nothing X: <https://github.com/krtkygpta/ha-remote/releases>. It connects to the watch's existing bonded BLE identity without rebinding and sends commands through the encrypted app channel.
- A Home Assistant instance configured in the companion app.

The BLE app channel is readable by any nearby BLE client that can obtain the pairing secret. Do not send credentials or personal data over it. The app protocol carries slot indexes, short labels, states and generic error codes only.
