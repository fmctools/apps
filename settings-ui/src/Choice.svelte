<!-- One of a few, all in sight: <fmc-choice name="clock"><option value="24" selected>24-hour</option>…</fmc-choice> -->
<svelte:options customElement={{ tag: "fmc-choice", shadow: "none", extend: field }} />

<script>
  import { field } from "./field.js"
  let { name } = $props()
  const options = [...$host().children]
  options.forEach(o => o.remove())
</script>

{#each options as { value, text, defaultSelected }}
  <label>{text} <input type="radio" {name} {value} defaultChecked={defaultSelected}></label>
{/each}
