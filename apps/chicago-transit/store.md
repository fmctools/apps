Category: Navigation & Transit
Companion: FMC Companion

Arrivals for Chicago's L trains and buses on your watch, in minutes.

The app opens on the stop you're at. If one of your saved stops is within a short walk, you get that one; otherwise
it uses the GPS to show the closest L station or bus stop. Each line and direction gets its own card, like the signs
on the platform: "Howard, Red, then 11" with the next train's minutes in large type on the right.

Swipe sideways for your other saved stops (up to six), the stops around you, and the alerts for your lines. You can
save any stop near you from the watch. A saved stop can be a whole station, one platform ("Loop-bound"), or a bus
stop.

Give a stop your walk time and its page shows when to head out ("Leave in 3 min"). The watch buzzes once for each
train or bus when it's time to go. If one of the stop's lines has delays, the alert shows on that stop's page; tap
it to read the whole alert.

Long-press Chicago Transit in Apps to add it as a page next to the watch face, which shows the stop you're at, or as
a widget card. The card lists the next trains at your first saved stop as clock times, so it stays correct after the
app closes; it updates each time you open the app.

## Setup

This is an unofficial app. It isn't made by, endorsed by or affiliated with the Chicago Transit Authority (CTA); it
uses the CTA's public data. Arrival times need two free keys from the CTA, one for trains and one for buses. Service
alerts work without a key.

1. Get a Train Tracker key. Fill in the form at
   [transitchicago.com/developers/traintrackerapply](https://www.transitchicago.com/developers/traintrackerapply/).
   The CTA reviews each request and says you should hear back pretty quickly.
2. Get a Bus Tracker key. Make an account at [ctabustracker.com](https://www.ctabustracker.com/) and sign in. Open
   My Account, then follow the link under Developer API to apply.
3. Install Chicago Transit on the watch and open it once.
4. On your phone, open FMC Companion, then Apps, then Chicago Transit, then Settings. Paste the keys into
   Train Tracker key and Bus Tracker key, add your stops, and tap Save.
5. Open Chicago Transit on the watch. When FMC Companion asks, allow `lapi.transitchicago.com` (trains),
   `www.ctabustracker.com` (buses) and `www.transitchicago.com` (alerts).

Keep the phone near the watch, with FMC Companion running and connected to it: the watch gets every arrival time
through the phone. "Near you" uses the watch's own GPS, so it needs no location permission on the phone.

## What the watch tells you

- No phone: the watch can't reach FMC Companion. Open it on your phone and keep the phone close.
- Allow it on your phone: FMC Companion is waiting for you to allow one of the three addresses above.
- Turned off on your phone: an address was turned down. Allow it again on Chicago Transit's page in FMC Companion.
- No key yet: that key isn't in Settings. Add it (step 4).
- The key was refused: the CTA didn't accept the key. Paste it again in Settings, copied exactly as the CTA gave it.
- Daily limit reached: the key used up its requests for the day. It works again the next day.
- Can't load: the CTA didn't answer. The watch tries again by itself.
- Update FMC Companion: the phone didn't give the app its settings. Update FMC Companion, then open the app again.
- Finding you: the GPS is still looking. It finds you faster outdoors.
- No stops close by: no L station or bus stop is within a short walk.
- Nothing soon: no train or bus is expected at that stop in the next half hour.

## Privacy

- Your keys stay on your phone. The phone adds them to each request, and they never go to the watch. An FMC
  Companion without key storage (`fmc.setSecret`) can't do that: with one, the keys go to the watch over Bluetooth
  until you update it and open Settings again.
- Your saved stops go to the watch over Bluetooth, where someone nearby could read them.
- The app reads your position on the watch and never sends it anywhere. To get arrivals, the watch sends the phone
  the numbers of the stops closest to you, and those numbers do go over Bluetooth. The GPS is on only while the app
  is open.

Data provided by Chicago Transit Authority.

## Requirements

- A free Train Tracker key for trains and a free Bus Tracker key for buses (Setup, steps 1 and 2).
- A phone with FMC Companion (iOS or Android,
  [github.com/fmctools/companion](https://github.com/fmctools/companion)), paired with the watch and near it. Any
  version with app settings pages works; one with key storage (`fmc.setSecret`) keeps the keys on the phone.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-19 or later, for GPS).
