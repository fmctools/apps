# Home Assistant through FMC Companion

The watch calls Home Assistant's REST API itself with FMC Companion's `http.request` (`src/bridge.rs`). The bridge
feeds `proto::Model` the same frames the screens were built for.

## Setup, as the user does it

1. **Token:** a long-lived access token of any Home Assistant user. Reading one entity's state
   (`GET /api/states/<id>`) and calling a service need no admin rights; only the labels' template does
   (`/api/template` is `@require_admin` in Home Assistant's `api/__init__.py`, and answers 401 otherwise).
2. **Settings page** (`settings.html`, the kit of `templates/settings.html`): the address (saved under `ha.url`) and
   the token (saved with `fmc.setHeader` as `Authorization: Bearer ...` for the address's host, in one save with the
   address). Load my entities is `fmc.request GET /api/states` from the phone, which lists what turns on and off; the
   user picks up to ten, or types an entity id, and gives each a name, section, icon, place and favorite switch.
3. **Picks** are stored per phone in `ha.p1` and `ha.p2`, five lines each:
   `entity|kind|favorite|icon|section|name` (`bridge::parse_pick`; kind `d` dims, lights only; icon `0`-`3` from the
   page, the watch takes `0`-`4`). Nothing in `ha.p1`: the watch falls back to the labels `watch` / `watch_fav`.

Entity ids are checked against Home Assistant's own rule (`VALID_ENTITY_ID`: `a-z 0-9 _`, one dot, no `__`, no `_`
at either end of a part) on the page and again on the watch (`bridge::valid_entity`), so an id never needs escaping
in the service call's JSON or the state read's URL. The address plus `/api/states/` plus the id must fit the phone's
255-byte URL; the page refuses a pick or an address that wouldn't.

## What goes over Bluetooth

The address, entity ids, the names and sections from the picks, and states. Anyone in BLE range who has the pairing
secret can read them. The token does not. The store page says so.

## Requests

| When | Request | Answer |
|---|---|---|
| start, resume, `R1C` (the page saved), and before each retry after an error | `storage.get ha.url`, then `ha.p1`, `ha.p2` | the address and the picks; none, not `https://` or too long: a note |
| with picks: after reading them, then every 15 s, one control after another | `GET /api/states/<entity>` | Home Assistant's JSON for it; 404 shows Inactive |
| without picks: start, every 15 s | `POST /api/template` with `TEMPLATE` | one line per labelled entity, at most 179 bytes each |
| tap a card | `POST /api/services/homeassistant/turn_on` or `turn_off` (a light keeps its last brightness) | the changed states |
| release a slider, crown at rest | `POST /api/services/light/turn_on` with `brightness_pct` | the same |
| 0.3 s after a service call answers 2xx | the state read of that control (or the template) | the status row leaves Busy, the card shows what it read |

One service call at a time: the watch waits up to 8 s for it (a read: 3 s) and keeps only the newest command made
meanwhile, which goes out once the read after the running one is in. A state over 3751 bytes (2048 on companions
before 2026-12-22) comes back `TOO_LARGE`: the card then shows what the last command asked for.

Status row (and widget card), from `bridge::note`; the store page says what each means: Set up in FMC Companion,
Address needs https://, Address too long (over `URL_MAX`, 200), Allow on phone (ASK), Turned off on phone (DENIED),
Phone not answering (no reply), Can't reach Home Assistant (UNAVAILABLE), Check the token (401/403 on a state read),
Check the token or pick controls (401/403 on the template), Home Assistant error (any other code, or TOO_LARGE on the
template), Pick controls in FMC Companion (no picks, no labels), Save the controls again (picks stored, none usable).
