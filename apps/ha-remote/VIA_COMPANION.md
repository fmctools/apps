# Home Assistant through FMC Companion

The watch asks Home Assistant's REST API through FMC Companion's `http.request` (`src/bridge.rs`). It knows each
control only by its slot (0 to 9) and the name, section, icon and kind the user gave it. The address, the token and
every entity id stay on the phone. The bridge feeds `proto::Model` the frames the screens were built for.

## Setup, as the user does it

1. **Token:** a long-lived access token of any Home Assistant user. Reading one entity's state
   (`GET /api/states/<id>`) and calling a service need no admin rights.
2. **Settings page** (`settings.html`, on the kit of `templates/settings.html`): the address (phone-only key `_ha`)
   and the token (saved with `fmc.setHeader` as `Authorization: Bearer ...` for the address's host, in one save with
   the address). Load my entities is `fmc.request GET /api/states#keep=entity_id,state,attributes.friendly_name,attributes.supported_color_modes`
   from the phone, which lists what turns on and off (a home of 852 entities answers 427 KB, more than a page may
   get; cut on the phone it is 105 KB). The user picks up to ten, or types an entity id. The picks are kit rows
   (`fmc-rows`): a tap opens a sheet with the name, the section, the kind, the icon and the favorite switch, and a drag
   or the arrow keys on a handle put them in the order the watch shows.
3. **Picks:** line `k` of `ha.p1` (slots 0-4) and `ha.p2` (slots 5-9) is slot `k`, `kind|favorite|icon|section|name`
   (`bridge::parse_pick`; kind `d` dims, offered for lights only; icon `1` bulb, `2` ceiling light, `3` fan, `4`
   power). Slot `k`'s entity id is the phone-only key `_e<k>`. The watch reads `ha.p1` and `ha.p2` and never the
   phone-only keys.

Entity ids are checked against Home Assistant's own rule (`VALID_ENTITY_ID`: `a-z 0-9 _`, one dot, no `__`, no `_`
at either end of a part) on the page before they are saved, so an id never needs escaping where the phone puts it.

Picks saved by 0.4 (entity id first, address in `ha.url`) don't parse on the watch, which says "Save the controls
again". The page reads them once, and Save stores them the new way and deletes `ha.url`.

## Phone-only values

What this needs from FMC Companion: its `miniapp-rpc.md`, "Phone-only values", on the companion's nightly branch
`phone-only-values` and not in a companion release yet (`docs/companion.md` in this repository, "Phone-only values"):

- A storage key that starts with `_` is for the phone: the settings page reads and writes it, the watch can't.
- In a request, `$_key$` is filled in on the phone: at the start of the URL with the whole address, percent-encoded
  elsewhere in the URL, as is in the body. The grant and the allow prompt are for the filled-in host.
- A reply never brings a filled-in value back, and a URL ending in `#keep=a,b.c` is answered with only those fields
  of the JSON, flat: `{"a":...,"b.c":...}`. `#keep=` with nothing after it: no body. `fmc.request` takes `#keep=` too.
- Pages see `fmc.phoneOnly`. Without it the kit refuses to save a phone-only field, and the watch's requests answer
  `BAD_REQUEST` (shown as "Save the controls again").

`companion-rpc`'s `url_ok` lets the watch send a URL that starts with `$_key$`.

## What goes over Bluetooth

To the watch: each control's name, section, icon, kind and favorite switch, as typed on the page, and its state (on,
off or inactive, and the brightness). From the watch: slot placeholders and on, off or a brightness. No address, no
entity id, no Home Assistant name and no token.

## Requests

| When | Request | Answer |
|---|---|---|
| start, resume, `R1C` (the page saved), and before each retry after an error | `storage.get ha.p1`, then `ha.p2` | the picks; none: "Set up in FMC Companion" |
| after reading them, then every 15 s, one slot after another | `GET $_ha$/api/states/$_e<k>$#keep=state,attributes.brightness` | `{"state":"on","attributes.brightness":128}`; 404 shows Inactive |
| tap a card | `POST $_ha$/api/services/homeassistant/turn_on#keep=` or `turn_off`, body `{"entity_id":"$_e<k>$"}` (a light keeps its last brightness) | no body |
| release a slider, crown at rest | `POST $_ha$/api/services/light/turn_on#keep=`, body `{"entity_id":"$_e<k>$","brightness_pct":n}` | no body |
| 0.3 s after a service call answers 2xx | the state read of that slot | the status row leaves Busy, the card shows what it read |

One service call at a time: the watch waits up to 8 s for it (a read: 3 s) and keeps only the newest command made
meanwhile, which goes out once the read after the running one is in. A line the watch can't read leaves its slot
empty; the slots after it keep their numbers, so each keeps its entity.

Status row (and widget card), from `bridge::note`; the store page says what each means: Set up in FMC Companion,
Allow on phone (ASK), Turned off on phone (DENIED), Phone not answering (no reply), Can't reach Home Assistant
(UNAVAILABLE), Check the token (401/403), Home Assistant error (any other code, or TOO_LARGE), Save the controls
again (picks that don't parse, or BAD_REQUEST on a request).
