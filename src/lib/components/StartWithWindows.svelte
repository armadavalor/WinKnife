<script lang="ts">
  import { onMount } from "svelte";
  import { autostartGet, autostartSet } from "$lib/api";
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
  <label class="flex items-center justify-between gap-4 text-sm text-ink">
    {t("autostart.label")}
    <input
      type="checkbox"
      role="switch"
      class="switch"
      checked={enabled ?? false}
      disabled={enabled === undefined || busy}
      aria-describedby="autostart-hint"
      onchange={(event) => void toggle(event.currentTarget.checked)}
    />
  </label>
  <p id="autostart-hint" class="text-xs text-ink-muted">{t("autostart.hint")}</p>
  {#if failed}
    <p role="alert" class="text-xs text-risk-review">{t("autostart.error")}</p>
  {/if}
</div>
