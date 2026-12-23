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

Arrival times come from the CTA's free Train Tracker and Bus Tracker APIs. Each one needs its own key.

1. Ask for the keys. Train Tracker: transitchicago.com/developers/traintrackerapply. Bus Tracker: sign in at
   ctabustracker.com, open My Account, then Developer API.
2. In FMC Companion, open Apps, then Chicago Transit, then Settings. Paste the keys there and add your stops.
3. When FMC Companion asks, allow `lapi.transitchicago.com` (trains), `www.ctabustracker.com` (buses) and
   `www.transitchicago.com` (alerts).

Alerts work without a key.

## Privacy

- Your keys stay on your phone. The phone adds them to each request, and they never go to the watch. An FMC
  Companion from before December 2026 can't do that: with one, the keys go to the watch over Bluetooth until you
  update it and open the settings again.
- Your saved stops go to the watch over Bluetooth, where someone nearby could read them.
- The app reads your position on the watch and never sends it anywhere. To get arrivals, the watch sends the phone
  the numbers of the stops closest to you, and those numbers do go over Bluetooth. The GPS is on only while the app
  is open.

This app isn't made by or affiliated with the Chicago Transit Authority. Data provided by Chicago Transit Authority.

## Requirements

- A free Train Tracker key, a free Bus Tracker key, or both.
- A phone with FMC Companion (iOS or Android,
  [github.com/fmctools/companion](https://github.com/fmctools/companion)), paired with the watch. Any version works.
  One that keeps keys for apps (`fmc.setSecret`) keeps them on the phone.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-19 or later, for GPS).
