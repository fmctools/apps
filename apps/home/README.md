# Home

The iPhone's Home (HomeKit) on the watch, from [FMC Companion](https://github.com/fmctools/companion)'s
`home.rooms`, `home.controls`, `home.scenes`, `home.set` and `home.scene`
([miniapp-rpc.md](https://github.com/fmctools/companion/blob/main/docs/miniapp-rpc.md), "0xB0–0xB4 Home (HomeKit)"), through
[`crates/companion-rpc`](../../crates/companion-rpc). LVGL, stock look; a menu app.

| File | |
|---|---|
| `src/model.rs` | no `Api`: the three read calls, the one write in flight, notices, the cache blob, texts |
| `src/screen.rs` | rooms, a room, scenes, a level, the confirm and the toast, host-tested batch by batch against the loader's checker |
| `src/main.rs` | the device loop: events, the crown, the buzz, storage |

What it does:

- Screens: the rooms ("Scenes" first, then each room with how many lights, switches, outlets and fans are on), a
  room (a row per control, a switch on the right for lights, switches, outlets, fans and blinds), the scenes, a
  level (brightness, speed, position or a thermostat's target), and the confirm for a secure control or scene.
  BUTTON goes one back.
- Reads: rooms and scenes at start, on `RESUME`, every 10 s while the phone is live (FMC Companion on its screen) and
  every 60 s while it isn't; the open room every 5 s / 30 s, and every 5 s for 2 minutes after `OPEN_PHONE`. No
  answer: back-off from 3 s, the cache on screen.
- Writes: one at a time, sent once. `Call` would send a request again after 3 s without an answer; a write never
  asks it again once it has left the watch. No answer in 12 s or `UNKNOWN`: "Home didn't answer. Check before you
  try again". `OPEN_PHONE`: "Tap the notification on your phone to finish". `send` = -11 (outbox full) sends it
  again 300 ms later (it never left); any other error ends it with "Phone not reachable. Nothing was sent". The
  crown's level is sent once it rests 600 ms; a level set while a write is on its way goes after the answer.
- Secure controls (lock, garage door, door, window) and secure scenes go through the confirm and are sent with
  `confirm` 1; the phone then asks for the `home.secure` cap the first time.
- Values come back from the phone after every write (`home.set` answers the control as it is now), and the room is
  asked again 1.5 s later.
- Names the phone hides (head bit 2, the default) show as "Room 1", "Light 2", "Scene 3".
- The watch fonts have no degree sign: temperatures are plain numbers in text, and the thermostat screen draws a
  ring after the number.
- The cache (`H1` blob, about 3.5 KB at most): rooms, scenes and the last open room's controls.

Run in the emulator against a fake phone with made-up rooms and accessories (`shots/`); not yet on a real watch
and iPhone.
