# FMC Companion from a watch app's side

What a watch app can count on from the phone, and what it can't. The services and their byte layouts are in
[`docs/miniapp-rpc.md`](https://github.com/fmctools/companion/blob/main/docs/miniapp-rpc.md) in the companion repo.
The companion side of this text is
[`docs/apps.md`](https://github.com/fmctools/companion/blob/main/docs/apps.md) there.

## What the phone answers

Every method, its capability (what the user allows per app) and where it works. "Android" or "iOS" alone: the other
phone answers `UNAVAILABLE` and `caps` doesn't list it. Request and record layouts are in
[`miniapp-rpc.md`](https://github.com/fmctools/companion/blob/main/docs/miniapp-rpc.md); in a watch app, use
[`crates/companion-rpc`](../crates/companion-rpc) instead of building bytes by hand.

| Method | Cap | Phone | |
|---|---|---|---|
| `caps` | none | both | which methods this app may call now |
| `calendar.events` | `calendar` | both | the next 1-7 days of events |
| `reminders`, `reminders.complete` | `reminders` | iOS | open reminders; mark one done |
| `location` | `location` | both | 0.1° and the town |
| `weather` | `weather` | both | now, the next hours (up to 24) and up to 7 days; hours need a companion of 2026-11-20 or later |
| `audio.transcribe` | `transcription` | both | transcribe a recording with the user's speech settings |
| `documents.list/read/create/write/append/delete` | `documents` | both | manage text files in a folder the user chooses for this app |
| `http.get`, `http.request` | `http:<host>` | both | an HTTPS request to that host, body ≤ 2048 B |
| `http.saved` | `saved:<host>` | both | a request the settings page saved, sent by name with a few values (below) |
| `notifications` | `notifications` | Android | the notifications shown now |
| `notify` | `notify` | both | a notification on the phone, or "find my phone" |
| `storage.get`, `.put`, `.delete` | none | both | 64 KiB of the app's own data on the phone |
| `phone.battery` | none | both | level, plugged in |
| `media.now_playing`, `media.control` | `media` | Android | the track playing; play, pause, skip |
| `job.set`, `job.delete` | the job's | both | the phone repeats a request while the app is closed and puts the answer into its widget card or start blob |

**Allow on your phone.** The first time an app calls a method, the phone answers `ASK` and shows a notification. The
app says so ("Allow Reminders in FMC Companion on your phone") and asks again every few seconds. The user allows or
denies it on the app's page in the Apps tab; a denied method answers `DENIED` from then on, and the app should say
where to turn it back on.

**Titles stay on the phone.** Calendar and reminder titles and notification text come empty, with a flag, unless the
user turns on "Show text on the watch" for that app: anyone in Bluetooth range can read the channel. Show a
placeholder ("busy", "Reminder") instead.

**Newer watches only.** `job.set` delivers its results with `PUSH`, which needs the patched firmware's **stub 8**
(published 2026-11-19 as `1.0.0.73-wp2.11`); the same update brings 16 app slots instead of 8. On an older stub the
phone runs the job and throws the result away. The order of the Apps menu is set by the user in FMC Companion; an app
can't change it.

## Speech and documents

Add `companion-rpc.workspace = true` under `[dependencies]` in the app's `Cargo.toml`.
Use `caps` to check each method separately. Speech works without folder access, and a notes app
can use documents without recording audio. Both use the existing app message channel.

### Transcribe a recording

1. Send `audio_start(id)`. Check the reply status, then call `SpeechSession::from_start(id, reply)`.
   Keep the session for this recording. A new start replaces the previous recording and result.
2. Send `session.chunk(seq, block)` in order from sequence zero. Use 8 kHz mono IMA ADPCM
   and keep the recording between one and sixty seconds. Send `session.cancel(id)` if interrupted.
3. Send `session.finish(id)`. Decode record zero with `speech_state`. For `SPEECH_PENDING`,
   back off and call `session.result(id)` with a fresh request ID. Do not resend the audio.
4. For `SPEECH_FINAL`, pass each remaining record to
   `transcript.put(reply.index - 1, reply.total - 1, reply.record)`. Record zero is the state.
   Treat `SPEECH_EMPTY` as no speech detected. Keep permission and transport failures distinct.

The [compiled example](../crates/companion-rpc/src/audio.rs) shows how to build messages.
Companion controls offline recognition, optional uploads and provider credentials per app.
Never put a provider token in a watch package or print recordings or transcripts to logs.

### Read or save a document

Ask the user to choose a folder in Companion. Start `documents_list` with offset and snapshot zero.
Use the returned snapshot for subsequent pages and the opaque document ID for `documents_read`.
Only direct children ending in `.md`, `.markdown` or `.txt` with valid UTF-8 up to 64 KiB are visible.

Use [the document helpers](../crates/companion-rpc/src/documents.rs) for mutations.
Use a new operation ID per change and reuse it only when retrying the same change.
Pass the expected revision for writes, appends and deletes. On a conflict, refresh the document
before asking the user whether to retry. Keep the transcript available if saving fails.

## The Apps tab

The companion has an Apps tab on iOS and Android. It lists the apps on the watch, plus the ones that asked for
something but are gone from the watch now. Each app's page has a switch for every service it asked for. When an app
asks for something new, the phone shows a notification and the request waits on that page.

## A settings page

What can't be typed on the watch (a server's address, a token, a list) can have a page on the phone:
`apps/<name>/settings.html`, one HTML file with its CSS and JS inside. With one there, the app's page in FMC Companion
has a Settings row that opens it. No file, no row.

**Build it from the components in [settings.md](settings.md)**: they have the companion's look and do the loading, checking
and saving described here. Examples from before them: [`before-i-go`](../apps/before-i-go/settings.html) (a
list), [`fall-alert`](../apps/fall-alert/settings.html) (an address and a token). A figOS app's is
`figos/<id>/settings.html` ([`agenda`](../figos/agenda/settings.html), how many days).

The page reaches the phone only through `fmc`. Every call returns a Promise:

| Call | What it does |
|---|---|
| `fmc.get(key)` | the stored text, or `null`. The same store the watch reads with `storage.get` |
| `fmc.set(key, value)` | saves it; `""` deletes the key. A key is 1-16 of `A-Za-z0-9._-`, a value 1-512 bytes of UTF-8, no control characters but `\n` (a list, one item a line) |
| `fmc.setHeader(host, name, value)` | a header for the app's requests to that host; `""` removes it. The host has no scheme, port or path |
| `fmc.headers(host)` | the names of the headers set for that host. Nothing reads a value back |
| `fmc.setQuery(host, name, value)` | a key the phone adds to the address of every request to that host (`?name=value`), for a service that takes it only there; `""` removes it |
| `fmc.queries(host)` | the names of those keys |
| `fmc.request(method, url, body, {keep})` | asks an allowed host, with its headers: `{status, body}`, at most 256 KiB. `keep: ["state"]` cuts a longer JSON reply to those fields |
| `fmc.saveRequests({name: request})` | saves web requests for the watch to send by name (below); `null` deletes one |
| `fmc.savedRequests()` | the names of the saved requests |
| `fmc.allow(host)` | asks the user to allow the saved requests to that host |
| `fmc.login(host, {authorize, token, client, scope})` | opens the host's sign-in and keeps the token as its `Authorization` header |
| `fmc.logout(host)` | forgets that sign-in |

A refused call throws an Error whose message is `invalid`, `token` (a token given to `set`), `full`,
`denied` (the user said no) or `failed` (no answer). Turn it into a sentence that says what to do; the kit does.

- **A secret goes to `setHeader` or `setQuery`, never to `set`.** Everything in the store goes to the watch over Bluetooth, and anyone
  nearby can read it there. Say so on the page. A header stays on the phone, in the Keychain or SecureStore.
- **The user still has to allow the host.** After `setHeader` it's on the app's page with a switch; tell them to go back
  and turn it on.
- **Check what the watch checks.** Take the limits from the app's own parser, and say what's wrong before saving. The
  watch still treats the value as untrusted: a link or an older page can have written it.
- **Don't save over what you couldn't read.** Keep Save disabled until `get` has answered.
- It runs only while it's on the screen: no background work.
- No network but `fmc.request` (`default-src 'none'`, images from `data:` only), no links or navigation, no `localStorage`, no `alert`
  or `confirm`.
- It starts from `color-scheme: light dark` and the system font at 17 px. Keep both, and look at it in light and dark, on
  iOS and Android.

For store installs, Companion reads the file from `main` on GitHub. A merge publishes it without a build or a store
release. A change to `settings.html` alone needs no new `version`. When the page and the watch app change together,
keep the new page working with the old app too.

To try one in a browser: `make settings APP=<name>`.

### Requests the phone keeps

When the watch asks a service for a few fixed things, save those requests on the phone. The watch then sends only a name
and the values, so the address, the ids and the keys never cross Bluetooth, and the user allows these requests instead of
any request to the host.

```js
await fmc.saveRequests({
  dim1: {
    method: "POST", url: url + "/api/services/light/turn_on",
    body: { entity_id: light, brightness_pct: "$1" },
    params: [{ type: "number", min: 1, max: 100 }], keep: [],
  },
})
await fmc.allow(new URL(url).hostname)
```

```rust
let msg = companion_rpc::http_saved(id, "dim1", &["40"]);
```

`$1` to `$9` are the watch's values. `keep` cuts a JSON reply to the fields the watch draws, `[]` to the status alone. On
`NOT_FOUND` nothing is saved on this phone yet: show "Open Settings in FMC Companion". All the fields and
limits: [apps.md](https://github.com/fmctools/companion/blob/main/docs/apps.md), "Saved requests".

`setQuery`, `saveRequests`, `allow` and `keep` need FMC Companion 0.1.64 on Android, and on iOS a build from after
2027-01-02. Check for `fmc.saveRequests` or `fmc.setQuery` and ask for an update when it's missing.

### Sideload a settings page

This needs an SDK with `wp2apps pack --settings` and `--bundle-output`. To try a page before it reaches
`main`, run `make sideload APP=before-i-go` and open
`target/sideload/before-i-go-sideload.wp2app` in a version of FMC Companion that supports bundled settings.
Companion keeps the page on the phone and strips it before sending the app to the watch. Only native apps
can bundle a page. For figOS, use `make build` as usual.

A bundled page can use only `fmc.get`, `fmc.set` and `fmc.haptic`. Accent, Before I Go, Did I Already and Wallet work
with those calls. Use the store page for Claude Usage and Home Assistant (requests and sign-in) and Fall Alert
(the optional token field checks saved headers even when the token is blank). The build checks for header fields
and direct calls to restricted methods. Companion enforces the limit.

Run `make test-sideload` to check the native examples. To try an SDK revision before the pin moves, fetch it
in `.sdk/wp2-apps` and pass `WP2_APPS_REV=<full commit hash>` to either make command.

Use the plain `target/before-i-go.wp2app` for the web installer or `wp2apps`. The store and `make run` use that
file too. The bundle starts with those exact bytes, including any widget icons, followed by the UTF-8 bytes of
`settings.html` (1–262144 bytes), their count as a little-endian u32 and the four bytes `FMC1`.

## One link, several sessions

There's one BLE link, the one Nothing X holds, but more than one client can use it. Android shares the LE link between
apps' GATT clients, so the companion connects next to Nothing X without a bind or a popup. The companion already runs
two sessions on it: one answers your app's requests, the other reads the watch's state.

The catch is that replies don't carry a request id. Every session sees every reply, so requests have to go one at a
time. The companion does that between its own sessions. Another host sending its own requests at the same moment can
still take a reply, and nothing guards against that.

Installing a watch face is the exception. The stock session binds the watch, so the companion stops answering apps
during the install and the user closes Nothing X first. Expect no answers for that stretch.

## iOS in the background

With `bluetooth-central`, iOS wakes the companion on each BLE notify from the watch and gives it about 10 seconds.
That's why every method answers within 8 s. Your app should show its cached copy and retry, not wait.

- Swiped away by the user: the companion doesn't run at all until it's opened again.
- Killed by the system: it's gone until the next launch. CoreBluetooth state restoration could fix this and isn't used
  yet.
- After a reboot and before the first unlock, the companion can't read K from the keychain.
- Nobody knows yet whether a notify on the link Nothing X holds wakes the companion at all. The companion's DEBUG Wake
  probe checks it, with `wake-probe` from the SDK examples on the watch, and it hasn't been run on hardware. If it
  doesn't wake, services on iOS only work while the companion is open.

## Why not web modules

This is about services. A settings page (above) is a web page, but it's needed only while it's on the screen, adds no
service, and reaches only its own app's values.

The idea came up to do it like KernelSU: each app ships config plus a web UI, and the companion is a JS bridge to a
web renderer. It doesn't fit here.

The phone side runs in the background almost all the time. A web UI needs its screen open, so when your app asks for
the weather with the phone in a pocket, nothing is there to answer. That's the hard part, and a web layer just sits
next to it.

Then there's the App Store. Downloading third-party JS that changes what the app does runs into guideline 2.5.2.
KernelSU never goes through review. The companion does. A settings page is downloaded too, and App Review hasn't seen
one yet.

Permissions are the third problem. Each watch app gets its own grant for calendar, location or notifications, and
native code checks the OS permission before any service runs. A JS bridge would have to expose all of that again and
keep modules from getting around it. A fixed list of methods is much easier to get right.

So the phone side stays a small set of native services. If your app needs one that's missing, propose a new method in
`miniapp-rpc.md`.

## Your own companion

If you need much more than the services give, build your own phone app on the same wire protocol. In the companion
repo, take the transport as it is: `wire/Session.kt`, `wire/Frame.kt` and `BleLink.kt` on Android, `ios/WireKit` on
iOS. Then write your own RPC and services next to it, using `wire/Rpc.kt` and `Services.kt` as the pattern, and check
the encoding against `ios/WireKit/Tests/WireKitTests/rpc-vectors.json`. The Android link isn't tested on a real
watch yet.

Your app's `store.md` then names that companion under `## Requirements`.
