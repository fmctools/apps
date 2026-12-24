# Fall alert: how it works and how to set up the phone side

A helper, not a medical or emergency device. Read "Limits" before relying on it.

## On the watch

The app asks the App Loader for the accelerometer (`Api::accelerometer`, 25 samples a second) and runs the
detector in `src/detect.rs` over every sample: a free fall (under 0.6 g for at least 120 ms), an impact of 2.5 g or
more within 1 s, then 2 s of lying still (within 0.3 g of 1 g, no axis drifting more than 0.4 g) after a 1 s settle,
in a position at least 40 degrees away from the last calm one before the fall. `src/detect.rs`'s tests run fake
sensor streams: falls forward, sideways, from a ladder, lying and breathing; and sitting down hard, a sofa, clapping,
a jump, jumping jacks, running, a stumble caught on a railing, lying down in bed, a watch dropped on or put down on a
table. Thresholds come from those streams, not from recordings of real falls.

After a fall: the motor buzzes hard every second, the screen stays on and asks **Are you OK?** with a 30 s
countdown. A tap anywhere, or the crown, answers it. With no answer, the phone gets the alert (below). After that,
**I'm OK** sends the all-clear.

## On the phone

FMC Companion does the request; this app adds no phone code.

| Step | Request (`crates/companion-rpc`) |
|---|---|
| App start | `storage.get alert.url`, then `caps` (is `http.request` allowed?) |
| Nobody answered | `http.request POST <alert.url>` with `{"event":"fall"}`, again every 3-20 s until a 2xx, then `notify` ("Fall alert") on the phone itself |
| I'm OK after that | `POST` `{"event":"ok"}` |
| Test | `POST` `{"event":"test"}` after a 10 s countdown |

Nothing personal goes over Bluetooth: the body is one of those three, and the address. A token the service needs is a
header set on the app's page in FMC Companion (`http:<host>`, Headers): it stays on the phone.

**Setting `alert.url`.** The watch types nothing. FMC Companion has no screen to edit an app's storage yet: the
`fmc://set?app=fall-alert&key=alert.url&value=https://...` link from the companion branch `app-setting-link`
(a prototype, not merged) does it. Until something like it ships, the address can't be set on a stock FMC Companion.

### Example: Home Assistant

A webhook automation receives the request and alerts the contact. With the Home Assistant app on the contact's
iPhone, a critical notification sounds even on silent or Do Not Disturb (the Home Assistant app has Apple's
critical-alert permission; the contact allows it once).

```yaml
alias: Fall alert from the watch
triggers:
  - trigger: webhook
    webhook_id: fall-alert-REPLACE-WITH-A-LONG-RANDOM-ID
    allowed_methods: [POST]
    local_only: false   # the phone may be on cellular
actions:
  - choose:
      - conditions: "{{ trigger.json.event == 'fall' }}"
        sequence:
          - action: notify.mobile_app_CONTACTS_PHONE
            data:
              title: Fall alert
              message: The watch saw a hard fall and nobody answered.
              data:
                push:
                  sound: { name: default, critical: 1, volume: 1.0 }
      - conditions: "{{ trigger.json.event == 'ok' }}"
        sequence:
          - action: notify.mobile_app_CONTACTS_PHONE
            data: { title: Fall alert, message: They answered on the watch. They are OK. }
      - conditions: "{{ trigger.json.event == 'test' }}"
        sequence:
          - action: notify.mobile_app_CONTACTS_PHONE
            data: { title: Fall alert, message: This is a test. }
```

`alert.url` is then `https://<your Home Assistant>/api/webhook/fall-alert-...`. Home Assistant answers 200 to a
webhook id it doesn't know and to an outside request for a local-only webhook, so the watch's "Alert sent" only
means the service answered: run **Test** and check that the contact's phone rings. The webhook id is the only secret,
and it crosses Bluetooth in the request: make it long and random, and change it if the watch is lost.

Other services work the same way if they take a POST: an SMS or voice-call API (Twilio and the like, token as a
header), ntfy, Pushover. iOS itself can't send an SMS or place a call without a person tapping, so the phone can only
ask a service to do it.

## Limits

- **Only while the app is open.** The loader gives motion to the app in the foreground only; leaving the app, a
  call or a notification over it (`PAUSE`) stops it. The screen may go dark: the app keeps running in the emulator
  (light sleep); whether it keeps getting samples in the watch's deep sleep is not tested on a real watch.
- **A dark screen stays dark.** No `Api` call lights a panel that has gone dark (`keep_screen_on` only holds one that
  is lit). After a fall with the screen off the motor buzzes, but the question is not shown, and the stock eats the
  first tap or crown press to wake the screen: it takes a second one to answer. Seen in both emulators.
- **The phone.** It must be in Bluetooth range with FMC Companion running and a network. On iPhone, FMC Companion
  runs in the background only when Bluetooth wakes it (about 10 s per wake); whether the watch's message wakes it
  is not yet verified on a real iPhone. The watch keeps resending the fall until the service answers 2xx.
- **25 samples a second.** That is what the stock runs the accelerometer at. A real impact lasts tens of
  milliseconds, so the sensor's own filter and the low rate show it smaller than it was; whether 2.5 g is reached
  on a real watch in a real fall is not measured. Recordings from a real watch (`motion()` batches, thrown onto a
  mattress, a dummy fall) should set `IMPACT_MG` before anyone relies on this. The emulator only takes up to 2 g per
  axis (its `a` input ignores larger values), so it tests the app's path, not the threshold.
- **Detection.** Tuned on synthetic streams, not real falls. Misses: falls without a free fall (sliding down,
  collapsing slowly), soft landings, getting up within about 3 s. False questions: a watch dropped from a height that
  lands in another position.
- **Battery**: the accelerometer runs anyway (the watch counts steps with it); the app's work is small. Holding the
  screen on during the question costs display power for 30 s.
