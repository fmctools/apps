Up to eight cards on your wrist, each with its title and its code on a white screen: a QR code, a Code 128 barcode or
a PDF417 code, whichever the scanner reads. Scroll up and down, or turn the crown, to go from card to card. The screen
stays on for a minute while a card is open.

## Adding a card

Cards come from your phone, never typed on the watch. In FMC Companion, open Wallet in the Apps tab, then Settings, and
tap Add a card. Give it a title, choose the type of its code, and type or paste what the code holds. Tap a card in the
list to change or remove it, or drag it by its handle to another place.

Wallet gets the cards by itself when you open it on the watch, and keeps its copy, so they work without the phone. With
no cards yet, it asks the phone every few seconds. If it can't read a card, a page after the others says which one and
why.

A link adds a card too, from a tap or the camera on a QR code:

```
fmc://set?app=wallet&key=card1&value=qr|Gym|0123456789
```

- `key` is the card's place, `card1` to `card8`.
- `value` is the code's format (`qr`, `code128` or `pdf417`), the title and what the code holds, split by `|`.
  Up to 400 characters for the code. In a link a space is written `%20`, `&` `%26` and `#` `%23`.

What the code holds crosses the Bluetooth link at every sync, and anyone nearby with the right tools could read it
then. Leave out what you would not show a stranger.

The more a code holds, the smaller its bars: a long PDF417 or Code 128 may be too fine for some scanners. Code 128 on
the watch takes up to 35 letters or 68 digits.

## Requirements

The [patched firmware](/firmware), the [App Loader](/firmware) and FMC Companion on your phone.
