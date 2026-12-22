Arrivals for Chicago's L trains and buses on your watch, in minutes.

Save up to six stops: L stations, single platforms or bus stops. Each one gets a row with its next arrivals, such as
"Due, 4, 9 min". Tap a row to see where each train or bus is headed.

Give a stop your walk time and its row counts down to when you should head out ("Leave in 3 min"). The watch buzzes
once for each train or bus when it's time to go.

Near me uses the watch's GPS to find the two closest L stations and the closest bus stops, with their arrivals. You
can save any of them from the watch.

The alerts screen shows the status of the lines and routes you ride, such as "Normal Service" or "Minor Delays", with
the alert's headline when there is one. The watch buzzes if a route runs into delays while the app is open.

To keep it one swipe from the watch face, long-press Chicago Transit in Apps and choose Add page.

## Setup

Arrival times come from the CTA's free Train Tracker and Bus Tracker APIs. Each one needs its own key.

1. Ask for the keys. Train Tracker: transitchicago.com/developers/traintrackerapply. Bus Tracker: sign in at
   ctabustracker.com, open My Account, then Developer API.
2. In FMC Companion, open Apps, then Chicago Transit, then Settings. Paste the keys there and add your stops.
3. When FMC Companion asks, allow `lapi.transitchicago.com` (trains), `www.ctabustracker.com` (buses) and
   `www.transitchicago.com` (alerts).

Alerts work without a key.

## Privacy

- Your keys stay on your phone. The phone adds them to each request, and they never go to the watch.
- Your saved stops go to the watch over Bluetooth, where someone nearby could read them.
- Near me reads your position on the watch and never sends it anywhere. To get arrivals, the watch sends the phone
  the numbers of the stops closest to you, and those numbers do go over Bluetooth. That only happens while Near me
  is open.

This app isn't made by or affiliated with the Chicago Transit Authority. Data provided by Chicago Transit Authority.

## Requirements

- A free Train Tracker key, a free Bus Tracker key, or both.
- A phone with an up-to-date FMC Companion (iOS or Android,
  [github.com/fmctools/companion](https://github.com/fmctools/companion)), paired with the watch. It needs the
  version that can add a key to a request's address (header names that start with `?`).
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-19 or later, for GPS).
