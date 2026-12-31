# Contributing

One app per pull request, in `apps/<name>/`. A PR that changes an app raises its `version` in `store.toml`; CI
checks that, and builds and tests the app. The one exception is a change to `settings.html` alone.

The same small change in several of your own apps (a time format, a renamed call) goes in one PR, not one per app.
When an API changes, a maintainer updates all the apps in one PR, together with the SDK.

## The description

Fill in the [template](.github/pull_request_template.md) and keep it short. A PR that changes the screen and has no
screenshots, or whose description is too long to read in two minutes, isn't reviewed until that's fixed.

## Changing someone else's app

Talk to its author before you open the PR, in an issue or on Discord. The author reviews it first, then a maintainer.

Any maintainer may change any app without asking, in `main` or in an open PR. They tag the author and say what changed,
and the author keeps their commits.

## The SDK and the firmware

These are shared, and every app depends on them, so the maintainers decide how they look and work. A maintainer may
edit, rebase or rewrite a PR to the SDK or the firmware without asking first. They say in the PR what changed and why,
and you stay the author of your commits. For a big change, open an issue first, so you don't build something that won't
fit.

## What a review checks

- **It builds from source here.** No prebuilt `.wp2app`, `.bin`, ELF or firmware file in the PR; the store gets what
  CI builds. Images for the icon and screenshots are fine.
- **It stays inside the app.** Only the `Api` table and the SDK, no writes to firmware or flash outside the app's own
  storage, nothing that keeps the motor or the screen on after the app exits.
- **No personal data.** No MAC addresses, serial numbers, pairing secrets or keys, GPS tracks, notification contents
  or real names other than the author's own. Placeholder MAC: `AA:BB:CC:DD:EE:FF`.
- **No copied code under an incompatible license.** This repository is MIT. In particular nothing from
  cmf-watch-utils (AGPL-3.0).
- **The listing tells the truth.** `store.md` says what the app does and what it needs (`## Requirements`). An app
  is listed as soon as it is merged, so merge it when it's ready. A new app has at least one screenshot in
  `store.toml`; CI fails without it.
- **Its settings page is safe.** `settings.html` ([docs/companion.md](docs/companion.md), "A settings page") goes live
  with the merge, with no build or release after it, so read all of it. One readable file: no minified or encoded code
  but the kit's (CI builds that from `settings-ui/` and compares), nothing loaded from
  elsewhere. Tokens and passwords go to `fmc.setHeader`, for the host the user typed, never to
  `fmc.set`; the page says that what it saves crosses Bluetooth. Its keys and limits match the watch's parser, and an
  error says what to fix. It's built from [docs/settings.md](docs/settings.md), the kit part untouched (CI checks), and was
  opened as iOS and Android, light and dark, with `make settings APP=<name>`.
- **It looks like the watch.** Screens are built from the native components ([docs/components.md](docs/components.md)).
  LVGL directly, a canvas or a font of its own only in a game, a watch face or a drawing, and `custom_ui` in
  `store.toml` says which; CI checks this for new apps.
- **It was run.** In the emulator or on your own watch; say which in the PR, with a screenshot.

Contributions are MIT-licensed, like the rest of the repository.
