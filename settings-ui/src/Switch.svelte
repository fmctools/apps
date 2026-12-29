<!-- <fmc-switch label="Vibrate" name="buzz" checked></fmc-switch>: stores 1 or 0, or `value` and `off`. `detail`: a second
  line under the name -->
<svelte:options customElement={{ tag: "fmc-switch", shadow: "none", extend: field }} />

<script>
  import { attributes, field } from "./field.js"
  let { label, detail } = $props()
</script>

<label><span>{label} {#if detail}<small>{detail}</small>{/if}</span><input type="checkbox" role="switch" value="1" {@attach attributes($host())}></label>
