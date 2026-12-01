A speedometer and trip computer on the watch's own GPS. Open it outdoors, wait a moment for the satellites, and go:

- **Speed screen**: your speed in big dot-matrix digits, the GPS status, the trip distance and moving time, and the average
  (while moving) and top speed. Before the first fix it says **Waiting for GPS** with the number of satellites in
  use; if the fix drops it says **GPS signal lost** and the speed shows `--`.
- **Details**: turn the crown or tap the speed screen. Altitude, ascent, elapsed time, moving time, average and top
  speed. **Units** switches between km and miles; **Reset** starts a new trip after you confirm. Turn the crown back
  or tap the title to return.

It can also live next to the watch face: long-press **Trip Computer** in Apps and choose **Add page** for the compact
speed screen one swipe from the face, or **Add widget** for a card with the trip distance, moving time, average and
top speed.

The watch's GPS gives positions only, so the speed is worked out from successive fixes and smoothed over a few
seconds. Readings without a proper fix, sudden jumps (over 300 km/h) and the drift of a receiver standing still
are left out, and nothing counts while the app is closed or the page is swiped away: the GPS is off then. The trip
records while the app is open, also with the screen dark. The receiver costs battery while it runs.

The trip totals and the unit are kept on the watch. The app stores no positions and sends nothing anywhere. Like
during a workout, the watch's own firmware keeps track points of its own while the GPS has a fix.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware) **from 2026-11-19 or later** for the GPS (an
  older App Loader shows "GPS unavailable"). The page and the widget need the App Loader from 2026-11-15 or later.
- Open it from the **Apps** row at the end of the watch's app list (list style, not the waterfall).
