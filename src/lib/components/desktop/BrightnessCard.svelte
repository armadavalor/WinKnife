<!--
  Monitor brightness as one card: a numbered display diagram, one row per
  display (name, slider, percentage), all displays together with Equal /
  Keep differences, and profiles. A display that cannot be read or written
  gets its own message and Try again, so the others stay usable.
  Used by /monitor-brightness and by /desktop.
-->
<script lang="ts">
  import { onMount } from "svelte";

  import {
    applyBrightnessProfile,
    listBrightnessProfiles,
    listMonitorBrightness,
    onMonitorBrightnessChanged,
    saveBrightnessProfile,
    setBrightnessTrayLocale,
    undoBrightnessProfile,
  } from "$lib/api";
  import { hasMonitorContrast, readSyncMode, relativeBrightness, SYNC_MODE_KEY, type SyncMode } from "$lib/brightnessQueue";
  import Icon from "$lib/components/Icon.svelte";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import TitleInfo from "$lib/components/TitleInfo.svelte";
  import { t } from "$lib/i18n";
  import { locale } from "$lib/stores/locale.svelte";
  import { queueMonitorBrightness, queueMonitorContrast } from "$lib/stores/monitorBrightness";
  import type { BrightnessBatch, BrightnessProfile, MonitorBrightnessRow } from "$lib/types";
  import CapabilityCard from "./CapabilityCard.svelte";

  type Control = "percent" | "contrastPercent";
  type Draft = { percent: number; revision: number };

  let monitors = $state<MonitorBrightnessRow[]>([]);
  let drafts = $state<Record<Control, Record<string, Draft>>>({ percent: {}, contrastPercent: {} });
  let failed = $state<Record<Control, Record<string, boolean>>>({ percent: {}, contrastPercent: {} });
  let loading = $state(true);
  let loadFailed = $state(false);
  let active = false;
  let refreshRequested = false;
  let reading = false;
  let revision = 0;
  let capabilityRevision = $state(0);
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;

  // The user's choice survives navigation and restarts.
  let syncMode = $state<SyncMode>(readSyncMode(localStorage.getItem(SYNC_MODE_KEY)));
  $effect(() => localStorage.setItem(SYNC_MODE_KEY, syncMode));
  let gesture: { id: string; value: number }[] | undefined;
  let pointerId: number | undefined;
  let groupPosition = $state<number | null>(null);

  const presets = ["game", "reading", "night"] as const;
  let profiles = $state<BrightnessProfile[]>([]);
  let selectedProfile = $state<string>("game");
  let profileName = $state("");
  let busy = $state(false);
  let canUndo = $state(false);
  let profilesLoadFailed = $state(false);
  let profileFailed = $state(false);
  let profileSaved = $state(false);
  let batch = $state<BrightnessBatch | null>(null);

  const controllable = $derived(monitors.filter((monitor) => monitor.percent !== null));
  const values = $derived(controllable.map((monitor) => drafts.percent[monitor.id]?.percent ?? monitor.percent ?? 0));
  const together = $derived(values[0] ?? 0);
  const mixed = $derived(values.some((value) => value !== together));
  const hasDrafts = $derived(Object.keys(drafts.percent).length + Object.keys(drafts.contrastPercent).length > 0);
  const disabled = $derived(loading || loadFailed || busy);
  const hasControls = $derived(controllable.length > 0 || monitors.some(hasMonitorContrast));

  async function refresh() {
    refreshRequested = true;
    if (!active || reading || hasDrafts || gesture || busy) return;
    refreshRequested = false;
    reading = true;
    loading = true;
    const [displays, saved] = await Promise.allSettled([listMonitorBrightness(), listBrightnessProfiles()]);
    reading = false;
    if (!active) return;
    loadFailed = displays.status === "rejected";
    if (displays.status === "fulfilled") monitors = displays.value;
    profilesLoadFailed = saved.status === "rejected";
    if (saved.status === "fulfilled") {
      profiles = saved.value.profiles;
      canUndo = saved.value.canUndo;
    }
    loading = false;
    if (refreshRequested) void refresh();
  }

  /** Try a display again after a failed write: forget the error and read it back. */
  function retry(id: string) {
    failed.percent[id] = false;
    failed.contrastPercent[id] = false;
    void refresh();
  }

  function change(monitor: MonitorBrightnessRow, percent: number, control: Control = "percent") {
    const id = monitor.id;
    if ((drafts[control][id]?.percent ?? monitor[control]) === percent && !failed[control][id]) return;
    const requested = ++revision;
    drafts[control][id] = { percent, revision: requested };
    failed[control][id] = false;
    const queue = control === "percent" ? queueMonitorBrightness : queueMonitorContrast;
    queue(id, percent, (applied) => {
      if (!active) return;
      const current = monitors.find((item) => item.id === id);
      if (current && applied !== null) current[control] = applied;
      if (drafts[control][id]?.revision === requested) {
        delete drafts[control][id];
        failed[control][id] = applied === null;
        if (applied === null) refreshRequested = true;
      }
      if (refreshRequested && !hasDrafts) void refresh();
    });
  }

  function startGesture() {
    gesture ??= controllable.map((monitor, index) => ({ id: monitor.id, value: values[index] }));
  }

  function endGesture() {
    gesture = undefined;
    pointerId = undefined;
    groupPosition = null;
    if (refreshRequested) void refresh();
  }

  function endPointer(event: PointerEvent) {
    if (event.pointerId === pointerId) endGesture();
  }

  const rangeKeys = new Set(["ArrowLeft", "ArrowRight", "ArrowDown", "ArrowUp", "Home", "End", "PageDown", "PageUp"]);

  function changeTogether(position: number) {
    groupPosition = position;
    if (syncMode === "equal") {
      for (const monitor of controllable) change(monitor, position);
    } else {
      const oneInput = !gesture;
      startGesture();
      const baseline = gesture ?? [];
      const adjusted = relativeBrightness(baseline.map(({ value }) => value), position);
      baseline.forEach(({ id }, index) => {
        const monitor = controllable.find((item) => item.id === id);
        if (monitor) change(monitor, adjusted[index]);
      });
      if (oneInput) endGesture();
    }
  }

  async function profileOperation(operation: "save" | "apply" | "undo") {
    busy = true;
    profileFailed = false;
    profileSaved = false;
    batch = null;
    try {
      await Promise.all([queueMonitorBrightness.whenIdle(), queueMonitorContrast.whenIdle()]);
      if (operation === "save") {
        const profile = await saveBrightnessProfile(profileName);
        void setBrightnessTrayLocale(locale.current).catch(() => {});
        if (!active) return;
        profiles = [...profiles, profile];
        selectedProfile = profile.id;
        profileName = "";
        profileSaved = true;
      } else {
        const result = operation === "apply"
          ? await applyBrightnessProfile(selectedProfile)
          : await undoBrightnessProfile();
        if (!active) return;
        batch = result;
        canUndo = result.canUndo;
        failed = { percent: {}, contrastPercent: {} };
      }
    } catch {
      if (active) profileFailed = true;
    } finally {
      if (active) {
        busy = false;
        void refresh();
      }
    }
  }

  onMount(() => {
    active = true;
    let unsubscribe: (() => void) | undefined;
    void onMonitorBrightnessChanged(() => {
      clearTimeout(refreshTimer);
      refreshTimer = setTimeout(() => {
        capabilityRevision++;
        void refresh();
      }, 250);
    }).then((stop) => {
      if (active) unsubscribe = stop;
      else stop();
    }).catch(() => {}).finally(() => {
      if (active) void refresh();
    });
    return () => {
      active = false;
      clearTimeout(refreshTimer);
      unsubscribe?.();
    };
  });

  function displayName(monitor: MonitorBrightnessRow): string {
    return monitor.name === `Display ${monitor.number}`
      ? t("monitorBrightness.display", { number: monitor.number })
      : monitor.name;
  }

  const selectClass = "rounded-lg border border-surface-3 bg-surface-2 px-2 py-1.5 text-sm text-ink";
