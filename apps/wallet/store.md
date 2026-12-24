Up to eight cards on your wrist, each with its title and its code on a white screen: a QR code, a Code 128 barcode or
a PDF417 code, whichever the scanner reads. Swipe or turn the crown to go from card to card. The screen stays on for a
minute while a card is open.

## Adding a card

Cards come from your phone, never typed on the watch. In FMC Companion, open Wallet in the Apps tab and tap Add Card.
Give it a title, pick QR, Code 128 or PDF417, and type, paste or scan the code with the camera. A preview shows the
card as the watch draws it. From the same list you can edit cards, drag them into order and swipe one away to delete it.

Wallet on the watch picks up the change right away if it is open, and otherwise the next time it opens. The Sync button
on its last page asks again. The watch keeps its copy, so the cards work without the phone.

After each sync the watch's last page says how many cards it has, "Phone not found" when FMC Companion didn't answer,
or which card it couldn't read and why. FMC Companion shows the same on Wallet's page, and offers to fix a card that
was saved in a form the watch can't read.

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

The [patched firmware](/firmware), the [App Loader](/firmware) and FMC Companion on an iPhone, with Wallet's card
list.
