Shows the phone's charge on the watch: the percent, a ring, and the line Charging, Not charging, or Full. While the screen is open, the watch asks the phone every 5 seconds, so you can watch charging from your wrist.

The SDK does not report the watch or phone language. The screen has two languages, Russian and English, and opens in Russian. Tap the screen to switch to English, and tap again to return to Russian. The choice is saved.

The watch cannot read the phone battery itself. FMC Companion on the phone answers (`phone.battery`). Without Companion, the screen keeps the last saved value or shows Waiting for phone.

Long-press the app row in Apps: **Add widget** puts a card to the left of the watch face with the percent and status; **Add page** puts the same screen next to the watch face. The card updates only while the app or the page is running: the phone does not send the charge to a closed app.

## Requirements

- A phone with **FMC Companion** (iOS or Android), alongside Nothing X.
- The [patched firmware](/firmware) with the channel key (from 2026-11-13) and the [App Loader](/firmware) (from 2026-11-15 for the widget and the page).
