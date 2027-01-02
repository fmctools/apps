Category: Navigation & Transit
Companion: Companion Needed
Companion link: https://github.com/abdalrahmanmamdouh2004-svg/V-Maps/releases/tag/V-Maps

A full-screen VelaNav-layout live street-map navigation view in Google Maps Night Mode style for CMF Watch, powered by the Vela `n1` BLE protocol (compatible with `v-maps` `N`/`G`/`O` nearby streets and dual `n1H`/`n1W` + `n1A`/`P` Home/Work shortcuts):

- Full-screen 466×466 live night-mode map (no solid header or bottom walls blocking the route) with slate streets, vivid blue 512-point route polyline, white forward guidance chevrons, and seamless red teardrop destination pin
- VelaNav-style giant turn display in Google Maps colors: vibrant circular emerald/amber/red turn badge with bold SDF arrows, `74 px` RLE Bold turn distance with dark halo, unit, and optional compact **Then** follow-up pill
- Floating top ETA · remaining distance (mint-green `#6DD58C`), haloed street name, bottom-edge mint-green route-progress arc, rotating compass FAB with 6 zoom pips, and large speed limit sign
- Fast, flicker-free rendering: once-per-frame pre-projected `ScreenCache`, 20-row SRAM strip compositing (`Api::pixels`, 24 blits/frame), `isqrt`-free alpha heading beam, crown coalescing, adaptive frame pacing, and visual-diff dirty checks
- Clean dark Home / Work launcher with circular 4-color pin emblem, large touch pills with live status feedback, and dedicated arrived screen

## Requirements

- The patched firmware and App Loader from [FMC Firmware](/firmware). **Known limitation:** Watch 3 Pro builds are currently emulator-only.
- **Vela for Android** — specifically [Abdalrahman's V-Maps Android build](https://github.com/abdalrahmanmamdouh2004-svg/V-Maps/releases/tag/V-Maps) (uses `N`/`G`/`O` nearby streets and `n1H`/`n1W` Home/Work shortcuts), on the phone paired with the watch in Nothing X. In Vela: **Settings > Nav device > CMF watch test**, pick the watch, and turn on **Show navigation on the watch**.
- *Note:* Home/Work shortcuts also support `n1A` and `P` status packets (used by `arunk140`'s Vela `watch-v1.4.0` and FMC Companion iOS); `arunk140`'s nearby-streets format (`G`/`H`/`J`) is not currently drawn.
