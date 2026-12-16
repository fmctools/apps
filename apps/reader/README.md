# FMC Reader

An offline reader for CMF Watch Pro 2. Send a book, your lecture notes, or a shopping list to your watch and leave your phone behind.

<p>
  <img src="shots/01-library.png" width="24%" alt="Document library showing reading progress">
  <img src="shots/02-markdown.png" width="24%" alt="Travel guide with Markdown formatting">
  <img src="shots/03-search.png" width="24%" alt="Search result highlighted in the text">
  <img src="shots/04-checklist.png" width="24%" alt="Packing list with two items checked off">
</p>

## Features

- Read plain text and Markdown. Turn the crown or swipe to scroll.
- Follow links to headings and other documents. Check off tasks on your watch.
- Search with the on-screen keyboard.
- Adjust the font size and add bookmarks. Reader remembers where you left off in each document.

## Send a document

1. Open **reader** on your watch and keep the library on screen.
2. Connect from the [Android app](https://github.com/lavafrai/fmc-reader/releases) or [reader.fmc.lavafrai.id](https://reader.fmc.lavafrai.id) in a browser with Web Bluetooth.
3. Check that the six-digit codes match, then approve the connection on your watch.
4. Create a document or open a file and save it to your watch.

The connected device can access your entire library. Reader stores documents on the watch without additional encryption.

## Build

Run `make build APP=reader` from the repository root. The English build with keyboard vibration is saved to `target/reader.wp2app`.

[Source code](https://github.com/lavafrai/fmc-reader)
[GPLv3 license](LICENSE.txt)
