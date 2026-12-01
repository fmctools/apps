Islamic prayer times, worked out on the watch itself: no phone, no internet. Find your location once with the
watch's GPS and the app computes Fajr, sunrise, Dhuhr, Asr, Maghrib and Isha for every day from the sun's position.

- **Main screen**: the next prayer with a big dot-matrix countdown (`1:12`), then the day's six times: the ones that
  have passed dimmed, the next one highlighted. After Isha it shows tomorrow's times, counting down to Fajr. Below:
  the Hijri date and the date.
- **Settings**: turn the crown or tap the main screen. The calculation **method** (Egyptian by default, Muslim World
  League, Umm al-Qura, ISNA, Karachi), the **Asr** school (Shafi'i or Hanafi), the **high-latitude** rule for places
  where twilight lasts all night in summer (angle-based, a seventh of the night, or the middle of the night), the
  **Hijri** date moved by up to two days to match your local sighting, a ± minute adjustment for each time, and
  **Locate again** when you travel. Tap the title or turn the crown back to return.
- **First start**: tap **Locate** outdoors. The app waits for a fix with at least four satellites (it shows how many
  it sees; **Cancel** stops it), keeps your position rounded to 0.1° (about 10 km) and turns the GPS off.

It can also live next to the watch face: long-press **Prayer Times** in Apps and choose **Add page** for the next
prayer, the countdown and the day's remaining times one swipe from the face, or **Add widget** for a card with the
next prayer and the two after it (for example `Asr 15:26`, then `Maghrib 17:57` and `Isha 19:14`).

While the app or its page is on screen, the watch gives one short buzz when a prayer time comes. **There is no
prayer-time alert otherwise:** a watch app can't wake itself up, so the times show when you open the app or its page.
The widget card is brought up to date whenever the app or its page runs.

The times follow the method of PrayTimes.org and Aladhan; tested against Aladhan for ten cities over the year, they
agree to the minute (Asr within a minute; two in London and Oslo). Local mosques and printed timetables may add a few minutes
of caution: use the per-prayer adjustment for that. The Hijri date is the tabular (arithmetic) calendar.

Your location stays on the watch: it is stored rounded and never sent anywhere. Like during a workout, the watch's own
firmware keeps track points of its own while the GPS has a fix.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware) **from 2026-11-19 or later** for the GPS (an
  older App Loader says "GPS unavailable"). The page and the widget need the App Loader from 2026-11-15 or later.
- The watch's time zone, which it gets when it syncs with the Nothing X app on your phone. Until then the app asks
  you to set it.
- Open it from the **Apps** row at the end of the watch's app list (list style, not the waterfall).
