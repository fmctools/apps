---
name: pr-description
description: Write or shorten the title and description of a pull request or an issue in this repository, so that a person reads it in two minutes and it doesn't sound machine-written. Use every time before `gh pr create`, `gh pr edit` or `gh issue create`, and when someone says a description is too long or reads like AI.
---

# A pull request's description

The reader is a maintainer with two minutes and the diff one click away. They want to know what changes for the person
wearing the watch, how it looks, and what nobody has tried yet.

## Steps

1. Read the whole diff against the base, not only the last commit: `git diff origin/main...HEAD`.
2. Fill in `.github/pull_request_template.md`. Delete its comments and the sections that don't apply. Under 150 words
   outside the checklist, in English.
3. Ask the person what you can't know: which watch they tried it on and what they did there. Tick a box only for what
   they say they did. Your own test run is yours: "Tests pass; not tried on a watch".
4. Add the screenshots (below), then check the text against the two lists.
5. `gh pr create --title "…" --body-file body.md`. `--body` and `--body-file` skip the template, so fill it in yourself.

**Title:** the app, its version, and what the user notices. `Weather 0.3.2: hours follow the watch's 12 or 24 hour clock`.

**Screenshots:** `gh` can't upload images. Commit them to `apps/<name>/shots/`, push, and link them at that commit:
`![Main screen](https://github.com/<owner>/<repo>/raw/<commit>/apps/<name>/shots/main.png)`, where owner and repo are
the fork's if the branch is there. For the "before" picture use the base commit. Never describe a picture that isn't there.

## Write

- **The change first.** What the user sees now, then what they saw before. No introduction, no history of the work.
- **Facts someone can check.** "Opens in 0.4 s, was 2 s", if you measured it. Not "much faster". No number? Say what
  changed without one. Never invent a number, a test or a reason.
- **Who does what, in everyday words.** "The app reads the setting when it opens", not "synchronization is performed".
- **Each thing once.** The title, the first line and the last line don't repeat each other.
- **What you didn't test**, and known problems, as plainly as the rest.
- A list only for things that are separate. One sentence doesn't need a heading or a bullet.

## Cut

- How the code works, lists of files and functions, passing commands, logs. The diff and CI show them.
- What `store.md` already says.
- Praise and weight: robust, seamless, comprehensive, powerful, crucial, enhance, leverage, streamline, ensures.
- "It's not just X, it's Y", groups of three adjectives, "This PR introduces", "Key improvements", a summary at the end.
- Tails that explain the importance: "…, improving the overall user experience".
- Emoji in headings, bold in every line, and dashes where a comma or a full stop will do.
- Answers to the person you work with: "Here's the description", "Let me know if".

Shortening a text loses no fact, number, limit or warning. "May crash on an old loader" doesn't become "works on all
loaders". Leave a person's own wording alone where it is clear.

## Example

Before:

> This PR introduces a comprehensive refactoring of the timer subsystem, delivering a more robust and seamless
> experience. Key improvements: 🚀 enhanced alarm reliability, new `rearm()` helper in `model.rs`, 14 new unit tests.

After:

> The timer now rings after the watch restarts. Before, a restart lost it without a word.
>
> **Tested on:** Watch Pro 2: set 5 minutes, restarted, it rang on time. Not tried on the Watch 3 Pro.

---

Adapted from [unslop](https://github.com/jlwin/unslop_ai) 1.8.4 by Jean-Luc Winkler, MIT (`LICENSE` in this folder).
