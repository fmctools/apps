# Home Assistant through FMC Companion

The watch calls Home Assistant's REST API itself with FMC Companion's `http.request` (`src/bridge.rs`). The bridge
feeds `proto::Model` the same frames the screens were built for.

## Setup, as the user does it

1. **Home Assistant:** the entities for the watch get the label `watch` (at most 10); `watch_fav` on up to five puts
   them on the page and the widget card. Names come from the entity names, sections from their areas.
2. **FMC Companion:** the app's page (Watch, Apps, Home Assistant) has a Settings row, which opens
   [settings.html](settings.html): the address and the token. The address is checked as the watch takes it (`https://`
   only, at most `URL_MAX`, 200) and saved under `ha.url` without its path, so a pasted dashboard link works. A link
   sets the address too (`fmc://set?app=ha-remote&key=ha.url&value=...`).
3. **The token** is a long-lived access token of an **admin** user (templates need admin). The page hands it to
   `fmc.setHeader` as `Authorization: Bearer ...` for the address's host. Companion keeps it in the Keychain
   (SecureStore on Android); it never goes to the watch, the page can't read it back, and Companion refuses one typed
   into a setting or put in a link.
4. **Allow the host:** once the token is saved, the host is on the app's page with a switch. Until it's on, the watch
   says Allow on phone.

## What goes over Bluetooth

Entity ids (`light.kitchen`), names, areas and states, and the Home Assistant address in each request. Anyone in
BLE range who has the pairing secret can read them. The token does not.

## Requests

| When | Request | Answer |
|---|---|---|
| start, and before each retry after an error | `storage.get ha.url` | the address; none, not `https://` or too long: a note |
| start, every 15 s, 0.3 s after a tap | `POST /api/template` with `TEMPLATE` | one line per entity, about 40 bytes each |
| tap a card | `POST /api/services/homeassistant/turn_on` or `turn_off` (a light keeps its last brightness) | the changed states, 400-750 bytes |
| release a slider, crown at rest | `POST /api/services/light/turn_on` with `brightness_pct` | the same |

One service call at a time: the watch waits up to 8 s for it (a read: 3 s) and keeps only the newest command made
meanwhile.

Status row (and widget card), from `bridge::note`; the store page says what each means: Set up in FMC Companion,
Address needs https://, Address too long (over `URL_MAX`, 200), Allow on phone (ASK), Turned off on phone (DENIED),
Phone not answering (no reply), Can't reach Home Assistant (UNAVAILABLE), Check the token (401/403), Home Assistant
error (any other code, or TOO_LARGE on a read), No entity labeled watch.
