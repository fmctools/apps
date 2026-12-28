A Samsung Galaxy Watch (Wear OS Google Maps)–inspired live street-map navigation view powered by the Vela `n1` BLE protocol (compatible with `v-maps` `N`/`G`/`O` nearby streets and `n1H`/`n1W` Home/Work shortcuts):

- Full-bleed curved top maneuver header (Google Maps green, amber under 100 m, red off-route) with crisp SDF vector turn icons, road name, and optional attached **Then** next-turn badge
- Flicker-free 8-row SRAM strip compositing (`Api::pixels`) with crown coalescing and 50 ms frame pacing
- Dark-mode matte slate streets with sealed Bézier bends, vivid blue 512-point route polyline, and red teardrop destination pin
- Crisp white circular navigation puck with solid blue directional arrow and soft curved heading beam
- Right-edge circular compass FAB (rotating red/white needle), left speed limit sign, and compact scale bracket
- Curved dark bottom ETA sheet with top route-progress bar, grab handle, mint-green ETA, remaining distance, and orientation status
- Clean dark Home / Work launcher screen and arrived screen

## Requirements

- The patched firmware and App Loader from [FMC Firmware](/firmware) (note: Watch 3 Pro builds are currently emulator-only).
- **Vela for Android** — specifically [Abdalrahman's V-Maps Android build](https://github.com/abdalrahmanmamdouh2004-svg/V-Maps/releases/tag/V-Maps) (uses `N`/`G`/`O` nearby streets and `n1H`/`n1W` Home/Work shortcuts), on the phone paired with the watch in Nothing X. In Vela: **Settings > Nav device > CMF watch test**, pick the watch, and turn on **Show navigation on the watch**.
- *Note:* `arunk140`'s Vela `watch-v1.4.0` build uses a different nearby-streets/shortcut format (`G`/`H`/`J` and `n1A`) and is not currently supported for street context or shortcuts.
