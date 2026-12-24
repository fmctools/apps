Pick one accent color for the whole watch. Apps that use the accent draw their titles and highlights in it, whatever
color the watch face has.

Turn the crown to go through the choices. The screen shows each one as you go: the title, a big swatch and a row of
dots. Press the crown to set the one on screen (a tap works too). A white ring marks the color the watch has now.
Swipe right to leave; the color you were only looking at is not set.

The choices are Follow face and eight colors: Orange (the watch's own), Red, Amber, Green, Teal, Blue, Violet and
Pink. Each reads at least as clearly on black as the watch's own orange. Follow face is the default and uses the
color you picked in the watch face's editor, when the watch knows that face's colors. On a Watch Pro 2 with the Ember
firmware the watch's own screens follow the accent too, in the soft tone of figOS nearest its hue.

Any other color comes from your phone as a hex value, like `#22CFE0`. It shows up as Custom, the last stop on the
crown, and stays there when you switch to another color.

You can also pick from your phone. In FMC Companion's Apps tab, open Accent, then Settings. Choose between following the
watch face and a color of its own, pick the color, and save. The page says when a color is hard to read on black. The
watch takes it the next time Accent opens, even when it is the color you picked there last time. A color you pick on
the watch after that stays until you change it again. The page also shows the color the watch had when Accent was last
open.

## Requirements

- The [App Loader](/firmware) of 2026-12-18 or later, which keeps the setting. An older App Loader shows a note
  instead. A custom color needs a loader with accent setting version 2; the first one keeps the palette only, and
  FMC Companion says so. Accent tries the custom color again each time it opens, so it applies once the loader is
  updated.
- Picking from the phone needs **FMC Companion** with settings pages (iOS and Android). Without it, an `fmc://set` link
  with `app=accent`, `key=accent` and a color's name or a hex value as `value` does the same.
