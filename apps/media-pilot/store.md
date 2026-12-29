Media Pilot controls whatever is playing on an Android phone — Spotify, YouTube or another player — from the watch:
previous, play/pause and next, with the track's title, the artist, the player's name and a progress ring round the
play button.

Long-press **Media Pilot** in Apps and choose **Add page** to keep the remote a swipe away from the watch face, or
**Add widget** for a card left of the watch face with the playback state and the player's name
("Playing - Spotify"), and the track (title and artist). The widget
keeps the last track while the app is closed; tap it to open the remote.

The first time, allow **Media** for Media Pilot in FMC Companion on the phone: the Apps tab, Media Pilot. Until you
do, the watch says "Allow Media".

The watch asks the phone what is playing at the start, after every tap and once a second while shown. Every tap
buzzes.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware) (2026-11-15 or later for the widget and the page).
- [FMC Companion](https://github.com/fmctools/companion) on an Android phone. iOS doesn't let an app read or drive
  another app's player, so the media methods answer `UNAVAILABLE` there.
- Volume is not offered: FMC Companion has no volume control for apps yet. Change it on the phone or with the phone's
  buttons.
