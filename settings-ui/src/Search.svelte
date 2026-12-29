<!-- A search with filters over a long list, outside a card: <fmc-search id="search" label="Search"> <select id="room"
  aria-label="Room"><option value="">All rooms</option>…</select> </fmc-search>. search.oninput comes from both; the script
  fills the list by search.value and room.value. The option that filters nothing has an empty value. -->
<svelte:options customElement={{ tag: "fmc-search", shadow: "none", extend: field }} />

<script>
  import { field } from "./field.js"
  let { label = "Search" } = $props()
  const filters = [...$host().children]
</script>

<div class="find">
  <input type="search" aria-label={label} placeholder={label} autocomplete="off" autocapitalize="off" spellcheck="false">
  {#if filters.length}
    <div>{#each filters as filter}<span {@attach chip => chip.append(filter)}></span>{/each}</div>
  {/if}
</div>
