Up to eight cards on your wrist, each with its title and its code on a white screen: a QR code, a Code 128 barcode or
a PDF417 code, whichever the scanner reads. Swipe or turn the crown to go from card to card. The screen stays on for a
minute while a card is open.

## Adding a card

Cards come from your phone, never typed on the watch. Each card is a link that FMC Companion opens, from a tap or the
camera on a QR code:

```
fmc://set?app=wallet&key=card1&value=qr|Gym|0123456789
```

- `key` is the card's place, `card1` to `card8`.
- `value` is the code's format (`qr`, `code128` or `pdf417`), the title and what the code holds, split by `|`.
  Up to 400 characters for the code. In a link a space is written `%20`, `&` `%26` and `#` `%23`.
- To take a card off, set its place to `delete`.

Then open Wallet on the watch, swipe to the last page and tap Sync. The watch keeps its copy, so the cards work
without the phone.

What the code holds crosses the Bluetooth link once per sync, and anyone nearby with the right tools could read it
then. Sync only when you change your cards, and leave out what you would not show a stranger.

The more a code holds, the smaller its bars: a long PDF417 or Code 128 may be too fine for some scanners.

## Requirements

The [patched firmware](/firmware), the [App Loader](/firmware) and FMC Companion on an iPhone, with links to apps'
settings (`fmc://set`).
