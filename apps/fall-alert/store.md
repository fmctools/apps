While this app is open, it watches the watch's motion sensor for a hard fall: a moment of falling, a hard
impact, then lying still in a new position. When it sees one, the watch buzzes and asks **Are you OK?** for 30
seconds. Tap the screen or press the crown to say you are fine. If the screen was dark, the first press only
wakes it; press again to answer. If nobody answers, FMC Companion on your phone sends
a request to a web address you chose, such as a Home Assistant webhook, and the service behind that address alerts
the people you set up there.

**This is a helper, not a medical device or an emergency service.** It does not call emergency services. It can
miss falls and it can ask when you did not fall. It only watches while the app is open on the watch; leaving the
app, a call, or a notification on the watch pauses it. The alert needs your phone nearby, linked to the watch,
with FMC Companion running and a network connection. iPhone may not wake FMC Companion in time while it is in the
background. Do not rely on it as your only way to get help.

What counts as a hard fall: a fall where your wrist drops freely, hits something hard, and then stays still for a
few seconds. A slow slide to the floor, a soft landing, or getting right back up is not detected. A watch that is
not on your wrist and drops off a table can look like a fall; tap to cancel.

**Test** runs the same steps with a 10 second countdown and sends a test request, so you can check the whole path
before you need it.

## Setup

1. Make a web address that alerts your contact when it gets a POST request. The body is `{"event":"fall"}`,
   `{"event":"ok"}` when you tap after the alert went out, or `{"event":"test"}`. Nothing else about you is sent.
   It must be `https://`.
2. Save the address on your phone for this app under the key `alert.url`.
3. If the service needs a token, add it in FMC Companion on this app's page, under the address, as a header. It stays
   on your phone.
4. Open the app and tap **Test**. Allow the request in FMC Companion when your phone asks.

## Requirements

The [patched firmware](/firmware) and an [App Loader](/firmware) with motion sensors, and
[FMC Companion](https://github.com/fmctools/companion) on your phone.
