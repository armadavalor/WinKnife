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
  <label class="flex items-center gap-3 text-sm text-ink">
    <input
      type="checkbox"
      role="switch"
      checked={enabled ?? false}
      disabled={enabled === undefined || busy}
      onchange={(event) => void toggle(event.currentTarget.checked)}
    />
    {t("autostart.label")}
  </label>
  <p class="pl-7 text-xs text-ink-muted">{t("autostart.hint")}</p>
  {#if failed}
    <p role="alert" class="pl-7 text-xs text-risk-review">{t("autostart.error")}</p>
  {/if}
</div>
