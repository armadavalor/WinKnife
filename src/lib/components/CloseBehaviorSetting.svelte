<!-- "When closing the window": undoes "Don't ask again" from the close dialog. -->
<script lang="ts">
  import { onMount } from "svelte";

  import { closeBehaviorGet, closeBehaviorSet, type CloseBehavior } from "$lib/api";
  import { t } from "$lib/i18n";

  const choices: CloseBehavior[] = ["ask", "tray", "quit"];
  let value = $state<CloseBehavior>();
  let failed = $state(false);

  onMount(() => {
    closeBehaviorGet().then((current) => (value = current), () => (failed = true));
  });

  async function change(next: CloseBehavior) {
    failed = false;
    try {
      value = await closeBehaviorSet(next);
    } catch {
      failed = true;
    }
  }
</script>

<div class="flex flex-col gap-1">
  <label class="flex flex-wrap items-center justify-between gap-4 text-sm text-ink">
    {t("closeDialog.setting")}
    <select
      class="rounded-lg border border-surface-3 bg-surface-2 px-2 py-1 text-sm text-ink"
      value={value ?? "ask"}
      disabled={value === undefined}
      onchange={(event) => {
        const next = choices.find((choice) => choice === event.currentTarget.value);
        if (next) void change(next);
      }}
    >
      {#each choices as choice (choice)}
        <option value={choice}>{t(`closeDialog.setting.${choice}`)}</option>
      {/each}
    </select>
  </label>
  <p class="text-xs text-ink-muted">{t("closeDialog.settingHint")}</p>
  {#if failed}
    <p role="alert" class="text-xs text-risk-review">{t("closeDialog.failed")}</p>
  {/if}
</div>
