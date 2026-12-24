#!/bin/bash
# Claude Code's status line, on its way to the watch: keeps the limits it carries in a secret gist, and passes the JSON
# on unchanged. Needs jq, and gh signed in to GitHub. store.md has the setup.
#
#   claude-usage.sh setup                 makes the gist, prints its address
#   claude-usage.sh | my-statusline.sh    the "command" of "statusLine" in ~/.claude/settings.json
set -u
dir=${XDG_CONFIG_HOME:-$HOME/.config}/claude-usage
f=$dir/usage.json

case ${1:-} in
setup)
  mkdir -p "$dir" || exit 1
  if [ ! -s "$dir/gist" ]; then
    [ -s "$f" ] || echo '{}' > "$f"
    url=$(gh gist create --desc "Claude usage for my watch" "$f") || exit 1
    echo "${url##*/}" > "$dir/gist"
  fi
  echo "Address for the watch: https://gist.githubusercontent.com/raw/$(cat "$dir/gist")"
  exit ;;
publish) # in the background: now, then every 5 minutes for as long as the numbers change
  last=
  while [ "$(cat "$f")" != "$last" ]; do
    touch "$dir/publishing"
    sent=$(cat "$f")
    gh api --silent -X PATCH "gists/$(cat "$dir/gist")" -F "files[usage.json][content]=@$f" && last=$sent
    sleep "${CLAUDE_USAGE_EVERY:-300}"
  done
  rm -f "$dir/publishing"
  exit ;;
esac

json=$(cat)
printf '%s\n' "$json"
[ -s "$dir/gist" ] || exit 0

# A window the status line leaves out keeps its last numbers: the watch sees by resets_at that it's over.
new=$(printf '%s' "$json" | jq -ce --slurpfile old "$f" '
  ($old[0] // {}) as $old
  | (.rate_limits // {} | {five_hour, seven_day}
     | map_values(select(. != null) | {used_percentage: (.used_percentage | floor), resets_at})) as $now
  | ($old * $now) | select(. != $old) | .at = (now | floor)' 2>/dev/null) &&
  printf '%s\n' "$new" > "$f.$$" && mv "$f.$$" "$f"

# Claude Code stops a status line that takes long, so the upload gets a process group of its own. A file "publishing"
# older than 6 minutes is from one that was killed.
if [ -n "$new" ] && [ -z "$(find "$dir/publishing" -mmin -6 2>/dev/null)" ]; then
  set -m
  nohup "$0" publish > /dev/null 2>&1 &
fi
exit 0
