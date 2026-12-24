How much of your Claude plan's limits is used: the 5-hour session and the week, a ring for each, and how long until it
starts over. A ring turns orange from 75%. Tap one to ask again.

Long-press **Claude Usage** in Apps and choose **Add page** to have it one swipe from the watch face.

Sign in to Claude on your phone, and the phone asks Anthropic for the numbers when you open the app and every 5 minutes
while it's shown. The watch says how old they are.

## Setup

1. In FMC Companion, open Apps, Claude Usage, Settings, and tap **Sign in to Claude**.
2. Copy the link, open it in your browser and sign in.
3. Copy the code Claude shows, paste it in Settings and tap **Done**.

When FMC Companion asks, allow the requests to `platform.claude.com` (the sign-in) and `api.anthropic.com` (the
numbers).

The app asks the way Claude Code does. Anthropic doesn't document this for other apps, so it may stop working.

## Without signing in

Claude Code on your computer can put the numbers in a secret gist on your GitHub instead, and the watch reads the gist
through your phone. They change only after Claude Code's next answer.

1. On your computer, download
   [`claude-usage.sh`](https://github.com/fmctools/apps/blob/main/apps/claude-usage/claude-usage.sh) to `~/.claude/`,
   make it executable (`chmod +x`), and run `~/.claude/claude-usage.sh setup`. It makes the gist and prints its address.
   It needs [`jq`](https://jqlang.org) and [`gh`](https://cli.github.com), signed in.
2. In `~/.claude/settings.json`, put the script in front of your status line:

   ```json
   "statusLine": { "type": "command", "command": "~/.claude/claude-usage.sh | ~/.claude/statusline.sh" }
   ```

   Without a status line of your own, end it with `| jq -r .model.display_name` instead.
3. In FMC Companion, open Apps, Claude Usage, Settings, **Use a gist instead**, and enter the address. Allow the
   requests to `gist.githubusercontent.com`.

## Privacy

- **Signed in:** the app asks Claude only for access to your profile, which covers the usage numbers. The sign-in is
  separate from Claude Code's. It stays on your phone and never goes to the watch. **Sign out** in Settings removes it
  from the phone.
- **With a gist:** the script reads only the two percentages and their reset times, and never touches your Claude
  sign-in. Anyone who has the gist's address can read those numbers.
- Either way, the numbers go to the watch over Bluetooth, where someone nearby could read them. So does the gist's
  address.

This app isn't made by Anthropic. Claude is Anthropic's trademark.

## Requirements

- A Claude Pro, Max or Ultra plan. With an API key there are no such limits to show.
- A phone with an up-to-date **FMC Companion** (iOS or Android,
  [github.com/fmctools/companion](https://github.com/fmctools/companion)), paired with the watch.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-15 or later).
