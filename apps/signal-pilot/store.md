Signal Pilot shows the Signal notifications that are on the phone right now: who wrote, the message and how long ago,
newest first. The crown scrolls the list and a tap on a row asks the phone again.

It reads the notifications in the phone's notification shade through FMC Companion while the app (or its page, or its
widget) is shown — not a message history: once a message is read or dismissed on the phone, it leaves the list.

Long-press **Signal Pilot** in Apps and choose **Add page** to keep the list a swipe away from the watch face, or
**Add widget** for a card with the count: `2 new`, `No new messages`.

Only Android: iOS doesn't let an app read another app's notifications.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware) (2026-11-15 or later for the widget and the page).
- [FMC Companion](https://github.com/fmctools/companion) on an Android phone, with notification access on.
- Allow **Notifications** for Signal Pilot in FMC Companion: the Apps tab, Signal Pilot. Until you do, the watch says
  "Allow Notifications".
- Turn on **Show text on the watch** for Signal Pilot there too; otherwise the phone sends only that a Signal
  notification exists and the watch shows "Text hidden on the phone". Signal's own notification settings must show
  message content as well.
