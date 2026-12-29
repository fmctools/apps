Your Home Assistant on the wrist, with the devices you pick on your phone. Sign in, find a device by name or room, put
up to ten in your own order and give them short names. The list belongs to your phone, so everyone at home can have
their own.

- **Lights, switches, plugs, fans and humidifiers:** tap to turn on or off.
- **Brightness:** hold a light that dims and turn the crown.
- **Air conditioners and thermostats:** tap to turn on or off. Hold one that's on and turn the crown for the
  temperature. The mode and the fan speed are Home Assistant's.
- **Blinds and curtains:** tap to open or close.
- **Scenes, scripts and buttons:** tap to run.
- **Sensors:** the reading with its unit.

The watch asks for the states when you open the app and every 15 seconds while it's shown. A switch moves as you tap; if
Home Assistant refuses, the watch buzzes twice and the switch goes back. A name in grey has no state right now.

Locks, garage doors and gates can't be added, so that a stray tap doesn't open your home.

Long-press **Home Assistant** in Apps and choose **Page** to have the list one swipe from the watch face. There the
crown belongs to the watch, so brightness and temperature are only in the app.

## Setup

1. In FMC Companion, open Apps, Home Assistant, Settings.
2. Enter the address you open Home Assistant at, starting with `https://`.
3. Tap **Sign in**, allow the requests to that address, and sign in as an administrator.
4. Tap **Choose devices** and turn on the ones you want. They're listed by room; search, or filter by type and room.
   Drag the rows into the order you want, tap one to rename or remove it.

You can also use a long-lived access token instead of signing in.

## What the watch says

- **Set up in FMC Companion on your phone:** no address yet.
- **Choose devices in FMC Companion:** no devices yet.
- **Allow requests in FMC Companion:** the phone is asking you to allow requests to your address.
- **Requests are off in FMC Companion:** turn them on again on the app's page there.
- **Phone not answering:** it's out of range or asleep, or FMC Companion isn't running.
- **Can't reach Home Assistant:** the phone has no network, or Home Assistant didn't answer in time.
- **Sign in again in FMC Companion:** the sign-in has ended, or the user isn't an administrator.
- **Home Assistant error:** it answered with something else.

## Privacy

Your sign-in stays on the phone and never goes to the watch. The address, the devices' entity ids, the names you give
them and their states do go over Bluetooth, where someone nearby could read them.

This is a community app, not made or endorsed by the Home Assistant project. Home Assistant and its logo are trademarks of
the Open Home Foundation.

## Requirements

- Home Assistant at an `https://` address your phone can open, such as Home Assistant Cloud or your own reverse proxy.
  A local `http://` address doesn't work.
- An administrator's account: Home Assistant answers the app's request for states only to one.
- An up-to-date **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion)),
  paired with the watch.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-15 or later).
