<!-- A sheet over the page, after its form: <fmc-sheet id="sheet" heading="Edit card"> sections </fmc-sheet>.
  sheet.open() and sheet.close(); its Save is the page's: sheet.onsubmit. `save=""`: only a Done, for a sheet that stores
  every tap.

  A modal <dialog> whose panel rides a snap scroller, so a swipe down closes it, Esc and a tap outside slide it out, and
  it sits on the keyboard's top edge. From jiro's sheet.svelte. -->
<svelte:options customElement={{ tag: "fmc-sheet", shadow: "none" }} />

<script>
  let { heading, save = "Save" } = $props()
  const content = [...$host().children]
  let dialog, scroller, dock, panel
  // how far up the panel is, 0 to 1, and the keyboard's height: iOS lays it over the page instead of resizing that
  let travel = $state(0), keyboard = $state(0)

  export function open() {
    if (!dialog.open) dialog.showModal()
    dialog.querySelectorAll("[aria-invalid]").forEach(f => f.removeAttribute("aria-invalid"))
    dialog.querySelectorAll("small.bad").forEach(e => e.remove())
    dialog.querySelector("output").textContent = ""
    delete dialog.dataset.closing
    scroller.scrollTop = dock.offsetHeight
    travel = 1
    focusArmed = true
    fit()
  }
  // `closing`: settings.say() writes to the page by now
  export function close() {
    if (!dialog.open) return
    dialog.dataset.closing = ""
    // already at the top, a smooth scroll fires no scroll event
    if (scroller.scrollTop > 0 && !matchMedia("(prefers-reduced-motion: reduce)").matches) scroller.scrollTo({ top: 0, behavior: "smooth" })
    else dialog.close()
  }
  const onscroll = () => {
    if (!dialog.open) return
    travel = Math.min(Math.max(scroller.scrollTop / dock.offsetHeight, 0), 1)
    if (travel == 1) delete dialog.dataset.closing // caught by a finger on its way down
    if (scroller.scrollTop <= 0) dialog.close()
  }

  const fit = () => {
    if (dialog.open) keyboard = Math.max(0, dialog.getBoundingClientRect().bottom - visualViewport.height - visualViewport.offsetTop)
  }
  $effect(() => {
    const done = new AbortController()
    for (const name of ["resize", "scroll"]) visualViewport.addEventListener(name, fit, { signal: done.signal })
    return () => done.abort()
  })

  // A field inside never takes focus natively, since iOS then scrolls the page to reveal it, but by
  // focus({ preventScroll }); the sheet itself rises over the keyboard instead.
  const NOT_TEXT = ["button", "checkbox", "color", "file", "hidden", "image", "radio", "range", "reset", "submit"]
  const typable = e => e instanceof HTMLTextAreaElement || (e instanceof HTMLInputElement && !NOT_TEXT.includes(e.type))
  const nearKeyboard = e => {
    const r = e.getBoundingClientRect(), gap = visualViewport.height - r.bottom
    return gap > -r.height / 2 && gap < r.height + 32
  }

  // Until the first focus inside, focus sits on the dialog (autofocus, below), and iOS scrolling to keep it in view
  // fights the swipe. So the first touch in the panel moves focus onto the panel, before the browser focuses anything
  // itself; a field's native focus then arrives as the panel's focusout, where it is redone without the scroll.
  // Armed again whenever focus leaves for nothing (the keyboard's Done).
  let focusArmed = true
  const ontouchstart = e => {
    if (!focusArmed || !panel.contains(e.target)) return
    focusArmed = false
    panel.focus({ preventScroll: true })
  }
  // a tap on the field that still has focus with the keyboard down: iOS would scroll to reveal it again
  const ontouchend = e => {
    if (e.target == document.activeElement && typable(e.target) && innerHeight - 200 <= visualViewport.height) panel.focus({ preventScroll: true })
  }
  const onfocusout = e => {
    const from = e.target, to = e.relatedTarget
    if (!to) focusArmed = true
    if (!typable(to) || !panel.contains(to) || "twin" in from.dataset) return
    if (!typable(from) || !nearKeyboard(from)) return to.focus({ preventScroll: true })
    // from field to field right over the keyboard: a stand-in off screen holds the keyboard up meanwhile
    const twin = from.cloneNode()
    twin.removeAttribute("id")
    twin.removeAttribute("name")
    twin.dataset.twin = ""
    twin.className = "twin"
    dialog.append(twin)
    twin.focus({ preventScroll: true })
    setTimeout(() => {
      to.focus({ preventScroll: true })
      twin.remove()
    }, 32)
  }
  // the second focus loses the caret the tap set, so a field first focused gets it at the end
  const focused = new WeakSet()
  const onfocusin = ({ target: f }) => {
    if (!typable(f) || focused.has(f)) return
    focused.add(f)
    try { f.setSelectionRange(f.value.length, f.value.length) } catch { /* a number has no selection */ }
  }
