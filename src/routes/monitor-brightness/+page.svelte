<script lang="ts">
  import { onMount } from "svelte";
  import {
    applyBrightnessProfile, listBrightnessProfiles, listMonitorBrightness,
    onMonitorBrightnessChanged, saveBrightnessProfile, setBrightnessTrayLocale, undoBrightnessProfile,
  } from "$lib/api";
  import { hasMonitorContrast, relativeBrightness } from "$lib/brightnessQueue";
  import EmptyState from "$lib/components/EmptyState.svelte";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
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

  const SYNC_MODE_KEY = "winknife.brightness.syncMode";
  // The user's choice survives navigation and restarts.
  let syncMode = $state<"equal" | "relative">(
    localStorage.getItem(SYNC_MODE_KEY) === "equal" ? "equal" : "relative",
  );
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
</script>

<svelte:window onpointerup={endPointer} onpointercancel={endPointer} onblur={endGesture} />

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.monitor-brightness.name")} info={t("module.monitor-brightness.description")} />
  <div class="flex items-center justify-end">
    <button type="button" class="btn-outline" disabled={loading || busy} onclick={() => void refresh()}>
      {t("monitorBrightness.refresh")}
    </button>
  </div>

  {#if loadFailed}
    <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.loadFailed")}</p>
  {:else if loading && monitors.length === 0}
    <LoadingNote text={t("monitorBrightness.loading")} />
  {:else if monitors.length === 0}
    <EmptyState message={t("monitorBrightness.empty")} />
  {/if}

  {#if controllable.length > 0}
    {@const relative = syncMode === "relative"}
    {@const displayValue = mixed ? t("monitorBrightness.mixed") : t("monitorBrightness.percent", { value: together })}
    <div class="flex flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-5">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <label for="brightness-all" class="text-sm font-medium">{t("monitorBrightness.all")}</label>
        <select
          aria-label={t("monitorBrightness.syncMode")}
          class="btn-outline"
          bind:value={syncMode}
          onchange={endGesture}
          disabled={disabled}
        >
          <option value="relative">{t("monitorBrightness.relative")}</option>
          <option value="equal">{t("monitorBrightness.equal")}</option>
        </select>
      </div>
      <input
        id="brightness-all" type="range" min={relative ? -100 : 0} max="100"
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
      <p class="text-sm text-ink-muted">{relative ? t("monitorBrightness.relativeHint") : displayValue}</p>
    </div>
  {/if}

  {#each monitors as monitor (monitor.id)}
    {@const name = monitor.name === `Display ${monitor.number}`
      ? t("monitorBrightness.display", { number: monitor.number })
      : monitor.name}
    {@const percent = drafts.percent[monitor.id]?.percent ?? monitor.percent}
    {@const contrast = drafts.contrastPercent[monitor.id]?.percent ?? monitor.contrastPercent}
    <div class="flex flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-5">
      <label class="flex flex-col gap-3">
        <span class="flex justify-between gap-4 text-sm font-medium">
          {name}
          {#if percent !== null}
            <span class="tabular-nums">{t("monitorBrightness.percent", { value: percent })}</span>
          {/if}
        </span>
        <input
          type="range" min="0" max="100" value={percent ?? 0}
          disabled={percent === null || disabled}
          aria-describedby={percent === null ? `brightness-help-${monitor.number}` : undefined}
          oninput={(event) => change(monitor, event.currentTarget.valueAsNumber)}
        />
      </label>
      {#if percent === null}
        <p id={`brightness-help-${monitor.number}`} class="text-sm text-ink-muted">
          {t(monitor.internal ? "monitorBrightness.internalUnavailable" : "monitorBrightness.ddcUnavailable")}
        </p>
      {:else if failed.percent[monitor.id]}
        <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.writeFailed")}</p>
      {/if}

      {#if hasMonitorContrast(monitor) && contrast !== null}
        <label class="flex flex-col gap-3">
          <span class="flex justify-between gap-4 text-sm font-medium">
            {t("monitorBrightness.contrast")}
            <span class="tabular-nums">{t("monitorBrightness.percent", { value: contrast })}</span>
          </span>
          <input
            type="range" min="0" max="100" value={contrast} disabled={disabled}
            oninput={(event) => change(monitor, event.currentTarget.valueAsNumber, "contrastPercent")}
          />
        </label>
        {#if failed.contrastPercent[monitor.id]}
          <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.contrastFailed")}</p>
        {/if}
      {/if}
      <CapabilityCard {monitor} revision={capabilityRevision} />
    </div>
  {/each}

  <section class="flex flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-5">
    <h2 class="text-sm font-semibold">{t("monitorBrightness.profiles")}</h2>
    <div class="flex flex-wrap gap-2">
      <select class="btn-outline" aria-label={t("monitorBrightness.profiles")} bind:value={selectedProfile} disabled={busy}>
        {#each presets as preset}
          <option value={preset}>{t(`monitorBrightness.preset.${preset}`)}</option>
        {/each}
        {#each profiles as profile (profile.id)}
          <option value={profile.id}>{profile.name}</option>
        {/each}
      </select>
      <button type="button" class="btn-outline" disabled={disabled || !hasControls || hasDrafts} onclick={() => void profileOperation("apply")}>
        {t("monitorBrightness.apply")}
      </button>
      <button type="button" class="btn-outline" disabled={!canUndo || busy || loading || hasDrafts} onclick={() => void profileOperation("undo")}>
        {t("monitorBrightness.undo")}
      </button>
    </div>
    <form
      class="flex flex-wrap gap-2"
      onsubmit={(event) => {
        event.preventDefault();
        if (profileName.trim() && !disabled && !hasDrafts && hasControls) void profileOperation("save");
      }}
    >
      <input
        class="rounded-lg border border-surface-2 bg-transparent px-3 py-2 text-sm"
        aria-label={t("monitorBrightness.profileName")} placeholder={t("monitorBrightness.profileName")}
        bind:value={profileName} maxlength="80" required disabled={busy}
      />
      <button type="submit" class="btn-outline" disabled={disabled || !hasControls || hasDrafts || !profileName.trim()}>
        {t("monitorBrightness.saveProfile")}
      </button>
    </form>
    {#if profilesLoadFailed || profileFailed}
      <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.profileFailed")}</p>
    {:else if batch}
      <p role="status" class="text-sm text-ink-muted">{t("monitorBrightness.batch", { applied: batch.applied, skipped: batch.skipped, failed: batch.failed })}</p>
    {:else if profileSaved}
      <p role="status" class="text-sm text-ink-muted">{t("monitorBrightness.profileSaved")}</p>
    {/if}
  </section>
</div>
