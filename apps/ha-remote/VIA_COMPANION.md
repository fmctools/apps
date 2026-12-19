# Prototype: Home Assistant through FMC Companion

This branch makes ha-remote work with FMC Companion alone, on iPhone and Android, with no second phone app. The
watch calls Home Assistant's REST API itself with Companion's `http.request` (`src/bridge.rs`). The screens and
`proto::Model` are unchanged; the bridge feeds the model the frames the Android companion used to send.

## Setup

1. **Home Assistant:** give the entities for the watch the label `watch` (at most 10). Add `watch_fav` to the ones
   that should be on the page and the widget card (at most 5). Names come from the entity names, sections from their
   areas.
2. **The address:** Home Assistant must be reachable over `https://` from the phone (Companion only makes HTTPS
   requests). Open Home Assistant on the watch once: it asks the phone for `ha.url`, and the app's page in
   Companion (Apps tab) then shows `ha.url` under Settings. Type the address there, for example
   `https://your-home-assistant`. A link does the same (`fmc://set?app=ha-remote&key=ha.url&value=https://...`,
   tapped or scanned as a QR code). The watch picks it up within a few seconds.
3. **The token:** make a long-lived access token in Home Assistant (your profile, Security) for an **admin** user:
   templates need admin. In Companion, allow the `http:<your host>` request when it asks, open Headers under that
   row and tap Add Bearer Token. The token stays in the phone's Keychain and never goes to the watch. Companion
   refuses a token typed into Settings or put in a link.

Both need the settings change in FMC Companion (fmctools/companion#44); iOS only so far.

## What goes over Bluetooth

Entity ids (`light.kitchen`), names, areas and states, and the Home Assistant address in each request. Anyone in
BLE range who has the pairing secret can read them. The token does not.

## Requests

| When | Request | Answer |
|---|---|---|
| start, and before each retry after an error | `storage.get ha.url` | the address; none: "Set up"; not `https://`: "Bad address" |
| start, every 15 s, 0.3 s after a tap | `POST /api/template` with `TEMPLATE` | one line per entity, about 40 bytes each |
| tap a card | `POST /api/services/homeassistant/turn_on` or `turn_off` (a light keeps its last brightness) | the changed states, 400-750 bytes |
| release a slider, crown at rest | `POST /api/services/light/turn_on` with `brightness_pct` | the same |

One service call at a time: the watch waits up to 8 s for it (a read: 3 s) and keeps only the newest command made
meanwhile.

Status row: Set up, Bad address (what's stored isn't an `https://` address), Allow (allow the host in Companion), Denied, Offline (no answer or no network), Token (401/403),
No HA (any other error), No label (no entity labelled `watch`).
