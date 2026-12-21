<!--
  Taskbar style as one card: a segmented style picker that applies at once,
  tint colour and opacity only for the styles that use them, the maximized
  window style, and Reset to default. Used by /taskbar-style and by /desktop.
-->
<script lang="ts">
  import { onMount } from "svelte";

  import { taskbarStyleGet, taskbarStyleSet } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import { t } from "$lib/i18n";
  import type { TaskbarMode, TaskbarSettings, TaskbarStatus } from "$lib/types";

  const modes = ["normal", "clear", "opaque", "blur", "acrylic"] satisfies TaskbarMode[];
  /** Same values as the backend's `TaskbarSettings::default()`. */
  const DEFAULTS: TaskbarSettings = { enabled: false, mode: "clear", rgba: [32, 32, 32, 192], maximizedMode: null };

  let status = $state<TaskbarStatus>();
  let options = $state<TaskbarSettings>();
  let saving = $state(false);
  let loadFailed = $state(false);
  let saveFailed = $state(false);
  let saveRevision = 0;
  let refresh: () => Promise<void> = async () => {};

  /** The style the segments show: "normal" stands for "leave the taskbar alone". */
  const shown = $derived<TaskbarMode>(options?.enabled ? options.mode : "normal");
  const color = $derived(
    "#" + (options?.rgba.slice(0, 3) ?? [0, 0, 0]).map((channel) => channel.toString(16).padStart(2, "0")).join(""),
  );
  const opacity = $derived(Math.round(((options?.rgba[3] ?? 255) * 100) / 255));
  const selectedModes = $derived(options?.enabled ? [options.mode, options.maximizedMode] : []);
  const acceptsOpacity = $derived(selectedModes.includes("blur") || selectedModes.includes("acrylic"));
  const acceptsColor = $derived(acceptsOpacity || selectedModes.includes("opaque"));

  onMount(() => {
    let active = true;
    let refreshing = false;

    refresh = async () => {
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
    };

    void refresh();
    const timer = window.setInterval(() => {
      if (!document.hidden) void refresh();
    }, 2000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  });

  async function apply(next: TaskbarSettings) {
    saveRevision += 1;
    options = next;
    saving = true;
    saveFailed = false;
    try {
      status = await taskbarStyleSet(next);
      options = status.settings;
    } catch {
      saveFailed = true;
    } finally {
      saving = false;
    }
  }

  function pick(mode: TaskbarMode) {
    if (!options) return;
    const snapshot = $state.snapshot(options);
    void apply(mode === "normal" ? { ...snapshot, enabled: false } : { ...snapshot, enabled: true, mode });
  }

  function hexToRgb(value: string): [number, number, number] {
    return [1, 3, 5].map((start) => Number.parseInt(value.slice(start, start + 2), 16)) as [number, number, number];
  }
</script>

<section
  id="taskbar-style"
  aria-labelledby="taskbar-title"
  class="flex scroll-mt-6 flex-col gap-4 rounded-2xl border border-surface-3 bg-surface-1 p-5 shadow-sm"
>
  <header class="flex items-center justify-between gap-4">
    <h2 id="taskbar-title" class="flex items-center gap-2.5 text-lg font-semibold text-ink">
      <Icon name="panel-bottom" class="size-5 text-accent" />
      {t("module.taskbar-style.name")}
    </h2>
    {#if options}
      <button
        type="button"
        class="btn-ghost"
        disabled={saving || status?.support === "unsupported"}
        onclick={() => void apply({ ...DEFAULTS, rgba: [...DEFAULTS.rgba] })}
      >
        {t("desktop.resetDefault")}
      </button>
    {/if}
  </header>

  {#if loadFailed}
    <div role="alert" class="flex flex-wrap items-center gap-3 text-sm text-risk-danger">
      <p>{t("taskbarStyle.loadFailed")}</p>
      <button type="button" class="btn-outline" onclick={() => void refresh()}>{t("desktop.retry")}</button>
    </div>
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
    <fieldset disabled={saving || status?.support === "unsupported"} class="flex flex-col gap-4">
      <legend class="sr-only">{t("taskbarStyle.mode")}</legend>
      <div class="flex flex-wrap items-center gap-x-6 gap-y-4">
        <div
          role="radiogroup"
          aria-label={t("taskbarStyle.mode")}
          class="inline-flex flex-wrap rounded-xl border border-surface-3 bg-surface-0 p-1"
        >
          {#each modes as mode (mode)}
            <label
              class="cursor-pointer rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted transition-colors hover:text-ink has-[:checked]:bg-accent-soft has-[:checked]:text-ink has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-accent"
            >
              <input
                type="radio"
                name="taskbar-mode"
                class="sr-only"
                value={mode}
                checked={shown === mode}
                onchange={() => pick(mode)}
              />
              {t(`taskbarStyle.${mode}`)}
            </label>
          {/each}
        </div>

        {#if acceptsOpacity}
          <label class="flex min-w-48 flex-1 items-center gap-3 text-sm text-ink">
            {t("taskbarStyle.opacity")}
            <input
              type="range"
              min="0"
              max="100"
              class="flex-1 accent-accent"
              value={opacity}
              aria-valuetext={t("monitorBrightness.percent", { value: opacity })}
              oninput={(event) => {
                if (options) options.rgba[3] = Math.round((event.currentTarget.valueAsNumber * 255) / 100);
              }}
              onchange={() => options && void apply($state.snapshot(options))}
            />
            <span class="w-10 text-right tabular-nums">{t("monitorBrightness.percent", { value: opacity })}</span>
          </label>
        {/if}
        {#if acceptsColor}
          <label class="flex items-center gap-3 text-sm text-ink">
            {t("taskbarStyle.color")}
            <input
              type="color"
              value={color}
              class="h-8 w-12 cursor-pointer rounded border border-surface-3 bg-transparent"
              onchange={(event) => {
                if (!options) return;
                const snapshot = $state.snapshot(options);
                void apply({ ...snapshot, rgba: [...hexToRgb(event.currentTarget.value), snapshot.rgba[3]] });
              }}
            />
          </label>
        {/if}
      </div>

      {#if options.enabled}
        <label class="flex flex-wrap items-center gap-3 text-sm text-ink">
          {t("taskbarStyle.maximizedMode")}
          <select
            class="rounded-lg border border-surface-3 bg-surface-2 px-2 py-1 text-sm text-ink"
            value={options.maximizedMode ?? ""}
            onchange={(event) => {
              if (!options) return;
              const value = event.currentTarget.value;
              const maximizedMode = modes.find((mode) => mode === value) ?? null;
              void apply({ ...$state.snapshot(options), maximizedMode });
            }}
          >
            <option value="">{t("taskbarStyle.sameMode")}</option>
            {#each modes as mode (mode)}
              <option value={mode}>{t(`taskbarStyle.${mode}`)}</option>
            {/each}
          </select>
        </label>
      {/if}
    </fieldset>
    {#if saveFailed}
      <p role="alert" class="text-sm text-risk-danger">{t("taskbarStyle.saveFailed")}</p>
    {/if}
  {/if}
</section>
