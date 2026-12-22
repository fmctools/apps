How much of your Claude plan's limits is used: the 5-hour session and the week, a ring for each, and how long until it
starts over. A ring turns orange from 75%. Tap one to ask again.

Long-press **Claude Usage** in Apps and choose **Add page** to have it one swipe from the watch face.

The numbers come from Claude Code on your computer, which tells its status line how much of the limits is used. A
script there puts them in a secret gist on your GitHub, and the watch reads the gist through your phone, when you open
the app and every 5 minutes while it's shown. What you use on claude.ai counts too, but shows up only after Claude
Code's next answer. The watch says how old the numbers are.

## Setup

1. On your computer, download
   [`claude-usage.sh`](https://github.com/fmctools/apps/blob/main/apps/claude-usage/claude-usage.sh) to `~/.claude/`,
   make it executable (`chmod +x`), and run `~/.claude/claude-usage.sh setup`. It makes the gist and prints its address.
   It needs [`jq`](https://jqlang.org) and [`gh`](https://cli.github.com), signed in.
2. In `~/.claude/settings.json`, put the script in front of your status line:

   ```json
   "statusLine": { "type": "command", "command": "~/.claude/claude-usage.sh | ~/.claude/statusline.sh" }
   ```

   Without a status line of your own, end it with `| jq -r .model.display_name` instead.
3. In FMC Companion, open Apps, Claude Usage, Settings, and enter the address.

Any other `https://` address works too, with a token if it needs one, as long as it answers with the same JSON.

## Privacy

The script reads only the two percentages and their reset times. It never touches your Claude sign-in, and nothing
about your chats or code leaves the computer. Anyone who has the gist's address can read those numbers.

This app isn't made by Anthropic. Claude is Anthropic's trademark.

## Requirements

- Claude Code with a Claude Pro, Max or Ultra plan. With an API key there are no such limits to show.
- A phone with **FMC Companion** (iOS or Android, [github.com/fmctools/companion](https://github.com/fmctools/companion)),
  paired with the watch. In its Apps tab, allow Claude Usage to reach `http:gist.githubusercontent.com`.
- The [patched firmware](/firmware) with the channel key (2026-11-13 or later) and the [App Loader](/firmware)
  (2026-11-15 or later).
