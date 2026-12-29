<!-- One of many: <fmc-menu label="Show" name="days"><option value="3" selected>3 days</option>…</fmc-menu> -->
<svelte:options customElement={{ tag: "fmc-menu", shadow: "none", extend: field }} />

<script>
  import { attributes, field } from "./field.js"
  let { label } = $props()
  const options = [...$host().children]
</script>

<label>{label} <select {@attach attributes($host())} {@attach select => select.append(...options)}></select></label>
