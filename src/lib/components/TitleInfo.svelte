<!--
  Summary first, details on click: a short bold title, with the longer
  explanation behind an (i) popover instead of grey text under it.
  `for` makes the title the label of that control.
-->
<script lang="ts">
  import InfoTip from "$lib/components/InfoTip.svelte";

  interface Props {
    title: string;
    /** The explanation; shown only when the (i) is hovered, focused or clicked. */
    info?: string;
    tag?: "h1" | "h2" | "h3" | "span";
    /** Id of the control this title labels. */
    for?: string;
    id?: string;
    class?: string;
  }

  let { title, info, tag = "span", for: control, id, class: titleClass = "text-sm font-semibold text-ink" }: Props = $props();
</script>

<span class="flex min-w-0 items-center gap-1.5">
  {#if control}
    <label for={control} {id} class={titleClass}>{title}</label>
  {:else}
    <svelte:element this={tag} {id} class={titleClass}>{title}</svelte:element>
  {/if}
  {#if info}
    <InfoTip text={info} />
  {/if}
</span>
