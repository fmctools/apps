A Google Maps Night Mode–inspired live street-map navigation view for CMF Watch, powered by the Vela `n1` BLE protocol (compatible with `v-maps` `N`/`G`/`O` nearby streets and `n1H`/`n1W` Home/Work shortcuts):

- Full-bleed curved top maneuver header (emerald green, amber under 100 m, red off-route) with large, bold SDF vector turn arrows, larger distance/road text, true alpha drop shadow, and optional attached **Then** follow-up turn tab
- True alpha-blended translucent blue heading beam over live streets and route lines, plus soft drop shadows around the enlarged white circular puck, compass FAB, speed limit sign, and bottom sheet
- Google Maps night-mode slate streets with sealed Bézier bends, vivid blue 512-point route polyline with white forward guidance chevrons, and red teardrop destination pin
- Flicker-free 8-row SRAM strip compositing (`Api::pixels`) with crown coalescing, 50 ms frame pacing, larger scale bracket, and clear 6-pip zoom indicator
- Curved dark bottom ETA sheet with mint-green route-progress bar, grab handle, bold hero ETA · remaining distance, and live orientation caption
- Clean dark Home / Work launcher with circular 4-color pin emblem, larger touch pills, and dedicated arrived screen

## Requirements

- The patched firmware and App Loader from [FMC Firmware](/firmware) (note: Watch 3 Pro builds are currently emulator-only).
- **Vela for Android** — specifically [Abdalrahman's V-Maps Android build](https://github.com/abdalrahmanmamdouh2004-svg/V-Maps/releases/tag/V-Maps) (uses `N`/`G`/`O` nearby streets and `n1H`/`n1W` Home/Work shortcuts), on the phone paired with the watch in Nothing X. In Vela: **Settings > Nav device > CMF watch test**, pick the watch, and turn on **Show navigation on the watch**.
- *Note:* Home/Work shortcuts also support `n1A` and `P` status packets (used by `arunk140`'s Vela `watch-v1.4.0` and FMC Companion iOS); `arunk140`'s nearby-streets format (`G`/`H`/`J`) is not currently drawn.
