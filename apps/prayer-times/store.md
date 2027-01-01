Islamic prayer times, worked out on the watch itself. The location comes from your phone through FMC Companion and
is refreshed about once a day; from it the app computes Fajr, sunrise, Dhuhr, Asr, Maghrib and Isha for every day from
the sun's position, so the times keep working without the phone nearby.
Times are written the way the watch's clock is set, 12 or 24 hours.

- **Main screen**: the next prayer with a big dot-matrix countdown (`1:12`), then the day's six times: the ones that
  have passed dimmed, the next one highlighted. After Isha it shows tomorrow's times, counting down to Fajr. Below:
  the Hijri date, the date and your town with the day the phone gave it (`Cairo · 5 Mar`).
- **Settings**: turn the crown or tap the main screen. The calculation **method** (Egyptian by default, Muslim World
  League, Umm al-Qura, ISNA, Karachi), the **Asr** school (Shafi'i or Hanafi), the **high-latitude** rule for places
  where twilight lasts all night in summer (angle-based, a seventh of the night, or the middle of the night), the
  **Hijri** date moved by up to two days to match your local sighting, a ± minute adjustment for each time, the
  **alerts**, the location, its town and when it was updated, and **Update location** to ask the phone now. Tap the title or turn
  the crown back to return.
- **First start**: the app asks FMC Companion for your location. The first time, the phone shows a notification:
  open FMC Companion, **Apps**, **Prayer Times** and allow **location**. The watch says what it is waiting for
  ("Allow on your phone", "Off in Companion", "No phone") and has a **Retry**.

The app asks the phone again when its location is a day old, when you open it or come back to its page. If you have
moved 0.2° (about 20 km) or more, the new location and its town are saved and the times change. When the phone
doesn't answer, the times keep coming from the saved location ("Cairo · no phone").

It can also live next to the watch face: long-press **Prayer Times** in Apps and choose **Add page** for the next
prayer, the countdown and the day's remaining times one swipe from the face, or **Add widget** for a card with the
next prayer and the two after it (for example `Asr 15:26`, then `Maghrib 17:57` and `Isha 19:14`).

**Alerts**: at each prayer time the watch wakes up and shows a notification with the prayer's name; do-not-disturb
keeps it from vibrating. Until then a chip on the watch face runs down to the next prayer; tap it to open the app. Open the
app once to start this, and turn **Alerts** off in its settings if you want neither. On the Watch 3 Pro, or with an older
firmware, there is only one short buzz while the app or its page is on screen. The widget card is brought up to date at
each prayer, and whenever the app or its page runs.

The times follow the method of PrayTimes.org and Aladhan; tested against Aladhan for ten cities over the year, they
agree to the minute (Asr within a minute; two in London and Oslo). Local mosques and printed timetables may add a few minutes
of caution: use the per-prayer adjustment for that. The Hijri date is the tabular (arithmetic) calendar.

Your location: the phone sends it rounded to 0.1° (about 10 km) with the town's name, and both stay on the watch;
the watch sends nothing about you. The name is shown in the watch's Latin letters (Zürich as Zurich); a name written
only in another script (Cyrillic, Arabic, Chinese) isn't shown, and the line says "From phone" instead. Like any FMC
Companion answer, the location travels over Bluetooth readable by devices nearby, which is why it is rounded.

## Requirements

- A phone with **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion)),
  paired with the watch. In its Apps tab, allow **location** for Prayer Times.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-13 or later; 2026-11-15 or later for the page and the widget).
- For the alerts: a Watch Pro 2 with firmware stub 28 or later; the countdown on the watch face needs stub 46 and App
  Loader 8.
- The watch's time zone, which it gets when it syncs with the Nothing X app on your phone. Until then the app asks
  you to set it.
- Open it from the **Apps** row at the end of the watch's app list (list style, not the waterfall).
