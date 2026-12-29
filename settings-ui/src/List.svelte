<!-- One item a line: <fmc-list label="One per line" name="items" rows="6" lines="10" bytes="28"></fmc-list> -->
<svelte:options customElement={{ tag: "fmc-list", shadow: "none", extend: field }} />

<script>
  import { attributes, field } from "./field.js"
  let { label } = $props()
</script>

<label>{label} <textarea {@attach attributes($host())}></textarea></label>
