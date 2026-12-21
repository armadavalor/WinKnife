<script lang="ts">
  import { onMount } from "svelte";
  import { autostartGet, autostartSet } from "$lib/api";
  import TitleInfo from "$lib/components/TitleInfo.svelte";
  import { t } from "$lib/i18n";

  let enabled = $state<boolean>();
  let busy = $state(false);
  let failed = $state(false);

  onMount(() => {
    autostartGet().then((value) => (enabled = value), () => (failed = true));
  });

  async function toggle(next: boolean) {
    busy = true;
    failed = false;
    try {
      enabled = await autostartSet(next);
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex flex-col gap-1">
  <div class="flex items-center justify-between gap-4">
    <TitleInfo title={t("autostart.label")} info={t("autostart.hint")} for="autostart" />
    <input
      id="autostart"
      type="checkbox"
      role="switch"
      class="switch"
      checked={enabled ?? false}
      disabled={enabled === undefined || busy}
      onchange={(event) => void toggle(event.currentTarget.checked)}
    />
  </div>
  {#if failed}
    <p role="alert" class="text-xs text-risk-review">{t("autostart.error")}</p>
  {/if}
</div>
