<!-- A switch for something Windows remembers: it shows what is really set. -->
<script lang="ts">
  import { onMount } from "svelte";
  import TitleInfo from "$lib/components/TitleInfo.svelte";

  interface Props {
    id: string;
    label: string;
    hint: string;
    /** Shown when Windows refuses the change. */
    error: string;
    read: () => Promise<boolean>;
    write: (on: boolean) => Promise<boolean>;
  }
  const { id, label, hint, error, read, write }: Props = $props();

  let enabled = $state<boolean>();
  let busy = $state(false);
  let failed = $state(false);

  onMount(() => {
    read().then((value) => (enabled = value), () => (failed = true));
  });

  async function toggle(input: HTMLInputElement) {
    busy = true;
    failed = false;
    try {
      enabled = await write(input.checked);
    } catch {
      failed = true;
    } finally {
      input.checked = enabled ?? false;
      busy = false;
    }
  }
</script>

<div class="flex flex-col gap-1">
  <div class="flex items-center justify-between gap-4">
    <TitleInfo title={label} info={hint} for={id} />
    <input
      {id}
      type="checkbox"
      role="switch"
      class="switch"
      checked={enabled ?? false}
      disabled={enabled === undefined || busy}
      onchange={(event) => void toggle(event.currentTarget)}
    />
  </div>
  {#if failed}
    <p role="alert" class="text-xs text-risk-review">{error}</p>
  {/if}
</div>
