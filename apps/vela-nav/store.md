Shows the drive your phone is navigating: the next turn big at the bottom with its distance, a heading-up map of the
route, the road and your arrival time with the distance and time left, and an arc along the edge that fills as the
drive goes. The watch buzzes twice about 250 m before a turn, again as you reach it, and once more when you arrive.
The screen stays on while a route is active.

Without a drive, the app shows **Home** and **Work** buttons: a tap asks the phone to start the drive there from
where you are. The phone tells the watch only which of the two are set, never where they are.

What goes over Bluetooth is the turn, the road name, the route and your position in meters from the start of the
route: never latitude and longitude, and never the destination's name. The watch's app channel can be read by any
device in Bluetooth range, so a nearby listener could still see the shape of the drive and the road names.

## On Android: Vela

[Vela](https://github.com/arunk140/esp32-vela) plans the drive. With Vela the map also shows the streets around you,
which fade out away from the route (turn the crown to zoom), and the speed limit. Home and Work start with your avoid
settings and voice.

## On iPhone: FMC Companion

The **Directions** tab of [FMC Companion](https://github.com/fmctools/companion) plans the drive with Apple Maps:
search a place, tap it, and the turns go to the watch. Set Home and Work there too. The map on the watch shows the
route only: Apple Maps gives other apps no streets, speed limits or voice. If the companion is in the background when
you tap Home or Work, the phone shows a notification: tap it to start the drive.

## Requirements

- The [patched firmware](/firmware) (`fw-wp2.bin` from 2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-13 or later). The map is smoothest on a Watch Pro 2 with a loader that has direct display (version 3 does);
  on an older one it works the same, with fewer frames.
- One of these, on the phone that is paired with the watch in Nothing X:
  - Vela for Android with the watch link, [APK on GitHub](https://github.com/arunk140/esp32-vela/releases/latest).
    In Vela: Settings > Nav device > CMF watch test, pick the watch, turn on **Show navigation on the watch**.
  - FMC Companion for iPhone, with location allowed and Precise Location on.

Open it from the **Apps** row at the end of the watch's app list before you start driving.