</script>

<svelte:window onpointerup={endPointer} onpointercancel={endPointer} onblur={endGesture} />

<section
  id="monitor-brightness"
  aria-labelledby="brightness-title"
  class="flex scroll-mt-6 flex-col gap-4 rounded-2xl border border-surface-3 bg-surface-1 p-5 shadow-sm"
>
  <header class="flex items-center justify-between gap-4">
    <h2 id="brightness-title" class="flex items-center gap-2.5 text-lg font-semibold text-ink">
      <Icon name="sun" class="size-5 text-accent" />
      {t("module.monitor-brightness.name")}
    </h2>
    <button type="button" class="btn-ghost gap-1.5" disabled={loading || busy} onclick={() => void refresh()}>
      <Icon name="refresh-cw" class="size-4" />
      {t("monitorBrightness.refresh")}
    </button>
  </header>

  {#if loadFailed}
    <div role="alert" class="flex flex-wrap items-center gap-3 text-sm text-risk-danger">
      <p>{t("monitorBrightness.loadFailed")}</p>
      <button type="button" class="btn-outline" disabled={loading} onclick={() => void refresh()}>{t("desktop.retry")}</button>
    </div>
  {:else if loading && monitors.length === 0}
    <LoadingNote text={t("monitorBrightness.loading")} />
  {:else if monitors.length === 0}
    <p class="text-sm text-ink-muted">{t("monitorBrightness.empty")}</p>
  {/if}

  {#if monitors.length > 0}
    <div class="grid items-start gap-5 md:grid-cols-[minmax(0,15rem)_minmax(0,1fr)]">
      <!-- Displays in Windows' numbering; the rows beside it carry the same numbers. -->
      <div
        class="flex min-h-28 items-end justify-center gap-3 rounded-xl border border-surface-3 bg-surface-0 p-4"
        aria-hidden="true"
      >
        {#each monitors as monitor (monitor.id)}
          <div class="flex flex-col items-center gap-1">
            <div
              class="grid h-14 w-20 place-items-center rounded-md border-2 text-lg font-semibold {monitor.percent === null
                ? 'border-dashed border-surface-3 text-ink-muted'
                : 'border-accent bg-accent-soft text-ink'}"
            >
              {monitor.number}
            </div>
            <div class="h-1 w-8 rounded bg-surface-3"></div>
          </div>
        {/each}
      </div>

      <ul class="flex flex-col gap-4">
        {#each monitors as monitor (monitor.id)}
          {@const name = displayName(monitor)}
          {@const percent = drafts.percent[monitor.id]?.percent ?? monitor.percent}
          {@const contrast = drafts.contrastPercent[monitor.id]?.percent ?? monitor.contrastPercent}
          <li class="flex flex-col gap-2">
            <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)_3rem] items-center gap-3">
              <label for="brightness-{monitor.id}" class="truncate text-sm font-medium text-ink">
                {monitor.number} · {name}
              </label>
              <input
                id="brightness-{monitor.id}"
                type="range" min="0" max="100" value={percent ?? 0}
                class="accent-accent"
                disabled={percent === null || disabled}
                aria-describedby={percent === null ? `brightness-help-${monitor.number}` : undefined}
                aria-valuetext={percent === null ? undefined : t("monitorBrightness.percent", { value: percent })}
                oninput={(event) => change(monitor, event.currentTarget.valueAsNumber)}
              />
              <span class="text-right text-sm tabular-nums text-ink">
                {percent === null ? "—" : t("monitorBrightness.percent", { value: percent })}
              </span>
            </div>
            {#if percent === null}
              <div class="flex flex-wrap items-center gap-3">
                <p id={`brightness-help-${monitor.number}`} class="min-w-0 flex-1 text-sm text-ink-muted">
                  {t(monitor.internal ? "monitorBrightness.internalUnavailable" : "monitorBrightness.ddcUnavailable")}
                </p>
                <button type="button" class="btn-outline" disabled={loading} onclick={() => retry(monitor.id)}>{t("desktop.retry")}</button>
              </div>
            {:else if failed.percent[monitor.id]}
              <div role="alert" class="flex flex-wrap items-center gap-3">
                <p class="min-w-0 flex-1 text-sm text-risk-danger">{t("monitorBrightness.writeFailed")}</p>
                <button type="button" class="btn-outline" disabled={loading} onclick={() => retry(monitor.id)}>{t("desktop.retry")}</button>
              </div>
            {/if}

            {#if hasMonitorContrast(monitor) && contrast !== null}
              <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)_3rem] items-center gap-3">
                <label for="contrast-{monitor.id}" class="truncate text-sm text-ink-muted">{t("monitorBrightness.contrast")}</label>
                <input
                  id="contrast-{monitor.id}"
                  type="range" min="0" max="100" value={contrast} disabled={disabled}
                  class="accent-accent"
                  aria-valuetext={t("monitorBrightness.percent", { value: contrast })}
                  oninput={(event) => change(monitor, event.currentTarget.valueAsNumber, "contrastPercent")}
                />
                <span class="text-right text-sm tabular-nums text-ink">{t("monitorBrightness.percent", { value: contrast })}</span>
              </div>
              {#if failed.contrastPercent[monitor.id]}
                <div role="alert" class="flex flex-wrap items-center gap-3">
                  <p class="min-w-0 flex-1 text-sm text-risk-danger">{t("monitorBrightness.contrastFailed")}</p>
                  <button type="button" class="btn-outline" disabled={loading} onclick={() => retry(monitor.id)}>{t("desktop.retry")}</button>
                </div>
              {/if}
            {/if}
            <CapabilityCard {monitor} revision={capabilityRevision} />
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  {#if controllable.length > 1}
    {@const relative = syncMode === "relative"}
    {@const displayValue = mixed ? t("monitorBrightness.mixed") : t("monitorBrightness.percent", { value: together })}
    <div class="flex flex-col gap-3 border-t border-surface-3 pt-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <TitleInfo
          title={t("monitorBrightness.all")}
          info={relative ? t("monitorBrightness.relativeHint") : undefined}
          for="brightness-all"
        />
        <div
          role="radiogroup"
          aria-label={t("monitorBrightness.syncMode")}
          class="inline-flex rounded-xl border border-surface-3 bg-surface-0 p-1"
        >
          {#each ["equal", "relative"] as const as mode (mode)}
            <label
              class="cursor-pointer rounded-lg px-3 py-1 text-sm font-medium text-ink-muted transition-colors hover:text-ink has-[:checked]:bg-accent-soft has-[:checked]:text-ink has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-accent has-[:disabled]:cursor-default"
            >
              <input type="radio" name="brightness-sync" class="sr-only" value={mode} bind:group={syncMode} onchange={endGesture} {disabled} />
              {t(`monitorBrightness.${mode}`)}
            </label>
          {/each}
        </div>
      </div>
      <input
        id="brightness-all" type="range" min={relative ? -100 : 0} max="100"
        class="accent-accent"
        value={groupPosition ?? (relative ? 0 : together)} disabled={disabled}
        aria-valuetext={relative ? t("monitorBrightness.delta", { value: groupPosition ?? 0 }) : displayValue}
        onpointerdown={(event) => {
          if (!event.isPrimary || event.button !== 0) return;
          pointerId = event.pointerId;
          startGesture();
        }}
        onkeydown={(event) => {
          if (rangeKeys.has(event.key)) startGesture();
        }}
        onkeyup={(event) => {
          if (rangeKeys.has(event.key)) endGesture();
        }}
        onblur={endGesture}
        oninput={(event) => changeTogether(event.currentTarget.valueAsNumber)}
        onchange={() => { if (!gesture) endGesture(); }}
      />
      {#if !relative}
        <p class="text-sm font-medium tabular-nums text-ink">{displayValue}</p>
      {/if}
    </div>
  {/if}

  <div class="flex flex-col gap-3 border-t border-surface-3 pt-4">
    <div class="flex flex-wrap items-center gap-2">
      <label for="brightness-profile" class="mr-1 text-sm font-medium text-ink">{t("desktop.profile")}</label>
      <select id="brightness-profile" class={selectClass} bind:value={selectedProfile} disabled={busy}>
        {#each presets as preset}
          <option value={preset}>{t(`monitorBrightness.preset.${preset}`)}</option>
        {/each}
        {#each profiles as profile (profile.id)}
          <option value={profile.id}>{profile.name}</option>
        {/each}
      </select>
      <button type="button" class="btn-primary" disabled={disabled || !hasControls || hasDrafts} onclick={() => void profileOperation("apply")}>
        {t("monitorBrightness.apply")}
      </button>
      <button type="button" class="btn-outline" disabled={!canUndo || busy || loading || hasDrafts} onclick={() => void profileOperation("undo")}>
        {t("monitorBrightness.undo")}
      </button>
      <form
        class="ml-auto flex flex-wrap gap-2"
        onsubmit={(event) => {
          event.preventDefault();
          if (profileName.trim() && !disabled && !hasDrafts && hasControls) void profileOperation("save");
        }}
      >
        <input
          class="w-40 rounded-lg border border-surface-3 bg-surface-2 px-3 py-1.5 text-sm text-ink placeholder:text-ink-muted"
          aria-label={t("monitorBrightness.profileName")} placeholder={t("monitorBrightness.profileName")}
          bind:value={profileName} maxlength="80" required disabled={busy}
        />
        <button type="submit" class="btn-outline" disabled={disabled || !hasControls || hasDrafts || !profileName.trim()}>
          {t("desktop.saveProfile")}
        </button>
      </form>
    </div>
    {#if profilesLoadFailed || profileFailed}
      <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.profileFailed")}</p>
    {:else if batch}
      <p role="status" class="text-sm text-ink-muted">{t("monitorBrightness.batch", { applied: batch.applied, skipped: batch.skipped, failed: batch.failed })}</p>
    {:else if profileSaved}
      <p role="status" class="text-sm text-ink-muted">{t("monitorBrightness.profileSaved")}</p>
    {/if}
  </div>
</section>
