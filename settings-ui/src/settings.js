// Loads every field with a `name` from the storage key of that name, and on Save checks them all, then stores them.
window.settings = (() => {
  const WHY = {
    invalid: "Your phone can't store this: it holds characters it doesn't take.",
    token: "That looks like a token. It doesn't go in this field.",
    full: "This app's storage on the phone is full.",
    denied: "Not allowed. You can allow these requests on the app's page.",
    failed: "No answer. Check the address and your phone's internet connection.",
  }
  // not the fmc-… elements around them, which have the name too
  const NAMED = "form :is(input, select, textarea)[name]"
  const DRAWN = "input[type=range], input[type=color], textarea[data-lines]"
  const check = {}, first = {}
  let ready = false
  const all = s => [...document.querySelectorAll(s)]
  const bytes = s => new TextEncoder().encode(s).length
  const form = () => document.querySelector("form")
  const stored = () => all(NAMED).reduce((m, f) => m.set(f.name, [...m.get(f.name) ?? [], f]), new Map())
  const secrets = () => all("form input[data-header]")
  const title = f => f.labels?.[0]?.firstChild?.textContent.trim() || f.name
  const fail = (text, field) => { throw Object.assign(new Error(text), { field }) }
  const feel = kind => fmc.haptic?.(kind) // a companion from before it has none
  // `undo`: a button after the text that takes back what it says
  const say = (text, bad, undo) => {
    const o = document.querySelector("dialog[open]:not([data-closing]) output") ?? form().querySelector("output")
    o.className = bad ? "bad" : ""
    o.textContent = text
    if (undo) o.append(" ", Object.assign(document.createElement("button"), { type: "button", textContent: "Undo", onclick: () => run(undo) }))
  }
  // what's wrong with a field is said under it, until it's edited
  const wrong = (f, text) => {
    f.setAttribute("aria-invalid", "true")
    feel("error")
    if (!f.labels?.[0] || /radio|checkbox/.test(f.type)) return say(text, true)
    const small = Object.assign(document.createElement("small"), { className: "bad", textContent: text })
    small.setAttribute("role", "alert")
    f.labels[0].append(small)
  }
  const clear = f => {
    f.removeAttribute("aria-invalid")
    f.labels?.[0]?.querySelector("small.bad")?.remove()
  }
  const tooLong = (f, max) => fail(`“${title(f)}” is too long for the watch: at most ${max} English letters or ${max >> 1} Cyrillic ones.`, f)

  const address = f => {
    let u
    try { u = new URL(f.value.trim()) } catch { fail("This isn't an address. It starts with https://", f) }
    if (u.protocol != "https:") fail("The address must start with https://", f)
    // an IPv6 address or a name with _ (some local names): only a companion with phone-only values keeps a token for one
    const ipv6 = u.hostname.startsWith("[")
    if (ipv6 && !fmc.phoneOnly) fail("Update FMC Companion to use an IPv6 address, or use the host's name or its IPv4 address.", f)
    if (u.hostname.includes("_") && !fmc.phoneOnly) fail("Update FMC Companion to use a host name with _ in it, or use the host's IP address.", f)
    if (!ipv6 && (u.hostname.length > 253 || !u.hostname.split(".").every(l => /^[a-z0-9_]([a-z0-9_-]{0,61}[a-z0-9_])?$/.test(l))))
      fail("The address needs a host name, such as example.net.", f)
    if (u.username || u.password) fail("Take the user name and password out of the address.", f)
    u.hash = ""
    return u.href
  }
  const lines = f => {
    const max = +f.dataset.lines, each = +f.dataset.bytes || 512
    const items = f.value.split("\n").map(s => s.replace(/\s+/g, " ").trim()).filter(Boolean)
    if (items.length > max) fail(`The watch takes up to ${max} lines. You have ${items.length}.`, f)
    const long = items.find(s => bytes(s) > each)
    if (long) fail(`Too long for the watch: “${long}”. At most ${each} English letters or ${each >> 1} Cyrillic ones.`, f)
    return items.join("\n")
  }
  const read = fs => {
    const f = fs[0], v = f.validity
    if (f.type == "radio") return fs.find(r => r.checked)?.value ?? ""
    if (f.type == "checkbox") return f.checked ? f.value : f.dataset.off ?? "0"
    if (v.badInput) fail(`“${title(f)}” must be a number.`, f)
    if (f.required && !f.value.trim()) fail(`Fill in “${title(f)}”.`, f)
    if (v.rangeUnderflow || v.rangeOverflow) fail(`“${title(f)}” must be from ${f.min || "any number"} to ${f.max || "any number"}.`, f)
    if (v.stepMismatch) fail(`“${title(f)}” can't be ${f.value}.`, f)
    if (v.patternMismatch) fail(f.title || `“${title(f)}” doesn't look right.`, f)
    if (f.dataset.lines) return lines(f)
    return f.type == "url" && f.value.trim() ? address(f) : f.value.trim()
  }
  // a stored value the field can't show leaves the page's own default
  const write = (fs, v) => {
    const f = fs[0]
    if (f.type == "radio") return fs.forEach(r => r.checked = fs.some(x => x.value == v) ? r.value == v : r.defaultChecked)
    if (f.type == "checkbox") return void (f.checked = v == null ? f.defaultChecked : v == f.value)
    f.value = v ?? first[f.name]
    if (v != null && f.value != v && !f.dataset.lines) f.value = first[f.name]
  }
  // the slider's value and how full a list is, next to their names
  const show = f => {
    const b = f.labels[0].querySelector("b"), min = +f.min
    if (f.dataset.lines) {
      const n = f.value.split("\n").filter(l => l.trim()).length
      b.textContent = `${n} of ${f.dataset.lines}`
      b.className = n > f.dataset.lines ? "bad" : ""
      return
    }
    b.textContent = f.value + (f.dataset.unit ?? "")
    f.style.setProperty("--at", (f.value - min) / ((f.max || 100) - min))
  }
  const hostOf = url => { try { return new URL(url).hostname } catch { return "" } }
  const host = f => f.dataset.for ? hostOf(document.getElementsByName(f.dataset.for)[0]?.value ?? "") : f.dataset.host
  const has = async (h, f) => !!h && (await fmc.headers(h)).some(n => n.toLowerCase() == f.dataset.header.toLowerCase())

  const load = async () => {
    const kept = await Promise.all([...stored()].map(async ([key, fs]) => [fs, await fmc.get(key)]))
    kept.forEach(([fs, v]) => write(fs, v))
    all(DRAWN).forEach(f => f.dispatchEvent(new Event("show")))
    for (const f of secrets()) {
      f.value = ""
      f.placeholder = await has(host(f), f) ? "Saved" : "Not set"
    }
    ready = true
    return kit.loaded?.()
  }

  const save = async () => {
    // a key that starts with _ stays on this phone: an older companion would hand it to the watch
    const phoneOnly = [...stored()].find(([key, fs]) => key.startsWith("_") && fs[0].value.trim())
    if (phoneOnly && !fmc.phoneOnly) fail("Update FMC Companion first: this version would send settings meant for this phone to the watch.", phoneOnly[1][0])
    const values = [...stored()].map(([key, fs]) => {
      let v = read(fs)
      try { v = check[key]?.(v) ?? v } catch (e) { fail(e.message, fs[0]) }
      const max = +fs[0].dataset.bytes || 512
      if (!fs[0].dataset.lines && bytes(v) > max) tooLong(fs[0], max)
      if (bytes(v) > 512) fail("This is too much for the watch: 512 bytes at most.", fs[0])
      return [key, v, fs]
    })
    // the address and its token are one save: a token for a new host first, then the values (put back if one
    // fails), and last the old host's token goes, so the phone never keeps a token for an address no longer saved
    const before = new Map(await Promise.all(values.map(async ([key]) => [key, await fmc.get(key)])))
    const heads = [], drops = []
    for (const f of secrets()) {
      const pre = f.dataset.prefix ?? "", v = f.value.trim(), url = values.find(([k]) => k == f.dataset.for)?.[1]
      const now = f.dataset.for ? hostOf(url) : f.dataset.host, was = f.dataset.for ? hostOf(before.get(f.dataset.for)) : now
      const had = await has(was, f)
      if (had && was != now) drops.push([was, f.dataset.header, ""])
      if (!v) {
        if (had && now && was != now) fail(`Enter the token again: the saved one is for ${was}.`, f)
        continue
      }
      const bare = pre && v.toLowerCase().startsWith(pre.toLowerCase()) ? v.slice(pre.length).trim() : v
      if (!/^[!-~]+$/.test(bare) || bare.length > 4000) fail("This isn't a token. Copy it again.", f)
      if (f.dataset.for && !url) fail("Enter the address the token is for.", document.getElementsByName(f.dataset.for)[0])
      heads.push([now, f.dataset.header, pre + bare, was != now])
    }
    const set = [], put = []
    try {
      for (const [h, n, v, fresh] of heads) { await fmc.setHeader(h, n, v); if (fresh) put.push([h, n, ""]) }
      for (const [key, v, fs] of values) {
        if (v == (before.get(key) ?? "")) continue
        try { await fmc.set(key, v) } catch (e) { fail(e.message, fs[0]) }
        set.push(key)
      }
    } catch (e) {
      for (const key of set) await fmc.set(key, before.get(key) ?? "").catch(() => {})
      for (const h of put) await fmc.setHeader(...h).catch(() => {})
      throw e
    }
    for (const h of drops) await fmc.setHeader(...h)
    const text = await load()
    if (text) return text
    const ask = heads.length ? ` Then allow requests to ${heads[0][0]} on the app's page.` : ""
    return (form().dataset.saved ?? `Saved. The watch reads it when ${document.title} opens.`) + ask
  }

  // Runs `work` with the buttons off, then shows the text it returns, or why it failed. { text, undo }: with an Undo; { text, bad }: in red.
  const run = async work => {
    all("button").forEach(b => b.disabled = true)
    all("[aria-invalid]").forEach(clear)
    say("")
    try {
      const said = await work()
      say(said?.text ?? said ?? "", said?.bad, said?.undo)
    } catch (e) {
      const f = e.field?.control ?? e.field, text = (ready ? "" : "Your phone couldn't read these settings. ") + (WHY[e.message] ?? e.message)
      f ? wrong(f, text) : say(text, true)
      // in a sheet, a scroll of the browser's own would move the sheet
      const inSheet = !!f?.closest("fmc-sheet")
      f?.focus({ preventScroll: inSheet })
      if (inSheet) f.scrollIntoView({ block: "nearest" })
    }
    // Save stays off when something couldn't be read, so that it can't be saved over
    all("button").forEach(b => b.disabled = !ready && b.type == "submit")
  }

  // the app's own color: text on it is black or white, whichever contrasts more
  const paint = color => {
    const [r, g, b] = color.match(/[0-9a-f]{2}/gi).map(h => ((parseInt(h, 16) / 255 + .055) / 1.055) ** 2.4)
    const root = document.documentElement.style
    root.setProperty("--accent", color)
    root.setProperty("--on-accent", .2126 * r + .7152 * g + .0722 * b > .2 ? "#1c1c1c" : "#fff")
  }

  // Android's ripple: from the finger over the whole button (android.css draws it)
  const ripple = e => {
    const b = e.target.closest?.("button:not(.grip), label:has([type=radio], [type=checkbox])")
    if (!b || matchMedia("(prefers-reduced-motion: reduce)").matches) return
    const at = b.getBoundingClientRect()
    b.style.setProperty("--x", `${e.clientX - at.left}px`)
    b.style.setProperty("--y", `${e.clientY - at.top}px`)
    b.animate([{ "--ripple": "0%" }, { "--ripple": "100%", offset: .7 }, { "--ripple": "100%" }], { duration: 450, easing: "ease-out" })
  }

  // Rows dragged by their `.grip` into another order; the arrow keys on it do the same. The list then gets a `sort`
  // event. The neighbours move in the page, not the row: taken out of it, the row would lose the finger.
  // ponytail: the page doesn't scroll by itself at the screen's edge; add that for lists longer than a screen
  const still = row => row.getAnimations().forEach(a => a.cancel())
  const swap = (row, down) => {
    const other = down ? row.nextElementSibling : row.previousElementSibling
    if (!other) return false
    const from = other.getBoundingClientRect().top
    still(other)
    down ? row.before(other) : row.after(other)
    const by = from - other.getBoundingClientRect().top
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) other.animate([{ translate: `0 ${by}px` }, { translate: "0 0" }], { duration: 150, easing: "ease-out" })
    return true
  }
  const sorted = row => row.parentElement.dispatchEvent(new Event("sort", { bubbles: true }))
  const drag = e => {
    const grip = e.target.closest?.(".grip"), row = grip?.parentElement
    if (!row || e.button || !e.isPrimary) return
    e.preventDefault()
    grip.setPointerCapture(e.pointerId)
    still(row)
    const top = () => row.getBoundingClientRect().top, start = e.clientY
    let grab, by = 0, moved = false
    const pass = down => {
      moved = swap(row, down)
      feel("tick")
    }
    const move = e => {
      if (grab == null) {
        if (Math.abs(e.clientY - start) < 4) return
        grab = start - top()
        row.classList.add("dragged")
        feel("tap")
      }
      const to = e.clientY - grab
      let at = top() - by
      for (let o; (o = row.previousElementSibling) && to < at - o.offsetHeight / 2; at = top() - by) pass(false)
      for (let o; (o = row.nextElementSibling) && to > at + o.offsetHeight / 2; at = top() - by) pass(true)
      const list = row.parentElement.getBoundingClientRect()
      by = Math.min(Math.max(to, list.top), list.bottom - row.offsetHeight) - at
      row.style.translate = `0 ${by}px`
    }
    const end = () => {
      done.abort()
      row.classList.remove("dragged")
      row.style.translate = ""
      if (moved) sorted(row)
    }
    const done = new AbortController(), { signal } = done
    grip.addEventListener("pointermove", move, { signal })
    for (const n of ["pointerup", "pointercancel"]) grip.addEventListener(n, end, { signal })
  }
  const arrow = e => {
    const row = e.target.closest?.(".grip")?.parentElement
    if (!row || (e.key != "ArrowUp" && e.key != "ArrowDown")) return
    e.preventDefault()
    if (swap(row, e.key == "ArrowDown")) sorted(row)
  }

  // kit.css is iOS, android.css is on top of it on Android. The demo chooses for itself.
  const root = document.documentElement
  root.dataset.os ??= /Android/.test(navigator.userAgent) ? "android" : "ios"
  if (root.dataset.os == "android") document.addEventListener("pointerdown", ripple)

  const kit = { check, run, load, say, bytes }
  document.addEventListener("DOMContentLoaded", () => {
    const button = form().querySelector("button:not([type=button])")
    if (!form().querySelector("output")) (button ?? form().lastElementChild).after(document.createElement("output"))
    // a page without a Save stores every change
    if (!button) form().addEventListener("change", e => e.target.name && run(ready ? save : load))
    document.addEventListener("change", e => /checkbox|radio|color/.test(e.target.type) && feel("tick"))
    document.addEventListener("input", e => e.target.ariaInvalid && clear(e.target))
    // only where something can be typed that isn't for everyone
    // a field whose key starts with _ stays on the phone too (save, above)
    const text = document.querySelector(NAMED.replace("[name]", "[name^=_]")) ? "Some of this stays on this phone. The rest goes over Bluetooth."
      : secrets().length ? "The token stays here. The rest goes over Bluetooth."
      : document.querySelector("input:not([type]), [type=text], [type=url], textarea") && "Goes over Bluetooth, where others could read it."
    if (text) (button?.closest("details") ?? form()).append(Object.assign(document.createElement("p"), { textContent: text }))
    if (/^#[0-9a-f]{6}$/i.test(form().dataset.accent)) paint(form().dataset.accent)
    form().addEventListener("pointerdown", drag)
    form().addEventListener("keydown", arrow)
    all("body > dialog header [type=button]").forEach(b => b.onclick = () => b.closest("dialog").close())
    form().noValidate = true
    form().onsubmit = e => { e.preventDefault(); run(save) }
    all(NAMED).forEach(f => first[f.name] = f.value)
    all("input[type=checkbox]").forEach(f => f.setAttribute("role", "switch"))
    all("input[type=url], input[type=password]").forEach(f => {
      for (const a of ["autocapitalize", "autocorrect", "autocomplete"]) f.setAttribute(a, "off")
      f.spellcheck = false
    })
    all("input[type=range], textarea[data-lines]").forEach(f => {
      f.labels[0].firstChild.after(document.createElement("b"))
      for (const name of ["input", "show"]) f.addEventListener(name, () => show(f))
    })
    all("section").forEach(s => {
      const h = s.querySelector("h2"), g = s.querySelector("div")
      if (h && g?.querySelector("[type=radio]")) { g.setAttribute("role", "radiogroup"); g.setAttribute("aria-label", h.textContent) }
    })
    run(load)
  })
  return kit
})()
