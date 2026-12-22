<!--
  A page's title, for screen readers only: the title bar already shows the
  page name, and the old subtitle moves there as an (i) next to it.
  Page-level controls, if any, keep a row of their own at the top.
-->
<script lang="ts">
  import type { Snippet } from "svelte";

  import { pageInfo } from "$lib/stores/pageInfo.svelte";

  interface Props {
    title: string;
    /** What the page is for; reachable through the (i) in the title bar. */
    info?: string;
    /** Right-aligned controls. */
    actions?: Snippet;
  }

  let { title, info, actions }: Props = $props();

  const owner = {};
  $effect(() => {
    pageInfo.set(owner, info);
    return () => pageInfo.clear(owner);
  });
</script>

<h1 class="sr-only">{title}</h1>
{#if actions}
  <div class="flex items-center justify-end gap-2">{@render actions()}</div>
{/if}
