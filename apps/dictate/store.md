Hold the round button on the watch, speak, and let go. Dictate sends the recording to FMC Companion, transcribes it with Groq, and saves the complete note as a Markdown file in your chosen folder while showing the latest transcript on your watch.

## Setup

1. **Install firmware & app:** Install the [patched firmware](/firmware) and [App Loader](/firmware), then install **Dictate** onto your watch.
2. **Connect FMC Companion:** Install [FMC Companion](https://github.com/fmctools/companion) (with Dictate Markdown support) and pair it with your watch.
3. **Get a Groq API key:** Create an API key in the [Groq Console](https://console.groq.com). Companion uses Groq's `whisper-large-v3-turbo` model for transcription.
4. **Configure Dictate in Companion:** Open **FMC Companion → Apps → Dictate**:
   - Turn on **Groq transcription** (or allow the `groq` capability when prompted), then tap **Groq API key** and paste your key. Your key stays encrypted on your phone and is sent only to `api.groq.com`; it is never sent to the watch.
   - Under **Storage location**, tap **Choose folder** to select where `.md` notes are saved. If the folder is unavailable or not yet chosen, Companion keeps transcripts as pending exports and lets you retry with **Retry exports**.

## Features

- **Hold to record:** Speak for up to 25 seconds, then release the round button. Use the crown to scroll through the latest transcript (and **Previous part** / **Next part** on long notes).
- **History & note management:** Browse all `.md`, `.markdown`, and `.txt` notes in your selected folder, including files created elsewhere, newest modified first. Swipe or turn the crown to scroll; tap **Previous page** or **Next page** at the bottom to browse 15-note pages.
- **Continue or delete:** Tap any note to read it, then **Continue** to append with **Hold**, or **Delete** to permanently remove its file after confirmation. Tap **New note** on Home to start a separate note.
- **Offline cache:** Folder browsing requires FMC Companion; when offline, the watch retains its recent transcript cache.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware).
- [FMC Companion](https://github.com/fmctools/companion) with Dictate Markdown support.
- A [Groq](https://console.groq.com) API key configured in Companion.
- **Privacy notice:** The watch-to-phone Bluetooth link is readable by nearby devices, so use Dictate for speech you are comfortable sharing.
