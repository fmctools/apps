<!-- Things with fields of their own, dragged into an order: <fmc-rows id="cards" empty="No cards yet."></fmc-rows>, then
  cards.items = [{ title: "Gym", detail: "QR code" }]. `pick` (its `detail` is the item) when one is tapped, `sort` when
  `items` has a new order. `fixed`: no order to change. -->
<svelte:options customElement={{ tag: "fmc-rows", shadow: "none", props: { fixed: { type: "Boolean" } } }} />

<script>
  import { flushSync, onMount } from "svelte"
  let { items = [], empty = "", fixed = false } = $props()
  const host = $host()

  // settings.js moved the rows themselves. Svelte needs them back where it left them before it gets the new order.
  onMount(() => host.addEventListener("sort", () => {
    const rows = [...host.querySelectorAll(".row")], end = rows.at(-1).nextSibling, focused = document.activeElement
    const order = rows.map(r => items[r.dataset.at])
    rows.sort((a, b) => a.dataset.at - b.dataset.at).forEach(r => host.insertBefore(r, end))
    items = order
    flushSync()
    focused.focus({ preventScroll: true })
  }))
</script>

{#each items as item, at (item)}
  <div class="row" data-at={at}>
    {#if !fixed}<button type="button" class="grip" aria-label="Move {item.title}"></button>{/if}
    <button type="button" onclick={() => host.dispatchEvent(new CustomEvent("pick", { detail: item }))}>{item.title} <small>{item.detail}</small></button>
  </div>
{:else}
  {#if empty}<p>{empty}</p>{/if}
{/each}