</script>

<!-- autofocus on the dialog itself: showModal() would focus the first button inside, and the browser then nudges the
  scroller to keep it in view -->
<!-- svelte-ignore a11y_autofocus -->
<dialog
  bind:this={dialog} aria-label={heading} autofocus style:--travel={travel} style:--keyboard="{keyboard}px"
  onclose={() => dialog.open || (travel = 0) /* it comes late: the sheet can be open again */}
  oncancel={e => { e.preventDefault(); close() }}
  {ontouchstart} {ontouchend} {onfocusout} {onfocusin}
>
  <div class="overlay"></div>
  <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
  <div class="scroller" bind:this={scroller} {onscroll} onclick={e => e.composedPath().includes(panel) || close()}>
    <div class="spacer"></div>
    <div class="dock" bind:this={dock}>
      <div class="sheet" tabindex="-1" bind:this={panel}>
        <div class="bleed"></div>
        <div class="grabber"></div>
        <form novalidate onsubmit={e => e.preventDefault()}>
          <header>
            {#if save}<button type="button" onclick={close}>Cancel</button>{:else}<span></span>{/if}
            <h2>{heading}</h2>
            {#if save}<button>{save}</button>{:else}<button type="button" class="main" onclick={close}>Done</button>{/if}
          </header>
          <output></output>
          <div class="body" {@attach body => body.append(...content)}></div>
        </form>
      </div>
    </div>
    <div class="tail"></div>
  </div>
</dialog>

<style>
  dialog {
    width: 100vw;
    max-width: none;
    height: 100%;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    outline: 0;
    /* clip, not hidden: iOS scrolls a hidden box itself, and the tail comes into view */
    overflow: clip;
    background: none;
    color: var(--ink);
  }
  /* the overlay fades with the travel instead */
  dialog::backdrop { background: none }
  .overlay { position: absolute; inset: 0; background: #0006; pointer-events: none; opacity: var(--travel); transition: opacity .2s ease-out }
  .scroller { outline: 0; position: relative; height: 150%; overflow: hidden scroll; overscroll-behavior-y: contain; scrollbar-width: none; scroll-snap-type: y mandatory }
  .scroller::-webkit-scrollbar { display: none }
  .spacer { height: calc(100% / 1.5); scroll-snap-align: start }
  .dock { display: flex; flex-direction: column; justify-content: flex-end; height: calc(100% / 1.5); padding-bottom: var(--keyboard) }
  .tail { height: calc(50% / 1.5); scroll-snap-align: end }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(592px, 100%);
    max-height: calc(100% - 24px);
    margin-inline: auto;
    outline: 0;
    translate: 0 0;
    transition: translate .4s cubic-bezier(.32, .72, 0, 1);
  }
  /* the results under a search come and go, the sheet stays */
  .sheet:has(:global(.find)) { height: 100% }
  @starting-style { .sheet { translate: 0 100% } }
  /* the sheet's own color goes on below it, for the rubber band of a pull up; the shadow, since a longer box could be scrolled to */
  .bleed { position: absolute; inset: 0 0 -50svh; z-index: -1; border-radius: 24px 24px 0 0; background: var(--back); box-shadow: 0 50svh 0 var(--back) }
  .grabber { flex: none; width: 36px; height: 4px; margin: 8px auto 0; border-radius: 2px; background: color-mix(in srgb, var(--ink) 20%, transparent) }
  form { display: flex; flex: auto; flex-direction: column; gap: 0; width: 100%; min-height: 0; margin-block: 0 }
  header { flex: none; padding: 4px 16px 12px }
  form > :global(output) { flex: none; margin: 0 32px 12px }
  .body { flex: 1; min-height: 0; align-content: start; overflow-y: auto; padding: 4px 16px calc(24px + max(0px, env(safe-area-inset-bottom, 0px) - var(--keyboard))) }
  :global(.twin) { position: fixed; top: 0; left: 0; transform: translateY(-3000px) scale(0) }
</style>
