# Glitch for the CMF Watch Pro 2

One app, nine games, for the round 466x466 screen: **Dino Runner** (the Chrome T-Rex), **Snake**, **Spin the Bottle**,
**Dice**, **2048**, **Tic Tac Toe**, **Flappy Duck**, **Chess** (two players), **Sudoku** (6x6). Monochrome dot-matrix look with red accents. Haptic clicks only, no audio.
Per-game high scores live in the app's 4 KB storage. Built on the FMC apps SDK (`cmf-wp2-app`, `cmf-wp2-ui`), `no_std`,
no floats, no heap.

Controls: tap a game in the list. Dino: tap = jump, crown = duck (in the air: drop faster). Snake: tap left/right half
or turn the crown. Bottle, Dice: tap or turn the crown. 2048: swipe, or crown for up/down. Tic Tac Toe: two players, tap a cell (X then O). Flappy Duck: tap. Chess: tap a piece, tap a lit square (full rules incl. promotion picker and draws). Sudoku: tap a cell to step its digit, crown steps back. The list scrolls with the crown. Crown press or right
swipe: back to the list, and from the list leave the app (needs loader ABI 1.3; on an older loader the press leaves the
app from any screen).

Layout: `src/gfx.rs` is the shared drawing core (dots, 1-bit sprites, dot-matrix numbers, RNG, the `Game` trait). Every
game uses it. `src/app.rs` is the hub. `src/{dino,snake,bottle,dice,g2048,ttt,flappy,chess,sudoku}.rs` are the games.
`tools/extract_sprites.py` regenerates `src/sprites.rs` from Chromium's sprite sheet.

Size: the device image is about 56 KB of the 128 KiB limit (the package about 57 KB).

Licence: app code MIT (`LICENSE`). The T-Rex, cactus, pterodactyl, cloud and ground bitmaps in `src/sprites.rs` and the
game constants ported in `src/dino.rs` are from Chromium's offline game, BSD-3-Clause, see `NOTICE-CHROMIUM`. Credit:
(c) The Chromium Authors. The art of the other five games is original.

`shots/` are frames from the SDK simulator (the clock at the top is the simulator's own chrome, not the app).

Naming: the crate and folder are `glitch` (the store requires crate = folder). The store build names the on-watch package
after the crate (`glitch`); the sideload package in the zip is packed with the display name "Glitch"
(`wp2apps pack --name Glitch`). The old `game-hub` app is a separate slot: remove it on the watch (long-press > Delete).
