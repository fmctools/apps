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

1. Set up a web address that alerts your contact when it gets a POST request, such as a Home Assistant webhook. It
   must start with `https://`. The body it gets is `{"event":"fall"}`, then `{"event":"ok"}` if you tap after the
   alert went out, or `{"event":"test"}`. Nothing else about you is sent.
2. In FMC Companion, open Watch, then Apps, then Fall alert. Enter the address under Alert address and turn on Allow
   requests.
3. If the service needs a token, tap Headers under the address and add it there. It stays on your phone.
4. Open Fall alert on the watch and tap **Test**. If your phone asks whether Fall alert may send notifications, allow
   it: after a fall the phone shows one too. The watch says **Test sent** when the service answered.

## Settings

- **Alert address** (`alert.url`, https address, up to 255 characters): the web address that alerts your contact,
  starting with https://.

## What the watch says

- **Set up on phone**: no address is saved on the phone.
- **Address needs https://** or **Address too long**: the saved address can't be used; the limit is 255 characters.
- **Allow on phone**: FMC Companion is asking you to allow requests to the address. Test keeps trying until you do.
- **Denied on phone**: requests to the address are turned off on the app's page in FMC Companion.
- **No phone link** or **Phone offline**: the phone is out of reach, FMC Companion isn't running, or the phone has no
  network or the service didn't answer in time. A fall is sent again, waiting longer each time, until the service
  answers.
- **Service error** or **Phone refused**: the service answered with an error, or the phone couldn't send the request.

## Requirements

The [patched firmware](/firmware) and an [App Loader](/firmware) with motion sensors, and
[FMC Companion](https://github.com/fmctools/companion) on your phone.
