Turn the crown to zoom. The watch shows your next turn, speed limit, route, nearby streets and arrival time.
It vibrates at 250 m and 40 m before a turn, when you leave the route and on arrival.
Tap Home or Work before a drive to use a shortcut saved on your phone.

## Requirements

- Watch Pro 2 running figOS firmware with phone services.
- An Android phone paired with the watch and the [latest release of Vela for Android with the watch link](https://github.com/arunk140/esp32-vela/releases/latest).
  Close FMC Companion, select the paired watch in Vela under **Settings > Nav device > CMF watch test** and enable
  **Show navigation on the watch**. Check that **Watch OS** says **figOS**. Starting navigation asks the
  watch to open Vela Nav. If the watch is slow to respond, check the status under **Open on watch**.
  Open it manually for shortcuts or to resume after closing it.

The Bluetooth app channel can be read by nearby devices. It carries road text, route and street geometry
and relative position. The watch keeps these in memory only. Check directions on the phone if updates stop.
