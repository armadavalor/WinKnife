<!--
  Page title with the former subtitle tucked into an info popover (see TitleInfo).
-->
<script lang="ts">
  import type { Snippet } from "svelte";

  import TitleInfo from "$lib/components/TitleInfo.svelte";

  interface Props {
    title: string;
    /** The old subtitle; reachable through the (i) button. */
    info?: string;
    /** Right-aligned controls. */
    actions?: Snippet;
  }

  let { title, info, actions }: Props = $props();
</script>

<header class="flex items-center justify-between gap-4">
  <div class="on-sky min-w-0">
    <TitleInfo tag="h1" {title} {info} class="text-2xl font-semibold tracking-tight" />
  </div>
  {#if actions}
    <div class="flex items-center gap-2">{@render actions()}</div>
  {/if}
</header>
