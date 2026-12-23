The top 8 stories on the Hacker News front page, on the wrist. Each headline is wrapped to up to three lines, with
its points, comments and age under it in grey. Turn the crown to scroll, tap **Refresh** to ask again now. Tap a
headline to read the whole title with its points, comments and how long ago it was posted; turn the crown there to
step through the stories, tap or go back to return to the list.

Long-press **Tech News** in Apps and choose **Add page** for the top three headlines one swipe from the watch face
(tap it for the next three), or **Add widget** for a card with the top story's points and headline.

The watch asks the phone when you open the app or the page and every 15 minutes while it's shown, and keeps the last
headlines, so it opens at once without the phone and shows when they're from ("Stale" after an hour). Headlines
refresh only while the app or its page is open: the widget card shows the last ones the app or its page got. They
come from the public Hacker News search API at hn.algolia.com. Accents and typographic punctuation are shown as plain
letters, quotes and dashes; characters the watch can't draw (emoji, other scripts) are left out.

Times show as 24-hour (Updated 14:05). For 12-hour (Updated 2:05 PM), open Tech News' settings in FMC
Companion and pick 12-hour.


The first time, the watch says "Allow on phone": open FMC Companion, Apps, Tech News, and allow
`http:hn.algolia.com`. The phone's prompt says the app wants to "read and change data" on that site because the
request's address is too long for the read-only web method, so it goes through the general one (`http.request`); the
app only ever sends a GET and reads the answer. Nothing about you goes over Bluetooth.

## Requirements

- A phone with **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion)),
  paired with the watch. In its Apps tab, allow Tech News to reach `http:hn.algolia.com`.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-13 or later; 2026-11-15 or later for the page and the widget).
