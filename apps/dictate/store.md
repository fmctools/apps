Hold the round button on the watch, speak, and let go. Dictate sends the recording to FMC Companion, transcribes it using your phone's speech recognizer by default (with optional Groq fallback), and saves the complete note as a Markdown file in your chosen folder while showing the latest transcript on your watch.

## Setup

1. **Install firmware & app:** Install the [patched firmware](/firmware) and [App Loader](/firmware), then install **Dictate** onto your watch.
2. **Connect FMC Companion:** Install [FMC Companion](https://github.com/fmctools/companion) and pair it with your watch.
3. **Enable on-device / system speech recognition (default, no API key needed):**
   - **Android (13+):** Open **FMC Companion → Apps → Dictate**, turn on speech transcription, and grant **Microphone** permission when prompted. For offline on-device transcription, download your language pack in Android **Settings → Languages & input → On-device speech recognition** (or **Google → Settings → Voice → Offline speech recognition**). If using online Google speech recognition, ensure **Speech Services by Google** has network access.
   - **iOS:** Open **FMC Companion → Apps → Dictate**, enable speech transcription, and allow **Speech Recognition** when prompted.
4. **(Optional) Configure Groq fallback or primary provider:**
   - Create an API key in the [Groq Console](https://console.groq.com) (`whisper-large-v3-turbo`).
   - In **FMC Companion → Apps → Dictate → Groq API key**, paste your key and choose your **Transcription order** (**System first** by default, or **Groq first**). Your key stays encrypted on your phone and is sent only to `api.groq.com`; it is never sent to the watch.
5. **Choose a Documents folder:** Open **FMC Companion → Apps → Dictate**, allow **Documents folder**, and tap **Choose folder** to select where `.md` notes are saved. Existing supported text files (`.md`, `.markdown`, `.txt`) in that folder will be accessible to Dictate.

## Features

- **Hold to record:** Speak for up to 60 seconds, then release the round button. Use the crown to scroll through the latest transcript (and **Previous part** / **Next part** on long notes).
- **History & note management:** Browse all `.md`, `.markdown`, and `.txt` notes in your selected folder, including files created elsewhere, newest modified first. Swipe or turn the crown to scroll; tap **Previous page** or **Next page** at the bottom to browse 15-note pages.
- **Continue or delete:** Tap any note to read it, then **Continue** to append with **Hold**, or **Delete** to permanently remove its file after confirmation. Tap **New note** on Home to start a separate note.
- **Offline cache:** Folder browsing requires FMC Companion; when offline, the watch retains its recent transcript cache.

## Requirements

- The [patched firmware](/firmware) and the [App Loader](/firmware).
- [FMC Companion](https://github.com/fmctools/companion) with `audio.transcribe` and `documents.*` support.
- Android 13+ or iOS with speech recognition enabled (or an optional [Groq](https://console.groq.com) API key configured in Companion).
- **Privacy notice:** The watch-to-phone Bluetooth link is readable by nearby devices, so use Dictate for speech you are comfortable sharing.
