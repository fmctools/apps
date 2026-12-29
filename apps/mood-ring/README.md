# Mood Ring

A watch face that shows two things: how wound up or settled your body is, and the mood you pick.

- **Ring:** heart rate against a resting rate the app learns, read only after the wrist has been still for 90 seconds,
  so walking doesn't count. The ring runs blue (settled), green, amber, red (wound up), with one word under the mood:
  Settled, Steady, Lifted or Wound up.
- **Mood:** tap the middle and pick Calm, Cozy, Focus, Invigorate, Joyful, Loving, Refreshed or Wellness from a stock
  list. The pick shows for four hours.
- **Sensors:** heart rate and the accelerometer run in spells, about two and a half minutes in every ten and on a tap,
  so the watch can still sleep deeply.
- **Storage:** 21 bytes in the app's `save` blob: resting rate, seconds learned, last level and its minute, last mood
  and its minute. No heart rate is logged or stored.
- **Clock:** the watch's 12 or 24-hour setting (`Api::hour_format`). With AOD on, only the time stays lit, in grey.

## Watch face or page

`app_features!(FACE | PAGE)`. On the Watch Pro 2 it is a watch face (long press in Apps, then **Watch face**). On the
Watch 3 Pro the App Loader has no **Watch face** row yet, so it runs as a page next to the face (long press, then
**Add page**). A Watch 3 Pro page restarts each time it comes back on screen, so the last level and mood are saved and
restored at start.

## Layout

- `src/body.rs`: resting rate, motion filter, level 0 to 100, ring color and words. Pure, host tested.
- `src/model.rs`: the eight moods and their colors, the saved state, the sensor spell timing, the clock text.
- `src/view.rs`: the face (glow arcs, time, date, mood, word) and the mood picker, built from `cmf-look`. The tests
  check every batch against the loader's checker.
- `src/main.rs`: the event loop.

## Not tested yet

The always-on screen, a real walk (the emulator's accelerometer never moves) and a physical watch. The face was run in
the Watch 3 Pro emulator as a page, with heart rate set through the debugger.
