# Settings page components

A settings page is what can't be typed on the watch: an address, a token, a list, a choice. It's one file,
`apps/<name>/settings.html` or `figos/<id>/settings.html`, that FMC Companion opens from the app's page. What a page can
do and how it reaches the phone: [companion.md](companion.md#a-settings-page).

**Build it from the kit.** You write the fields; the kit has the look of FMC Companion, in light and dark, and does the
loading, checking and saving. The same markup looks like iOS on an iPhone and like Material 3 on Android: the kit sees
which phone it is, the page does nothing for it. CI refuses a new page without the kit or with styles of its own.

![Every component on iOS and Android, light and dark](components/settings.png)

## Start

```bash
make settings APP=my-app         # makes settings.html if there is none, opens the demo on it
make settings                    # the demo on every component
scripts/settings dev my-app      # the same, and the demo follows every edit (needs Node)
```

The demo shows a page as four phones, iOS and Android, light and dark. In its bar you pick the screen, the phone, the
theme and an accent to try. The screens are every component, examples to copy from
([`settings-ui/demo`](../settings-ui/demo): plain settings, a list with a sheet, a sign-in, an error) and every app's
page. After an edit without `dev`, run `make settings` again. The pretend phone refuses what a real one does (keys, lengths, a token given to `set`) and
forgets everything on reload.

A page can load nothing, so the kit is copied into it, between `<!-- kit … -->` and `<!-- /kit -->`. Leave that part
alone: `make settings` writes it, from [`templates/settings.html`](../templates/settings.html). Your markup goes above
it, your script (if you need one) below.

```html
<title>Before I Go</title>
<form>
  <fmc-section heading="Things to check" note="Leave empty for the built-in list.">
    <fmc-list label="One per line" name="items" rows="6" lines="10" bytes="28"></fmc-list>
  </fmc-section>
  <button>Save</button>
</form>
```

That's a whole page. `<title>` is the app's name. An `fmc-section` is a card: `heading` its title, `note` the text under
it, both optional. The `fmc-…` elements are web components from the kit. Close each with its own tag: HTML has no
`<fmc-field />`.

**Few words.** Most cards need no `note`: the label names the thing, the placeholder shows its form, a list counts itself, and
what's wrong is said when it's wrong. A paragraph under a card means the card isn't clear. A note is one line about what to
do, 60 characters at most (CI checks). How the app works and what it needs goes in `store.md`.

Buttons and switches are in the companion's yellow. For the app's own color, put the main color of its `icon.svg` on the
form: `<form data-accent="#D97757">`, six digits (CI checks). It colors buttons, switches, sliders, focus and, on Android,
titles. The kit picks black or white for the text on it, and a darker or lighter tone where the color itself has to be
read on Android.

## Fields

Each is one element in an `fmc-section`, with its text in `label`. **`name` is the storage key** the watch reads with
`storage.get`. The value in the HTML (`value`, `checked`, `selected`) is the default: it shows while nothing is stored,
or when what's stored isn't one of the choices.

| Component | Markup | Stored as |
|---|---|---|
| Text | `<fmc-field label="Title" name="title" bytes="24">` | the text, trimmed |
| Address | `<fmc-field label="Address" type="url" name="url">` | an `https://` address without `#…`; user names and passwords are refused. An IPv6 address or a name with `_` needs a companion with `fmc.phoneOnly`; on an older one the page says to update |
| Secret | `<fmc-field label="Token" type="password" header="Authorization" prefix="Bearer " for="url">` | nothing: it goes to `fmc.setHeader`. **It has no `name`** |
| Number | `<fmc-field label="Goal" type="number" name="goal" min="1" max="99" value="8" inputmode="numeric">` | `8` |
| Time | `<fmc-field label="Remind me at" type="time" name="at" value="09:00">` | `09:00`, always 24-hour |
| Menu | `<fmc-menu label="Show" name="days"><option value="3" selected>3 days</option>…</fmc-menu>` | the option's `value` |
| Choice | `<fmc-choice name="clock"><option value="24" selected>24-hour</option>…</fmc-choice>`, in a card of its own | the `value` picked |
| Switch | `<fmc-switch label="Vibrate" name="buzz" checked>` | `1` when on, `0` when off (`value` and `off` change them) |
| Slider | `<fmc-field label="Volume" type="range" name="volume" min="0" max="100" value="40" unit="%">` | `40` |
| Color | `<fmc-field label="Color" type="color" name="color" value="#ff4419">` | `#ff4419` |
| Color out of a few | `<fmc-colors label="Color" name="color" value="#ff4419"><option value="#ff4419">Orange</option>…</fmc-colors>`, in a card of its own. Lowercase; the last circle picks any other | `#ff4419` |
| List | `<fmc-list label="One per line" name="items" rows="6" lines="10" bytes="28">` | one item a line, without blank lines and double spaces |

- `bytes`: the most the watch takes, in UTF-8 bytes; in a list, per line. Copy it from the app's parser. Without it
  the limit is the phone's 512, which a whole list has to fit in too.
- Any other attribute goes to the native field inside: `required`, `min`, `max`, `step`, `pattern`, `placeholder`. For `pattern`, put the sentence to show in
  `title`.
- An empty field deletes its key.
- A `name` that starts with `_` is for this phone only: it never goes to the watch, whose requests name it as
  `$_name$` and get it filled in on the phone ([companion.md](companion.md), "Phone-only values"). The kit's line
  about Bluetooth then says some settings stay on the phone, and Save refuses such a field on a companion without
  `fmc.phoneOnly`, which would hand it to the watch.
- Secret: `for` names the address field its host comes from; for a fixed server use `host="api.example.com"`.
  A typed `Bearer ` isn't doubled. An empty field keeps the saved secret, and says "Saved".
- The address and its secret are one save. The secret is set first; if a value then can't be stored, the values already
  stored are put back and a secret for a new host is taken away again. When the address moves to another host, Save
  asks for the secret again and removes the old host's; clearing the address removes it too.
- Menu for more than about four choices, Choice for fewer.

## Buttons, facts and messages

| Component | Markup |
|---|---|
| Save, one per page. **Without it every change is stored at once** | `<button>Save</button>` |
| The main action that isn't Save, such as a sign-in | `<button type="button" id="login" class="main">Sign in</button>` |
| Another action | `<button type="button" id="test">Test the connection</button>` |
| One that deletes | `<button type="button" id="clear" class="delete">Clear the list</button>` |
| A fact in a card | `<p id="who">Not signed in.</p>` in place of a field |
| What few people need | `<details><summary>Use a gist instead</summary> … </details>`, around whole sections |
| Things with fields of their own, such as cards | `<fmc-rows id="cards" empty="No cards yet."></fmc-rows>` in a card, filled by your script (below) |
| A search with filters, over a long list | `<fmc-search id="search" label="Search"><select id="room" aria-label="Room"><option value="">All rooms</option>…</select></fmc-search>`, a `select` for each filter, outside a card. The option that filters nothing has an empty `value`. Your script fills the list on `search.oninput`, from `search.value` and `room.value` |
| A second line under a switch's name | `<fmc-switch label="Desk lamp" detail="Light"></fmc-switch>` |
| A sheet over the page | `<fmc-sheet id="sheet" heading="Edit card">` sections `</fmc-sheet>` after the page's form (below) |
| Rows that come and go | `<div id="steps" hidden> … </div>` around sections and buttons |

The kit writes the messages under Save, or where you put an `<output></output>`: that
it's saved, or what's wrong. What's wrong with a field is said under it, until it's edited. `data-saved="…"` on the form replaces "Saved. The watch reads it when … opens.". The line about
Bluetooth at the bottom is the kit's too; it's there when the page has something to type.

## Your own script

Most pages need none. After the kit:

```html
<script>
  // a check of your own: throw a sentence, or return the value to store
  settings.check.url = v => v.replace(/\/+$/, "")

  // a button: the text returned is shown, and so is the reason when it throws
  test.onclick = () => settings.run(async () => {
    const r = await fmc.request("GET", await fmc.get("url"))
    if (r.status != 200) throw new Error(`The server answered ${r.status}.`)
    return "It works."
  })
</script>
```

- An `fmc-…` field with an `id` stands for the native one inside: `url.value`, `buzz.checked`, `oninput`, and as the `field` of an
  error. The native one itself is `url.control`.
- `settings.load()` reads the fields again after your script changed the store.
- `settings.loaded = async () => …` runs after every read: when the page opens and after Save. Set up what isn't a field
  there. `{ text, bad: true }` is shown in red. The text it returns is shown, in place of "Saved…" too, so it can try the address that was just saved.
- Leave Save out where each field stands alone: switches, menus, choices, colors. Keep it where fields are checked together
  (an address and its token) or are typed (a list).
- `return { text: "Removed.", undo: () => store(before) }` from `settings.run` puts an Undo after the text. Use it instead of
  asking "are you sure".
- `settings.say("Checking...")` shows a message while something runs.

A list the user edits is `fmc-rows` and `fmc-sheet`:

```html
<script>
  let card
  cards.items = [{ title: "Gym", detail: "QR code" }]  // an object a row; put what else you need in it
  cards.addEventListener("pick", e => { card = e.detail; caption.value = card.title; sheet.open() })
  cards.addEventListener("sort", () => store(cards.items))  // dragged: `items` has the new order already
  sheet.onsubmit = () => settings.run(async () => {
    if (!caption.value.trim()) throw Object.assign(new Error("Enter a title."), { field: caption })
    cards.items = cards.items.map(c => c == card ? { ...c, title: caption.value.trim() } : c)
    await store(cards.items)
    sheet.close()
    return "Saved."
  })
</script>
```

- The kit makes the phone tick when a row is picked up and passes another, a switch or a choice changes, or a field is
  refused. For something of your own: `fmc.haptic?.("tap")`, `"tick"` or `"error"`, with the `?.` for older companions.
- Give `items` a new array for every change: `push` into the old one shows nothing.
- `sheet.open()` clears the last message and the marked field; the values are your script's to set.
- `sheet.close()`, Cancel, Esc, a tap beside it and a swipe down all close it. Nothing is stored by that.
- `fixed` on `fmc-rows`: rows to tap and not to drag, such as the results of a search.
- Fields in a sheet have an `id` and no `name`: your script stores them. With `save=""` the sheet has one button, Done:
  for switches that are stored as they're tapped.

The apps' pages are examples too, all built from the components:

- [`before-i-go`](../apps/before-i-go/settings.html): no script at all.
- [`agenda`](../figos/agenda/settings.html): one menu and no Save.
- [`accent`](../apps/accent/settings.html): a choice and colors, without a Save too.
- [`claude-usage`](../apps/claude-usage/settings.html): a sign-in in steps, and a test of every address.
- [`wallet`](../apps/wallet/settings.html): a list of things, each stored as one text. Every change is stored at once, and
  hidden `<input type="hidden" name="card1">` fields bring them from the kit.
- [`home-assistant`](../apps/home-assistant/settings.html): a search in a sheet, with cards and switches made by the script.

An error thrown in `settings.run` shows in the open sheet, and its `field` is marked.

The kit also styles, loads and saves the markup the components make (`<section>`, `<label>Goal <input name="goal"
data-bytes="24"></label>`, `<div class="row">`, `<dialog>`), as pages had it before the components. Don't write new pages in it.

## Something is missing

Add it to the kit. Its source is [`settings-ui/`](../settings-ui): a Svelte 5 file per component in `src/`, compiled to a
web component, `settings.js` (loading, checking, saving, dragging), `kit.css` (the look, as on iOS) and `android.css`
(what differs on Android). The components have no shadow
root, so that both reach the native fields inside. Then add it to `templates/settings-gallery.html`, `settings-ui/test.js` and this
page, and run

```bash
scripts/settings kit    # needs Node 22.12 or later: builds the kit, copies it into every page that has one, tests it
scripts/settings dev    # while you work: builds on every change, the demo follows
```

Commit all it changed: CI builds the kit again and compares. Only this needs Node, writing a page doesn't. A merge puts
those pages on people's phones at once, so open them all first.
