Category: Productivity & Utilities
Companion: FMC Companion

Up to 10 things from your Home Assistant, as tiles. Tap a tile to switch it, run a scene or open a door sensor's
state. Tap a light, a fan, blinds or a thermostat to open a dial, and turn the crown to set it.

A tile changes only when Home Assistant says the change happened. Until then its ring shows that it's waiting. If
nothing changes after 15 seconds, the tile says so. A device that's offline is dimmed and says Inactive.

Mark your favorites in Settings. They come first in the app. Long-press **HA Link** in Apps and choose **Add page** to
have only your favorites one swipe from the watch face.

## Setup

1. Open your profile in Home Assistant, go to its Security tab, and make a new long-lived token there.
2. In FMC Companion, open Apps, HA Link, Settings. Enter your Home Assistant's HTTPS address and the
   token, then tap **Save**.
3. Tap **Add a device** and choose one. Give it a short name for the watch, an icon, and whether it's a favorite.
   Drag the rows to change the order.

When FMC Companion asks, allow the requests to your Home Assistant's address.

Your phone has to reach Home Assistant at an HTTPS address, for example through Home Assistant Cloud or your own
domain.

## Sent over Bluetooth

Only your phone talks to Home Assistant. The watch asks it to, over Bluetooth, and someone nearby could read that traffic.

- **Never sent:** your token. It stays on the phone.
- **Sent:** your Home Assistant's address, the names you typed for the watch, and each device's type and icon.
- **Sent:** the state Home Assistant returns for each device you picked (on or off, the level, the temperature), and
  the change you ask for.
- **Entity ids** (such as `light.desk_lamp`): sent to the watch, unless your FMC Companion keeps them on the phone (the
  Settings page tells you which). Then the watch asks for a placeholder and the phone fills it in.

## Requirements

- Home Assistant at an HTTPS address your phone can reach, and a long-lived access token. A Home Assistant
  administrator's token works with the FMC Companion versions below. Any other token needs a FMC Companion with
  phone-only values, which isn't released yet; until then the Settings page says to update.
- **FMC Companion**: on Android, version 0.1.39 and up; on iOS, the build of 2026-12-22 and up
  ([github.com/fmctools/companion](https://github.com/fmctools/companion)), paired with the watch.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-15 or later).

This app isn't made by or affiliated with Home Assistant or the Open Home Foundation.
