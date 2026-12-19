# Twemoji emoji pack

`pack.font` is a pack for the stock notifications (`docs/emoji.md` in the SDK): 519 Twemoji 16.0.1 emoji (525 index entries: plus the packer's stand-in and 5 skin tones), built from
the 72×72 PNGs with `wp2apps emoji pack`. It replaces the stock 52 emoji on a Watch Pro 2 with stub 15 or newer.

Licence: the graphics are CC-BY 4.0. Keep the attribution with the pack (`store.toml` carries it). Source:
<https://github.com/jdecked/twemoji> (the maintained fork of Twemoji); the artwork is by Twitter, Inc. and other
contributors.

Publishing runs by hand, not from CI (the store workflow publishes `apps/` only). Dry run first, which asks the store
what would change and saves nothing, then the real publish:

```sh
STORE_URL=... STORE_PUBLISH_TOKEN=... scripts/store publish-emoji twemoji --dry-run
STORE_URL=... STORE_PUBLISH_TOKEN=... scripts/store publish-emoji twemoji
```
