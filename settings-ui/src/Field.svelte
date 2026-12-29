<!-- One line to type or pick in, any `type` an <input> has: <fmc-field label="Address" type="url" name="url"></fmc-field> -->
<svelte:options customElement={{ tag: "fmc-field", shadow: "none", extend: field }} />

<script>
  import { attributes, field } from "./field.js"
  let { label } = $props()
</script>

<label>{label} <input {@attach attributes($host())}></label>
