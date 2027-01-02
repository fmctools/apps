Control up to ten Home Assistant entities from your watch: lights, switches, fans, plugs, anything that turns on and
off (light, switch, fan, input_boolean, automation, script, siren, humidifier, remote). Covers, valves and groups have
no on and off in Home Assistant, so the page doesn't offer them. You pick them on your phone, each with its own name,
section and icon, in the order you drag them into, so everyone in a household can have their own set. FMC Companion
carries each request to Home Assistant, so there is no other phone app to install. Your Home Assistant address, your
token and which entities you picked stay on your phone.

- One card per control, in your order, with your section headings. The icon fills with the watch face's accent color
  while the entity is on.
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
3. On the Settings page again, tap Load my entities and pick the ones you want, or type an entity id. Tap one to give
   it a name for the watch, a section if you like and an icon, or to make it one of up to five favorites. Drag them by
   their handles into the order you want. Tap Save.
4. Open Home Assistant on the watch.

Each phone keeps its own picks. Someone else in the house sets up the app on their own phone and watch, with their
own token if they like.

## Settings

- **Home Assistant address** (an https address): the address you open Home Assistant at, starting with https://. A
  host name (`_` is fine), an IPv4 address or an IPv6 address in brackets. It stays on the phone.
- **Long-lived access token**: saved on the phone as `Authorization: Bearer ...` for the address's host. It never goes
  to the watch. Change the address to another host and Save asks for the token again and removes the old one.
- **Controls**: up to ten entities, each with a name of up to 15 characters, a section of up to 10, an icon, a
  favorite switch, and for a light, whether it dims. The watch shows them in the order on the page. The entities stay
  on the phone; the watch gets the names.

## What the watch says

- **Set up in FMC Companion**: no controls are saved on the phone.
- **Allow on phone**: FMC Companion is asking you to allow requests to your Home Assistant address.
- **Turned off on phone**: requests to that address are turned off on the app's page in FMC Companion.
- **Phone not answering**: the phone is out of range or asleep, or FMC Companion isn't running.
- **Can't reach Home Assistant**: the phone has no network, or Home Assistant didn't answer in time.
- **Check the token**: Home Assistant refused the token.
- **Home Assistant error**: Home Assistant answered with an error.
- **Save the controls again**: the phone can't fill in a control, or the saved controls are from an older version.
  Open Settings and tap Save; if FMC Companion is too old, the page says so.

An entity that's renamed or deleted in Home Assistant shows as Inactive; pick it again.

## What goes over Bluetooth

The names, sections and icons you give your controls, and their states, go to the watch over Bluetooth, where anyone
nearby who has the watch's pairing secret could read them. Your Home Assistant address, your token, the entity ids
and Home Assistant's own names for them stay on your phone. If a name says too much, give it a plainer one.

## Android users

This app used to have its own Android companion app, which is retired. Install FMC Companion for Android, set up as
above, and uninstall the old app. Your old picks don't carry over, so pick your controls again on the Settings page.

FMC Companion for Android connects next to Nothing X as a second Bluetooth client. That link hasn't been tried on a
real watch yet.

## Requirements

Companion: FMC Companion

- [FMC Companion](https://github.com/fmctools/companion) with phone-only values, which keep your address and entities
  on the phone. No release has them yet; the Settings page says when yours is too old.
- The [patched firmware](/firmware) and an [App Loader](/firmware) from 2026-11-13 or later; the page and the widget
  card need one from 2026-11-15 or later.
- Home Assistant reachable from your phone at an `https://` address, such as one from Home Assistant Cloud or your
  own reverse proxy.
