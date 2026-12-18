# Prototype: Home Assistant through FMC Companion

This branch makes ha-remote work with FMC Companion alone, on iPhone and Android, with no second phone app. The
watch calls Home Assistant's REST API itself with Companion's `http.request` (`src/bridge.rs`). The screens and
`proto::Model` are unchanged; the bridge feeds the model the frames the Android companion used to send.

## Setup

1. **Home Assistant:** give the entities for the watch the label `watch` (at most 10). Add `watch_fav` to the ones
   that should be on the page and the widget card (at most 5). Names come from the entity names, sections from their
   areas.
2. **The address:** Home Assistant must be reachable over `https://` from the phone (Companion only makes HTTPS
   requests). Open this link on the phone, or scan it as a QR code:
   `fmc://set?app=ha-remote&key=ha.url&value=https://your-home-assistant`. Companion shows it and saves it on your
   yes (this needs the `app-setting-link` change in FMC Companion).
3. **The token:** make a long-lived access token in Home Assistant (your profile, Security) for an **admin** user:
   templates need admin. In Companion, open the app's page and allow the `http:<your host>` request when it asks.
   Under that row, Headers, add `Authorization` = `Bearer <token>`. The token stays in the phone's Keychain and
   never goes to the watch.

## What goes over Bluetooth

Entity ids (`light.kitchen`), names, areas and states, and the Home Assistant address in each request. Anyone in
BLE range who has the pairing secret can read them. The token does not.

## Requests

| When | Request | Answer |
|---|---|---|
| start | `storage.get ha.url` | the address, or none: "Set up" |
| start, every 15 s, 0.3 s after a tap | `POST /api/template` with `TEMPLATE` | one line per entity, about 40 bytes each |
| tap a switch | `POST /api/services/homeassistant/turn_on` or `turn_off` | the changed states, 400-750 bytes |
| tap a light, drag, crown | `POST /api/services/light/turn_on` with `brightness_pct` (0: `turn_off`) | the same |

Status row: Set up, Allow (allow the host in Companion), Denied, Offline (no answer or no network), Token (401/403),
No HA (any other error), No label (no entity labelled `watch`).
