Hold the recording button on the watch, speak, and let go. Dictate sends the recording to FMC Companion, transcribes it on your phone by default, and saves the complete note as a Markdown file in your chosen folder while showing the latest transcript on your watch.

## Setup

1. **Install firmware & app:** Install the [patched firmware](/firmware) and [App Loader](/firmware), then install **Dictate** onto your watch.
2. **Connect FMC Companion:** Install [FMC Companion](https://github.com/fmctools/companion) and pair it with your watch.
3. **Enable on-device / system speech recognition (default, no API key needed):**
   - **Android (13+):** Open **FMC Companion → Apps → Dictate**, turn on **Speech transcription**, and grant **Microphone** permission when prompted. Download your language pack in Android **Settings → Languages & input → On-device speech recognition** (or **Google → Settings → Voice → Offline speech recognition**).
   - **iOS:** Open **FMC Companion → Apps → Dictate**, enable **Speech transcription**, and allow **Speech Recognition** when prompted.
4. **Optional hosted speech.** To use a Whisper-compatible service, open **Speech settings**. Enable **Allow cloud transcription** to reveal the provider settings. Enter the HTTPS transcription endpoint, model and API key, then choose the order and save. Leave uploads off for offline use.
5. **Choose a Documents folder:** Open **FMC Companion → Apps → Dictate**, allow **Documents folder**, and tap **Choose folder** to select where `.md` notes are saved. Existing supported text files (`.md`, `.markdown`, `.txt`) in that folder will be accessible to Dictate.

## Features

- **Hold to record:** Speak for up to 60 seconds, then release the button. Use the crown to scroll through the latest transcript (and **Previous part** / **Next part** on long notes).
- **History & note management:** Browse all `.md`, `.markdown`, and `.txt` notes in your selected folder, including files created elsewhere, newest modified first. Swipe or turn the crown to scroll; tap **Previous page** or **Next page** at the bottom to browse 15-note pages.
- **Continue or delete:** Tap any note to read it, choose **Continue**, then hold **Append** to add more speech, or **Delete** to permanently remove its file after confirmation. Tap **New note** on Home to start a separate note.
- **Offline cache:** Folder browsing requires FMC Companion; when offline, the watch retains its recent transcript cache.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware).
- [FMC Companion](https://github.com/fmctools/companion) with `audio.transcribe` and `documents.*` support.
- Android 13+ or iOS with speech recognition enabled or a configured speech provider.
- **Privacy notice:** The watch-to-phone Bluetooth link is readable by nearby devices, so use Dictate for speech you are comfortable sharing.
