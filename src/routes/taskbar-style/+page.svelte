<script lang="ts">
  import { onMount } from "svelte";

  import { taskbarStyleGet, taskbarStyleSet } from "$lib/api";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import StartWithWindows from "$lib/components/StartWithWindows.svelte";
  import { t } from "$lib/i18n";
  import type { TaskbarMode, TaskbarSettings, TaskbarStatus } from "$lib/types";

  const modes = ["normal", "clear", "opaque", "blur", "acrylic"] satisfies TaskbarMode[];
  const fieldClass = "rounded-lg border border-surface-3 bg-surface-0 px-3 py-2 text-ink";

  let status = $state<TaskbarStatus>();
  let options = $state<TaskbarSettings>();
  let saving = $state(false);
  let saved = $state(false);
  let loadFailed = $state(false);
  let saveFailed = $state(false);
  let saveRevision = 0;

  const color = $derived(
    "#" + (options?.rgba.slice(0, 3) ?? [0, 0, 0])
      .map((channel) => channel.toString(16).padStart(2, "0")).join(""),
  );
  const opacity = $derived(Math.round(((options?.rgba[3] ?? 255) * 100) / 255));
  const selectedModes = $derived([options?.mode, options?.maximizedMode]);
  const acceptsOpacity = $derived(selectedModes.includes("blur") || selectedModes.includes("acrylic"));
  const acceptsColor = $derived(acceptsOpacity || selectedModes.includes("opaque"));

  onMount(() => {
    let active = true;
    let refreshing = false;

    async function refresh() {
      if (saving || refreshing) return;
      refreshing = true;
      const revision = saveRevision;
      try {
        const current = await taskbarStyleGet();
        if (active && !saving && revision === saveRevision) {
          status = current;
          options ??= current.settings;
          loadFailed = false;
        }
      } catch {
        if (active && !status) loadFailed = true;
      } finally {
        refreshing = false;
      }
    }

    void refresh();
    const timer = window.setInterval(() => {
      if (!document.hidden) void refresh();
    }, 2000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  });

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!options || saving) return;
    saveRevision += 1;
    saving = true;
    saved = false;
    saveFailed = false;
    try {
      status = await taskbarStyleSet($state.snapshot(options));
      options = status.settings;
      saved = true;
    } catch {
      saveFailed = true;
    } finally {
      saving = false;
    }
  }

  function setColor(value: string) {
    if (!options) return;
    options.rgba = [
      Number.parseInt(value.slice(1, 3), 16),
      Number.parseInt(value.slice(3, 5), 16),
      Number.parseInt(value.slice(5, 7), 16),
      options.rgba[3],
    ];
  }
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.taskbar-style.name")} info={t("module.taskbar-style.description")} />

  {#if loadFailed}
    <p role="alert" class="text-sm text-risk-danger">{t("taskbarStyle.loadFailed")}</p>
  {:else if !status}
    <LoadingNote text={t("dashboard.loading")} />
  {/if}
  <div aria-live="polite" class="contents">
    {#if status?.support === "unsupported"}
      <p class="text-sm text-ink-muted">{t("taskbarStyle.unsupported")}</p>
    {:else if status?.support === "limited"}
      <p class="text-sm text-risk-review">{t("taskbarStyle.limited")}</p>
    {/if}
    {#if status?.conflict}
      <p class="text-sm text-risk-review">{t("taskbarStyle.conflict")}</p>
    {/if}
    {#if status?.applyFailed}
      <p class="text-sm text-risk-review">{t("taskbarStyle.applyFailed")}</p>
    {/if}
  </div>

  {#if options}
    <form
      class="rounded-xl border border-surface-2 bg-surface-1 p-6"
      onsubmit={save}
      onchange={() => (saved = false)}
    >
      <fieldset disabled={saving || status?.support === "unsupported"} class="flex flex-col gap-4">
        <label class="flex items-center gap-2 text-sm">
          <input type="checkbox" bind:checked={options.enabled} />
          {t("taskbarStyle.enabled")}
        </label>
        <div class="grid gap-4 sm:grid-cols-2">
          <label class="flex flex-col gap-2 text-sm">
            {t("taskbarStyle.mode")}
            <select class={fieldClass} bind:value={options.mode}>
              {#each modes as mode (mode)}
                <option value={mode}>{t(`taskbarStyle.${mode}`)}</option>
              {/each}
            </select>
          </label>
          <label class="flex flex-col gap-2 text-sm">
            {t("taskbarStyle.maximizedMode")}
            <select class={fieldClass} bind:value={options.maximizedMode}>
              <option value={null}>{t("taskbarStyle.sameMode")}</option>
              {#each modes as mode (mode)}
                <option value={mode}>{t(`taskbarStyle.${mode}`)}</option>
              {/each}
            </select>
          </label>
          <label class="flex flex-col gap-2 text-sm">
            {t("taskbarStyle.color")}
            <input
              type="color"
              value={color}
              class="h-10 w-16"
              disabled={!acceptsColor}
              oninput={(event) => setColor(event.currentTarget.value)}
            />
          </label>
          <label class="flex flex-col gap-2 text-sm">
            <span>{t("taskbarStyle.opacity")} · {opacity}%</span>
            <input
              type="range"
              min="0"
              max="100"
              value={opacity}
              disabled={!acceptsOpacity}
              oninput={(event) => {
                if (options) options.rgba[3] = Math.round(event.currentTarget.valueAsNumber * 255 / 100);
              }}
            />
          </label>
        </div>
        <button type="submit" class="btn-primary self-start">
          {saving ? t("settings.saving") : t("settings.save")}
        </button>
      </fieldset>
      {#if saveFailed}
        <p role="alert" class="mt-3 text-sm text-risk-danger">{t("taskbarStyle.saveFailed")}</p>
      {:else if saved}
        <p role="status" class="mt-3 text-sm text-ink-muted">{t("settings.saved")}</p>
      {/if}
    </form>
    <div class="rounded-xl border border-surface-2 bg-surface-1 p-6"><StartWithWindows /></div>
  {/if}
</div>
