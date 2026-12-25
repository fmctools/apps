# Home Assistant (ha-remote)

Up to ten Home Assistant controls on the watch, picked per phone on the app's settings page (`settings.html`):
toggles for on/off entities and brightness sliders for lights. The Apps row lists every control; the page next to
the face and the widget card show up to five favorites. With nothing picked it falls back to the entities labelled
`watch` in Home Assistant.

The watch calls Home Assistant's REST API itself, through FMC Companion's `http.request`; there is no other phone app.
How, and what each request is: [VIA_COMPANION.md](VIA_COMPANION.md). The user's setup is in `store.md`.

`store.toml` and `store.md` are the FMC store listing.

## Build and install

```bash
make test APP=ha-remote     # bridge, model and screen-batch tests
make build APP=ha-remote    # target/ha-remote.wp2app
make settings APP=ha-remote # the settings page, in the browser with a pretend phone
make run APP=ha-remote ADDRESS=AA:BB:CC:DD:EE:FF   # install on the watch over BLE
```

The watch needs the FMC patched firmware and App Loader with channel key K (2026-11-13 or newer); the page and
widget surfaces need a loader from 2026-11-15 or newer.
