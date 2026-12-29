Your Home Assistant on the wrist, with the devices you pick on your phone. Sign in, find a device by name or room, put
up to ten in your own order and give them short names. The list belongs to your phone, so everyone at home can have
their own.

- **Lights, switches, plugs, fans and humidifiers:** tap to turn on or off.
- **Brightness:** hold a light that dims, then turn the crown or slide up and down.
- **Air conditioners and thermostats:** tap to turn on or off. Hold one that's on, then turn the crown or slide for the
  temperature. The mode and the fan speed are Home Assistant's.
- **Blinds and curtains:** tap to open or close.
- **Scenes, scripts and buttons:** tap to run.
- **Sensors:** the reading with its unit.

The watch asks for the states when you open the app and every 15 seconds while it's shown. A switch moves as you tap; if
Home Assistant refuses, the watch buzzes and the switch goes back. A dimmed row has no state right now.

Locks, garage doors and gates can't be added, so that a stray tap doesn't open your home.

## Setup

1. In FMC Companion, open Home Assistant's page, then Settings.
2. Enter the address you open Home Assistant at, starting with `https://`.
3. Tap **Sign in**, allow the requests to that address, and sign in as an administrator.
4. Tap **Choose devices** and turn on the ones you want. They're listed by room; search, or filter by type and room.
   Drag the rows into the order you want, tap one to rename or remove it.

You can also use a long-lived access token instead of signing in.

## What the watch says

- **Not set up:** no address yet.
- **No devices:** choose them in Settings.
- **Allow it:** the phone is asking you to allow requests to your address.
- **No access:** turn the requests on again on the app's page in FMC Companion.
- **No answer:** the phone is out of range or asleep, or FMC Companion isn't running.
- **Can't reach it:** the phone has no network, or Home Assistant didn't answer in time.
- **Sign-in ended:** sign in again, or as an administrator.
- **Can't load:** Home Assistant answered with something else.

## Privacy

Your sign-in stays on the phone and never goes to the watch. The address, the devices' entity ids, the names you give
them and their states do go over Bluetooth, where someone nearby could read them.

This is a community app, not made or endorsed by the Home Assistant project. Home Assistant and its logo are trademarks of
the Open Home Foundation.

This is a figOS app: it runs on figOS, the alternative firmware for the CMF Watch Pro 2, in place of the stock
watch software. For the stock firmware there is
[another Home Assistant app](https://github.com/fmctools/apps/tree/main/apps/home-assistant), with the same settings page.

## Requirements

- The figOS firmware, 1.0.0.73-figos.30 or later: earlier ones can't ask the phone and refuse the app. It doesn't run on
  the stock firmware or with the App Loader, and a watch with figOS takes figOS apps only.
- FMC Companion on the phone, a version that answers figOS apps.
- Home Assistant at an `https://` address your phone can open, such as Home Assistant Cloud or your own reverse proxy.
  A local `http://` address doesn't work.
- An administrator's account: Home Assistant answers the app's request for states only to one.
