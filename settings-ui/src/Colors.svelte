<!-- A color out of a few, or any: <fmc-colors label="Color" name="color" value="#ff4419"><option value="#ff4419">Orange</option>
  …</fmc-colors>. The last one opens the phone's own picker. -->
<svelte:options customElement={{ tag: "fmc-colors", shadow: "none", extend: field }} />

<script>
  import { attributes, field } from "./field.js"
  let { label } = $props()
  const options = [...$host().children]
  options.forEach(o => o.remove())
  let input, now = $state("")
  const seen = () => now = input.value
  const pick = value => {
    input.value = value
    for (const name of ["input", "change"]) input.dispatchEvent(new Event(name, { bubbles: true }))
  }
  const own = $derived(now && !options.some(o => o.value == now))
</script>

<div class="colors" role="group" aria-label={label}>
  {#each options as { value, text }}
    <button type="button" {value} aria-label={text} aria-pressed={value == now} style:--color={value} onclick={() => pick(value)}></button>
  {/each}
  <input type="color" aria-label="Another color" class={{ own }} style:--color={now} bind:this={input} {@attach attributes($host())} onshow={seen} oninput={seen}>
</div>
