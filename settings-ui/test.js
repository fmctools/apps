// scripts/settings test: runs after the gallery (templates/settings-gallery.html) with a pretend phone behind it and
// leaves the outcome in the page's title.
addEventListener("load", async () => {
  const is = (what, got, want) => {
    if (JSON.stringify(got) != JSON.stringify(want)) throw new Error(`${what}: ${JSON.stringify(got)}, not ${JSON.stringify(want)}`)
  }
  const wait = ms => new Promise(done => setTimeout(done, ms))
  // a sheet slides out for as long as the browser likes
  const closed = async (what, d = $("dialog")) => {
    for (let n = 0; d.open && n < 100; n++) await wait(50)
    is(what, d.open, false)
  }
  const $ = s => document.querySelector(s), el = name => document.getElementsByName(name)[0]
  const save = async () => { $("body > form > button").click(); await wait(100); return ($("form .bad") ?? { textContent: "" }).textContent }
  const KEYS = ["url", "title", "goal", "at", "days", "buzz", "volume", "color", "clock", "items"]
  const stored = async () => Object.fromEntries(await Promise.all(KEYS.map(async k => [k, await fmc.get(k)])))
  try {
    await wait(100)
    // the defaults of the page, stored by a Save without a touch
    is("save", await save(), "")
    is("defaults", await stored(), { url: null, title: "Home", goal: "8", at: "09:00", days: "3", buzz: "1", volume: "40", color: "#ff4419", clock: "24", items: null })

    // what is stored shows in the fields
    const other = { url: "https://a.example/x", title: "Дом", goal: "3", at: "21:15", days: "7", buzz: "0", volume: "75", color: "#00ff00", clock: "12", items: "a\nb" }
    for (const k in other) await fmc.set(k, other[k])
    await settings.load()
    is("shown", KEYS.filter(k => k != "buzz").map(k => el(k).value), KEYS.filter(k => k != "buzz").map(k => other[k]))
    is("switch", el("buzz").checked, false)
    is("slider", $("[name=volume] b").textContent, "75%")
    is("saved again", await save(), "")
    is("same", await stored(), other)

    // a default comes back for what isn't one of the choices
    await fmc.set("days", "99"); await fmc.set("clock", "x")
    await settings.load()
    is("unknown", [el("days").value, el("clock").value], ["3", "24"])

    // a choice is set as any other field
    el("clock").value = "12"
    is("choice", [...document.querySelectorAll("[type=radio]")].map(r => [r.value, r.checked]), [["12", true], ["24", false]])
    el("clock").value = "24"

    // limits reach the native fields, and a refused Save stores nothing
    for (const [name, bad] of [["title", ""], ["title", "x".repeat(25)], ["goal", "100"], ["url", "http://a.example"], ["items", "1\n2\n3\n4\n5\n6\n7"]]) {
      const good = el(name).value, before = await stored()
      el(name).value = bad
      is(`${name} refused`, await save() != "", true)
      is(`${name} marked`, el(name).control.getAttribute("aria-invalid"), "true")
      is(`${name} not stored`, await stored(), before)
      is(`${name} says why`, el(name).control.labels[0].querySelector("small.bad").textContent != "", true)
      el(name).value = good
      el(name).control.dispatchEvent(new Event("input", { bubbles: true }))
      is(`${name} edited`, [el(name).control.ariaInvalid, $("form .bad")], [null, null])
    }

    // how full a list is
    el("items").value = "1\n\n2"
    is("counter", $("[name=items] b").textContent, "2 of 6")
    el("items").value = "a\nb"

    // a color out of a few is shown and picked
    const theme = () => [...document.querySelectorAll("[name=theme] [aria-pressed=true]")].map(b => b.ariaLabel)
    is("color", theme(), ["Green"])
    $("[name=theme] button").click(); await wait(20)
    const ring = b => [getComputedStyle(b).width, getComputedStyle(b).height, getComputedStyle(b).boxShadow != "none", getComputedStyle(b).backgroundColor]
    is("circles", [...document.querySelectorAll("[name=theme] button")].slice(0, 2).map(ring), [["44px", "44px", true, "rgb(255, 68, 25)"], ["44px", "44px", false, "rgb(255, 79, 106)"]])
    is("color picked", [el("theme").value, theme()], ["#ff4419", ["Orange"]])
    el("theme").value = "#123456"; await wait(20)
    is("another color", [theme(), el("theme").control.className], [[], "own"])

    // a secret goes to a header, never to the store
    const token = $("[data-header]")
    token.value = "abc"
    is("secret saved", await save(), "")
    is("header", await fmc.headers("a.example"), ["Authorization"])
    is("secret gone", [token.value, token.placeholder], ["", "Saved"])

    // the address and its secret are one save: another host needs the secret again, and the old host's goes
    el("url").value = "https://b.example/x"
    is("secret asked again", await save(), "Enter the token again: the saved one is for a.example.")
    is("nothing moved", [await fmc.get("url"), await fmc.headers("a.example")], ["https://a.example/x", ["Authorization"]])
    token.value = "def"
    is("moved", await save(), "")
    is("secret moved", [await fmc.get("url"), await fmc.headers("a.example"), await fmc.headers("b.example")], ["https://b.example/x", [], ["Authorization"]])
    // hosts only a companion with phone-only values keeps a secret for: this pretend phone has none
    for (const bad of ["https://my_host.example", "https://[::1]"]) {
      el("url").value = bad
      is(`${bad} refused`, (await save()).startsWith("Update FMC Companion"), true)
      is(`${bad} not stored`, await fmc.get("url"), "https://b.example/x")
    }
    el("url").value = "https://b.example/x"

    // rows: the arrow keys and a drag give `items` the new order, twice, so Svelte and the page agree on the rows
    const order = () => [cards.items.map(c => c.title), [...cards.querySelectorAll(".row > :last-child")].map(b => b.firstChild.textContent.trim())]
    const both = (what, ...titles) => is(what, order(), [titles, titles])
    const grip = i => cards.querySelectorAll(".grip")[i]
    const key = (i, k) => grip(i).dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }))
    both("rows", "Gym", "Library", "Pool")
    grip(0).focus()
    key(0, "ArrowDown"); both("down", "Library", "Gym", "Pool")
    is("focus stays", document.activeElement == grip(1), true)
    key(1, "ArrowDown"); both("down again", "Library", "Pool", "Gym")
    const g = grip(2), y = g.getBoundingClientRect().top + 5
    g.setPointerCapture = () => {} // no pointer is down for real
    const point = (type, clientY) => g.dispatchEvent(new PointerEvent(type, { clientY, isPrimary: true, bubbles: true, cancelable: true }))
    window.felt = []
    point("pointerdown", y); point("pointermove", y - 10); point("pointermove", y - 200); point("pointerup", y - 200)
    both("dragged", "Gym", "Library", "Pool")
    is("felt", felt, ["tap", "tick", "tick"])
    el("buzz").control.click()
    is("switch felt", felt.pop(), "tick")
    el("buzz").control.click()

    // a sheet: opens with the row's item, marks its own field, saves, removes
    cards.querySelectorAll(".row > :last-child")[1].click()
    is("sheet", [$("dialog").open, caption.value], [true, "Library"])
    caption.value = ""
    $("dialog header button:last-child").click(); await wait(100)
    is("sheet refused", [$("dialog").open, $("dialog small.bad").textContent, caption.control.getAttribute("aria-invalid")], [true, "Enter a title.", "true"])
    sheet.open()
    is("clean when opened again", [$("dialog small.bad"), caption.control.hasAttribute("aria-invalid")], [null, false])
    caption.value = "Books"
    $("dialog header button:last-child").click(); await closed("sheet closed")
    is("said on the page", $("form > output").textContent, "Saved.")
    both("renamed", "Gym", "Books", "Pool")
    cards.querySelector(".row > :last-child").click(); remove.click(); await closed("removed once")
    both("one less", "Books", "Pool")
    $("form > output button").click(); await wait(50)
    both("undone", "Gym", "Books", "Pool")
    for (let n = 3; n; n--) { cards.querySelector(".row > :last-child").click(); remove.click(); await closed("removed") }
    // it closes by a tap beside it, Esc and a swipe (the scroller at its top), and not by a tap on it
    sheet.open(); await wait(50)
    $(".sheet h2").click(); await wait(600)
    is("tap on it", [$("dialog").open, getComputedStyle($("dialog")).getPropertyValue("--travel")], [true, "1"])
    $(".dock").click(); await closed("tap beside it")
    sheet.open(); $("dialog").dispatchEvent(new Event("cancel", { cancelable: true })); await closed("Esc")
    sheet.open(); await wait(50); $(".scroller").scrollTop = 0
    $(".scroller").dispatchEvent(new Event("scroll")) // no frames are drawn here, so none comes by itself
    await closed("swipe")
    is("empty", cards.textContent.trim(), "No cards yet.")

    // each phone has its own look
    const android = /Android/.test(navigator.userAgent)
    is("phone", document.documentElement.dataset.os, android ? "android" : "ios")
    is("switch look", getComputedStyle(el("buzz").control).width, android ? "52px" : "51px")
    is("radio look", getComputedStyle(el("clock").control).order, android ? "-1" : "1")

    // a search and its filters
    let asked = 0
    search.oninput = () => asked++
    search.value = "lamp"
    search.control.dispatchEvent(new Event("input", { bubbles: true }))
    const chip = () => getComputedStyle(type.parentElement).backgroundColor == getComputedStyle($("body > form > button")).backgroundColor
    is("search", [search.value, type.value, asked, chip()], ["lamp", "Lights", 1, true])
    type.value = ""
    is("filter off", chip(), false)

    // made by a script, without what can be left out
    document.body.insertAdjacentHTML("beforeend", `<fmc-rows id="found" fixed></fmc-rows><fmc-sheet id="picker" heading="Add" save=""></fmc-sheet>`)
    await wait(50)
    let picked
    found.items = [{ title: "Lamp" }]
    found.addEventListener("pick", e => picked = e.detail.title)
    await wait(50)
    found.querySelector(".row > :last-child").click()
    is("fixed", [found.querySelectorAll("button").length, picked], [1, "Lamp"])
    is("no Save", [...picker.querySelectorAll("button")].map(b => b.textContent), ["Done"])
    // a search in it: as tall as it gets, the heading still at its top
    picker.querySelector(".body").innerHTML = `<fmc-search></fmc-search>`
    picker.open(); await wait(50)
    const top = s => picker.querySelector(s).getBoundingClientRect().top
    is("tall", [Math.round(top(".sheet") - top(".dock")), top("header") - top(".sheet") < 30], [24, true])
    picker.querySelector("button").click(); await closed("done", picker.querySelector("dialog"))

    document.title = `ok: every component on ${android ? "Android" : "iOS"}`
  } catch (e) { document.title = `failed: ${e.message}` }
})
