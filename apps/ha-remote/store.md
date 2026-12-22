Control up to ten Home Assistant entities from your watch: lights, switches, fans, plugs, anything that turns on and
off. FMC Companion on your phone carries each request to Home Assistant, so there is no other phone app to install.

- One card per entity, grouped by area. The icon fills with the watch face's accent color while the entity is on.
- Tap a card to turn it on or off. A light comes back at its last brightness.
- A light that dims has a brightness slider in its card: drag it left or right, and the level is sent when you let
  go. A long press opens a full-screen slider, where the crown works too.
- Commands go out one at a time, in the order you make them. A tap made while one is running replaces anything still
  waiting.
- Up to five favorites sit on the page next to the watch face and on the widget card.
- An entity Home Assistant has no data for (a lamp without power, say) shows as Inactive until it comes back.

## Setup

1. In Home Assistant, give the entities you want on the watch the label `watch`, up to ten. Give up to five of them
   the label `watch_fav` too, for the page and the widget card. Names come from the entity names, sections from
   their areas.
2. In FMC Companion, open Watch, then Apps, then Home Assistant, then Settings. Enter the address you open Home
   Assistant at, which must start with `https://`, tap Sign in and allow requests to that address. Sign in as an
   administrator: the watch reads its entities through a template, and only administrators can run one.
3. Open Home Assistant on the watch.

No Sign in button? Your FMC Companion is older. Update it, or make a long-lived access token in Home Assistant (your
profile, then Security), paste it there and tap Save.

## Settings

- **Home Assistant address** (`ha.url`, https address, up to 200 characters): the address you open Home Assistant at,
  starting with https://.

## What the watch says

- **Set up in FMC Companion**: no address is saved on the phone.
- **Address needs https://**: the saved address doesn't start with https://. The phone only makes https requests.
- **Address too long**: the saved address is over 200 characters.
- **Allow on phone**: FMC Companion is asking you to allow requests to your Home Assistant address.
- **Turned off on phone**: requests to that address are turned off on the app's page in FMC Companion.
- **Phone not answering**: the phone is out of range or asleep, or FMC Companion isn't running.
- **Can't reach Home Assistant**: the phone has no network, or Home Assistant didn't answer within 6 seconds.
- **Check the token**: Home Assistant refused the sign-in or the token, or the user isn't an administrator. Sign in
  again in Settings.
- **Home Assistant error**: Home Assistant answered with an error.
- **No entity labeled watch**: no entity has the label `watch` yet.

Entity ids, names, areas, states and the address go to the watch over Bluetooth, where anyone nearby with the pairing
secret could read them. The sign-in and the token stay on your phone.

## Requirements

Companion: FMC Companion

- [FMC Companion](https://github.com/fmctools/companion) for iPhone or Android, a version that shows Settings on this
  app's page.
- The [patched firmware](/firmware) and an [App Loader](/firmware) from 2026-11-13 or later; the page and the widget
  card need one from 2026-11-15 or later.
- Home Assistant reachable from your phone at an `https://` address, such as one from Home Assistant Cloud or your
  own reverse proxy.
