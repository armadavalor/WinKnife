<!-- "When closing the window": undoes "Don't ask again" from the close dialog. -->
<script lang="ts">
  import { onMount } from "svelte";

  import { closeBehaviorGet, closeBehaviorSet, type CloseBehavior } from "$lib/api";
  import TitleInfo from "$lib/components/TitleInfo.svelte";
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
  <div class="flex flex-wrap items-center justify-between gap-4">
    <TitleInfo title={t("closeDialog.setting")} info={t("closeDialog.settingHint")} for="close-behavior" />
    <select
      id="close-behavior"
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
  </div>
  {#if failed}
    <p role="alert" class="text-xs text-risk-review">{t("closeDialog.failed")}</p>
  {/if}
</div>
