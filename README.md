# oxygenmove

A simple, intuitive Air Mouse app that lets you control your PC with your hand.

No screenshots for now as i can't get the emulator to work :/

It uses the gyroscope on the CMF Watch 3 Pro over Bluetooth with 120Hz polling for smooth cursor movement.

## Features

- **Cursor Movement:** Move the cursor by swooping your hand (may require sensitivity tuning in settings).
- **Scrolling:** Use the watch crown to scroll.
- **Mouse Clicks:** Left, right, and middle click support.
- **Status Icons:** At-a-glance connection states.
- **Pause Toggle:** Temporarily pause input without disconnecting.
- **Gestures:** Basic gesture support (kinda).

## Status Icons Guide

- **Green:** Active / Connected
- **Red:** Inactive / Disconnected
- **Yellow:** Paused

You can leave the app running on your watch and come back to it without it breaking. When you're done, close the Python script first, then turn Bluetooth back on for your phone.

## Requirements

- [Patched firmware](/firmware) *(tested on: `1.0.1.77-wp3.2`)* and the [App Loader](/firmware) *(tested on: `2026-12-19-d9dd88d`)* for the CMF Watch 3 Pro.
- **The receiver Python script** running on your Windows PC (uses a simple CLI—no pairing dialog required).
- **Bluetooth** turned **off** on your phone and **on** on your PC receiver.

## License

This project is licensed under the [GNU General Public License v3.0](LICENSE).

## Credits

**[fmc-reader](https://github.com/lavafrai/fmc-reader)**: For the file structure.

**[The FMC-CMF modding community](https://fmc.tools/community)**: For letting this app exist.
