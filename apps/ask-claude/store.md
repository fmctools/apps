Ask Claude a question out loud and read a short answer a few seconds later. Hold the microphone while you speak and
let go, or tap it, speak and tap it again. The answer is two to four short sentences, written for the round screen;
turn the crown or swipe for the rest. **Follow up** asks again with the last question and answer in mind, a few times
in a row.

The last ten questions and answers stay on the watch, newest first under the microphone: tap one to read it again or
follow up on it. Long-press **Ask Claude** in Apps and choose **Add widget** for a card with the last answer's first
line.

The phone does the work. FMC Companion turns your speech into text with the phone's own speech recognizer and sends
the question to Claude (Anthropic's `claude-haiku-5-5`) with your own API key. Your voice isn't saved anywhere, and
it's uploaded only if you turn on cloud transcription for Ask Claude in FMC Companion yourself. The key stays on the
phone and never goes to the watch. You pay Anthropic for what you use; a question costs a small fraction of a cent.
This is a community app, not one made by Anthropic.

Your voice travels over the watch's Bluetooth link to the phone, where anyone close enough could listen in. Only the
question's text leaves the phone, to Anthropic. The watch keeps no recording.

## Setup

1. Get an API key at console.anthropic.com (API keys, Create key).
2. In FMC Companion, open Apps, Ask Claude, Settings, paste the key and tap **Save**.
3. Ask your first question. When FMC Companion asks, allow Speech transcription and `api.anthropic.com` for
   Ask Claude.

## Requirements

- The [patched firmware](/firmware) and an [App Loader](/firmware) that lets apps use the mic: the one of 2026-11-30
  or later on the Watch Pro 2, the Watch 3 Pro one of 2026-12-28 or later on the Watch 3 Pro.
- **FMC Companion** with speech transcription (`audio.transcribe`), on the iPhone or Android phone the watch is
  paired with.
- An Anthropic API key.
