<!-- A card: <fmc-section heading="Watch" note="What the note under it says."> fields </fmc-section> -->
<svelte:options customElement={{ tag: "fmc-section", shadow: "none" }} />

<script>
  let { heading, note } = $props()
  const rows = [...$host().children]
</script>

<section>
  {#if heading}<h2>{heading}</h2>{/if}
  <div {@attach card => card.append(...rows)}></div>
  {#if note}<p>{note}</p>{/if}
</section>
