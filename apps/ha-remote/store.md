Control up to ten Home Assistant entities from your watch: lights, switches, fans, plugs, anything that turns on and
off (light, switch, fan, input_boolean, automation, script, siren, humidifier, remote). Covers, valves and groups have
no on and off in Home Assistant, so the page doesn't offer them. You pick them on your phone, each with its own name, section, icon and place, so everyone in a household can
have their own set. FMC Companion carries each request to Home Assistant, so there is no other phone app to install.

- One card per control, grouped by section, in your order. The icon fills with the watch face's accent color while
  the entity is on.
- Tap a card to turn it on or off. A light comes back at its last brightness.
- A light you set to dim has a brightness slider in its card: drag it left or right, and the level is sent when you
  let go. A long press opens a full-screen slider, where the crown works too.
- After a tap the status row says Busy until Home Assistant shows the new state, and the card changes only then,
  so the watch never shows a state that didn't happen.
- Commands go out one at a time, in the order you make them. A tap made while one is running replaces anything still
  waiting.
- Up to five favorites sit on the page next to the watch face and on the widget card.
- An entity Home Assistant has no data for (a lamp without power, say) shows as Inactive until it comes back.

## Setup

1. In Home Assistant, open your profile, then Security, and create a long-lived access token. Any user's token
   works, it doesn't have to be an administrator's.
2. In FMC Companion, open Watch, then Apps, then Home Assistant, then Settings. Enter the address you open Home
   Assistant at, which must start with `https://`, paste the token and tap Save. Back on the app's page, turn on
   requests to that address.
3. On the Settings page again, tap Load my entities and pick the ones you want, or type an entity id. Give each a
   name for the watch, a section if you like, an icon, and mark up to five as favorites. Tap Save.
4. Open Home Assistant on the watch.

Each phone keeps its own picks. Someone else in the house sets up the app on their own phone and watch, with their
own token if they like.

Picked nothing? Then the watch shows the entities that have the Home Assistant label `watch` instead (up to ten, in
order of entity id; `watch_fav` marks the favorites), the way the app worked before 0.4. That way reads all of them
in one template, and Home Assistant answers templates only for administrators, so it needs an administrator's token. A
labelled cover, valve or group shows up there but doesn't move when tapped.

## Settings

- **Home Assistant address** (`ha.url`, https address, up to 200 characters): the address you open Home Assistant at,
  starting with https://. A host name or an IPv4 address: FMC Companion can't keep a token for an IPv6 address or a
  host name with `_` in it yet.
- **Long-lived access token**: saved on the phone as `Authorization: Bearer ...` for the address's host. It never goes
  to the watch. Change the address to another host and Save asks for the token again and removes the old one.
- **Controls** (`ha.p1`, `ha.p2`, five each): up to ten entities, each with a name of up to 15 characters, a section of
  up to 10, an icon, a favorite switch, and for a light, whether it dims.

## What the watch says

- **Set up in FMC Companion**: no address is saved on the phone.
- **Address needs https://**: the saved address doesn't start with https://. The phone only makes https requests.
- **Address too long**: the saved address is over 200 characters.
- **Allow on phone**: FMC Companion is asking you to allow requests to your Home Assistant address.
- **Turned off on phone**: requests to that address are turned off on the app's page in FMC Companion.
- **Phone not answering**: the phone is out of range or asleep, or FMC Companion isn't running.
- **Can't reach Home Assistant**: the phone has no network, or Home Assistant didn't answer in time.
- **Check the token**: Home Assistant refused the token.
- **Check the token or pick controls**: nothing is picked, and Home Assistant refused to read the `watch` labels. The
  token is wrong, or it isn't an administrator's. Pick controls on the Settings page, or use an administrator's token.
- **Home Assistant error**: Home Assistant answered with an error.
- **Pick controls in FMC Companion**: nothing is picked and no entity has the label `watch`.
- **Save the controls again**: the saved picks can't be read. Open Settings and tap Save.

An entity that's renamed or deleted in Home Assistant shows as Inactive; pick it again. A light with a very long
list of effects can have a state too long for FMC Companion to pass on (the Settings page says so when you add it).
It still turns on, off and dims, but its card shows what your last tap asked for, not what Home Assistant reports.

## What goes over Bluetooth

The address, and for each control its entity id, name, section and state, go to the watch over Bluetooth, where
anyone nearby who has the watch's pairing secret could read them. The token stays on your phone. If that's too much
for an entity, leave it off the watch or give it a plain name.

## Android users

This app used to have its own Android companion app. It doesn't talk to the watch any more: since 0.3 the watch
calls Home Assistant through FMC Companion. Install FMC Companion for Android (0.1.39 or later), set up as above, and
uninstall the old app. Your old picks don't carry over, so pick your controls again on the Settings page.

FMC Companion for Android connects next to Nothing X as a second Bluetooth client. That link hasn't been tried on a
real watch yet.

## Requirements

Companion: FMC Companion

- [FMC Companion](https://github.com/fmctools/companion) with settings pages that can make requests: Android 0.1.39
  or later, or an iPhone build from 2026-12-22 or later. An older one has no Settings row for this app, or can't load
  your entities.
- The [patched firmware](/firmware) and an [App Loader](/firmware) from 2026-11-13 or later; the page and the widget
  card need one from 2026-11-15 or later.
- Home Assistant reachable from your phone at an `https://` address, such as one from Home Assistant Cloud or your
  own reverse proxy.
