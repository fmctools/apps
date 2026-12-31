Category: Games
Companion: FMC Companion

Follow one NFL team on the wrist. Before a game the watch shows who they play, the day and kickoff time in the
watch's own 12 or 24-hour clock, a countdown and the season record; the ring round the edge fills over the last week
before kickoff.

During the game it shows the score, the quarter and the clock, updated every 20 seconds while the screen is on, and
the ring follows the game time played. When your team scores the watch buzzes (three long for a touchdown, two for a
field goal, one for anything else) and the top line says what it was. After the game: the final score, won or lost,
the record and the next game's day.

Long-press **Game Day** in Apps and choose **Add page** to keep it one swipe from the watch face, or **Add widget**
for a card with the score or the next game. Pick the team on the app's settings page in FMC Companion; it starts on
Chicago.

The watch asks the phone only while the app or its page is on screen, so the score is live while you look at it and
the widget card shows the last one it saw. Game data comes from ESPN's public NFL feed; nothing about you goes over
Bluetooth, only the team's number.

## Requirements

- A phone with **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion)),
  paired with the watch. The first time, the watch says "Allow on your phone": in the companion's Apps tab, allow
  Game Day to reach `http:sports.core.api.espn.com`.
- The [patched firmware](/firmware) with the channel key and the [App Loader](/firmware) (2026-11-15 or later for the
  page and the widget).
