<!--
  Every window of the app starts here. A sticky note is a small window of its
  own, so it gets the page alone; everything else gets the shell around it.
-->
<script lang="ts">
  import "../app.css";

  import { locale } from "$lib/stores/locale.svelte";

  let { data, children } = $props();

  // Before the first render, so no window flashes in the wrong language.
  locale.init();

  const Shell = $derived(data.Shell);
</script>

{#if Shell}
  <Shell>{@render children()}</Shell>
{:else}
  {@render children()}
{/if}
