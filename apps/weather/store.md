The weather where your phone is, in three pages you turn with the crown or a swipe:

- **Now**: the place, the temperature, the condition, today's high and low, wind and humidity.
- **Hours**: the next 12 hours with the temperature and, when it is likely, the chance of rain or snow.
- **Days**: the week ahead, each day with its low, its high and a bar that shows where they sit in the week.

Long-press **Weather** in Apps and choose **Add page** to keep the Now screen one swipe from the watch face, or
**Add widget** for a card by the hour: now and the next three hours, each with its icon (a moon at night) and
temperature. On patched firmware from before stub 10 the card shows the temperature, the condition and today's high
and low in text instead. The app brings the card up to date while it runs.

The watch asks the phone when you open the app and every 15 minutes while it's shown, and keeps the last answer, so
it opens at once without the phone and says how old the weather is.

Temperatures are in °C. To show °F, scroll to the end of the Days page and tap **Units**; tap it again for °C. The
watch keeps the choice, and the card by the hour follows it too.

Hours show as 24-hour (09, 13). For 12-hour (9 AM, 1 PM), open Weather's settings in FMC Companion and pick
12-hour.

The first time, the watch says "Allow Weather in FMC Companion on your phone": open FMC Companion, Apps, Weather, and
allow it (the phone then asks for your location). To name the place, the watch asks the phone for its position,
rounded to about 10 km; it keeps only the place's name and the weather. If the phone has no location yet, the watch
says to open FMC Companion on your phone.

## Requirements

- A phone with **FMC Companion** (iOS or Android), paired with the watch. The hours need FMC Companion from
  2026-11-20 or later; with an older one the Hours page asks you to update it and the rest works.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-15 or later for the page and the widget). The card by the hour needs the patched firmware's stub 10 and
  the App Loader that comes with it.
